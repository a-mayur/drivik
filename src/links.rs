use axum::Extension;
use axum::Json;
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::header::{ACCEPT_RANGES, SET_COOKIE};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::app::AppState;
use crate::audit::{self, Actor, Client, Outcome};
use crate::auth::{
    Session, check_password_rules, cookie_value, hash_password, take_attempt, undo_attempt,
    verify_password,
};
use crate::crypto::{random_token, token_hash};
use crate::error::{AppError, AppResult};
use crate::items::{Crumb, file_response, get_item, open_file, validate_name, writable_item};
use crate::previews;
use crate::uploads::{self, UploadState, Uploader};

const LINK_COOKIE: &str = "drivik_link";
const UNLOCK_HOURS: i64 = 12;
const PASSWORD_TRIES: u32 = 10;
const MAX_DOWNLOAD_LIMIT: i32 = 10_000;

fn unavailable() -> AppError {
    AppError::new(
        StatusCode::NOT_FOUND,
        "LINK_UNAVAILABLE",
        "This link does not exist, has expired or was turned off.",
    )
}

/// `stored` is what the database holds; expired and exhausted are worked out from the dates and counts.
pub fn effective_status(
    stored: &str,
    expires_at: DateTime<Utc>,
    max_downloads: Option<i32>,
    downloads: i32,
) -> &str {
    if stored != "active" {
        stored
    } else if expires_at <= Utc::now() {
        "expired"
    } else if max_downloads.is_some_and(|m| downloads >= m) {
        "exhausted"
    } else {
        "active"
    }
}

// Owner side

#[derive(Deserialize)]
pub struct LinkSettings {
    access: String,
    expires_at: DateTime<Utc>,
    #[serde(default)]
    password: Option<String>,
    #[serde(default)]
    remove_password: bool,
    #[serde(default)]
    max_downloads: Option<i32>,
    reason: String,
}

fn check_settings(
    app: &AppState,
    body: &LinkSettings,
    is_folder: bool,
    has_password: bool,
) -> AppResult<String> {
    let bad = |m: String| AppError::bad_request("INVALID_LINK", m);
    match (body.access.as_str(), is_folder) {
        ("view" | "download", _) | ("edit" | "file_drop", true) => {}
        ("edit" | "file_drop", false) => {
            return Err(bad("Edit and file drop links are only for folders.".into()));
        }
        _ => {
            return Err(bad(
                "Access must be view, download, edit or file_drop.".into()
            ));
        }
    }
    let settings = app.settings();
    let latest = Utc::now() + Duration::days(settings.link_max_days as i64);
    if body.expires_at <= Utc::now() {
        return Err(bad("The expiry must be in the future.".into()));
    }
    if body.expires_at > latest {
        return Err(bad(format!(
            "Links can last at most {} days.",
            settings.link_max_days
        )));
    }
    if let Some(n) = body.max_downloads {
        if ["view", "file_drop"].contains(&body.access.as_str()) {
            return Err(bad(
                "Only download and edit links have a download limit.".into()
            ));
        }
        if !(1..=MAX_DOWNLOAD_LIMIT).contains(&n) {
            return Err(bad(format!(
                "The download limit must be between 1 and {MAX_DOWNLOAD_LIMIT}."
            )));
        }
    }
    let new_password = body.password.as_deref().filter(|p| !p.is_empty());
    if let Some(p) = new_password {
        check_password_rules(p)?;
    }
    let will_have_password = new_password.is_some() || (has_password && !body.remove_password);
    if settings.link_password_required && !will_have_password {
        return Err(bad("Your admin requires a password on every link.".into()));
    }
    let reason = body.reason.trim();
    if reason.is_empty() || reason.chars().count() > 500 {
        return Err(bad(
            "Say why the link is needed, in at most 500 characters.".into(),
        ));
    }
    Ok(reason.to_string())
}

#[derive(Serialize, sqlx::FromRow)]
pub struct LinkView {
    id: Uuid,
    item_id: Uuid,
    item_name: String,
    item_kind: String,
    access: String,
    expires_at: DateTime<Utc>,
    has_password: bool,
    max_downloads: Option<i32>,
    downloads: i32,
    reason: String,
    status: String,
    revision: i32,
    created_by: String,
    created_at: DateTime<Utc>,
    reviewed_by: Option<String>,
    reviewed_at: Option<DateTime<Utc>>,
    review_note: Option<String>,
    self_approved: bool,
    #[sqlx(skip)]
    token: Option<String>,
    owner_name: String,
    #[sqlx(skip)]
    path: String,
    #[sqlx(skip)]
    files: i64,
    #[sqlx(skip)]
    total_bytes: i64,
    #[serde(skip)]
    token_sealed: Vec<u8>,
}

const LINK_VIEW_SELECT: &str = "SELECT l.id, l.item_id, i.name AS item_name, i.kind AS item_kind, l.access, l.expires_at, \
     l.password_hash IS NOT NULL AS has_password, l.max_downloads, l.downloads, l.reason, l.status, l.revision, \
     c.display_name AS created_by, l.created_at, r.display_name AS reviewed_by, l.reviewed_at, l.review_note, \
     l.reviewed_by IS NOT NULL AND l.reviewed_by = l.created_by AS self_approved, o.display_name AS owner_name, l.token_sealed \
     FROM links l JOIN items i ON i.id = l.item_id JOIN users o ON o.id = i.owner_id JOIN users c ON c.id = l.created_by \
     LEFT JOIN users r ON r.id = l.reviewed_by";

/// Works out the status, and hands out the token only while the link works.
fn finish_views(app: &AppState, mut views: Vec<LinkView>) -> AppResult<Vec<LinkView>> {
    for v in &mut views {
        v.status =
            effective_status(&v.status, v.expires_at, v.max_downloads, v.downloads).to_string();
        if v.status == "active" {
            let plain = app
                .master
                .unwrap(&v.token_sealed)
                .map_err(AppError::internal)?;
            v.token = Some(String::from_utf8(plain).map_err(AppError::internal)?);
        }
    }
    Ok(views)
}

pub async fn list_item_links(
    State(app): State<AppState>,
    Extension(s): Extension<Session>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Vec<LinkView>>> {
    writable_item(&app, &s.user, id).await?;
    let views: Vec<LinkView> = sqlx::query_as(&format!(
        "{LINK_VIEW_SELECT} WHERE l.item_id = $1 ORDER BY l.created_at DESC"
    ))
    .bind(id)
    .fetch_all(&app.db)
    .await?;
    Ok(Json(finish_views(&app, views)?))
}

async fn link_view(app: &AppState, id: Uuid) -> AppResult<LinkView> {
    let view: LinkView = sqlx::query_as(&format!("{LINK_VIEW_SELECT} WHERE l.id = $1"))
        .bind(id)
        .fetch_optional(&app.db)
        .await?
        .ok_or_else(AppError::not_found)?;
    Ok(finish_views(app, vec![view])?.remove(0))
}

pub async fn request_link(
    State(app): State<AppState>,
    client: Client,
    Extension(s): Extension<Session>,
    Path(id): Path<Uuid>,
    Json(body): Json<LinkSettings>,
) -> AppResult<(StatusCode, Json<LinkView>)> {
    let item = writable_item(&app, &s.user, id).await?;
    if item.trashed_at.is_some() {
        return Err(AppError::bad_request(
            "IN_TRASH",
            "Restore the item before sharing it.",
        ));
    }
    let reason = check_settings(&app, &body, item.is_folder(), false)?;
    let password_hash = match body.password.filter(|p| !p.is_empty()) {
        Some(p) => Some(hash_password(p).await?),
        None => None,
    };
    let token = random_token();
    let link_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO links (id, item_id, created_by, token_hash, token_sealed, access, expires_at, password_hash, \
         max_downloads, reason, status) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, 'pending')",
    )
    .bind(link_id)
    .bind(id)
    .bind(s.user.id)
    .bind(token_hash(&token))
    .bind(app.master.wrap(token.as_bytes()))
    .bind(&body.access)
    .bind(body.expires_at)
    .bind(password_hash)
    .bind(body.max_downloads)
    .bind(&reason)
    .execute(&app.db)
    .await?;
    audit::record(
        &app.db,
        Actor::User(&s.user),
        &client,
        "link.request",
        &item.name,
        Outcome::Ok,
        json!({"id": link_id, "item": id, "access": body.access, "expires_at": body.expires_at, "max_downloads": body.max_downloads}),
    )
    .await;
    Ok((StatusCode::CREATED, Json(link_view(&app, link_id).await?)))
}

/// The link and its item, for someone allowed to manage links on that item.
async fn managed_link(app: &AppState, s: &Session, id: Uuid) -> AppResult<(Uuid, String, bool)> {
    let row: Option<(Uuid, String, bool)> = sqlx::query_as(
        "SELECT item_id, status, password_hash IS NOT NULL FROM links WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&app.db)
    .await?;
    let (item_id, status, has_password) = row.ok_or_else(AppError::not_found)?;
    writable_item(app, &s.user, item_id).await?;
    Ok((item_id, status, has_password))
}

pub async fn update_link(
    State(app): State<AppState>,
    client: Client,
    Extension(s): Extension<Session>,
    Path(id): Path<Uuid>,
    Json(body): Json<LinkSettings>,
) -> AppResult<Json<LinkView>> {
    let (item_id, status, has_password) = managed_link(&app, &s, id).await?;
    if status == "revoked" {
        return Err(AppError::bad_request(
            "LINK_REVOKED",
            "A turned-off link can't be changed. Request a new one.",
        ));
    }
    let item = get_item(&app, item_id).await?;
    let reason = check_settings(&app, &body, item.is_folder(), has_password)?;
    let new_hash = match body.password.as_deref().filter(|p| !p.is_empty()) {
        Some(p) => Some(hash_password(p.to_string()).await?),
        None => None,
    };
    sqlx::query(
        "UPDATE links SET access = $2, expires_at = $3, max_downloads = $4, reason = $5, \
         password_hash = CASE WHEN $6::text IS NOT NULL THEN $6 WHEN $7 THEN NULL ELSE password_hash END, \
         status = 'pending', revision = revision + 1, reviewed_by = NULL, reviewed_at = NULL, review_note = NULL, \
         updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(&body.access)
    .bind(body.expires_at)
    .bind(body.max_downloads)
    .bind(&reason)
    .bind(new_hash)
    .bind(body.remove_password)
    .execute(&app.db)
    .await?;
    audit::record(
        &app.db,
        Actor::User(&s.user),
        &client,
        "link.update",
        &item.name,
        Outcome::Ok,
        json!({"id": id, "access": body.access, "expires_at": body.expires_at, "max_downloads": body.max_downloads}),
    )
    .await;
    Ok(Json(link_view(&app, id).await?))
}

pub async fn revoke_link(
    State(app): State<AppState>,
    client: Client,
    Extension(s): Extension<Session>,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    let (item_id, _, _) = managed_link(&app, &s, id).await?;
    sqlx::query("UPDATE links SET status = 'revoked', updated_at = now() WHERE id = $1")
        .bind(id)
        .execute(&app.db)
        .await?;
    let item = get_item(&app, item_id).await?;
    audit::record(
        &app.db,
        Actor::User(&s.user),
        &client,
        "link.revoke",
        &item.name,
        Outcome::Ok,
        json!({"id": id}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

// Admin

#[derive(Deserialize)]
pub struct AdminLinkQuery {
    state: String,
}

pub async fn admin_links(
    State(app): State<AppState>,
    Query(q): Query<AdminLinkQuery>,
) -> AppResult<Json<Vec<LinkView>>> {
    if !["pending", "active", "history"].contains(&q.state.as_str()) {
        return Err(AppError::bad_request(
            "INVALID_REQUEST",
            "state must be pending, active or history.",
        ));
    }
    let stored = if q.state == "pending" {
        "pending"
    } else {
        "active"
    };
    let candidates: Vec<LinkView> = if q.state == "history" {
        sqlx::query_as(&format!(
            "{LINK_VIEW_SELECT} ORDER BY l.updated_at DESC LIMIT 500"
        ))
        .fetch_all(&app.db)
        .await?
    } else {
        sqlx::query_as(&format!(
            "{LINK_VIEW_SELECT} WHERE l.status = $1 ORDER BY l.created_at"
        ))
        .bind(stored)
        .fetch_all(&app.db)
        .await?
    };
    let mut views = finish_views(&app, candidates)?;
    views.retain(|v| match q.state.as_str() {
        "history" => v.status != "pending" && v.status != "active",
        state => v.status == state,
    });
    // Only the approval queue needs the preview of what a link exposes.
    if q.state == "pending" {
        for v in &mut views {
            (v.path, v.files, v.total_bytes) = exposure(&app, v.item_id).await?;
        }
    }
    Ok(Json(views))
}

/// The item's path in its owner's drive, and the files a link to it would expose.
async fn exposure(app: &AppState, item_id: Uuid) -> AppResult<(String, i64, i64)> {
    let names: Vec<String> = sqlx::query_scalar(
        "WITH RECURSIVE p AS (SELECT id, name, parent_id, 0 AS depth FROM items WHERE id = $1 \
         UNION ALL SELECT i.id, i.name, i.parent_id, p.depth + 1 FROM items i JOIN p ON i.id = p.parent_id) \
         SELECT name FROM p ORDER BY depth DESC",
    )
    .bind(item_id)
    .fetch_all(&app.db)
    .await?;
    let (files, bytes): (i64, i64) = sqlx::query_as(
        "WITH RECURSIVE t AS (SELECT id, kind, size FROM items WHERE id = $1 AND trashed_at IS NULL \
         UNION ALL SELECT i.id, i.kind, i.size FROM items i JOIN t ON i.parent_id = t.id WHERE i.trashed_at IS NULL) \
         SELECT count(*) FILTER (WHERE kind = 'file'), COALESCE(sum(size) FILTER (WHERE kind = 'file'), 0)::bigint FROM t",
    )
    .bind(item_id)
    .fetch_one(&app.db)
    .await?;
    Ok((format!("/{}", names.join("/")), files, bytes))
}

#[derive(Deserialize)]
pub struct Review {
    revision: i32,
    #[serde(default)]
    note: Option<String>,
}

pub async fn approve_link(
    State(app): State<AppState>,
    client: Client,
    Extension(s): Extension<Session>,
    Path(id): Path<Uuid>,
    Json(body): Json<Review>,
) -> AppResult<Json<LinkView>> {
    review(&app, &client, &s, id, &body, true).await
}

pub async fn reject_link(
    State(app): State<AppState>,
    client: Client,
    Extension(s): Extension<Session>,
    Path(id): Path<Uuid>,
    Json(body): Json<Review>,
) -> AppResult<Json<LinkView>> {
    review(&app, &client, &s, id, &body, false).await
}

async fn review(
    app: &AppState,
    client: &Client,
    s: &Session,
    id: Uuid,
    body: &Review,
    approve: bool,
) -> AppResult<Json<LinkView>> {
    let note = body
        .note
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty());
    if !approve && note.is_none() {
        return Err(AppError::bad_request(
            "NOTE_REQUIRED",
            "Say why the link is rejected.",
        ));
    }
    let changed: Option<(Uuid, Uuid)> = sqlx::query_as(
        "UPDATE links SET status = $3, reviewed_by = $4, reviewed_at = now(), review_note = $5, updated_at = now() \
         WHERE id = $1 AND revision = $2 AND status = 'pending' RETURNING item_id, created_by",
    )
    .bind(id)
    .bind(body.revision)
    .bind(if approve { "active" } else { "rejected" })
    .bind(s.user.id)
    .bind(note)
    .fetch_optional(&app.db)
    .await?;
    let Some((item_id, created_by)) = changed else {
        return Err(AppError::conflict(
            "LINK_CHANGED",
            "This request changed or was already handled. Reload and review it again.",
        ));
    };
    let item = get_item(app, item_id).await?;
    audit::record(
        &app.db,
        Actor::User(&s.user),
        client,
        if approve {
            "link.approve"
        } else {
            "link.reject"
        },
        &item.name,
        Outcome::Ok,
        json!({"id": id, "revision": body.revision, "note": note, "self_approved": created_by == s.user.id}),
    )
    .await;
    Ok(Json(link_view(app, id).await?))
}

// Public side

/// A link a visitor is using, checked to be active.
pub struct LinkCtx {
    pub id: Uuid,
    item_id: Uuid,
    access: String,
    owner_id: Uuid,
    kind: String,
    name: String,
    size: i64,
    expires_at: DateTime<Utc>,
    max_downloads: Option<i32>,
}

#[derive(sqlx::FromRow)]
struct LinkLookup {
    id: Uuid,
    item_id: Uuid,
    access: String,
    revision: i32,
    status: String,
    expires_at: DateTime<Utc>,
    password_hash: Option<String>,
    max_downloads: Option<i32>,
    downloads: i32,
    owner_id: Uuid,
    kind: String,
    name: String,
    size: i64,
    trashed: bool,
    owner_disabled: bool,
}

const LOOKUP_SELECT: &str = "SELECT l.id, l.item_id, l.access, l.revision, l.status, l.expires_at, l.password_hash, \
     l.max_downloads, l.downloads, i.owner_id, i.kind, i.name, i.size, i.trashed_at IS NOT NULL AS trashed, \
     o.disabled AS owner_disabled FROM links l JOIN items i ON i.id = l.item_id JOIN users o ON o.id = i.owner_id";

/// Links stop working while their item is in the trash or its owner's account is disabled.
fn usable(l: &LinkLookup) -> bool {
    !l.trashed
        && !l.owner_disabled
        && effective_status(&l.status, l.expires_at, l.max_downloads, l.downloads) == "active"
}

async fn is_unlocked(app: &AppState, l: &LinkLookup, headers: &HeaderMap) -> AppResult<bool> {
    if l.password_hash.is_none() {
        return Ok(true);
    }
    let Some(cookie) = cookie_value(headers, LINK_COOKIE) else {
        return Ok(false);
    };
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM link_unlocks WHERE token_hash = $1 AND link_id = $2 AND revision = $3 AND expires_at > now())",
    )
    .bind(token_hash(cookie))
    .bind(l.id)
    .bind(l.revision)
    .fetch_one(&app.db)
    .await?)
}

async fn lookup(app: &AppState, token: &str) -> AppResult<LinkLookup> {
    let l: LinkLookup = sqlx::query_as(&format!("{LOOKUP_SELECT} WHERE l.token_hash = $1"))
        .bind(token_hash(token))
        .fetch_optional(&app.db)
        .await?
        .ok_or_else(unavailable)?;
    if !usable(&l) {
        return Err(unavailable());
    }
    Ok(l)
}

fn ctx(l: LinkLookup) -> LinkCtx {
    LinkCtx {
        id: l.id,
        item_id: l.item_id,
        access: l.access,
        owner_id: l.owner_id,
        kind: l.kind,
        name: l.name,
        size: l.size,
        expires_at: l.expires_at,
        max_downloads: l.max_downloads,
    }
}

/// An active link whose password, if it has one, this visitor has entered.
async fn open_link(app: &AppState, token: &str, headers: &HeaderMap) -> AppResult<LinkCtx> {
    let l = lookup(app, token).await?;
    if !is_unlocked(app, &l, headers).await? {
        return Err(AppError::new(
            StatusCode::UNAUTHORIZED,
            "PASSWORD_REQUIRED",
            "Enter the link's password.",
        ));
    }
    Ok(ctx(l))
}

fn require(link: &LinkCtx, allowed: &[&str]) -> AppResult<()> {
    if allowed.contains(&link.access.as_str()) {
        Ok(())
    } else {
        Err(AppError::forbidden())
    }
}

/// The item if it is the link's own item or below it, and not in the trash.
async fn inside(app: &AppState, link: &LinkCtx, id: Uuid) -> AppResult<crate::items::Item> {
    let found: bool = sqlx::query_scalar(
        "WITH RECURSIVE a AS (SELECT id, parent_id, trashed_at FROM items WHERE id = $1 \
         UNION ALL SELECT i.id, i.parent_id, i.trashed_at FROM items i JOIN a ON i.id = a.parent_id) \
         SELECT EXISTS (SELECT 1 FROM a WHERE id = $2) AND NOT EXISTS (SELECT 1 FROM a WHERE trashed_at IS NOT NULL)",
    )
    .bind(id)
    .bind(link.item_id)
    .fetch_one(&app.db)
    .await?;
    if !found {
        return Err(AppError::not_found());
    }
    get_item(app, id).await
}

/// Where a link visitor's finished upload goes. Checked again at the end, because the link may have changed.
pub async fn upload_target(
    app: &AppState,
    link: &LinkCtx,
    parent_id: Option<Uuid>,
) -> AppResult<(Uuid, Option<Uuid>)> {
    let l: LinkLookup = sqlx::query_as(&format!("{LOOKUP_SELECT} WHERE l.id = $1"))
        .bind(link.id)
        .fetch_optional(&app.db)
        .await?
        .ok_or_else(unavailable)?;
    if !usable(&l) {
        return Err(unavailable());
    }
    let current = ctx(l);
    require(&current, &["edit", "file_drop"])?;
    let folder = inside(app, &current, parent_id.unwrap_or(current.item_id)).await?;
    if !folder.is_folder() {
        return Err(AppError::bad_request(
            "NOT_A_FOLDER",
            "The target is not a folder.",
        ));
    }
    Ok((current.owner_id, Some(folder.id)))
}

#[derive(Serialize)]
pub struct LinkInfo {
    needs_password: bool,
    name: Option<String>,
    kind: Option<String>,
    access: Option<String>,
    item_id: Option<Uuid>,
    size: Option<i64>,
    expires_at: Option<DateTime<Utc>>,
    download_limit: Option<i32>,
    can_preview: bool,
}

pub async fn public_info(
    State(app): State<AppState>,
    client: Client,
    Path(token): Path<String>,
    headers: HeaderMap,
) -> AppResult<Json<LinkInfo>> {
    let l = lookup(&app, &token).await?;
    if !is_unlocked(&app, &l, &headers).await? {
        return Ok(Json(LinkInfo {
            needs_password: true,
            name: None,
            kind: None,
            access: None,
            item_id: None,
            size: None,
            expires_at: None,
            download_limit: None,
            can_preview: false,
        }));
    }
    let link = ctx(l);
    audit::record(
        &app.db,
        Actor::Link(link.id),
        &client,
        "link.view",
        &link.name,
        Outcome::Ok,
        json!({"link": link.id}),
    )
    .await;
    Ok(Json(LinkInfo {
        needs_password: false,
        can_preview: can_preview(&link),
        name: Some(link.name),
        kind: Some(link.kind),
        access: Some(link.access),
        item_id: Some(link.item_id),
        size: Some(link.size),
        expires_at: Some(link.expires_at),
        download_limit: link.max_downloads,
    }))
}

#[derive(Deserialize)]
pub struct UnlockBody {
    password: String,
}

pub async fn unlock(
    State(app): State<AppState>,
    client: Client,
    Path(token): Path<String>,
    Json(body): Json<UnlockBody>,
) -> AppResult<Response> {
    let l = lookup(&app, &token).await?;
    let Some(hash) = l.password_hash.clone() else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let link_key = format!("link:{}", l.id);
    let ip_key = format!("ip:{}", client.ip.clone().unwrap_or_default());
    let allowed = take_attempt(&app.link_attempts, &link_key, PASSWORD_TRIES);
    let allowed = allowed && {
        let ip_ok = take_attempt(&app.link_attempts, &ip_key, PASSWORD_TRIES);
        if !ip_ok {
            undo_attempt(&app.link_attempts, &link_key);
        }
        ip_ok
    };
    if !allowed {
        audit::record(
            &app.db,
            Actor::Link(l.id),
            &client,
            "link.password",
            &l.name,
            Outcome::Denied,
            json!({"link": l.id, "reason": "rate_limit"}),
        )
        .await;
        return Err(AppError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "TOO_MANY_ATTEMPTS",
            "Too many wrong passwords. Try again in 15 minutes.",
        ));
    }
    if !verify_password(body.password, hash).await {
        audit::record(
            &app.db,
            Actor::Link(l.id),
            &client,
            "link.password",
            &l.name,
            Outcome::Denied,
            json!({"link": l.id, "reason": "wrong_password"}),
        )
        .await;
        return Err(AppError::new(
            StatusCode::UNAUTHORIZED,
            "WRONG_PASSWORD",
            "Wrong password.",
        ));
    }
    undo_attempt(&app.link_attempts, &link_key);
    undo_attempt(&app.link_attempts, &ip_key);
    let secret = random_token();
    sqlx::query(
        "INSERT INTO link_unlocks (token_hash, link_id, revision, expires_at) VALUES ($1, $2, $3, now() + make_interval(hours => $4))",
    )
    .bind(token_hash(&secret))
    .bind(l.id)
    .bind(l.revision)
    .bind(UNLOCK_HOURS as i32)
    .execute(&app.db)
    .await?;
    let cookie = format!(
        "{LINK_COOKIE}={secret}; Path=/api/v1/s/{token}; HttpOnly; Secure; SameSite=Strict; Max-Age={}",
        UNLOCK_HOURS * 3600
    );
    let mut response = StatusCode::NO_CONTENT.into_response();
    response.headers_mut().insert(
        SET_COOKIE,
        HeaderValue::from_str(&cookie).map_err(|_| unavailable())?,
    );
    Ok(response)
}

#[derive(Serialize, sqlx::FromRow)]
pub struct PublicItem {
    id: Uuid,
    kind: String,
    name: String,
    size: i64,
    updated_at: DateTime<Utc>,
}

#[derive(Serialize)]
pub struct PublicListing {
    path: Vec<Crumb>,
    items: Vec<PublicItem>,
}

pub async fn public_list(
    State(app): State<AppState>,
    Path((token, id)): Path<(String, Uuid)>,
    headers: HeaderMap,
) -> AppResult<Json<PublicListing>> {
    let link = open_link(&app, &token, &headers).await?;
    require(&link, &["view", "download", "edit"])?;
    let folder = inside(&app, &link, id).await?;
    if !folder.is_folder() {
        return Err(AppError::not_found());
    }
    let items: Vec<PublicItem> = sqlx::query_as(
        "SELECT id, kind, name, size, updated_at FROM items WHERE parent_id = $1 AND trashed_at IS NULL \
         ORDER BY kind DESC, lower(name)",
    )
    .bind(id)
    .fetch_all(&app.db)
    .await?;
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "WITH RECURSIVE p AS (SELECT id, name, parent_id, 0 AS depth FROM items WHERE id = $1 \
         UNION ALL SELECT i.id, i.name, i.parent_id, p.depth + 1 FROM items i JOIN p ON i.id = p.parent_id \
         WHERE p.id <> $2) SELECT id, name FROM p ORDER BY depth DESC",
    )
    .bind(id)
    .bind(link.item_id)
    .fetch_all(&app.db)
    .await?;
    Ok(Json(PublicListing {
        path: rows
            .into_iter()
            .map(|(id, name)| Crumb { id, name })
            .collect(),
        items,
    }))
}

/// Previewing a video or text sends its content, so a link that limits downloads has no previews.
fn can_preview(link: &LinkCtx) -> bool {
    link.access != "file_drop" && link.max_downloads.is_none()
}

pub async fn public_preview(
    State(app): State<AppState>,
    client: Client,
    Path((token, id, part)): Path<(String, Uuid, String)>,
    headers: HeaderMap,
) -> AppResult<Response> {
    let link = open_link(&app, &token, &headers).await?;
    if !can_preview(&link) {
        return Err(AppError::forbidden());
    }
    let item = inside(&app, &link, id).await?;
    if item.is_folder() {
        return Err(AppError::not_found());
    }
    let viewer = format!("{}:{}", link.id, client.ip.as_deref().unwrap_or_default());
    if previews::first_look(&app, &item, &viewer) {
        audit::record(
            &app.db,
            Actor::Link(link.id),
            &client,
            "link.preview",
            &item.name,
            Outcome::Ok,
            json!({"link": link.id, "id": id}),
        )
        .await;
    }
    previews::serve(&app, &item, &part, &headers).await
}

/// Always sends the whole file, and counts the download when it starts, so a limit caps how
/// often a file leaves, even if the visitor stops the transfer early.
pub async fn public_download(
    State(app): State<AppState>,
    client: Client,
    Path((token, id)): Path<(String, Uuid)>,
    headers: HeaderMap,
) -> AppResult<Response> {
    let link = open_link(&app, &token, &headers).await?;
    require(&link, &["download", "edit"])?;
    let item = inside(&app, &link, id).await?;
    if item.is_folder() {
        return Err(AppError::not_found());
    }
    let file = open_file(&app, id).await?;
    let counted: Option<i32> = sqlx::query_scalar(
        "UPDATE links SET downloads = downloads + 1 WHERE id = $1 AND status = 'active' \
         AND (max_downloads IS NULL OR downloads < max_downloads) RETURNING downloads",
    )
    .bind(link.id)
    .fetch_optional(&app.db)
    .await?;
    if counted.is_none() {
        return Err(unavailable());
    }
    audit::record(
        &app.db,
        Actor::Link(link.id),
        &client,
        "link.download",
        &item.name,
        Outcome::Ok,
        json!({"link": link.id, "id": id, "size": file.size}),
    )
    .await;
    let body = file.stream(&app, 0, file.size.saturating_sub(1));
    let mut response = file_response(&item.name, file.size, None, Body::from_stream(body));
    response
        .headers_mut()
        .insert(ACCEPT_RANGES, HeaderValue::from_static("none"));
    Ok(response)
}

#[derive(Deserialize)]
pub struct PublicUpload {
    parent_id: Option<Uuid>,
    name: String,
    size: i64,
}

pub async fn public_upload_create(
    State(app): State<AppState>,
    Path(token): Path<String>,
    headers: HeaderMap,
    Json(body): Json<PublicUpload>,
) -> AppResult<(StatusCode, Json<UploadState>)> {
    let link = open_link(&app, &token, &headers).await?;
    let (owner_id, parent_id) = upload_target(&app, &link, body.parent_id).await?;
    // Visitors never overwrite files, and on a file drop they must not learn which names exist.
    let state = uploads::begin(
        &app,
        Uploader::Link(&link),
        owner_id,
        parent_id,
        &body.name,
        body.size,
        "rename",
    )
    .await?;
    Ok((StatusCode::CREATED, Json(state)))
}

pub async fn public_upload_status(
    State(app): State<AppState>,
    Path((token, id)): Path<(String, Uuid)>,
    headers: HeaderMap,
) -> AppResult<Json<UploadState>> {
    let link = open_link(&app, &token, &headers).await?;
    Ok(Json(uploads::state(&app, Uploader::Link(&link), id).await?))
}

pub async fn public_upload_append(
    State(app): State<AppState>,
    Path((token, id)): Path<(String, Uuid)>,
    headers: HeaderMap,
    body: Body,
) -> AppResult<Json<UploadState>> {
    let link = open_link(&app, &token, &headers).await?;
    Ok(Json(
        uploads::receive(&app, Uploader::Link(&link), id, &headers, body).await?,
    ))
}

pub async fn public_upload_complete(
    State(app): State<AppState>,
    client: Client,
    Path((token, id)): Path<(String, Uuid)>,
    headers: HeaderMap,
) -> AppResult<StatusCode> {
    let link = open_link(&app, &token, &headers).await?;
    // No name in the reply: a renamed upload would tell a file drop visitor which names exist.
    uploads::finish_upload(&app, Uploader::Link(&link), &client, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn public_upload_cancel(
    State(app): State<AppState>,
    Path((token, id)): Path<(String, Uuid)>,
    headers: HeaderMap,
) -> AppResult<StatusCode> {
    let link = open_link(&app, &token, &headers).await?;
    uploads::discard(&app, Uploader::Link(&link), id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Only items below the link's own folder can be renamed or trashed, never the shared folder itself.
async fn editable_inside(
    app: &AppState,
    token: &str,
    headers: &HeaderMap,
    id: Uuid,
) -> AppResult<(LinkCtx, crate::items::Item)> {
    let link = open_link(app, token, headers).await?;
    require(&link, &["edit"])?;
    if id == link.item_id {
        return Err(AppError::forbidden());
    }
    let item = inside(app, &link, id).await?;
    Ok((link, item))
}

#[derive(Deserialize)]
pub struct RenameBody {
    name: String,
}

pub async fn public_rename(
    State(app): State<AppState>,
    client: Client,
    Path((token, id)): Path<(String, Uuid)>,
    headers: HeaderMap,
    Json(body): Json<RenameBody>,
) -> AppResult<StatusCode> {
    let (link, item) = editable_inside(&app, &token, &headers, id).await?;
    let name = validate_name(&body.name)?;
    sqlx::query("UPDATE items SET name = $2, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(&name)
        .execute(&app.db)
        .await?;
    audit::record(
        &app.db,
        Actor::Link(link.id),
        &client,
        "item.rename",
        &name,
        Outcome::Ok,
        json!({"link": link.id, "id": id, "from": item.name}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn public_trash(
    State(app): State<AppState>,
    client: Client,
    Path((token, id)): Path<(String, Uuid)>,
    headers: HeaderMap,
) -> AppResult<StatusCode> {
    let (link, item) = editable_inside(&app, &token, &headers, id).await?;
    crate::items::trash_tree(&app, id).await?;
    audit::record(
        &app.db,
        Actor::Link(link.id),
        &client,
        "item.trash",
        &item.name,
        Outcome::Ok,
        json!({"link": link.id, "id": id}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_is_worked_out_from_dates_and_counts() {
        let later = Utc::now() + Duration::days(1);
        let earlier = Utc::now() - Duration::seconds(1);
        assert_eq!(effective_status("active", later, None, 0), "active");
        assert_eq!(effective_status("active", earlier, None, 0), "expired");
        assert_eq!(effective_status("active", later, Some(2), 2), "exhausted");
        assert_eq!(effective_status("active", later, Some(2), 1), "active");
        assert_eq!(effective_status("pending", earlier, None, 0), "pending");
        assert_eq!(effective_status("revoked", later, None, 0), "revoked");
    }
}
