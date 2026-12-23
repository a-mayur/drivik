//! Earlier versions of a file: kept when its content is replaced, listed, downloaded and restored.

use axum::Extension;
use axum::Json;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::response::Response;
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::app::{AppState, Settings};
use crate::audit::{self, Actor, Client, Outcome};
use crate::auth::Session;
use crate::error::{AppError, AppResult};
use crate::items::{
    Item, file_response, get_item, insider_item, note_admin_access, open_version, writable_item,
};
use crate::uploads::free_name;

/// Turns the content of file `id` into an old version, so that other content can take its place. The file
/// stays locked until `tx` ends. `prune` comes next, once the new content is current. Returns the file's name.
pub async fn retire(tx: &mut PgConnection, id: Uuid) -> AppResult<String> {
    let name: String = sqlx::query_scalar(
        "SELECT name FROM items WHERE id = $1 AND trashed_at IS NULL FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(AppError::not_found)?;
    // This includes an original without a time limit: once its shrunk copy is replaced, it is an old
    // version like any other.
    sqlx::query(
        "UPDATE versions SET replaced_at = now(), name = COALESCE(name, $2) \
         WHERE item_id = $1 AND replaced_at IS NULL AND keep_until IS NULL",
    )
    .bind(id)
    .bind(&name)
    .execute(tx)
    .await?;
    Ok(name)
}

/// Deletes the old versions of file `id`, or of all files, that are past the admin's limits. Empty ones are
/// never kept: many programs save an empty file first and then the content. Returns the versions whose blobs
/// can go after the commit.
pub async fn prune(
    tx: &mut PgConnection,
    settings: &Settings,
    id: Option<Uuid>,
) -> sqlx::Result<Vec<Uuid>> {
    // The conditions on `v` are checked again if a restore changed the row meanwhile.
    sqlx::query_scalar(
        "DELETE FROM versions v USING (SELECT id, row_number() OVER \
         (PARTITION BY item_id ORDER BY replaced_at DESC, created_at DESC, id) AS n FROM versions \
         WHERE replaced_at IS NOT NULL AND ($1::uuid IS NULL OR item_id = $1)) r \
         WHERE r.id = v.id AND v.replaced_at IS NOT NULL \
         AND (v.size = 0 OR r.n > $2 OR v.replaced_at <= now() - make_interval(days => $3)) RETURNING v.id",
    )
    .bind(id)
    .bind(settings.version_keep_count)
    .bind(settings.version_keep_days)
    .fetch_all(tx)
    .await
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Version {
    id: Uuid,
    name: String,
    size: i64,
    created_at: DateTime<Utc>,
    /// None when a link visitor uploaded it.
    by_id: Option<Uuid>,
    by_name: Option<String>,
    current: bool,
    /// "original" or "shrunk", for a file that was shrunk.
    kind: Option<String>,
    keep_until: Option<DateTime<Utc>>,
}

pub async fn list(
    State(app): State<AppState>,
    Extension(s): Extension<Session>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Vec<Version>>> {
    insider_item(&app, &s.user, id).await?;
    let versions: Vec<Version> = sqlx::query_as(
        "SELECT v.id, COALESCE(v.name, i.name) AS name, v.size, v.created_at, u.id AS by_id, u.display_name AS by_name, \
         v.id = i.current_version_id AS current, \
         CASE WHEN v.original_size IS NOT NULL THEN 'shrunk' \
         WHEN EXISTS (SELECT 1 FROM versions c WHERE c.shrunk_from = v.id) THEN 'original' END AS kind, \
         COALESCE(v.keep_until, v.replaced_at + make_interval(days => $2)) AS keep_until \
         FROM versions v JOIN items i ON i.id = v.item_id LEFT JOIN users u ON u.id = v.created_by \
         WHERE v.item_id = $1 ORDER BY v.id = i.current_version_id DESC, v.created_at DESC, v.id",
    )
    .bind(id)
    .bind(app.settings().version_keep_days)
    .fetch_all(&app.db)
    .await?;
    Ok(Json(versions))
}

/// The name file `id` had while this version was current, or its name today.
async fn name_of(app: &AppState, id: Uuid, version: Uuid) -> AppResult<String> {
    sqlx::query_scalar(
        "SELECT COALESCE(v.name, i.name) FROM versions v JOIN items i ON i.id = v.item_id \
         WHERE v.id = $1 AND i.id = $2 AND i.trashed_at IS NULL",
    )
    .bind(version)
    .bind(id)
    .fetch_optional(&app.db)
    .await?
    .ok_or_else(AppError::not_found)
}

pub async fn download(
    State(app): State<AppState>,
    client: Client,
    Extension(s): Extension<Session>,
    Path((id, version)): Path<(Uuid, Uuid)>,
) -> AppResult<Response> {
    let (item, found) = insider_item(&app, &s.user, id).await?;
    let name = name_of(&app, id, version).await?;
    let file = open_version(&app, version).await?;
    audit::record(
        &app.db,
        Actor::User(&s.user),
        &client,
        "file.download",
        &name,
        Outcome::Ok,
        json!({"id": id, "size": file.size, "version": version}),
    )
    .await;
    note_admin_access(
        &app,
        &s.user,
        &client,
        found,
        item.owner_id,
        "download",
        &name,
        Some(id),
    )
    .await;
    let body = Body::from_stream(file.stream(&app, 0, file.size.saturating_sub(1)));
    Ok(file_response(&name, file.size, None, body))
}

fn ending(name: &str) -> Option<String> {
    name.rsplit_once('.').map(|(_, e)| e.to_lowercase())
}

/// Makes an old version current again. The content it replaces becomes an old version.
pub async fn restore(
    State(app): State<AppState>,
    client: Client,
    Extension(s): Extension<Session>,
    Path((id, version)): Path<(Uuid, Uuid)>,
) -> AppResult<Json<Item>> {
    let item = writable_item(&app, &s.user, id).await?;
    let old_name = name_of(&app, id, version).await?;
    let settings = app.settings();
    let mut tx = app.db.begin().await?;
    let name_now = retire(&mut tx, id).await?;
    // Shrinking can change what kind of file it is, for example from .bmp to .png.
    let name = if ending(&old_name) == ending(&name_now) {
        name_now.clone()
    } else {
        free_name(&app, item.owner_id, item.parent_id, &old_name).await?
    };
    let restored = sqlx::query(
        "UPDATE items SET current_version_id = v.id, size = v.size, name = $3, updated_at = now() \
         FROM versions v WHERE items.id = $1 AND v.id = $2 AND v.item_id = $1 AND current_version_id <> v.id",
    )
    .bind(id)
    .bind(version)
    .bind(&name)
    .execute(&mut *tx)
    .await?;
    if restored.rows_affected() == 0 {
        return Err(AppError::conflict(
            "FILE_CHANGED",
            "The file changed. Reload and try again.",
        ));
    }
    sqlx::query(
        "UPDATE versions SET replaced_at = NULL, keep_until = NULL, name = NULL WHERE id = $1",
    )
    .bind(version)
    .execute(&mut *tx)
    .await?;
    // An original beside its shrunk copy is kept as the admin chose, not as an old version.
    sqlx::query(
        "UPDATE versions o SET replaced_at = NULL, \
         keep_until = CASE WHEN $2 = 'keep_days' THEN now() + make_interval(days => $3) END \
         FROM versions s WHERE s.id = $1 AND o.id = s.shrunk_from AND o.replaced_at IS NOT NULL AND $2 <> 'replace'",
    )
    .bind(version)
    .bind(&settings.original_policy)
    .bind(settings.original_keep_days)
    .execute(&mut *tx)
    .await?;
    let old = prune(&mut tx, &settings, Some(id)).await?;
    tx.commit().await?;
    for blob in old {
        app.storage.remove_blob(blob).await;
    }
    audit::record(
        &app.db,
        Actor::User(&s.user),
        &client,
        "file.restore_version",
        &name,
        Outcome::Ok,
        json!({"id": id, "version": version, "from": name_now}),
    )
    .await;
    Ok(Json(get_item(&app, id).await?))
}
