use std::collections::HashSet;
use std::time::Duration;

use serde_json::json;
use uuid::Uuid;

use crate::app::AppState;
use crate::audit::{self, Actor, Client, Outcome};
use crate::history::prune;
use crate::items::delete_tree;
use crate::storage::Known;

const EVERY: Duration = Duration::from_secs(10 * 60);
const DAILY: u32 = 6 * 24;
const STALE_UPLOAD_HOURS: i32 = 24;

pub async fn run(app: AppState) {
    let mut tick = tokio::time::interval(EVERY);
    let mut round: u32 = 0;
    loop {
        tick.tick().await;
        if let Err(e) = cleanup(&app).await {
            tracing::error!("cleanup failed: {e}");
        }
        if round.is_multiple_of(DAILY)
            && let Err(e) = daily(&app).await
        {
            tracing::error!("daily cleanup failed: {e}");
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

    // Originals kept after a shrink, once their time is up.
    let originals: Vec<Uuid> = sqlx::query_scalar(
        "DELETE FROM versions v WHERE v.keep_until < now() \
         AND NOT EXISTS (SELECT 1 FROM items i WHERE i.current_version_id = v.id) RETURNING v.id",
    )
    .fetch_all(&app.db)
    .await
    .map_err(|e| e.to_string())?;
    let mut db = app.db.acquire().await.map_err(|e| e.to_string())?;
    let versions = prune(&mut db, &settings, None)
        .await
        .map_err(|e| e.to_string())?;
    drop(db);
    for id in originals.iter().chain(&versions) {
        app.storage.remove_blob(*id).await;
    }
    if originals.len() + versions.len() > 0 {
        audit::record(
            &app.db,
            Actor::System,
            &Client::default(),
            "version.purge",
            "",
            Outcome::Ok,
            json!({"originals": originals.len(), "versions": versions.len()}),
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

async fn daily(app: &AppState) -> Result<(), String> {
    reset_previews(app).await?;
    sweep_orphans(app).await
}

/// Forgets pictures that could not be drawn, and those whose file is gone, as after a restore without
/// /data/thumbs. They are drawn on the next look.
async fn reset_previews(app: &AppState) -> Result<(), String> {
    let drawn = ids(app, "SELECT id FROM previews WHERE dek_wrapped IS NOT NULL").await?;
    let storage = app.storage.clone();
    let lost: Vec<Uuid> = tokio::task::spawn_blocking(move || {
        drawn
            .into_iter()
            .filter(|id| !storage.thumb_path(*id).exists())
            .collect()
    })
    .await
    .map_err(|e| e.to_string())?;
    sqlx::query("DELETE FROM previews WHERE dek_wrapped IS NULL OR id = ANY($1)")
        .bind(lost)
        .execute(&app.db)
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

async fn sweep_orphans(app: &AppState) -> Result<(), String> {
    let known = Known {
        blobs: ids(app, "SELECT id FROM versions").await?,
        // Pictures of deleted files lose their row, and with it their key, at once. The file goes here.
        thumbs: ids(app, "SELECT id FROM previews").await?,
        uploads: ids(app, "SELECT id FROM uploads").await?,
    };
    let storage = app.storage.clone();
    let removed = tokio::task::spawn_blocking(move || {
        storage.sweep_orphans(&known, Duration::from_secs(3600))
    })
    .await
    .map_err(|e| e.to_string())?;
    if removed > 0 {
        tracing::info!(removed, "deleted files that no database row refers to");
    }
    Ok(())
}

async fn ids(app: &AppState, query: &'static str) -> Result<HashSet<Uuid>, String> {
    let rows: Vec<Uuid> = sqlx::query_scalar(query)
        .fetch_all(&app.db)
        .await
        .map_err(|e| e.to_string())?;
    Ok(rows.into_iter().collect())
}
