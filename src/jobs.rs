use std::collections::HashSet;
use std::time::Duration;

use serde_json::json;
use uuid::Uuid;

use crate::app::AppState;
use crate::audit::{self, Actor, Client, Outcome};
use crate::items::delete_tree;

const EVERY: Duration = Duration::from_secs(10 * 60);
const ORPHAN_SWEEP_EVERY: u32 = 6 * 24;
const STALE_UPLOAD_HOURS: i32 = 24;

pub async fn run(app: AppState) {
    let mut tick = tokio::time::interval(EVERY);
    let mut round: u32 = 0;
    loop {
        tick.tick().await;
        if let Err(e) = cleanup(&app).await {
            tracing::error!("cleanup failed: {e}");
        }
        if round.is_multiple_of(ORPHAN_SWEEP_EVERY)
            && let Err(e) = sweep_orphans(&app).await
        {
            tracing::error!("orphan sweep failed: {e}");
        }
        round = round.wrapping_add(1);
    }
}

async fn cleanup(app: &AppState) -> Result<(), String> {
    let settings = app.settings();
    let expired: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM items WHERE trash_root = id AND trashed_at < now() - make_interval(days => $1)")
        .bind(settings.trash_days)
        .fetch_all(&app.db)
        .await
        .map_err(|e| e.to_string())?;
    let mut purged = 0;
    for id in expired {
        purged += delete_tree(app, id).await.map_err(|e| e.message)?;
    }
    if purged > 0 {
        audit::record(
            &app.db,
            Actor::System,
            &Client::default(),
            "trash.purge",
            "",
            Outcome::Ok,
            json!({"items": purged}),
        )
        .await;
    }

    let stale: Vec<Uuid> = sqlx::query_scalar(
        "DELETE FROM uploads WHERE updated_at < now() - make_interval(hours => $1) RETURNING id",
    )
    .bind(STALE_UPLOAD_HOURS)
    .fetch_all(&app.db)
    .await
    .map_err(|e| e.to_string())?;
    for id in &stale {
        app.storage.remove_upload(*id).await;
    }

    sqlx::query("DELETE FROM sessions WHERE last_seen < now() - make_interval(hours => $1) OR created_at < now() - interval '7 days'")
        .bind(settings.session_idle_hours)
        .execute(&app.db)
        .await
        .map_err(|e| e.to_string())?;

    sqlx::query("DELETE FROM link_unlocks WHERE expires_at < now()")
        .execute(&app.db)
        .await
        .map_err(|e| e.to_string())?;

    let mut tx = app.db.begin().await.map_err(|e| e.to_string())?;
    sqlx::query("SELECT set_config('drivik.audit_purge', 'on', true)")
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    let removed = sqlx::query("DELETE FROM audit_log WHERE at < now() - make_interval(days => $1)")
        .bind(settings.audit_days)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?
        .rows_affected();
    tx.commit().await.map_err(|e| e.to_string())?;
    if purged > 0 || !stale.is_empty() || removed > 0 {
        tracing::info!(
            purged,
            stale_uploads = stale.len(),
            audit_rows = removed,
            "cleanup done"
        );
    }
    Ok(())
}

async fn sweep_orphans(app: &AppState) -> Result<(), String> {
    let blobs: HashSet<Uuid> = sqlx::query_scalar("SELECT id FROM versions")
        .fetch_all(&app.db)
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .collect();
    let uploads: HashSet<Uuid> = sqlx::query_scalar("SELECT id FROM uploads")
        .fetch_all(&app.db)
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .collect();
    let storage = app.storage.clone();
    let removed = tokio::task::spawn_blocking(move || {
        storage.sweep_orphans(&blobs, &uploads, Duration::from_secs(3600))
    })
    .await
    .map_err(|e| e.to_string())?;
    if removed > 0 {
        tracing::info!(removed, "deleted files that no database row refers to");
    }
    Ok(())
}
