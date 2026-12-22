use std::time::{Duration, Instant};

use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};
use axum::Json;
use axum::extract::{Path, Request, State};
use axum::http::header::{COOKIE, HOST, ORIGIN, SET_COOKIE};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::app::AppState;
use crate::audit::{self, Actor, Client, Outcome};
use crate::crypto::{random_token, token_hash};
use crate::error::{AppError, AppResult};

pub const SESSION_COOKIE: &str = "drivik_session";
pub const CSRF_HEADER: &str = "x-drivik";
const SESSION_MAX_AGE: Duration = Duration::from_secs(7 * 24 * 3600);
const ACCOUNT_LOCK_AFTER: i32 = 5;
const ACCOUNT_LOCK_MINUTES: i64 = 15;
const IP_WINDOW: Duration = Duration::from_secs(15 * 60);
const CLEAN_EVERY: Duration = Duration::from_secs(60);
const IP_MAX_FAILURES: u32 = 20;
pub const MIN_PASSWORD_LEN: usize = 12;

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct User {
    pub id: Uuid,
    pub username: String,
    pub display_name: String,
    pub role: String,
    pub disabled: bool,
    pub must_change_password: bool,
}

impl User {
    pub fn is_admin(&self) -> bool {
        self.role == "admin"
    }
    pub fn has_drive(&self) -> bool {
        self.role != "readonly"
    }
}

type SessionTimes = (Uuid, DateTime<Utc>, DateTime<Utc>);

#[derive(Clone)]
pub struct Session {
    pub user: User,
    pub session_id: Uuid,
}

// Each hash needs 64 MiB; a cap keeps a login flood from exhausting memory.
static HASH_SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

fn argon2() -> Argon2<'static> {
    Argon2::new(
        Algorithm::Argon2id,
        Version::V0x13,
        Params::new(64 * 1024, 3, 1, None).expect("valid argon2 params"),
    )
}

pub async fn hash_password(password: String) -> AppResult<String> {
    let _slot = HASH_SLOTS.acquire().await.expect("hash slots never close");
    tokio::task::spawn_blocking(move || {
        let salt = SaltString::generate(&mut rand::rngs::OsRng);
        argon2()
            .hash_password(password.as_bytes(), &salt)
            .map(|h| h.to_string())
    })
    .await
    .map_err(AppError::internal)?
    .map_err(AppError::internal)
}

pub async fn verify_password(password: String, hash: String) -> bool {
    let _slot = HASH_SLOTS.acquire().await.expect("hash slots never close");
    tokio::task::spawn_blocking(move || {
        PasswordHash::new(&hash).is_ok_and(|parsed| {
            argon2()
                .verify_password(password.as_bytes(), &parsed)
                .is_ok()
        })
    })
    .await
    .unwrap_or(false)
}

pub fn check_password_rules(password: &str) -> AppResult<()> {
    let len = password.chars().count();
    if len < MIN_PASSWORD_LEN {
        return Err(AppError::bad_request(
            "WEAK_PASSWORD",
            format!("Use at least {MIN_PASSWORD_LEN} characters."),
        ));
    }
    if len > 1024 {
        return Err(AppError::bad_request(
            "WEAK_PASSWORD",
            "Use at most 1024 characters.",
        ));
    }
    Ok(())
}

pub fn check_username(username: &str) -> AppResult<()> {
    let ok = (3..=32).contains(&username.len())
        && username
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "._-".contains(c));
    if ok {
        Ok(())
    } else {
        Err(AppError::bad_request(
            "INVALID_USERNAME",
            "Usernames are 3 to 32 characters: lowercase letters, digits, dot, dash or underscore.",
        ))
    }
}

pub fn check_display_name(name: &str) -> AppResult<()> {
    let len = name.trim().chars().count();
    if (1..=64).contains(&len) && !name.chars().any(char::is_control) {
        Ok(())
    } else {
        Err(AppError::bad_request(
            "INVALID_NAME",
            "Display names are 1 to 64 characters.",
        ))
    }
}

pub fn check_role(role: &str) -> AppResult<()> {
    if ["admin", "user", "readonly"].contains(&role) {
        Ok(())
    } else {
        Err(AppError::bad_request(
            "INVALID_ROLE",
            "Role must be admin, user or readonly.",
        ))
    }
}

pub fn cookie_value<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v)
}

fn session_cookie(token: &str) -> HeaderValue {
    HeaderValue::from_str(&format!(
        "{SESSION_COOKIE}={token}; Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age={}",
        SESSION_MAX_AGE.as_secs()
    ))
    .expect("cookie is ASCII")
}

fn clear_cookie() -> HeaderValue {
    HeaderValue::from_static(
        "drivik_session=; Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age=0",
    )
}

/// Rejects state-changing requests that don't carry the custom header or come from another origin.
pub async fn csrf(req: Request, next: Next) -> Response {
    if matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS) {
        return next.run(req).await;
    }
    let headers = req.headers();
    let has_header = headers.get(CSRF_HEADER).is_some_and(|v| v == "1");
    let host = req
        .uri()
        .authority()
        .map(|a| a.as_str())
        .or_else(|| headers.get(HOST).and_then(|h| h.to_str().ok()));
    let same_origin = match (headers.get(ORIGIN), host) {
        (None, _) => true,
        (Some(origin), Some(host)) => origin
            .to_str()
            .is_ok_and(|o| o == format!("https://{host}")),
        (Some(_), None) => false,
    };
    if has_header && same_origin {
        return next.run(req).await;
    }
    AppError::new(
        StatusCode::FORBIDDEN,
        "CSRF",
        "Request blocked: it did not come from the Drivik web app.",
    )
    .into_response()
}

pub async fn require_user(State(app): State<AppState>, mut req: Request, next: Next) -> Response {
    let Some(token) = cookie_value(req.headers(), SESSION_COOKIE) else {
        return AppError::unauthorized().into_response();
    };
    let hash = token_hash(token);
    let idle = Duration::from_secs(app.settings().session_idle_hours as u64 * 3600);
    let row = sqlx::query_as::<_, SessionTimes>(
        "SELECT id, created_at, last_seen FROM sessions WHERE token_hash = $1",
    )
    .bind(&hash)
    .fetch_optional(&app.db)
    .await;
    let (session_id, created_at, last_seen) = match row {
        Ok(Some(r)) => r,
        Ok(None) => return AppError::unauthorized().into_response(),
        Err(e) => return AppError::from(e).into_response(),
    };
    let now = Utc::now();
    let expired = now - created_at > chrono::Duration::from_std(SESSION_MAX_AGE).expect("fits")
        || now - last_seen > chrono::Duration::from_std(idle).expect("fits");
    if expired {
        let _ = sqlx::query("DELETE FROM sessions WHERE id = $1")
            .bind(session_id)
            .execute(&app.db)
            .await;
        return AppError::new(
            StatusCode::UNAUTHORIZED,
            "SESSION_EXPIRED",
            "Your session ended. Sign in again.",
        )
        .into_response();
    }
    let user: Option<User> = match sqlx::query_as(
        "SELECT u.id, u.username, u.display_name, u.role, u.disabled, u.must_change_password FROM users u JOIN sessions s ON s.user_id = u.id WHERE s.id = $1",
    )
    .bind(session_id)
    .fetch_optional(&app.db)
    .await
    {
        Ok(u) => u,
        Err(e) => return AppError::from(e).into_response(),
    };
    let Some(user) = user.filter(|u| !u.disabled) else {
        return AppError::unauthorized().into_response();
    };
    if now - last_seen > chrono::Duration::seconds(60) {
        let _ = sqlx::query("UPDATE sessions SET last_seen = now() WHERE id = $1")
            .bind(session_id)
            .execute(&app.db)
            .await;
        let _ = sqlx::query("UPDATE users SET last_active = now() WHERE id = $1")
            .bind(user.id)
            .execute(&app.db)
            .await;
    }
    if user.must_change_password && !allowed_while_changing(req.uri().path()) {
        return AppError::new(
            StatusCode::FORBIDDEN,
            "PASSWORD_CHANGE_REQUIRED",
            "Choose a new password to continue.",
        )
        .into_response();
    }
    req.extensions_mut().insert(Session { user, session_id });
    next.run(req).await
}

/// Paths are relative to /api/v1, because the router is nested there.
fn allowed_while_changing(path: &str) -> bool {
    ["/me", "/auth/password", "/auth/logout"].contains(&path)
}

pub async fn require_admin(req: Request, next: Next) -> Response {
    match req.extensions().get::<Session>() {
        Some(s) if s.user.is_admin() => next.run(req).await,
        _ => AppError::forbidden().into_response(),
    }
}

#[derive(Deserialize)]
pub struct LoginBody {
    username: String,
    password: String,
}

#[derive(sqlx::FromRow)]
struct LoginRow {
    id: Uuid,
    password_hash: String,
    disabled: bool,
    locked_until: Option<DateTime<Utc>>,
}

/// How often each key was used in the last `IP_WINDOW`.
pub struct Attempts(std::sync::Mutex<Counts>);

struct Counts {
    by_key: std::collections::HashMap<String, (u32, Instant)>,
    cleaned: Instant,
}

impl Default for Attempts {
    fn default() -> Self {
        Self(std::sync::Mutex::new(Counts {
            by_key: Default::default(),
            cleaned: Instant::now(),
        }))
    }
}

/// Counts an attempt before the password is checked, so parallel guesses can't slip past the limit.
pub fn take_attempt(attempts: &Attempts, key: &str, max: u32) -> bool {
    let now = Instant::now();
    let mut counts = attempts.0.lock().expect("login lock poisoned");
    // Going through every key on every call would slow down a sync that reads thousands of files.
    if now - counts.cleaned >= CLEAN_EVERY {
        counts
            .by_key
            .retain(|_, (_, since)| now - *since < IP_WINDOW);
        counts.cleaned = now;
    }
    let entry = counts.by_key.entry(key.to_string()).or_insert((0, now));
    if now - entry.1 >= IP_WINDOW {
        *entry = (0, now);
    }
    if entry.0 >= max {
        return false;
    }
    entry.0 += 1;
    true
}

pub fn undo_attempt(attempts: &Attempts, key: &str) {
    let mut counts = attempts.0.lock().expect("login lock poisoned");
    if let Some(entry) = counts.by_key.get_mut(key) {
        entry.0 = entry.0.saturating_sub(1);
    }
}

pub async fn login(
    State(app): State<AppState>,
    client: Client,
    Json(body): Json<LoginBody>,
) -> AppResult<Response> {
    let ip = client.ip.clone().unwrap_or_default();
    let username = body.username.trim().to_lowercase();
    if !take_attempt(&app.login_attempts, &ip, IP_MAX_FAILURES) {
        audit::record(
            &app.db,
            Actor::Named(&username),
            &client,
            "sign_in",
            "",
            Outcome::Denied,
            json!({"reason": "ip_rate_limit"}),
        )
        .await;
        return Err(AppError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "TOO_MANY_ATTEMPTS",
            "Too many failed sign-ins from this address. Try again in 15 minutes.",
        ));
    }
    let row: Option<LoginRow> = sqlx::query_as(
        "SELECT id, password_hash, disabled, locked_until FROM users WHERE lower(username) = $1",
    )
    .bind(&username)
    .fetch_optional(&app.db)
    .await?;
    let wrong = || {
        AppError::new(
            StatusCode::UNAUTHORIZED,
            "WRONG_CREDENTIALS",
            "Wrong username or password.",
        )
    };
    let Some(row) = row else {
        verify_password(body.password, app.dummy_hash.clone()).await;
        audit::record(
            &app.db,
            Actor::Named(&username),
            &client,
            "sign_in",
            "",
            Outcome::Denied,
            json!({"reason": "unknown_user"}),
        )
        .await;
        return Err(wrong());
    };
    if row.locked_until.is_some_and(|t| t > Utc::now()) {
        audit::record(
            &app.db,
            Actor::Named(&username),
            &client,
            "sign_in",
            "",
            Outcome::Denied,
            json!({"reason": "locked"}),
        )
        .await;
        return Err(AppError::new(
            StatusCode::LOCKED,
            "ACCOUNT_LOCKED",
            "Too many wrong passwords. This account is locked for 15 minutes.",
        ));
    }
    if !verify_password(body.password, row.password_hash).await {
        let failures: i32 = sqlx::query_scalar(
            "UPDATE users SET failed_logins = failed_logins + 1 WHERE id = $1 RETURNING failed_logins",
        )
        .bind(row.id)
        .fetch_one(&app.db)
        .await?;
        if failures >= ACCOUNT_LOCK_AFTER {
            sqlx::query("UPDATE users SET failed_logins = 0, locked_until = now() + make_interval(mins => $2) WHERE id = $1")
                .bind(row.id)
                .bind(ACCOUNT_LOCK_MINUTES as i32)
                .execute(&app.db)
                .await?;
            audit::record(
                &app.db,
                Actor::Named(&username),
                &client,
                "account.locked",
                &username,
                Outcome::Ok,
                json!({}),
            )
            .await;
        }
        audit::record(
            &app.db,
            Actor::Named(&username),
            &client,
            "sign_in",
            "",
            Outcome::Denied,
            json!({"reason": "wrong_password"}),
        )
        .await;
        return Err(wrong());
    }
    if row.disabled {
        audit::record(
            &app.db,
            Actor::Named(&username),
            &client,
            "sign_in",
            "",
            Outcome::Denied,
            json!({"reason": "disabled"}),
        )
        .await;
        return Err(AppError::new(
            StatusCode::FORBIDDEN,
            "ACCOUNT_DISABLED",
            "This account is disabled. Ask your admin.",
        ));
    }
    undo_attempt(&app.login_attempts, &ip);
    sqlx::query("UPDATE users SET failed_logins = 0, locked_until = NULL, last_active = now() WHERE id = $1").bind(row.id).execute(&app.db).await?;
    let token = random_token();
    sqlx::query("INSERT INTO sessions (id, token_hash, user_id, ip, user_agent) VALUES ($1, $2, $3, $4, $5)")
        .bind(Uuid::new_v4())
        .bind(token_hash(&token))
        .bind(row.id)
        .bind(&client.ip)
        .bind(&client.user_agent)
        .execute(&app.db)
        .await?;
    let user = load_user(&app, row.id).await?;
    audit::record(
        &app.db,
        Actor::User(&user),
        &client,
        "sign_in",
        "",
        Outcome::Ok,
        json!({}),
    )
    .await;
    let mut response = Json(&user).into_response();
    response
        .headers_mut()
        .insert(SET_COOKIE, session_cookie(&token));
    Ok(response)
}

/// Signs a user out everywhere: ends their web sessions, except `keep`, and removes the app passwords of
/// their devices. Returns how many of each there were.
pub async fn end_access(
    tx: &mut sqlx::PgConnection,
    user_id: Uuid,
    keep: Option<Uuid>,
) -> Result<(u64, u64), sqlx::Error> {
    let sessions =
        sqlx::query("DELETE FROM sessions WHERE user_id = $1 AND id IS DISTINCT FROM $2")
            .bind(user_id)
            .bind(keep)
            .execute(&mut *tx)
            .await?;
    let app_passwords = sqlx::query("DELETE FROM app_passwords WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    Ok((sessions.rows_affected(), app_passwords.rows_affected()))
}

pub async fn load_user(app: &AppState, id: Uuid) -> AppResult<User> {
    sqlx::query_as("SELECT id, username, display_name, role, disabled, must_change_password FROM users WHERE id = $1")
        .bind(id)
        .fetch_optional(&app.db)
        .await?
        .ok_or_else(AppError::not_found)
}

pub async fn logout(
    State(app): State<AppState>,
    client: Client,
    axum::Extension(s): axum::Extension<Session>,
) -> AppResult<Response> {
    sqlx::query("DELETE FROM sessions WHERE id = $1")
        .bind(s.session_id)
        .execute(&app.db)
        .await?;
    audit::record(
        &app.db,
        Actor::User(&s.user),
        &client,
        "sign_out",
        "",
        Outcome::Ok,
        json!({}),
    )
    .await;
    let mut response = StatusCode::NO_CONTENT.into_response();
    response.headers_mut().insert(SET_COOKIE, clear_cookie());
    Ok(response)
}

pub async fn me(axum::Extension(s): axum::Extension<Session>) -> Json<User> {
    Json(s.user)
}

#[derive(Deserialize)]
pub struct PasswordBody {
    current: String,
    new: String,
}

pub async fn change_password(
    State(app): State<AppState>,
    client: Client,
    axum::Extension(s): axum::Extension<Session>,
    Json(body): Json<PasswordBody>,
) -> AppResult<Json<User>> {
    let hash: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
        .bind(s.user.id)
        .fetch_one(&app.db)
        .await?;
    if !verify_password(body.current, hash).await {
        audit::record(
            &app.db,
            Actor::User(&s.user),
            &client,
            "password.change",
            &s.user.username,
            Outcome::Denied,
            json!({}),
        )
        .await;
        return Err(AppError::bad_request(
            "WRONG_PASSWORD",
            "Your current password is wrong.",
        ));
    }
    check_password_rules(&body.new)?;
    let new_hash = hash_password(body.new).await?;
    let mut tx = app.db.begin().await?;
    sqlx::query("UPDATE users SET password_hash = $2, must_change_password = false WHERE id = $1")
        .bind(s.user.id)
        .bind(new_hash)
        .execute(&mut *tx)
        .await?;
    end_access(&mut tx, s.user.id, Some(s.session_id)).await?;
    tx.commit().await?;
    audit::record(
        &app.db,
        Actor::User(&s.user),
        &client,
        "password.change",
        &s.user.username,
        Outcome::Ok,
        json!({}),
    )
    .await;
    Ok(Json(load_user(&app, s.user.id).await?))
}

#[derive(Serialize, sqlx::FromRow)]
pub struct SessionInfo {
    id: Uuid,
    created_at: DateTime<Utc>,
    last_seen: DateTime<Utc>,
    ip: Option<String>,
    user_agent: Option<String>,
    #[sqlx(default)]
    current: bool,
}

pub async fn list_sessions_for(
    app: &AppState,
    user_id: Uuid,
    current: Option<Uuid>,
) -> AppResult<Vec<SessionInfo>> {
    let mut rows: Vec<SessionInfo> =
        sqlx::query_as("SELECT id, created_at, last_seen, ip, user_agent FROM sessions WHERE user_id = $1 ORDER BY last_seen DESC")
            .bind(user_id)
            .fetch_all(&app.db)
            .await?;
    for r in &mut rows {
        r.current = Some(r.id) == current;
    }
    Ok(rows)
}

pub async fn my_sessions(
    State(app): State<AppState>,
    axum::Extension(s): axum::Extension<Session>,
) -> AppResult<Json<Vec<SessionInfo>>> {
    Ok(Json(
        list_sessions_for(&app, s.user.id, Some(s.session_id)).await?,
    ))
}

pub async fn revoke_my_session(
    State(app): State<AppState>,
    client: Client,
    axum::Extension(s): axum::Extension<Session>,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    let done = sqlx::query("DELETE FROM sessions WHERE id = $1 AND user_id = $2")
        .bind(id)
        .bind(s.user.id)
        .execute(&app.db)
        .await?;
    if done.rows_affected() == 0 {
        return Err(AppError::not_found());
    }
    audit::record(
        &app.db,
        Actor::User(&s.user),
        &client,
        "session.revoke",
        &s.user.username,
        Outcome::Ok,
        json!({"session": id}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::Router;
    use axum::body::Body;
    use axum::middleware::from_fn;
    use axum::routing::post;
    use tower::ServiceExt;

    async fn status(app: Router, req: axum::http::Request<Body>) -> StatusCode {
        app.oneshot(req).await.unwrap().status()
    }

    fn csrf_app() -> Router {
        Router::new()
            .route("/x", post(|| async { "ok" }))
            .layer(from_fn(csrf))
    }

    fn post_req(
        uri: &str,
        host: Option<&str>,
        origin: &str,
        header: bool,
    ) -> axum::http::Request<Body> {
        let mut b = axum::http::Request::post(uri).header(ORIGIN, origin);
        if let Some(h) = host {
            b = b.header(HOST, h);
        }
        if header {
            b = b.header(CSRF_HEADER, "1");
        }
        b.body(Body::empty()).unwrap()
    }

    #[tokio::test]
    async fn csrf_accepts_same_origin_over_http1_and_http2() {
        let h2 = post_req(
            "https://drive.lan:8443/x",
            None,
            "https://drive.lan:8443",
            true,
        );
        assert_eq!(status(csrf_app(), h2).await, StatusCode::OK);
        let h1 = post_req("/x", Some("drive.lan:8443"), "https://drive.lan:8443", true);
        assert_eq!(status(csrf_app(), h1).await, StatusCode::OK);
    }

    #[tokio::test]
    async fn csrf_rejects_other_origin_or_missing_header() {
        let other = post_req("/x", Some("drive.lan"), "https://evil.example", true);
        assert_eq!(status(csrf_app(), other).await, StatusCode::FORBIDDEN);
        let bare = post_req("/x", Some("drive.lan"), "https://drive.lan", false);
        assert_eq!(status(csrf_app(), bare).await, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn password_change_paths_match_the_nested_router() {
        async fn gate(req: Request, next: Next) -> Response {
            if allowed_while_changing(req.uri().path()) {
                next.run(req).await
            } else {
                StatusCode::FORBIDDEN.into_response()
            }
        }
        let api = Router::new()
            .route("/auth/password", post(|| async { "ok" }))
            .route("/folders", post(|| async { "ok" }))
            .route_layer(from_fn(gate));
        let app = Router::new().nest("/api/v1", api);
        let req = |p: &str| axum::http::Request::post(p).body(Body::empty()).unwrap();
        assert_eq!(
            status(app.clone(), req("/api/v1/auth/password")).await,
            StatusCode::OK
        );
        assert_eq!(
            status(app, req("/api/v1/folders")).await,
            StatusCode::FORBIDDEN
        );
    }

    #[test]
    fn ip_limit_counts_attempts_before_checking() {
        let attempts = Attempts::default();
        for _ in 0..IP_MAX_FAILURES {
            assert!(take_attempt(&attempts, "10.0.0.9", IP_MAX_FAILURES));
        }
        assert!(!take_attempt(&attempts, "10.0.0.9", IP_MAX_FAILURES));
        undo_attempt(&attempts, "10.0.0.9");
        assert!(take_attempt(&attempts, "10.0.0.9", IP_MAX_FAILURES));
        assert!(take_attempt(&attempts, "10.0.0.10", IP_MAX_FAILURES));
    }

    #[test]
    fn old_attempts_run_out() {
        let attempts = Attempts::default();
        let old = Instant::now().checked_sub(IP_WINDOW).unwrap();
        let known = |key: &str| attempts.0.lock().unwrap().by_key.contains_key(key);
        for key in ["back", "gone"] {
            let mut counts = attempts.0.lock().unwrap();
            counts.by_key.insert(key.into(), (1, old));
        }
        assert!(take_attempt(&attempts, "back", 1) && !take_attempt(&attempts, "back", 1));
        assert!(known("gone"), "a call does not go through all keys");
        attempts.0.lock().unwrap().cleaned = old;
        assert!(take_attempt(&attempts, "new", 1));
        assert!(known("back") && !known("gone"), "but one a minute does");
    }
}
