use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Extension;
use axum::Json;
use axum::body::Body;
use axum::extract::{Path as UrlPath, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use chrono::{DateTime, Utc};
use minifold::engines::{self, Control, Hw, HwAccel, Options, Outcome, Rename};
use minifold::level::Level;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::Notify;
use uuid::Uuid;

use crate::app::AppState;
use crate::audit::{self, Actor, Client, Outcome as AuditOutcome};
use crate::auth::Session;
use crate::error::{AppError, AppResult, is_unique_violation};
use crate::items::{
    Item, file_response, get_item, note_admin_access, open_version, readable_item, writable_item,
};
use crate::storage::seal_file;
use crate::uploads::free_name;

pub const LEVELS: [&str; 4] = ["low", "medium", "high", "extra"];
const POLL: Duration = Duration::from_secs(30);
const PROGRESS_EVERY: Duration = Duration::from_secs(2);
const CHANGED: &str = "The file changed, was moved to the trash or became read-only before it was shrunk, so nothing was done.";
// The file must still be in its drive, unchanged, and its owner not Read-only.
const LIVE_ITEM: &str = "FROM items i JOIN users u ON u.id = i.owner_id \
     WHERE i.id = $1 AND i.trashed_at IS NULL AND u.role <> 'readonly'";
const CANCELLED: &str = "Cancelled by an admin.";

pub fn parse_hw(name: &str) -> Option<HwAccel> {
    match name {
        "off" => Some(HwAccel::Off),
        "vaapi" => Some(HwAccel::Vaapi),
        "qsv" => Some(HwAccel::Qsv),
        "nvenc" => Some(HwAccel::Nvenc),
        _ => None,
    }
}

pub fn hw_name(hw: HwAccel) -> &'static str {
    match hw {
        HwAccel::Off => "off",
        HwAccel::Vaapi => "vaapi",
        HwAccel::Qsv => "qsv",
        HwAccel::Nvenc => "nvenc",
    }
}

/// The shrink queue's in-memory side: what is running, and how to wake the dispatcher.
pub struct Shrinker {
    signal: Notify,
    running: Mutex<HashMap<Uuid, Arc<Control>>>,
    pub hw_detected: Vec<HwAccel>,
}

impl Shrinker {
    /// Fails when a tool minifold runs is missing, and finds the GPUs that can encode video. Blocking.
    pub fn start() -> Result<Self, String> {
        engines::check_tools()?;
        Ok(Self {
            signal: Notify::new(),
            running: Mutex::new(HashMap::new()),
            hw_detected: engines::detect_hw(),
        })
    }

    /// Lets the dispatcher look for queued jobs now.
    pub fn wake(&self) {
        self.signal.notify_one();
    }

    fn running(&self) -> std::sync::MutexGuard<'_, HashMap<Uuid, Arc<Control>>> {
        self.running.lock().expect("shrink lock poisoned")
    }

    /// The configured accelerator, or `Missing` if it was not found at startup.
    fn hw(&self, setting: &str) -> Hw {
        match parse_hw(setting) {
            None | Some(HwAccel::Off) => Hw::Off,
            Some(a) if self.hw_detected.contains(&a) => Hw::Use(a),
            Some(a) => Hw::Missing(a),
        }
    }

    pub fn missing_hw(&self, setting: &str) -> Option<&'static str> {
        match self.hw(setting) {
            Hw::Missing(a) => Some(hw_name(a)),
            _ => None,
        }
    }
}

#[derive(sqlx::FromRow)]
struct Job {
    id: Uuid,
    item_id: Uuid,
    version_id: Option<Uuid>,
    level: String,
    requested_by: Option<Uuid>,
    original_size: i64,
}

/// Starts queued jobs, up to `shrink_workers` at a time.
pub async fn run(app: AppState) {
    if let Err(e) = sqlx::query(
        "UPDATE shrink_jobs SET status = 'queued', started_at = NULL, progress = 0 WHERE status = 'running'",
    )
    .execute(&app.db)
    .await
    {
        tracing::error!("cannot requeue interrupted shrink jobs: {e}");
    }
    loop {
        while app.shrink.running().len() < app.settings().shrink_workers as usize {
            match claim(&app).await {
                Ok(Some(job)) => {
                    let ctl = Arc::new(Control::default());
                    app.shrink.running().insert(job.id, ctl.clone());
                    tokio::spawn(run_job(app.clone(), job, ctl));
                }
                Ok(None) => break,
                Err(e) => {
                    tracing::error!("cannot start a shrink job: {e}");
                    break;
                }
            }
        }
        tokio::select! {
            _ = app.shrink.signal.notified() => {}
            _ = tokio::time::sleep(POLL) => {}
        }
    }
}

async fn claim(app: &AppState) -> Result<Option<Job>, sqlx::Error> {
    sqlx::query_as(
        "UPDATE shrink_jobs SET status = 'running', started_at = now(), progress = 0 WHERE id = \
         (SELECT id FROM shrink_jobs WHERE status = 'queued' ORDER BY created_at LIMIT 1 FOR UPDATE SKIP LOCKED) \
         RETURNING id, item_id, version_id, level, requested_by, original_size",
    )
    .fetch_optional(&app.db)
    .await
}

enum Done {
    Shrunk { size: u64, note: String },
    Kept(String),
}

async fn run_job(app: AppState, job: Job, ctl: Arc<Control>) {
    let dir = app.storage.job_dir(job.id);
    let result = match &dir {
        Ok(dir) => shrink(&app, &job, &ctl, dir).await,
        Err(e) => Err(internal(e)),
    };
    if let Ok(dir) = dir
        && let Err(e) = tokio::fs::remove_dir_all(&dir).await
    {
        tracing::error!("cannot wipe {}: {e}", dir.display());
    }
    let cancelled = ctl.cancel.load(Ordering::Relaxed);
    let (status, note, size, action, outcome) = match result {
        Ok(Done::Shrunk { size, note }) => {
            ("done", note, Some(size), "shrink.done", AuditOutcome::Ok)
        }
        Ok(Done::Kept(note)) => ("no_gain", note, None, "shrink.kept", AuditOutcome::Ok),
        Err(_) if cancelled => (
            "cancelled",
            CANCELLED.to_string(),
            None,
            "shrink.cancelled",
            AuditOutcome::Ok,
        ),
        Err(note) => ("failed", note, None, "shrink.failed", AuditOutcome::Failed),
    };
    // A shrunk file's job was already finished in the same transaction as its new version.
    if let Err(e) = sqlx::query(
        "UPDATE shrink_jobs SET status = $2, note = $3, finished_at = now() WHERE id = $1 AND status = 'running'",
    )
    .bind(job.id)
    .bind(status)
    .bind(&note)
    .execute(&app.db)
    .await
    {
        tracing::error!("cannot record the end of shrink job {}: {e}", job.id);
    }
    let name: Option<String> = sqlx::query_scalar("SELECT name FROM items WHERE id = $1")
        .bind(job.item_id)
        .fetch_optional(&app.db)
        .await
        .unwrap_or(None);
    audit::record(
        &app.db,
        Actor::System,
        &Client::default(),
        action,
        name.as_deref().unwrap_or(""),
        outcome,
        json!({"id": job.item_id, "job": job.id, "level": job.level, "from": job.original_size, "to": size, "note": note}),
    )
    .await;
    app.shrink.running().remove(&job.id);
    app.shrink.wake();
}

/// Logs the real error and gives users a message that is safe to show.
fn internal(e: impl std::fmt::Display) -> String {
    tracing::error!("shrink job: {e}");
    "Something went wrong on the server. Check the server logs.".into()
}

async fn shrink(app: &AppState, job: &Job, ctl: &Arc<Control>, dir: &Path) -> Result<Done, String> {
    let current: Option<Option<Uuid>> =
        sqlx::query_scalar(&format!("SELECT i.current_version_id {LIVE_ITEM}"))
            .bind(job.item_id)
            .fetch_optional(&app.db)
            .await
            .map_err(internal)?;
    // A job whose version was deleted (the file was replaced) has no source left.
    let source = job.version_id.ok_or(CHANGED)?;
    if current.flatten() != Some(source) {
        return Err(CHANGED.into());
    }
    // Room for the plaintext, minifold's output and the sealed result, for this job and the others running.
    let others: i64 = sqlx::query_scalar(
        "SELECT COALESCE(sum(original_size), 0)::bigint FROM shrink_jobs WHERE status = 'running' AND id <> $1",
    )
    .bind(job.id)
    .fetch_one(&app.db)
    .await
    .map_err(internal)?;
    let needed = (job.original_size + others) as u64 * 3 + 256 * 1024 * 1024;
    if app.storage.free_space().map_err(internal)? < needed {
        return Err("Not enough free disk space on the server to shrink this file.".into());
    }
    let input = dir.join("in");
    let output = dir.join("out");
    let file = open_version(app, source).await.map_err(|e| e.message)?;
    file.write_plaintext(app, &input, &[(0, file.size.saturating_sub(1))])
        .await
        .map_err(internal)?;

    let settings = app.settings();
    let level: Level = job
        .level
        .parse()
        .map_err(|e: minifold::error::AppError| e.message)?;
    let opts = Options {
        level,
        strip_metadata: settings.strip_metadata,
        fast: false,
    };
    let hw = app.shrink.hw(&settings.hw_accel);
    let generic = settings.shrink_generic_zstd;
    let task = {
        let (input, output, ctl) = (input.clone(), output.clone(), ctl.clone());
        tokio::task::spawn_blocking(move || {
            if !generic && !engines::has_engine(&input)? {
                return Ok(None);
            }
            engines::process(&input, &output, opts, hw, &ctl).map(Some)
        })
    };
    let outcome = watch_progress(app, job.id, ctl, task).await?;
    if ctl.cancel.load(Ordering::Relaxed) {
        return Err(CANCELLED.into());
    }
    let Some(outcome) = outcome else {
        return Ok(Done::Kept(
            "Drivik has no shrinker for this type of file. An admin can allow shrinking other files into .zst files.".into(),
        ));
    };
    if outcome.no_gain {
        return Ok(Done::Kept(outcome.note));
    }

    let version_id = Uuid::new_v4();
    let (key, wrapped, prefix) = app.master.new_file_key(version_id);
    let sealed = dir.join("sealed");
    let size = {
        let (output, sealed) = (output.clone(), sealed.clone());
        tokio::task::spawn_blocking(move || seal_file(&output, &sealed, &key))
            .await
            .map_err(internal)?
            .map_err(internal)?
    };
    app.storage
        .add_blob(&sealed, version_id)
        .map_err(internal)?;
    let new = NewVersion {
        id: version_id,
        size,
        wrapped,
        prefix,
        outcome: &outcome,
    };
    match commit(app, job, source, &new).await {
        Ok(()) => Ok(Done::Shrunk {
            size,
            note: outcome.note,
        }),
        Err(e) => {
            app.storage.remove_blob(version_id).await;
            Err(e)
        }
    }
}

/// Waits for minifold, copying its progress to the job every few seconds.
async fn watch_progress(
    app: &AppState,
    job_id: Uuid,
    ctl: &Control,
    mut task: tokio::task::JoinHandle<Result<Option<Outcome>, minifold::error::AppError>>,
) -> Result<Option<Outcome>, String> {
    let mut tick = tokio::time::interval(PROGRESS_EVERY);
    loop {
        tokio::select! {
            done = &mut task => {
                return match done {
                    Ok(result) => result.map_err(|e| e.message),
                    Err(e) => Err(internal(format!("the shrink engine stopped: {e}"))),
                };
            }
            _ = tick.tick() => {
                let _ = sqlx::query("UPDATE shrink_jobs SET progress = $2 WHERE id = $1")
                    .bind(job_id)
                    .bind(ctl.progress.load(Ordering::Relaxed) as i16)
                    .execute(&app.db)
                    .await;
            }
        }
    }
}

struct NewVersion<'a> {
    id: Uuid,
    size: u64,
    wrapped: Vec<u8>,
    prefix: Vec<u8>,
    outcome: &'a Outcome,
}

/// Makes the shrunk file current and deals with the original as the admin chose.
async fn commit(
    app: &AppState,
    job: &Job,
    source: Uuid,
    new: &NewVersion<'_>,
) -> Result<(), String> {
    let settings = app.settings();
    let mut tx = app.db.begin().await.map_err(internal)?;
    let row: Option<(Option<Uuid>, String, Uuid, Option<Uuid>)> = sqlx::query_as(&format!(
        "SELECT i.current_version_id, i.name, i.owner_id, i.parent_id {LIVE_ITEM} FOR UPDATE OF i"
    ))
    .bind(job.item_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(internal)?;
    let Some((current, name, owner_id, parent_id)) = row else {
        return Err(CHANGED.into());
    };
    if current != Some(source) {
        return Err(CHANGED.into());
    }
    let mut new_name = new.outcome.rename.apply(&name);
    if new.outcome.rename != Rename::Keep {
        new_name = free_name(app, owner_id, parent_id, &new_name)
            .await
            .map_err(|e| e.message)?;
    }
    sqlx::query(
        "INSERT INTO versions (id, item_id, size, dek_wrapped, nonce_prefix, created_by, shrunk_from, original_size, \
         original_name, shrink_level, shrink_note) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
    )
    .bind(new.id)
    .bind(job.item_id)
    .bind(new.size as i64)
    .bind(&new.wrapped)
    .bind(&new.prefix)
    .bind(job.requested_by)
    .bind(source)
    .bind(job.original_size)
    .bind(&name)
    .bind(&job.level)
    .bind(&new.outcome.note)
    .execute(&mut *tx)
    .await
    .map_err(internal)?;
    sqlx::query("UPDATE items SET current_version_id = $2, size = $3, name = $4, updated_at = now() WHERE id = $1")
        .bind(job.item_id)
        .bind(new.id)
        .bind(new.size as i64)
        .bind(&new_name)
        .execute(&mut *tx)
        .await
        .map_err(|e| {
            if is_unique_violation(&e) {
                "A file with the shrunk file's name appeared in the folder. Try again.".into()
            } else {
                internal(e)
            }
        })?;
    match settings.original_policy.as_str() {
        "replace" => {
            sqlx::query("DELETE FROM versions WHERE id = $1")
                .bind(source)
                .execute(&mut *tx)
                .await
                .map_err(internal)?;
        }
        "keep_days" => {
            sqlx::query(
                "UPDATE versions SET keep_until = now() + make_interval(days => $2) WHERE id = $1",
            )
            .bind(source)
            .bind(settings.original_keep_days)
            .execute(&mut *tx)
            .await
            .map_err(internal)?;
        }
        _ => {}
    }
    sqlx::query(
        "UPDATE shrink_jobs SET status = 'done', progress = 100, note = $2, output_size = $3, finished_at = now() WHERE id = $1",
    )
    .bind(job.id)
    .bind(&new.outcome.note)
    .bind(new.size as i64)
    .execute(&mut *tx)
    .await
    .map_err(internal)?;
    tx.commit().await.map_err(internal)?;
    if settings.original_policy == "replace" {
        app.storage.remove_blob(source).await;
    }
    Ok(())
}

// API

#[derive(Serialize, sqlx::FromRow)]
pub struct JobView {
    id: Uuid,
    item_id: Uuid,
    item_name: String,
    owner_name: String,
    requested_by: Option<String>,
    level: String,
    status: String,
    progress: i16,
    note: Option<String>,
    original_size: i64,
    output_size: Option<i64>,
    created_at: DateTime<Utc>,
    started_at: Option<DateTime<Utc>>,
    finished_at: Option<DateTime<Utc>>,
}

const JOB_SELECT: &str = "SELECT j.id, j.item_id, i.name AS item_name, o.display_name AS owner_name, r.display_name AS requested_by, \
     j.level, j.status, j.progress, j.note, j.original_size, j.output_size, j.created_at, j.started_at, j.finished_at \
     FROM shrink_jobs j JOIN items i ON i.id = j.item_id JOIN users o ON o.id = i.owner_id LEFT JOIN users r ON r.id = j.requested_by";

async fn job_view(app: &AppState, id: Uuid) -> AppResult<JobView> {
    Ok(sqlx::query_as(&format!("{JOB_SELECT} WHERE j.id = $1"))
        .bind(id)
        .fetch_one(&app.db)
        .await?)
}

#[derive(Serialize)]
pub struct ShrinkOptions {
    enabled: bool,
    default_level: String,
}

pub async fn options(State(app): State<AppState>) -> Json<ShrinkOptions> {
    let s = app.settings();
    Json(ShrinkOptions {
        enabled: s.shrink_enabled,
        default_level: s.shrink_default_level,
    })
}

#[derive(Deserialize)]
pub struct ShrinkRequest {
    level: Option<String>,
}

pub async fn request(
    State(app): State<AppState>,
    client: Client,
    Extension(s): Extension<Session>,
    UrlPath(id): UrlPath<Uuid>,
    Json(body): Json<ShrinkRequest>,
) -> AppResult<(StatusCode, Json<JobView>)> {
    let item = writable_item(&app, &s.user, id).await?;
    let settings = app.settings();
    if !settings.shrink_enabled {
        return Err(AppError::bad_request(
            "SHRINK_OFF",
            "Shrinking is turned off by your admin.",
        ));
    }
    if item.is_folder() || item.trashed_at.is_some() {
        return Err(AppError::bad_request(
            "NOT_A_FILE",
            "Only files that are not in the trash can be shrunk.",
        ));
    }
    let level = body.level.unwrap_or(settings.shrink_default_level);
    if !LEVELS.contains(&level.as_str()) {
        return Err(AppError::bad_request(
            "INVALID_LEVEL",
            "The level must be low, medium, high or extra.",
        ));
    }
    let (version_id, shrunk): (Uuid, bool) = sqlx::query_as(
        "SELECT v.id, v.original_size IS NOT NULL FROM items i JOIN versions v ON v.id = i.current_version_id WHERE i.id = $1",
    )
    .bind(id)
    .fetch_optional(&app.db)
    .await?
    .ok_or_else(AppError::not_found)?;
    if shrunk {
        return Err(AppError::conflict(
            "ALREADY_SHRUNK",
            "This file is already shrunk. Restore the original to shrink it again.",
        ));
    }
    let job_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO shrink_jobs (id, item_id, version_id, level, requested_by, status, original_size) \
         VALUES ($1, $2, $3, $4, $5, 'queued', $6)",
    )
    .bind(job_id)
    .bind(id)
    .bind(version_id)
    .bind(&level)
    .bind(s.user.id)
    .bind(item.size)
    .execute(&app.db)
    .await
    .map_err(|e| {
        if is_unique_violation(&e) {
            AppError::conflict("SHRINK_QUEUED", "This file is already waiting to be shrunk.")
        } else {
            e.into()
        }
    })?;
    audit::record(
        &app.db,
        Actor::User(&s.user),
        &client,
        "file.shrink",
        &item.name,
        AuditOutcome::Ok,
        json!({"id": id, "job": job_id, "level": level}),
    )
    .await;
    app.shrink.wake();
    Ok((StatusCode::ACCEPTED, Json(job_view(&app, job_id).await?)))
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Shrunk {
    original_size: i64,
    original_name: Option<String>,
    level: Option<String>,
    note: Option<String>,
    original_kept: bool,
    keep_until: Option<DateTime<Utc>>,
}

#[derive(Serialize)]
pub struct ShrinkState {
    job: Option<JobView>,
    shrunk: Option<Shrunk>,
}

/// The file's latest job, and how it was shrunk if its current version is a shrunk one.
pub async fn state(
    State(app): State<AppState>,
    Extension(s): Extension<Session>,
    UrlPath(id): UrlPath<Uuid>,
) -> AppResult<Json<ShrinkState>> {
    readable_item(&app, &s.user, id).await?;
    let job: Option<JobView> = sqlx::query_as(&format!(
        "{JOB_SELECT} WHERE j.item_id = $1 ORDER BY j.created_at DESC LIMIT 1"
    ))
    .bind(id)
    .fetch_optional(&app.db)
    .await?;
    let shrunk: Option<Shrunk> = sqlx::query_as(
        "SELECT v.original_size, v.original_name, v.shrink_level AS level, v.shrink_note AS note, \
         o.id IS NOT NULL AS original_kept, o.keep_until FROM items i JOIN versions v ON v.id = i.current_version_id \
         LEFT JOIN versions o ON o.id = v.shrunk_from WHERE i.id = $1 AND v.original_size IS NOT NULL",
    )
    .bind(id)
    .fetch_optional(&app.db)
    .await?;
    Ok(Json(ShrinkState { job, shrunk }))
}

/// The shrunk version of `id` and the original it was made from.
async fn versions(app: &AppState, id: Uuid) -> AppResult<(Uuid, Uuid, String)> {
    let row: Option<(Uuid, Option<Uuid>, Option<String>)> = sqlx::query_as(
        "SELECT v.id, v.shrunk_from, v.original_name FROM items i JOIN versions v ON v.id = i.current_version_id WHERE i.id = $1",
    )
    .bind(id)
    .fetch_optional(&app.db)
    .await?;
    match row {
        Some((shrunk, Some(original), Some(name))) => Ok((shrunk, original, name)),
        _ => Err(AppError::new(
            StatusCode::NOT_FOUND,
            "NO_ORIGINAL",
            "This file has no original kept.",
        )),
    }
}

pub async fn download_original(
    State(app): State<AppState>,
    client: Client,
    Extension(s): Extension<Session>,
    UrlPath(id): UrlPath<Uuid>,
) -> AppResult<Response> {
    let (item, found) = readable_item(&app, &s.user, id).await?;
    if item.trashed_at.is_some() {
        return Err(AppError::not_found());
    }
    let (_, original, name) = versions(&app, id).await?;
    let file = open_version(&app, original).await?;
    audit::record(
        &app.db,
        Actor::User(&s.user),
        &client,
        "file.download",
        &name,
        AuditOutcome::Ok,
        json!({"id": id, "size": file.size, "original": true}),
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

/// Makes the original current again and deletes the shrunk copy.
pub async fn restore_original(
    State(app): State<AppState>,
    client: Client,
    Extension(s): Extension<Session>,
    UrlPath(id): UrlPath<Uuid>,
) -> AppResult<Json<Item>> {
    let item = writable_item(&app, &s.user, id).await?;
    if item.trashed_at.is_some() {
        return Err(AppError::bad_request(
            "IN_TRASH",
            "Restore the file from the trash first.",
        ));
    }
    let mut tx = app.db.begin().await?;
    sqlx::query("SELECT 1 FROM items WHERE id = $1 FOR UPDATE")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    let (shrunk, original, mut name) = versions(&app, id).await?;
    if !name.eq_ignore_ascii_case(&item.name) {
        name = free_name(&app, item.owner_id, item.parent_id, &name).await?;
    }
    let restored = sqlx::query(
        "UPDATE items SET current_version_id = $2, size = (SELECT size FROM versions WHERE id = $2), name = $3, \
         updated_at = now() WHERE id = $1 AND current_version_id = $4",
    )
    .bind(id)
    .bind(original)
    .bind(&name)
    .bind(shrunk)
    .execute(&mut *tx)
    .await?;
    if restored.rows_affected() == 0 {
        return Err(AppError::conflict(
            "FILE_CHANGED",
            "The file changed. Reload and try again.",
        ));
    }
    sqlx::query("DELETE FROM versions WHERE id = $1")
        .bind(shrunk)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE versions SET keep_until = NULL WHERE id = $1")
        .bind(original)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    app.storage.remove_blob(shrunk).await;
    audit::record(
        &app.db,
        Actor::User(&s.user),
        &client,
        "file.restore_original",
        &name,
        AuditOutcome::Ok,
        json!({"id": id, "from": item.name}),
    )
    .await;
    Ok(Json(get_item(&app, id).await?))
}

// Admin

#[derive(Deserialize)]
pub struct JobQuery {
    state: String,
}

pub async fn admin_jobs(
    State(app): State<AppState>,
    Query(q): Query<JobQuery>,
) -> AppResult<Json<Vec<JobView>>> {
    let filter = match q.state.as_str() {
        "active" => "WHERE j.status IN ('queued', 'running') ORDER BY j.created_at",
        "history" => {
            "WHERE j.status NOT IN ('queued', 'running') ORDER BY j.finished_at DESC LIMIT 200"
        }
        _ => {
            return Err(AppError::bad_request(
                "INVALID_REQUEST",
                "state must be active or history.",
            ));
        }
    };
    Ok(Json(
        sqlx::query_as(&format!("{JOB_SELECT} {filter}"))
            .fetch_all(&app.db)
            .await?,
    ))
}

pub async fn cancel_job(
    State(app): State<AppState>,
    client: Client,
    Extension(s): Extension<Session>,
    UrlPath(id): UrlPath<Uuid>,
) -> AppResult<StatusCode> {
    let queued = sqlx::query(
        "UPDATE shrink_jobs SET status = 'cancelled', note = $2, finished_at = now() WHERE id = $1 AND status = 'queued'",
    )
    .bind(id)
    .bind(CANCELLED)
    .execute(&app.db)
    .await?
    .rows_affected()
        > 0;
    let running = app.shrink.running().get(&id).cloned();
    if !queued {
        let Some(ctl) = running else {
            return Err(AppError::conflict(
                "JOB_FINISHED",
                "This job has already finished.",
            ));
        };
        // minifold stops the program it runs; the job then ends as cancelled.
        ctl.cancel.store(true, Ordering::Relaxed);
    }
    let job = job_view(&app, id).await?;
    audit::record(
        &app.db,
        Actor::User(&s.user),
        &client,
        "job.cancel",
        &job.item_name,
        AuditOutcome::Ok,
        json!({"job": id, "id": job.item_id}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn retry_job(
    State(app): State<AppState>,
    client: Client,
    Extension(s): Extension<Session>,
    UrlPath(id): UrlPath<Uuid>,
) -> AppResult<Json<JobView>> {
    let requeued = sqlx::query(
        "UPDATE shrink_jobs j SET status = 'queued', progress = 0, note = NULL, output_size = NULL, started_at = NULL, \
         finished_at = NULL, created_at = now() FROM items i WHERE j.id = $1 AND i.id = j.item_id \
         AND j.status IN ('failed', 'cancelled') AND j.version_id = i.current_version_id",
    )
    .bind(id)
    .execute(&app.db)
    .await
    .map_err(|e| {
        if is_unique_violation(&e) {
            AppError::conflict("SHRINK_QUEUED", "This file is already waiting to be shrunk.")
        } else {
            e.into()
        }
    })?;
    if requeued.rows_affected() == 0 {
        return Err(AppError::conflict(
            "CANNOT_RETRY",
            "Only failed or cancelled jobs can be retried, and only while the file is unchanged.",
        ));
    }
    let job = job_view(&app, id).await?;
    audit::record(
        &app.db,
        Actor::User(&s.user),
        &client,
        "job.retry",
        &job.item_name,
        AuditOutcome::Ok,
        json!({"job": id, "id": job.item_id}),
    )
    .await;
    app.shrink.wake();
    Ok(Json(job))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hw_names_round_trip() {
        for name in ["off", "vaapi", "qsv", "nvenc"] {
            assert_eq!(hw_name(parse_hw(name).unwrap()), name);
        }
        assert!(parse_hw("cuda").is_none());
    }
}
