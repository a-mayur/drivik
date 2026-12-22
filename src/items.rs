use std::sync::Arc;

use axum::Extension;
use axum::Json;
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::header::{
    ACCEPT_RANGES, CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE,
    RANGE,
};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Utc};
use futures_util::TryStreamExt;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::io::{AsyncSeekExt, AsyncWriteExt};
use unicode_normalization::UnicodeNormalization;
use uuid::Uuid;

use crate::access::{Access, Role, access};
use crate::app::AppState;
use crate::audit::{self, Actor, Client, Outcome};
use crate::auth::{Session, User};
use crate::error::{AppError, AppResult};
use crate::marks::note_used;
use crate::storage::{decrypt_range, private_file};

pub const ITEM_SELECT: &str = "SELECT i.id, i.owner_id, u.display_name AS owner_name, i.parent_id, i.kind, i.name, i.size, \
     i.created_at, i.updated_at, i.trashed_at FROM items i JOIN users u ON u.id = i.owner_id";

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct Item {
    pub id: Uuid,
    pub owner_id: Uuid,
    pub owner_name: String,
    pub parent_id: Option<Uuid>,
    pub kind: String,
    pub name: String,
    pub size: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub trashed_at: Option<DateTime<Utc>>,
}

impl Item {
    pub fn is_folder(&self) -> bool {
        self.kind == "folder"
    }
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Crumb {
    pub id: Uuid,
    pub name: String,
}

#[derive(Serialize)]
pub struct Owner {
    id: Uuid,
    display_name: String,
}

/// Writes accented letters as one character. macOS can send them as a letter and a separate accent,
/// which looks the same but would be another name.
pub fn composed(text: &str) -> String {
    text.nfc().collect()
}

pub fn validate_name(name: &str) -> AppResult<String> {
    let name = composed(name.trim());
    let bad = name.is_empty()
        || name.len() > 255
        || name == "."
        || name == ".."
        || name
            .chars()
            .any(|c| c == '/' || c == '\\' || c.is_control());
    if bad {
        return Err(AppError::bad_request(
            "INVALID_NAME",
            "Names can't be empty, longer than 255 bytes, \".\" or \"..\", or contain / or \\.",
        ));
    }
    Ok(name)
}

pub fn can_read(user: &User, owner_id: Uuid) -> bool {
    user.is_admin() || user.id == owner_id
}

pub fn can_write(user: &User, owner_id: Uuid) -> bool {
    user.has_drive() && can_read(user, owner_id)
}

pub async fn get_item(app: &AppState, id: Uuid) -> AppResult<Item> {
    sqlx::query_as(&format!("{ITEM_SELECT} WHERE i.id = $1"))
        .bind(id)
        .fetch_optional(&app.db)
        .await?
        .ok_or_else(AppError::not_found)
}

pub async fn readable_item(app: &AppState, user: &User, id: Uuid) -> AppResult<(Item, Access)> {
    let item = get_item(app, id).await?;
    let found = access(app, user, item.id, item.owner_id).await?;
    let found = found.ok_or_else(AppError::not_found)?;
    Ok((item, found))
}

async fn item_with_role(app: &AppState, user: &User, id: Uuid, needed: Role) -> AppResult<Item> {
    let (item, found) = readable_item(app, user, id).await?;
    if found.role < needed {
        return Err(AppError::forbidden());
    }
    Ok(item)
}

pub async fn writable_item(app: &AppState, user: &User, id: Uuid) -> AppResult<Item> {
    item_with_role(app, user, id, Role::Editor).await
}

async fn owner(app: &AppState, id: Uuid) -> AppResult<(Owner, String)> {
    let row: Option<(Uuid, String, String)> =
        sqlx::query_as("SELECT id, display_name, role FROM users WHERE id = $1")
            .bind(id)
            .fetch_optional(&app.db)
            .await?;
    let (id, display_name, role) = row.ok_or_else(AppError::not_found)?;
    Ok((Owner { id, display_name }, role))
}

/// Where new items go: the owner's root (`parent` is None) or a live folder. Returns (owner_id, parent_id).
pub async fn writable_target(
    app: &AppState,
    user: &User,
    parent: Option<Uuid>,
    owner_id: Option<Uuid>,
) -> AppResult<(Uuid, Option<Uuid>)> {
    match parent {
        Some(parent_id) => {
            let folder = writable_item(app, user, parent_id).await?;
            if !folder.is_folder() {
                return Err(AppError::bad_request(
                    "NOT_A_FOLDER",
                    "The target is not a folder.",
                ));
            }
            if folder.trashed_at.is_some() {
                return Err(AppError::bad_request(
                    "IN_TRASH",
                    "The target folder is in the trash.",
                ));
            }
            Ok((folder.owner_id, Some(parent_id)))
        }
        None => {
            let owner_id = owner_id.unwrap_or(user.id);
            let (_, role) = owner(app, owner_id).await?;
            if !can_write(user, owner_id) {
                return Err(AppError::forbidden());
            }
            if role == "readonly" {
                return Err(AppError::bad_request(
                    "NO_DRIVE",
                    "Read-only users have no drive of their own.",
                ));
            }
            Ok((owner_id, None))
        }
    }
}

/// The folders from the drive root down to `folder`. Someone who only reaches the folder through a grant
/// sees the path from the highest folder shared with them, not the names of the folders above it.
async fn path_of(
    app: &AppState,
    user: &User,
    owner_id: Uuid,
    folder: Option<Uuid>,
) -> AppResult<Vec<Crumb>> {
    let Some(id) = folder else {
        return Ok(Vec::new());
    };
    let rows: Vec<(Uuid, String, bool)> = sqlx::query_as(
        "WITH RECURSIVE p AS (SELECT id, name, parent_id, 0 AS depth FROM items WHERE id = $1 \
         UNION ALL SELECT i.id, i.name, i.parent_id, p.depth + 1 FROM items i JOIN p ON i.id = p.parent_id) \
         SELECT id, name, EXISTS (SELECT 1 FROM grants g WHERE g.item_id = p.id AND g.user_id = $2) \
         FROM p ORDER BY depth DESC",
    )
    .bind(id)
    .bind(user.id)
    .fetch_all(&app.db)
    .await?;
    let full_path = user.id == owner_id || user.is_admin();
    let start = if full_path {
        0
    } else {
        rows.iter().position(|r| r.2).unwrap_or(rows.len())
    };
    Ok(rows
        .into_iter()
        .skip(start)
        .map(|(id, name, _)| Crumb { id, name })
        .collect())
}

#[allow(clippy::too_many_arguments)]
pub async fn note_admin_access(
    app: &AppState,
    user: &User,
    client: &Client,
    found: Access,
    owner_id: Uuid,
    what: &str,
    target: &str,
    id: Option<Uuid>,
) {
    if found.admin_override {
        audit::record(
            &app.db,
            Actor::User(user),
            client,
            "admin.access",
            target,
            Outcome::Ok,
            json!({"what": what, "owner": owner_id, "id": id}),
        )
        .await;
    }
}

#[derive(Deserialize)]
pub struct ListQuery {
    owner: Option<Uuid>,
}

#[derive(Serialize)]
pub struct Listing {
    owner: Owner,
    folder: Option<Item>,
    path: Vec<Crumb>,
    items: Vec<Item>,
    can_write: bool,
    role: Role,
    /// The admin sees this only through the admin role, and the visit is in the audit log.
    admin_view: bool,
}

pub async fn list(
    State(app): State<AppState>,
    client: Client,
    Extension(s): Extension<Session>,
    Path(id): Path<String>,
    Query(q): Query<ListQuery>,
) -> AppResult<Json<Listing>> {
    let user = &s.user;
    let (folder, owner_id, found) = if id == "root" {
        let owner_id = q.owner.unwrap_or(user.id);
        if !can_read(user, owner_id) {
            return Err(AppError::not_found());
        }
        let found = Access {
            role: Role::Owner,
            admin_override: owner_id != user.id,
        };
        (None, owner_id, found)
    } else {
        let id = Uuid::parse_str(&id).map_err(|_| AppError::not_found())?;
        let (folder, found) = readable_item(&app, user, id).await?;
        if !folder.is_folder() || folder.trashed_at.is_some() {
            return Err(AppError::not_found());
        }
        let owner_id = folder.owner_id;
        (Some(folder), owner_id, found)
    };
    let (owner, role) = owner(&app, owner_id).await?;
    let items: Vec<Item> = sqlx::query_as(&format!(
        "{ITEM_SELECT} WHERE i.owner_id = $1 AND i.parent_id IS NOT DISTINCT FROM $2 AND i.trashed_at IS NULL \
         ORDER BY i.kind DESC, lower(i.name)"
    ))
    .bind(owner_id)
    .bind(folder.as_ref().map(|f| f.id))
    .fetch_all(&app.db)
    .await?;
    let path = path_of(&app, user, owner_id, folder.as_ref().map(|f| f.id)).await?;
    let target = folder.as_ref().map_or_else(
        || format!("{}:/", owner.display_name),
        |f| format!("{}:{}", owner.display_name, f.name),
    );
    let folder_id = folder.as_ref().map(|f| f.id);
    note_admin_access(
        &app, user, &client, found, owner_id, "list", &target, folder_id,
    )
    .await;
    Ok(Json(Listing {
        can_write: found.role >= Role::Editor && user.has_drive() && role != "readonly",
        role: found.role,
        admin_view: found.admin_override,
        owner,
        folder,
        path,
        items,
    }))
}

pub async fn item_details(
    State(app): State<AppState>,
    Extension(s): Extension<Session>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Item>> {
    Ok(Json(readable_item(&app, &s.user, id).await?.0))
}

#[derive(Deserialize)]
pub struct NewFolder {
    parent_id: Option<Uuid>,
    owner_id: Option<Uuid>,
    name: String,
}

pub async fn create_folder(
    State(app): State<AppState>,
    client: Client,
    Extension(s): Extension<Session>,
    Json(body): Json<NewFolder>,
) -> AppResult<(StatusCode, Json<Item>)> {
    let target = writable_target(&app, &s.user, body.parent_id, body.owner_id).await?;
    let id = add_folder(&app, &s.user, &client, target, &body.name).await?;
    Ok((StatusCode::CREATED, Json(get_item(&app, id).await?)))
}

/// Creates a folder in a place `writable_target` returned.
pub async fn add_folder(
    app: &AppState,
    user: &User,
    client: &Client,
    (owner_id, parent_id): (Uuid, Option<Uuid>),
    name: &str,
) -> AppResult<Uuid> {
    let name = validate_name(name)?;
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO items (id, owner_id, parent_id, kind, name) VALUES ($1, $2, $3, 'folder', $4)",
    )
    .bind(id)
    .bind(owner_id)
    .bind(parent_id)
    .bind(&name)
    .execute(&app.db)
    .await?;
    audit::record(
        &app.db,
        Actor::User(user),
        client,
        "folder.create",
        &name,
        Outcome::Ok,
        json!({"id": id}),
    )
    .await;
    Ok(id)
}

#[derive(Deserialize)]
pub struct Rename {
    name: String,
}

pub async fn rename(
    State(app): State<AppState>,
    client: Client,
    Extension(s): Extension<Session>,
    Path(id): Path<Uuid>,
    Json(body): Json<Rename>,
) -> AppResult<Json<Item>> {
    set_name(&app, &s.user, &client, id, &body.name).await?;
    Ok(Json(get_item(&app, id).await?))
}

pub async fn set_name(
    app: &AppState,
    user: &User,
    client: &Client,
    id: Uuid,
    name: &str,
) -> AppResult<()> {
    let item = writable_item(app, user, id).await?;
    if item.trashed_at.is_some() {
        return Err(AppError::bad_request(
            "IN_TRASH",
            "Restore the item before renaming it.",
        ));
    }
    let name = validate_name(name)?;
    sqlx::query("UPDATE items SET name = $2, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(&name)
        .execute(&app.db)
        .await?;
    audit::record(
        &app.db,
        Actor::User(user),
        client,
        "item.rename",
        &name,
        Outcome::Ok,
        json!({"id": id, "from": item.name}),
    )
    .await;
    Ok(())
}

#[derive(Deserialize)]
pub struct Move {
    parent_id: Option<Uuid>,
    #[serde(default)]
    confirm: bool,
}

/// How many people reach `from` through a grant on it or a folder above it, but would not reach `to`.
async fn people_losing_access(
    app: &AppState,
    from: Option<Uuid>,
    to: Option<Uuid>,
) -> AppResult<i64> {
    Ok(sqlx::query_scalar(
        "WITH RECURSIVE a AS (SELECT id, parent_id FROM items WHERE id = $1 \
         UNION ALL SELECT i.id, i.parent_id FROM items i JOIN a ON i.id = a.parent_id), \
         b AS (SELECT id, parent_id FROM items WHERE id = $2 \
         UNION ALL SELECT i.id, i.parent_id FROM items i JOIN b ON i.id = b.parent_id) \
         SELECT count(DISTINCT g.user_id) FROM grants g JOIN a ON a.id = g.item_id \
         WHERE g.user_id NOT IN (SELECT g2.user_id FROM grants g2 JOIN b ON b.id = g2.item_id)",
    )
    .bind(from)
    .bind(to)
    .fetch_one(&app.db)
    .await?)
}

pub async fn move_item(
    State(app): State<AppState>,
    client: Client,
    Extension(s): Extension<Session>,
    Path(id): Path<Uuid>,
    Json(body): Json<Move>,
) -> AppResult<Json<Item>> {
    relocate(
        &app,
        &s.user,
        &client,
        id,
        body.parent_id,
        None,
        body.confirm,
    )
    .await?;
    Ok(Json(get_item(&app, id).await?))
}

/// Moves an item to another folder of the same drive, under a new name if one is given. Unless `confirm`
/// is set, it refuses when people would lose access by it.
pub async fn relocate(
    app: &AppState,
    user: &User,
    client: &Client,
    id: Uuid,
    parent_id: Option<Uuid>,
    new_name: Option<&str>,
    confirm: bool,
) -> AppResult<()> {
    let item = writable_item(app, user, id).await?;
    if item.trashed_at.is_some() {
        return Err(AppError::bad_request(
            "IN_TRASH",
            "Restore the item before moving it.",
        ));
    }
    let name = match new_name {
        Some(n) => validate_name(n)?,
        None => item.name.clone(),
    };
    let (owner_id, parent_id) = writable_target(app, user, parent_id, Some(item.owner_id)).await?;
    if owner_id != item.owner_id {
        return Err(other_drive());
    }
    if !confirm {
        let losing = people_losing_access(app, item.parent_id, parent_id).await?;
        if losing > 0 {
            return Err(AppError::conflict(
                "SHARING_CHANGES",
                format!(
                    "{losing} {} will lose access to this item, because it leaves a shared folder.",
                    if losing == 1 { "person" } else { "people" }
                ),
            ));
        }
    }
    let mut tx = app.db.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1::text))")
        .bind(owner_id)
        .execute(&mut *tx)
        .await?;
    if let Some(target) = parent_id {
        let inside: bool = sqlx::query_scalar(
            "WITH RECURSIVE p AS (SELECT id, parent_id FROM items WHERE id = $1 \
             UNION ALL SELECT i.id, i.parent_id FROM items i JOIN p ON i.id = p.parent_id) \
             SELECT EXISTS (SELECT 1 FROM p WHERE id = $2)",
        )
        .bind(target)
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
        if inside {
            return Err(AppError::bad_request(
                "MOVE_INTO_ITSELF",
                "A folder can't be moved into itself.",
            ));
        }
    }
    sqlx::query("UPDATE items SET parent_id = $2, name = $3, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(parent_id)
        .bind(&name)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    audit::record(
        &app.db,
        Actor::User(user),
        client,
        "item.move",
        &name,
        Outcome::Ok,
        json!({"id": id, "to": parent_id, "from": new_name.map(|_| item.name)}),
    )
    .await;
    Ok(())
}

fn other_drive() -> AppError {
    AppError::bad_request(
        "OTHER_DRIVE",
        "Items can only be moved within the same drive.",
    )
}

/// Takes the content away from file `id`, which stays locked until `tx` ends, so that `new_size` bytes can
/// take its place. Returns the versions whose blobs can go after the commit.
///
/// Many programs save in two steps: an empty file, then the content. If the second step never comes, the
/// old content would be lost, so what an empty file replaces goes to the trash.
pub async fn take_content(
    tx: &mut sqlx::PgConnection,
    id: Uuid,
    new_size: i64,
) -> AppResult<Vec<Uuid>> {
    let size: i64 = sqlx::query_scalar(
        "SELECT size FROM items WHERE id = $1 AND trashed_at IS NULL FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(AppError::not_found)?;
    if new_size > 0 || size == 0 {
        return Ok(
            sqlx::query_scalar("DELETE FROM versions WHERE item_id = $1 RETURNING id")
                .bind(id)
                .fetch_all(tx)
                .await?,
        );
    }
    let trashed = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO items (id, owner_id, parent_id, kind, name, size, current_version_id, created_at, updated_at, \
         trashed_at, trash_root) SELECT $2, owner_id, parent_id, kind, name, size, current_version_id, created_at, \
         updated_at, now(), $2 FROM items WHERE id = $1",
    )
    .bind(id)
    .bind(trashed)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE versions SET item_id = $2 WHERE item_id = $1")
        .bind(id)
        .bind(trashed)
        .execute(tx)
        .await?;
    Ok(Vec::new())
}

/// Makes the content of file `from` the new content of file `onto`, and removes `from`. The target keeps
/// its shares, links and stars, which a delete and a rename would lose.
pub async fn replace_with(
    app: &AppState,
    user: &User,
    client: &Client,
    from: Uuid,
    onto: Uuid,
) -> AppResult<()> {
    let source = writable_item(app, user, from).await?;
    let target = writable_item(app, user, onto).await?;
    if source.owner_id != target.owner_id {
        return Err(other_drive());
    }
    let mut tx = app.db.begin().await?;
    let live: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM items WHERE id IN ($1, $2) AND kind = 'file' AND trashed_at IS NULL ORDER BY id FOR UPDATE",
    )
    .bind(from)
    .bind(onto)
    .fetch_all(&mut *tx)
    .await?;
    if live.len() != 2 {
        return Err(AppError::not_found());
    }
    let old_versions = take_content(&mut tx, onto, source.size).await?;
    sqlx::query("UPDATE versions SET item_id = $2 WHERE item_id = $1")
        .bind(from)
        .bind(onto)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE items t SET current_version_id = s.current_version_id, size = s.size, updated_at = now() \
         FROM items s WHERE s.id = $1 AND t.id = $2",
    )
    .bind(from)
    .bind(onto)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM items WHERE id = $1")
        .bind(from)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    for old in old_versions {
        app.storage.remove_blob(old).await;
    }
    audit::record(
        &app.db,
        Actor::User(user),
        client,
        "file.replace",
        &target.name,
        Outcome::Ok,
        json!({"id": onto, "size": source.size, "from": source.name}),
    )
    .await;
    note_used(app, user.id, onto).await
}

pub async fn trash(
    State(app): State<AppState>,
    client: Client,
    Extension(s): Extension<Session>,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    move_to_trash(&app, &s.user, &client, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn move_to_trash(
    app: &AppState,
    user: &User,
    client: &Client,
    id: Uuid,
) -> AppResult<()> {
    let item = writable_item(app, user, id).await?;
    if item.trashed_at.is_some() {
        return Err(AppError::bad_request(
            "IN_TRASH",
            "The item is already in the trash.",
        ));
    }
    trash_tree(app, id).await?;
    audit::record(
        &app.db,
        Actor::User(user),
        client,
        "item.trash",
        &item.name,
        Outcome::Ok,
        json!({"id": id}),
    )
    .await;
    Ok(())
}

pub async fn restore(
    State(app): State<AppState>,
    client: Client,
    Extension(s): Extension<Session>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Item>> {
    let item = writable_item(&app, &s.user, id).await?;
    let is_root: bool = sqlx::query_scalar("SELECT trash_root = id FROM items WHERE id = $1")
        .bind(id)
        .fetch_one(&app.db)
        .await
        .unwrap_or(false);
    if !is_root {
        return Err(AppError::bad_request(
            "NOT_IN_TRASH",
            "This item is not in the trash.",
        ));
    }
    let parent_live = match item.parent_id {
        Some(p) => {
            sqlx::query_scalar::<_, bool>("SELECT trashed_at IS NULL FROM items WHERE id = $1")
                .bind(p)
                .fetch_one(&app.db)
                .await?
        }
        None => true,
    };
    let mut tx = app.db.begin().await?;
    if !parent_live {
        sqlx::query("UPDATE items SET parent_id = NULL WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    let restored =
        sqlx::query("UPDATE items SET trashed_at = NULL, trash_root = NULL WHERE trash_root = $1")
            .bind(id)
            .execute(&mut *tx)
            .await;
    if let Err(e) = restored {
        return Err(if crate::error::is_unique_violation(&e) {
            AppError::conflict(
                "NAME_CONFLICT",
                "Something with the same name is already in that folder. Rename or move it first.",
            )
        } else {
            e.into()
        });
    }
    tx.commit().await?;
    audit::record(
        &app.db,
        Actor::User(&s.user),
        &client,
        "item.restore",
        &item.name,
        Outcome::Ok,
        json!({"id": id}),
    )
    .await;
    Ok(Json(get_item(&app, id).await?))
}

/// Moves an item and everything below it that is not already there to the trash.
pub async fn trash_tree(app: &AppState, id: Uuid) -> AppResult<()> {
    sqlx::query(
        "WITH RECURSIVE t AS (SELECT id FROM items WHERE id = $1 \
         UNION ALL SELECT i.id FROM items i JOIN t ON i.parent_id = t.id WHERE i.trashed_at IS NULL) \
         UPDATE items SET trashed_at = now(), trash_root = $1 WHERE id IN (SELECT id FROM t)",
    )
    .bind(id)
    .execute(&app.db)
    .await?;
    Ok(())
}

/// Deletes an item, everything below it and their encrypted files. Returns how many items were removed.
pub async fn delete_tree(app: &AppState, id: Uuid) -> AppResult<usize> {
    let mut tx = app.db.begin().await?;
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "WITH RECURSIVE t AS (SELECT id FROM items WHERE id = $1 UNION ALL SELECT i.id FROM items i JOIN t ON i.parent_id = t.id) SELECT id FROM t",
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    let blobs: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM versions WHERE item_id = ANY($1)")
        .bind(&ids)
        .fetch_all(&mut *tx)
        .await?;
    let uploads: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM uploads WHERE parent_id = ANY($1)")
        .bind(&ids)
        .fetch_all(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM items WHERE id = ANY($1)")
        .bind(&ids)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    for blob in blobs {
        app.storage.remove_blob(blob).await;
    }
    for upload in uploads {
        app.storage.remove_upload(upload).await;
    }
    Ok(ids.len())
}

pub async fn delete_forever(
    State(app): State<AppState>,
    client: Client,
    Extension(s): Extension<Session>,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    let item = item_with_role(&app, &s.user, id, Role::Owner).await?;
    if item.trashed_at.is_none() {
        return Err(AppError::bad_request(
            "NOT_IN_TRASH",
            "Move the item to the trash first.",
        ));
    }
    let count = delete_tree(&app, id).await?;
    audit::record(
        &app.db,
        Actor::User(&s.user),
        &client,
        "item.delete",
        &item.name,
        Outcome::Ok,
        json!({"id": id, "items": count}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn list_trash(
    State(app): State<AppState>,
    Extension(s): Extension<Session>,
) -> AppResult<Json<Vec<Item>>> {
    let items: Vec<Item> = sqlx::query_as(&format!(
        "{ITEM_SELECT} WHERE i.owner_id = $1 AND i.trash_root = i.id ORDER BY i.trashed_at DESC"
    ))
    .bind(s.user.id)
    .fetch_all(&app.db)
    .await?;
    Ok(Json(items))
}

pub async fn empty_trash(
    State(app): State<AppState>,
    client: Client,
    Extension(s): Extension<Session>,
) -> AppResult<StatusCode> {
    let roots: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM items WHERE owner_id = $1 AND trash_root = id")
            .bind(s.user.id)
            .fetch_all(&app.db)
            .await?;
    let mut count = 0;
    for root in &roots {
        count += delete_tree(&app, *root).await?;
    }
    audit::record(
        &app.db,
        Actor::User(&s.user),
        &client,
        "trash.empty",
        "",
        Outcome::Ok,
        json!({"items": count}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct SearchQuery {
    q: String,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct SearchHit {
    #[sqlx(flatten)]
    #[serde(flatten)]
    item: Item,
    parent_name: Option<String>,
    can_write: bool,
}

/// A user's own items and those shared with them. Add conditions with AND; `$1` is the user.
/// `can_write` follows the rules in `access::access`. A parent folder is named only if the user can open it.
pub const HIT_SELECT: &str = "WITH RECURSIVE shared AS (SELECT item_id AS id, role = 'editor' AS editor FROM grants WHERE user_id = $1 \
     UNION SELECT i.id, shared.editor FROM items i JOIN shared ON i.parent_id = shared.id) \
     SELECT i.id, i.owner_id, u.display_name AS owner_name, i.parent_id, i.kind, i.name, i.size, i.created_at, i.updated_at, \
     i.trashed_at, CASE WHEN i.owner_id = $1 OR p.id IN (SELECT id FROM shared) THEN p.name END AS parent_name, \
     u.role <> 'readonly' AND me.role <> 'readonly' \
     AND (i.owner_id = $1 OR me.role = 'admin' OR i.id IN (SELECT id FROM shared WHERE editor)) AS can_write \
     FROM items i JOIN users u ON u.id = i.owner_id JOIN users me ON me.id = $1 LEFT JOIN items p ON p.id = i.parent_id \
     WHERE (i.owner_id = $1 OR i.id IN (SELECT id FROM shared)) AND i.trashed_at IS NULL";

pub fn like_pattern(q: &str) -> String {
    let escaped = q
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{}%", escaped.to_lowercase())
}

pub async fn search(
    State(app): State<AppState>,
    Extension(s): Extension<Session>,
    Query(q): Query<SearchQuery>,
) -> AppResult<Json<Vec<SearchHit>>> {
    let term = composed(q.q.trim());
    if term.is_empty() {
        return Ok(Json(Vec::new()));
    }
    let hits: Vec<SearchHit> = sqlx::query_as(&format!(
        "{HIT_SELECT} AND lower(i.name) LIKE $2 ESCAPE '\\' ORDER BY i.kind DESC, lower(i.name) LIMIT 200"
    ))
    .bind(s.user.id)
    .bind(like_pattern(&term))
    .fetch_all(&app.db)
    .await?;
    Ok(Json(hits))
}

/// Parses a single `bytes=` range. `Ok(None)` means "send the whole file".
pub fn parse_range(header: Option<&HeaderValue>, size: u64) -> Result<Option<(u64, u64)>, ()> {
    let Some(value) = header.and_then(|h| h.to_str().ok()) else {
        return Ok(None);
    };
    let Some(spec) = value.strip_prefix("bytes=") else {
        return Ok(None);
    };
    if spec.contains(',') {
        return Ok(None);
    }
    let (a, b) = spec.split_once('-').ok_or(())?;
    let (start, end) = match (a.trim(), b.trim()) {
        ("", n) => {
            let n: u64 = n.parse().map_err(|_| ())?;
            if n == 0 {
                return Err(());
            }
            (size.saturating_sub(n), size.saturating_sub(1))
        }
        (s, "") => (s.parse().map_err(|_| ())?, size.saturating_sub(1)),
        (s, e) => {
            let (s, e): (u64, u64) = (s.parse().map_err(|_| ())?, e.parse().map_err(|_| ())?);
            (s, e.min(size.saturating_sub(1)))
        }
    };
    if size == 0 || start > end || start >= size {
        return Err(());
    }
    Ok(Some((start, end)))
}

/// The part of a file a request asks for, or the 416 response to send back.
pub fn requested_range(
    headers: &HeaderMap,
    size: u64,
) -> Result<Option<(u64, u64)>, Box<Response>> {
    parse_range(headers.get(RANGE), size).map_err(|()| {
        let mut response = StatusCode::RANGE_NOT_SATISFIABLE.into_response();
        response.headers_mut().insert(
            CONTENT_RANGE,
            HeaderValue::from_str(&format!("bytes */{size}")).expect("ascii"),
        );
        Box::new(response)
    })
}

pub fn content_disposition(name: &str) -> HeaderValue {
    let ascii: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() && c != '"' && c != '\\' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let encoded = percent_encoding::utf8_percent_encode(name, percent_encoding::NON_ALPHANUMERIC);
    HeaderValue::from_str(&format!(
        "attachment; filename=\"{ascii}\"; filename*=UTF-8''{encoded}"
    ))
    .expect("header is ASCII")
}

pub async fn download(
    State(app): State<AppState>,
    client: Client,
    Extension(s): Extension<Session>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> AppResult<Response> {
    let (item, found) = readable_item(&app, &s.user, id).await?;
    if item.is_folder() || item.trashed_at.is_some() {
        return Err(AppError::not_found());
    }
    let file = open_file(&app, id).await?;
    let range = match requested_range(&headers, file.size) {
        Ok(range) => range,
        Err(refused) => return Ok(*refused),
    };
    if range.is_none_or(|(start, _)| start == 0) {
        note_used(&app, s.user.id, id).await?;
        note_download(&app, &s.user, &client, id, &item.name, file.size).await;
        note_admin_access(
            &app,
            &s.user,
            &client,
            found,
            item.owner_id,
            "download",
            &item.name,
            Some(id),
        )
        .await;
    }
    let (start, end) = range.unwrap_or((0, file.size.saturating_sub(1)));
    let stream = file.stream(&app, start, end);
    Ok(file_response(
        &item.name,
        file.size,
        range,
        Body::from_stream(stream),
    ))
}

pub async fn note_download(
    app: &AppState,
    user: &User,
    client: &Client,
    id: Uuid,
    name: &str,
    size: u64,
) {
    audit::record(
        &app.db,
        Actor::User(user),
        client,
        "file.download",
        name,
        Outcome::Ok,
        json!({"id": id, "size": size}),
    )
    .await;
}

pub struct OpenFile {
    pub version_id: Uuid,
    pub size: u64,
    key: Arc<crate::crypto::FileKey>,
}

impl OpenFile {
    pub fn stream(
        &self,
        app: &AppState,
        start: u64,
        end: u64,
    ) -> impl futures_util::Stream<Item = std::io::Result<bytes::Bytes>> + use<> {
        decrypt_range(
            app.storage.blob_path(self.version_id),
            self.key.clone(),
            self.size,
            start,
            end,
        )
    }

    /// Decrypts `parts` (first and last byte of each) into a new file that only the server can read.
    /// Bytes between the parts stay zero.
    pub async fn write_plaintext(
        &self,
        app: &AppState,
        path: &std::path::Path,
        parts: &[(u64, u64)],
    ) -> std::io::Result<()> {
        let mut out = tokio::fs::File::from_std(private_file(path)?);
        for &(start, end) in parts {
            out.seek(std::io::SeekFrom::Start(start)).await?;
            let mut stream = std::pin::pin!(self.stream(app, start, end));
            while let Some(bytes) = stream.try_next().await? {
                out.write_all(&bytes).await?;
            }
        }
        out.flush().await
    }
}

/// The current version of file `id`.
pub async fn open_file(app: &AppState, id: Uuid) -> AppResult<OpenFile> {
    let version: Option<Uuid> =
        sqlx::query_scalar("SELECT current_version_id FROM items WHERE id = $1")
            .bind(id)
            .fetch_optional(&app.db)
            .await?
            .flatten();
    open_version(app, version.ok_or_else(AppError::not_found)?).await
}

pub async fn open_version(app: &AppState, version_id: Uuid) -> AppResult<OpenFile> {
    let row: (i64, Vec<u8>, Vec<u8>) =
        sqlx::query_as("SELECT size, dek_wrapped, nonce_prefix FROM versions WHERE id = $1")
            .bind(version_id)
            .fetch_optional(&app.db)
            .await?
            .ok_or_else(AppError::not_found)?;
    let (size, wrapped, prefix) = row;
    let key = app
        .master
        .open_file_key(version_id, &wrapped, &prefix)
        .map_err(AppError::internal)?;
    Ok(OpenFile {
        version_id,
        size: size as u64,
        key: Arc::new(key),
    })
}

/// Headers for a file download. `range` is the part being sent, or None for the whole file.
pub fn file_response(name: &str, size: u64, range: Option<(u64, u64)>, body: Body) -> Response {
    let (start, end) = range.unwrap_or((0, size.saturating_sub(1)));
    let length = if size == 0 { 0 } else { end - start + 1 };
    let mut response = Response::new(body);
    let h = response.headers_mut();
    h.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    h.insert(CONTENT_DISPOSITION, content_disposition(name));
    h.insert(CONTENT_LENGTH, HeaderValue::from(length));
    h.insert(ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    h.insert(CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
    if range.is_some() {
        *response.status_mut() = StatusCode::PARTIAL_CONTENT;
        response.headers_mut().insert(
            CONTENT_RANGE,
            HeaderValue::from_str(&format!("bytes {start}-{end}/{size}")).expect("ascii"),
        );
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hv(s: &str) -> HeaderValue {
        HeaderValue::from_str(s).unwrap()
    }

    #[test]
    fn ranges() {
        assert_eq!(parse_range(None, 100), Ok(None));
        assert_eq!(parse_range(Some(&hv("bytes=0-9")), 100), Ok(Some((0, 9))));
        assert_eq!(parse_range(Some(&hv("bytes=90-")), 100), Ok(Some((90, 99))));
        assert_eq!(parse_range(Some(&hv("bytes=-10")), 100), Ok(Some((90, 99))));
        assert_eq!(
            parse_range(Some(&hv("bytes=50-500")), 100),
            Ok(Some((50, 99)))
        );
        assert_eq!(parse_range(Some(&hv("bytes=0-1,5-6")), 100), Ok(None));
        assert_eq!(parse_range(Some(&hv("bytes=100-")), 100), Err(()));
        assert_eq!(parse_range(Some(&hv("bytes=9-3")), 100), Err(()));
        assert_eq!(parse_range(Some(&hv("bytes=0-0")), 0), Err(()));
    }

    #[test]
    fn names() {
        assert_eq!(validate_name("  a.txt ").unwrap(), "a.txt");
        assert_eq!(validate_name("u\u{308}.txt").unwrap(), "\u{fc}.txt");
        for bad in ["", " ", ".", "..", "a/b", "a\\b", "a\u{0}b"] {
            assert!(validate_name(bad).is_err(), "{bad:?}");
        }
        assert!(validate_name(&"x".repeat(256)).is_err());
    }

    #[test]
    fn like_escapes_wildcards() {
        assert_eq!(like_pattern("50%_A\\"), "%50\\%\\_a\\\\%");
    }

    #[test]
    fn disposition_has_ascii_fallback() {
        let v = content_disposition("résumé \"final\".pdf");
        let s = v.to_str().unwrap();
        assert!(s.starts_with("attachment; filename=\"r_sum_ _final_.pdf\""));
        assert!(s.contains("filename*=UTF-8''r%C3%A9sum%C3%A9"));
    }
}
