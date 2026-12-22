//! What a user keeps track of for themselves: starred items and recently used files.

use axum::Extension;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use uuid::Uuid;

use crate::app::AppState;
use crate::auth::Session;
use crate::error::{AppError, AppResult};
use crate::items::{HIT_SELECT, SearchHit, readable_item};

pub async fn star(
    State(app): State<AppState>,
    Extension(s): Extension<Session>,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    let (_, found) = readable_item(&app, &s.user, id).await?;
    // Starred lists a user's own and shared items, so a star on anything else would not show up.
    if found.admin_override {
        return Err(AppError::forbidden());
    }
    sqlx::query("INSERT INTO stars (user_id, item_id) VALUES ($1, $2) ON CONFLICT DO NOTHING")
        .bind(s.user.id)
        .bind(id)
        .execute(&app.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn unstar(
    State(app): State<AppState>,
    Extension(s): Extension<Session>,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    sqlx::query("DELETE FROM stars WHERE user_id = $1 AND item_id = $2")
        .bind(s.user.id)
        .bind(id)
        .execute(&app.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn starred(
    State(app): State<AppState>,
    Extension(s): Extension<Session>,
) -> AppResult<Json<Vec<SearchHit>>> {
    let hits: Vec<SearchHit> = sqlx::query_as(&format!(
        "{HIT_SELECT} AND i.id IN (SELECT item_id FROM stars WHERE user_id = $1) \
         ORDER BY i.kind DESC, lower(i.name)"
    ))
    .bind(s.user.id)
    .fetch_all(&app.db)
    .await?;
    Ok(Json(hits))
}

pub async fn recent(
    State(app): State<AppState>,
    Extension(s): Extension<Session>,
) -> AppResult<Json<Vec<SearchHit>>> {
    let hits: Vec<SearchHit> = sqlx::query_as(&format!(
        "{HIT_SELECT} AND i.id IN (SELECT item_id FROM recents WHERE user_id = $1) \
         ORDER BY (SELECT at FROM recents r WHERE r.user_id = $1 AND r.item_id = i.id) DESC LIMIT 100"
    ))
    .bind(s.user.id)
    .fetch_all(&app.db)
    .await?;
    Ok(Json(hits))
}

pub async fn note_used(app: &AppState, user_id: Uuid, item_id: Uuid) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO recents (user_id, item_id) VALUES ($1, $2) \
         ON CONFLICT (user_id, item_id) DO UPDATE SET at = now()",
    )
    .bind(user_id)
    .bind(item_id)
    .execute(&app.db)
    .await?;
    Ok(())
}
