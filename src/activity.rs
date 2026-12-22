//! What happened to one item, taken from the audit log, for its owner and editors.

use axum::Extension;
use axum::Json;
use axum::extract::{Path, State};
use chrono::{DateTime, Utc};
use serde::Serialize;
use uuid::Uuid;

use crate::access::Role;
use crate::app::AppState;
use crate::auth::Session;
use crate::error::{AppError, AppResult};
use crate::items::readable_item;

#[derive(Serialize, sqlx::FromRow)]
pub struct Entry {
    at: DateTime<Utc>,
    who: String,
    action: String,
    /// The name before a rename.
    old_name: Option<String>,
    /// Who an item was shared with, or no longer shared with.
    shared_with: Option<String>,
    /// The file inside a shared folder that a link visitor touched, when it is not the item itself.
    file: Option<String>,
}

pub async fn list(
    State(app): State<AppState>,
    Extension(s): Extension<Session>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Vec<Entry>>> {
    let (item, found) = readable_item(&app, &s.user, id).await?;
    // Nobody can change a Read-only owner's files, but the owner and admins still see what happened to them.
    if found.role < Role::Editor && item.owner_id != s.user.id && !s.user.is_admin() {
        return Err(AppError::forbidden());
    }
    let mut ids: Vec<String> = sqlx::query_scalar("SELECT id::text FROM links WHERE item_id = $1")
        .bind(id)
        .fetch_all(&app.db)
        .await?;
    ids.push(id.to_string());
    // Opening a file as an admin also writes a row for the preview or download itself, so only
    // folder visits are taken from admin.access.
    // MATERIALIZED makes PostgreSQL look the item up by index first. Without it, the LIMIT makes it walk
    // the whole log from the newest entry.
    let entries: Vec<Entry> = sqlx::query_as(
        "WITH hits AS MATERIALIZED (SELECT * FROM audit_log WHERE details->>'id' = ANY($1) OR details->>'link' = ANY($1)) \
         SELECT a.at, a.action, COALESCE(u.display_name, CASE WHEN a.actor LIKE 'link %' THEN 'A link visitor' ELSE 'Drivik' END) AS who, \
         CASE WHEN a.action = 'item.rename' THEN a.details->>'from' END AS old_name, \
         CASE WHEN a.action LIKE 'share.%' THEN COALESCE(w.display_name, a.details->>'user') END AS shared_with, \
         CASE WHEN a.details->>'link' = ANY($1) AND a.details->>'id' <> $2 THEN a.target END AS file \
         FROM hits a LEFT JOIN users u ON u.id = a.actor_id \
         LEFT JOIN users w ON a.action LIKE 'share.%' AND w.username = a.details->>'user' \
         WHERE a.result = 'ok' \
         AND (a.action <> 'admin.access' OR a.details->>'what' = 'list') \
         ORDER BY a.id DESC LIMIT 50",
    )
    .bind(&ids)
    .bind(id.to_string())
    .fetch_all(&app.db)
    .await?;
    Ok(Json(entries))
}
