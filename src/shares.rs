use axum::Extension;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::access::Role;
use crate::app::AppState;
use crate::audit::{self, Actor, Client, Outcome};
use crate::auth::Session;
use crate::error::{AppError, AppResult};
use crate::items::{Item, writable_item};

#[derive(Deserialize)]
pub struct LookupQuery {
    username: String,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct PublicUser {
    id: Uuid,
    username: String,
    display_name: String,
}

/// Finds one active user by exact username, so people can share without seeing a list of every account.
pub async fn lookup_user(
    State(app): State<AppState>,
    Extension(s): Extension<Session>,
    Query(q): Query<LookupQuery>,
) -> AppResult<Json<PublicUser>> {
    if !s.user.has_drive() {
        return Err(AppError::forbidden());
    }
    let user: Option<PublicUser> = sqlx::query_as(
        "SELECT id, username, display_name FROM users WHERE lower(username) = lower($1) AND NOT disabled",
    )
    .bind(q.username.trim())
    .fetch_optional(&app.db)
    .await?;
    user.map(Json).ok_or_else(|| {
        AppError::new(
            StatusCode::NOT_FOUND,
            "NO_SUCH_USER",
            "No active user has that username.",
        )
    })
}

#[derive(Serialize, sqlx::FromRow)]
pub struct GrantRow {
    user_id: Uuid,
    username: String,
    display_name: String,
    role: String,
    granted_by: Option<String>,
    created_at: DateTime<Utc>,
    /// The folder the grant was made on, when it is not the item itself.
    from_id: Option<Uuid>,
    from_name: Option<String>,
}

#[derive(Serialize)]
pub struct Shares {
    owner_id: Uuid,
    direct: Vec<GrantRow>,
    inherited: Vec<GrantRow>,
}

pub async fn list_shares(
    State(app): State<AppState>,
    Extension(s): Extension<Session>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Shares>> {
    let item = writable_item(&app, &s.user, id).await?;
    let rows: Vec<GrantRow> = sqlx::query_as(
        "WITH RECURSIVE a AS (SELECT id, parent_id, name FROM items WHERE id = $1 \
         UNION ALL SELECT i.id, i.parent_id, i.name FROM items i JOIN a ON i.id = a.parent_id) \
         SELECT g.user_id, u.username, u.display_name, g.role, b.display_name AS granted_by, g.created_at, \
         CASE WHEN a.id = $1 THEN NULL ELSE a.id END AS from_id, CASE WHEN a.id = $1 THEN NULL ELSE a.name END AS from_name \
         FROM grants g JOIN a ON a.id = g.item_id JOIN users u ON u.id = g.user_id LEFT JOIN users b ON b.id = g.granted_by \
         ORDER BY lower(u.display_name)",
    )
    .bind(id)
    .fetch_all(&app.db)
    .await?;
    let (mut inherited, direct): (Vec<GrantRow>, _) =
        rows.into_iter().partition(|r| r.from_id.is_some());
    // People reached through a share see no folder names above it, as in the folder path.
    if item.owner_id != s.user.id && !s.user.is_admin() {
        for r in &mut inherited {
            r.from_id = None;
            r.from_name = None;
        }
    }
    Ok(Json(Shares {
        owner_id: item.owner_id,
        direct,
        inherited,
    }))
}

#[derive(Deserialize)]
pub struct GrantBody {
    role: String,
}

pub async fn put_share(
    State(app): State<AppState>,
    client: Client,
    Extension(s): Extension<Session>,
    Path((id, user_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<GrantBody>,
) -> AppResult<StatusCode> {
    let item = writable_item(&app, &s.user, id).await?;
    if Role::parse(&body.role).is_none() {
        return Err(AppError::bad_request(
            "INVALID_ROLE",
            "Role must be viewer or editor.",
        ));
    }
    if item.trashed_at.is_some() {
        return Err(AppError::bad_request(
            "IN_TRASH",
            "Restore the item before sharing it.",
        ));
    }
    if user_id == item.owner_id {
        return Err(AppError::bad_request(
            "IS_OWNER",
            "The owner already has full access.",
        ));
    }
    let target: Option<(String, bool)> =
        sqlx::query_as("SELECT username, disabled FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_optional(&app.db)
            .await?;
    let Some((username, false)) = target else {
        return Err(AppError::new(
            StatusCode::NOT_FOUND,
            "NO_SUCH_USER",
            "No active user has that username.",
        ));
    };
    sqlx::query(
        "INSERT INTO grants (item_id, user_id, role, granted_by) VALUES ($1, $2, $3, $4) \
         ON CONFLICT (item_id, user_id) DO UPDATE SET role = excluded.role, granted_by = excluded.granted_by",
    )
    .bind(id)
    .bind(user_id)
    .bind(&body.role)
    .bind(s.user.id)
    .execute(&app.db)
    .await?;
    audit::record(
        &app.db,
        Actor::User(&s.user),
        &client,
        "share.grant",
        &item.name,
        Outcome::Ok,
        json!({"id": id, "user": username, "role": body.role}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn delete_share(
    State(app): State<AppState>,
    client: Client,
    Extension(s): Extension<Session>,
    Path((id, user_id)): Path<(Uuid, Uuid)>,
) -> AppResult<StatusCode> {
    let item = writable_item(&app, &s.user, id).await?;
    let removed: Option<String> = sqlx::query_scalar(
        "DELETE FROM grants g USING users u WHERE g.item_id = $1 AND g.user_id = $2 AND u.id = g.user_id RETURNING u.username",
    )
    .bind(id)
    .bind(user_id)
    .fetch_optional(&app.db)
    .await?;
    let username = removed.ok_or_else(AppError::not_found)?;
    audit::record(
        &app.db,
        Actor::User(&s.user),
        &client,
        "share.revoke",
        &item.name,
        Outcome::Ok,
        json!({"id": id, "user": username}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, sqlx::FromRow)]
pub struct SharedItem {
    #[sqlx(flatten)]
    #[serde(flatten)]
    item: Item,
    role: String,
    shared_by: Option<String>,
    shared_at: DateTime<Utc>,
}

/// Items shared directly with the signed-in user. Opening this list clears the "new" badge.
pub async fn shared_with_me(
    State(app): State<AppState>,
    Extension(s): Extension<Session>,
) -> AppResult<Json<Vec<SharedItem>>> {
    let items: Vec<SharedItem> = sqlx::query_as(
        "SELECT i.id, i.owner_id, u.display_name AS owner_name, i.parent_id, i.kind, i.name, i.size, i.created_at, \
         i.updated_at, i.trashed_at, g.role, b.display_name AS shared_by, g.created_at AS shared_at \
         FROM grants g JOIN items i ON i.id = g.item_id JOIN users u ON u.id = i.owner_id \
         LEFT JOIN users b ON b.id = g.granted_by WHERE g.user_id = $1 AND i.trashed_at IS NULL ORDER BY g.created_at DESC",
    )
    .bind(s.user.id)
    .fetch_all(&app.db)
    .await?;
    sqlx::query("UPDATE users SET shared_seen_at = now() WHERE id = $1")
        .bind(s.user.id)
        .execute(&app.db)
        .await?;
    Ok(Json(items))
}

pub async fn shared_unseen(
    State(app): State<AppState>,
    Extension(s): Extension<Session>,
) -> AppResult<Json<serde_json::Value>> {
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM grants g JOIN items i ON i.id = g.item_id JOIN users u ON u.id = g.user_id \
         WHERE g.user_id = $1 AND g.created_at > u.shared_seen_at AND i.trashed_at IS NULL",
    )
    .bind(s.user.id)
    .fetch_one(&app.db)
    .await?;
    Ok(Json(json!({ "count": count })))
}

#[derive(Serialize, sqlx::FromRow)]
pub struct AccessRow {
    item_id: Uuid,
    item_name: String,
    kind: String,
    owner_id: Uuid,
    owner_name: String,
    user_id: Uuid,
    username: String,
    display_name: String,
    role: String,
    granted_by: Option<String>,
    created_at: DateTime<Utc>,
}

/// Every grant on the server, for the admin Access page.
pub async fn admin_access(State(app): State<AppState>) -> AppResult<Json<Vec<AccessRow>>> {
    let rows: Vec<AccessRow> = sqlx::query_as(
        "SELECT i.id AS item_id, i.name AS item_name, i.kind, i.owner_id, o.display_name AS owner_name, \
         g.user_id, u.username, u.display_name, g.role, b.display_name AS granted_by, g.created_at \
         FROM grants g JOIN items i ON i.id = g.item_id JOIN users o ON o.id = i.owner_id \
         JOIN users u ON u.id = g.user_id LEFT JOIN users b ON b.id = g.granted_by \
         WHERE i.trashed_at IS NULL ORDER BY lower(o.display_name), lower(i.name), lower(u.display_name)",
    )
    .fetch_all(&app.db)
    .await?;
    Ok(Json(rows))
}
