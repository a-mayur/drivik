use axum::Extension;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::app::{AppState, Settings};
use crate::audit::{self, Actor, Client, Outcome};
use crate::auth::{
    Session, SessionInfo, check_display_name, check_password_rules, check_role, check_username,
    end_access, hash_password, list_sessions_for,
};
use crate::error::{AppError, AppResult};
use crate::shrink;

#[derive(Serialize, sqlx::FromRow)]
pub struct UserRow {
    id: Uuid,
    username: String,
    display_name: String,
    role: String,
    disabled: bool,
    must_change_password: bool,
    locked_until: Option<DateTime<Utc>>,
    last_active: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    used_bytes: i64,
    files: i64,
}

const USER_SELECT: &str = "SELECT u.id, u.username, u.display_name, u.role, u.disabled, u.must_change_password, u.locked_until, \
     u.last_active, u.created_at, COALESCE(sum(i.size) FILTER (WHERE i.kind = 'file'), 0)::bigint AS used_bytes, \
     count(i.id) FILTER (WHERE i.kind = 'file')::bigint AS files FROM users u LEFT JOIN items i ON i.owner_id = u.id";

async fn user_row(app: &AppState, id: Uuid) -> AppResult<UserRow> {
    sqlx::query_as(&format!("{USER_SELECT} WHERE u.id = $1 GROUP BY u.id"))
        .bind(id)
        .fetch_optional(&app.db)
        .await?
        .ok_or_else(AppError::not_found)
}

pub async fn list_users(State(app): State<AppState>) -> AppResult<Json<Vec<UserRow>>> {
    let rows = sqlx::query_as(&format!(
        "{USER_SELECT} GROUP BY u.id ORDER BY lower(u.username)"
    ))
    .fetch_all(&app.db)
    .await?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
pub struct NewUser {
    username: String,
    display_name: String,
    role: String,
    password: String,
}

pub async fn create_user(
    State(app): State<AppState>,
    client: Client,
    Extension(s): Extension<Session>,
    Json(body): Json<NewUser>,
) -> AppResult<(StatusCode, Json<UserRow>)> {
    let username = body.username.trim().to_lowercase();
    check_username(&username)?;
    check_display_name(&body.display_name)?;
    check_role(&body.role)?;
    check_password_rules(&body.password)?;
    let hash = hash_password(body.password).await?;
    let id = Uuid::new_v4();
    let inserted = sqlx::query(
        "INSERT INTO users (id, username, display_name, password_hash, role, must_change_password) VALUES ($1, $2, $3, $4, $5, true)",
    )
    .bind(id)
    .bind(&username)
    .bind(body.display_name.trim())
    .bind(hash)
    .bind(&body.role)
    .execute(&app.db)
    .await;
    if let Err(e) = inserted {
        return Err(if crate::error::is_unique_violation(&e) {
            AppError::conflict("USERNAME_TAKEN", "That username is taken.")
        } else {
            e.into()
        });
    }
    audit::record(
        &app.db,
        Actor::User(&s.user),
        &client,
        "user.create",
        &username,
        Outcome::Ok,
        json!({"role": body.role}),
    )
    .await;
    Ok((StatusCode::CREATED, Json(user_row(&app, id).await?)))
}

#[derive(Deserialize)]
pub struct UserChange {
    display_name: Option<String>,
    role: Option<String>,
    disabled: Option<bool>,
}

async fn other_active_admins(app: &AppState, id: Uuid) -> AppResult<i64> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM users WHERE role = 'admin' AND NOT disabled AND id <> $1",
    )
    .bind(id)
    .fetch_one(&app.db)
    .await?)
}

pub async fn update_user(
    State(app): State<AppState>,
    client: Client,
    Extension(s): Extension<Session>,
    Path(id): Path<Uuid>,
    Json(body): Json<UserChange>,
) -> AppResult<Json<UserRow>> {
    let current = user_row(&app, id).await?;
    if let Some(name) = &body.display_name {
        check_display_name(name)?;
    }
    if let Some(role) = &body.role {
        check_role(role)?;
    }
    let loses_admin = current.role == "admin"
        && (body.role.as_deref().is_some_and(|r| r != "admin") || body.disabled == Some(true));
    if loses_admin && other_active_admins(&app, id).await? == 0 {
        return Err(AppError::conflict(
            "LAST_ADMIN",
            "This is the only active admin. Make someone else an admin first.",
        ));
    }
    if id == s.user.id && body.disabled == Some(true) {
        return Err(AppError::conflict(
            "SELF_DISABLE",
            "You can't disable your own account.",
        ));
    }
    let mut tx = app.db.begin().await?;
    sqlx::query(
        "UPDATE users SET display_name = COALESCE($2, display_name), role = COALESCE($3, role), disabled = COALESCE($4, disabled) WHERE id = $1",
    )
    .bind(id)
    .bind(body.display_name.as_deref().map(str::trim))
    .bind(&body.role)
    .bind(body.disabled)
    .execute(&mut *tx)
    .await?;
    if body.disabled == Some(true) {
        end_access(&mut tx, id, None).await?;
    }
    tx.commit().await?;
    let changes =
        json!({"display_name": body.display_name, "role": body.role, "disabled": body.disabled});
    audit::record(
        &app.db,
        Actor::User(&s.user),
        &client,
        "user.update",
        &current.username,
        Outcome::Ok,
        changes,
    )
    .await;
    Ok(Json(user_row(&app, id).await?))
}

#[derive(Deserialize)]
pub struct ResetPassword {
    password: String,
}

pub async fn reset_password(
    State(app): State<AppState>,
    client: Client,
    Extension(s): Extension<Session>,
    Path(id): Path<Uuid>,
    Json(body): Json<ResetPassword>,
) -> AppResult<StatusCode> {
    let user = user_row(&app, id).await?;
    check_password_rules(&body.password)?;
    let hash = hash_password(body.password).await?;
    let mut tx = app.db.begin().await?;
    sqlx::query("UPDATE users SET password_hash = $2, must_change_password = true, failed_logins = 0, locked_until = NULL WHERE id = $1")
        .bind(id)
        .bind(hash)
        .execute(&mut *tx)
        .await?;
    end_access(&mut tx, id, None).await?;
    tx.commit().await?;
    audit::record(
        &app.db,
        Actor::User(&s.user),
        &client,
        "user.password_reset",
        &user.username,
        Outcome::Ok,
        json!({}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn user_sessions(
    State(app): State<AppState>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Vec<SessionInfo>>> {
    Ok(Json(list_sessions_for(&app, id, None).await?))
}

pub async fn revoke_sessions(
    State(app): State<AppState>,
    client: Client,
    Extension(s): Extension<Session>,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    let user = user_row(&app, id).await?;
    let mut tx = app.db.begin().await?;
    let (sessions, app_passwords) = end_access(&mut tx, id, Some(s.session_id)).await?;
    tx.commit().await?;
    audit::record(
        &app.db,
        Actor::User(&s.user),
        &client,
        "session.revoke_all",
        &user.username,
        Outcome::Ok,
        json!({"count": sessions, "app_passwords": app_passwords}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
pub struct Overview {
    used_bytes: i64,
    old_version_bytes: i64,
    free_bytes: u64,
    total_bytes: u64,
    files: i64,
    folders: i64,
    users_active: i64,
    users_disabled: i64,
    uploads_in_progress: i64,
    links_pending: i64,
    links_active: i64,
    jobs_queued: i64,
    jobs_running: i64,
    /// The hardware encoder chosen in the settings, when it was not found at startup.
    hw_missing: Option<&'static str>,
    tls_self_signed: bool,
    version: &'static str,
}

pub async fn overview(State(app): State<AppState>) -> AppResult<Json<Overview>> {
    let (used_bytes, files, folders): (i64, i64, i64) = sqlx::query_as(
        "SELECT COALESCE(sum(size) FILTER (WHERE kind = 'file'), 0)::bigint, count(*) FILTER (WHERE kind = 'file'), count(*) FILTER (WHERE kind = 'folder') FROM items",
    )
    .fetch_one(&app.db)
    .await?;
    let old_version_bytes: i64 = sqlx::query_scalar(
        "SELECT COALESCE(sum(v.size), 0)::bigint FROM versions v JOIN items i ON i.id = v.item_id WHERE i.current_version_id <> v.id",
    )
    .fetch_one(&app.db)
    .await?;
    let (users_active, users_disabled): (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE NOT disabled), count(*) FILTER (WHERE disabled) FROM users",
    )
    .fetch_one(&app.db)
    .await?;
    let (links_pending, links_active): (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE status = 'pending'), count(*) FILTER (WHERE status = 'active' AND expires_at > now() \
         AND (max_downloads IS NULL OR downloads < max_downloads)) FROM links",
    )
    .fetch_one(&app.db)
    .await?;
    let uploads_in_progress: i64 = sqlx::query_scalar("SELECT count(*) FROM uploads")
        .fetch_one(&app.db)
        .await?;
    let (jobs_queued, jobs_running): (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE status = 'queued'), count(*) FILTER (WHERE status = 'running') FROM shrink_jobs",
    )
    .fetch_one(&app.db)
    .await?;
    Ok(Json(Overview {
        used_bytes,
        old_version_bytes,
        free_bytes: app.storage.free_space()?,
        total_bytes: app.storage.total_space()?,
        files,
        folders,
        users_active,
        users_disabled,
        uploads_in_progress,
        links_pending,
        links_active,
        jobs_queued,
        jobs_running,
        hw_missing: app.shrink.missing_hw(&app.settings().hw_accel),
        tls_self_signed: app.tls_self_signed,
        version: env!("CARGO_PKG_VERSION"),
    }))
}

#[derive(Serialize)]
pub struct SettingsView {
    #[serde(flatten)]
    settings: Settings,
    /// Hardware video encoders found at startup; only these can be chosen.
    hw_detected: Vec<&'static str>,
}

fn settings_view(app: &AppState, settings: Settings) -> SettingsView {
    SettingsView {
        settings,
        hw_detected: app
            .shrink
            .hw_detected
            .iter()
            .map(|h| shrink::hw_name(*h))
            .collect(),
    }
}

pub async fn get_settings(State(app): State<AppState>) -> Json<SettingsView> {
    Json(settings_view(&app, app.settings()))
}

pub async fn put_settings(
    State(app): State<AppState>,
    client: Client,
    Extension(s): Extension<Session>,
    Json(body): Json<Settings>,
) -> AppResult<Json<SettingsView>> {
    body.validate()
        .map_err(|m| AppError::bad_request("INVALID_SETTING", m))?;
    if body.hw_accel != "off" && app.shrink.missing_hw(&body.hw_accel).is_some() {
        return Err(AppError::bad_request(
            "INVALID_SETTING",
            "That hardware encoder was not found when Drivik started.",
        ));
    }
    sqlx::query("UPDATE settings SET trash_days = $1, audit_days = $2, session_idle_hours = $3, link_max_days = $4, \
         link_password_required = $5, shrink_enabled = $6, shrink_default_level = $7, original_policy = $8, \
         original_keep_days = $9, strip_metadata = $10, shrink_generic_zstd = $11, shrink_workers = $12, hw_accel = $13, \
         webdav_enabled = $14, version_keep_days = $15, version_keep_count = $16 \
         WHERE id = 1")
        .bind(body.trash_days)
        .bind(body.audit_days)
        .bind(body.session_idle_hours)
        .bind(body.link_max_days)
        .bind(body.link_password_required)
        .bind(body.shrink_enabled)
        .bind(&body.shrink_default_level)
        .bind(&body.original_policy)
        .bind(body.original_keep_days)
        .bind(body.strip_metadata)
        .bind(body.shrink_generic_zstd)
        .bind(body.shrink_workers)
        .bind(&body.hw_accel)
        .bind(body.webdav_enabled)
        .bind(body.version_keep_days)
        .bind(body.version_keep_count)
        .execute(&app.db)
        .await?;
    let old = std::mem::replace(
        &mut *app.settings.write().expect("settings lock poisoned"),
        body.clone(),
    );
    audit::record(
        &app.db,
        Actor::User(&s.user),
        &client,
        "settings.update",
        "",
        Outcome::Ok,
        json!({"from": old, "to": body}),
    )
    .await;
    app.shrink.wake();
    Ok(Json(settings_view(&app, body)))
}

#[derive(Deserialize)]
pub struct AuditQuery {
    actor: Option<String>,
    action: Option<String>,
    result: Option<String>,
    from: Option<DateTime<Utc>>,
    to: Option<DateTime<Utc>>,
    before: Option<i64>,
    limit: Option<i64>,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct AuditRow {
    id: i64,
    at: DateTime<Utc>,
    actor: String,
    ip: Option<String>,
    user_agent: Option<String>,
    action: String,
    target: String,
    result: String,
    details: Value,
}

async fn audit_rows(app: &AppState, q: &AuditQuery, limit: i64) -> AppResult<Vec<AuditRow>> {
    Ok(sqlx::query_as(
        "SELECT id, at, actor, ip, user_agent, action, target, result, details FROM audit_log \
         WHERE ($1::text IS NULL OR actor = $1) AND ($2::text IS NULL OR action LIKE $2 || '%') AND ($3::text IS NULL OR result = $3) \
         AND ($4::timestamptz IS NULL OR at >= $4) AND ($5::timestamptz IS NULL OR at < $5) AND ($6::bigint IS NULL OR id < $6) \
         ORDER BY id DESC LIMIT $7",
    )
    .bind(&q.actor)
    .bind(&q.action)
    .bind(&q.result)
    .bind(q.from)
    .bind(q.to)
    .bind(q.before)
    .bind(limit)
    .fetch_all(&app.db)
    .await?)
}

pub async fn audit_list(
    State(app): State<AppState>,
    Query(q): Query<AuditQuery>,
) -> AppResult<Json<Vec<AuditRow>>> {
    let limit = q.limit.unwrap_or(100).clamp(1, 500);
    Ok(Json(audit_rows(&app, &q, limit).await?))
}

const CSV_MAX_ROWS: i64 = 100_000;

fn csv_field(s: &str) -> String {
    let s = match s.chars().next() {
        Some('=' | '+' | '-' | '@') => format!("'{s}"),
        _ => s.to_string(),
    };
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

pub async fn audit_csv(
    State(app): State<AppState>,
    client: Client,
    Extension(s): Extension<Session>,
    Query(q): Query<AuditQuery>,
) -> AppResult<Response> {
    let rows = audit_rows(&app, &q, CSV_MAX_ROWS + 1).await?;
    if rows.len() as i64 > CSV_MAX_ROWS {
        return Err(AppError::bad_request(
            "TOO_MANY_ROWS",
            format!("More than {CSV_MAX_ROWS} events match. Narrow the dates or filters."),
        ));
    }
    let mut out = String::from("id,time,actor,ip,user_agent,action,target,result,details\n");
    for r in &rows {
        let fields = [
            r.id.to_string(),
            r.at.to_rfc3339(),
            r.actor.clone(),
            r.ip.clone().unwrap_or_default(),
            r.user_agent.clone().unwrap_or_default(),
            r.action.clone(),
            r.target.clone(),
            r.result.clone(),
            r.details.to_string(),
        ];
        out.push_str(
            &fields
                .iter()
                .map(|f| csv_field(f))
                .collect::<Vec<_>>()
                .join(","),
        );
        out.push('\n');
    }
    audit::record(
        &app.db,
        Actor::User(&s.user),
        &client,
        "audit.export",
        "",
        Outcome::Ok,
        json!({"rows": rows.len()}),
    )
    .await;
    let mut response = out.into_response();
    response.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/csv; charset=utf-8"),
    );
    response.headers_mut().insert(
        CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment; filename=\"drivik-audit.csv\""),
    );
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::csv_field;

    #[test]
    fn csv_quotes_and_defuses_formulas() {
        assert_eq!(csv_field("plain"), "plain");
        assert_eq!(csv_field("a,b"), "\"a,b\"");
        assert_eq!(csv_field("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_field("=SUM(A1)"), "'=SUM(A1)");
    }
}
