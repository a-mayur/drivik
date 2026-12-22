//! App passwords: one per device that opens a user's files over WebDAV.

use axum::Extension;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::header::AUTHORIZATION;
use axum::http::{HeaderMap, StatusCode};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::app::AppState;
use crate::audit::{self, Actor, Client, Outcome};
use crate::auth::{Session, User, take_attempt};
use crate::crypto::{random_chars, token_hash};
use crate::error::{AppError, AppResult};

const LENGTH: usize = 24;
/// Refused sign-ins written to the audit log per address every 15 minutes. A device with a revoked
/// password keeps trying, and would fill the log.
const AUDITED_REFUSALS: u32 = 20;

#[derive(Serialize, sqlx::FromRow)]
pub struct AppPassword {
    id: Uuid,
    name: String,
    read_only: bool,
    created_at: DateTime<Utc>,
    last_used: Option<DateTime<Utc>>,
    last_ip: Option<String>,
}

async fn list_for(app: &AppState, user_id: Uuid) -> AppResult<Vec<AppPassword>> {
    Ok(sqlx::query_as(
        "SELECT id, name, read_only, created_at, last_used, last_ip FROM app_passwords WHERE user_id = $1 ORDER BY created_at DESC",
    )
    .bind(user_id)
    .fetch_all(&app.db)
    .await?)
}

#[derive(Serialize)]
pub struct Mine {
    /// Whether the admin has turned WebDAV on.
    enabled: bool,
    passwords: Vec<AppPassword>,
}

pub async fn mine(
    State(app): State<AppState>,
    Extension(s): Extension<Session>,
) -> AppResult<Json<Mine>> {
    Ok(Json(Mine {
        enabled: app.settings().webdav_enabled,
        passwords: list_for(&app, s.user.id).await?,
    }))
}

pub async fn of_user(
    State(app): State<AppState>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Vec<AppPassword>>> {
    Ok(Json(list_for(&app, id).await?))
}

#[derive(Deserialize)]
pub struct NewAppPassword {
    name: String,
    read_only: bool,
}

#[derive(Serialize)]
pub struct Created {
    /// Shown to the user now and never again.
    password: String,
}

pub async fn create(
    State(app): State<AppState>,
    client: Client,
    Extension(s): Extension<Session>,
    Json(body): Json<NewAppPassword>,
) -> AppResult<(StatusCode, Json<Created>)> {
    if !app.settings().webdav_enabled {
        return Err(AppError::conflict(
            "WEBDAV_OFF",
            "Network drive access is turned off on this server.",
        ));
    }
    let name = body.name.trim();
    if !(1..=64).contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return Err(AppError::bad_request(
            "INVALID_NAME",
            "Device names are 1 to 64 characters.",
        ));
    }
    let password = random_chars(b"abcdefghijkmnpqrstuvwxyz23456789", LENGTH);
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO app_passwords (id, user_id, name, hash, read_only) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(id)
    .bind(s.user.id)
    .bind(name)
    .bind(token_hash(&password))
    .bind(body.read_only)
    .execute(&app.db)
    .await?;
    audit::record(
        &app.db,
        Actor::User(&s.user),
        &client,
        "app_password.create",
        name,
        Outcome::Ok,
        json!({"id": id, "read_only": body.read_only}),
    )
    .await;
    Ok((StatusCode::CREATED, Json(Created { password })))
}

pub async fn revoke(
    State(app): State<AppState>,
    client: Client,
    Extension(s): Extension<Session>,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    let name: Option<String> = sqlx::query_scalar(
        "DELETE FROM app_passwords WHERE id = $1 AND user_id = $2 RETURNING name",
    )
    .bind(id)
    .bind(s.user.id)
    .fetch_optional(&app.db)
    .await?;
    let name = name.ok_or_else(AppError::not_found)?;
    audit::record(
        &app.db,
        Actor::User(&s.user),
        &client,
        "app_password.revoke",
        &name,
        Outcome::Ok,
        json!({"id": id}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

/// A device that signed in with an app password.
#[derive(sqlx::FromRow)]
pub struct Device {
    #[sqlx(rename = "device_id")]
    pub id: Uuid,
    pub read_only: bool,
    #[sqlx(rename = "device_created_at")]
    pub created_at: DateTime<Utc>,
    last_used: Option<DateTime<Utc>>,
    #[sqlx(flatten)]
    pub user: User,
}

/// The username and password of an `Authorization: Basic` header.
fn basic_credentials(headers: &HeaderMap) -> Option<(String, String)> {
    let (scheme, value) = headers.get(AUTHORIZATION)?.to_str().ok()?.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("basic") {
        return None;
    }
    let decoded = String::from_utf8(STANDARD.decode(value.trim()).ok()?).ok()?;
    let (username, password) = decoded.split_once(':')?;
    Some((username.to_string(), password.to_string()))
}

/// The device whose app password a request carries, or None when it has to sign in.
///
/// Failed tries are not limited: an app password has 120 random bits, and a device that keeps sending a
/// revoked one must not lock everybody else at its address out of the web app.
pub async fn sign_in(
    app: &AppState,
    client: &Client,
    headers: &HeaderMap,
) -> AppResult<Option<Device>> {
    let Some((username, password)) = basic_credentials(headers) else {
        return Ok(None);
    };
    let found: Option<Device> = sqlx::query_as(
        "SELECT p.id AS device_id, p.read_only, p.created_at AS device_created_at, p.last_used, \
         u.id, u.username, u.display_name, u.role, u.disabled, u.must_change_password \
         FROM app_passwords p JOIN users u ON u.id = p.user_id WHERE p.hash = $1",
    )
    .bind(token_hash(&password))
    .fetch_optional(&app.db)
    .await?;
    let device = found.filter(|d| {
        d.user.username == username.trim().to_lowercase()
            && !d.user.disabled
            && !d.user.must_change_password
    });
    let Some(device) = device else {
        let ip = client.ip.clone().unwrap_or_default();
        if take_attempt(&app.dav_refusals, &ip, AUDITED_REFUSALS) {
            let shown: String = username.chars().take(64).collect();
            audit::record(
                &app.db,
                Actor::Named(&shown),
                client,
                "app_password.sign_in",
                "",
                Outcome::Denied,
                json!({}),
            )
            .await;
        }
        return Ok(None);
    };
    if device
        .last_used
        .is_none_or(|t| Utc::now() - t > chrono::Duration::seconds(60))
    {
        sqlx::query("UPDATE app_passwords SET last_used = now(), last_ip = $2 WHERE id = $1")
            .bind(device.id)
            .bind(&client.ip)
            .execute(&app.db)
            .await?;
        sqlx::query("UPDATE users SET last_active = now() WHERE id = $1")
            .bind(device.user.id)
            .execute(&app.db)
            .await?;
    }
    Ok(Some(device))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn reads_basic_credentials() {
        let read = |value: &str| {
            let mut h = HeaderMap::new();
            h.insert(AUTHORIZATION, HeaderValue::from_str(value).unwrap());
            basic_credentials(&h)
        };
        let encoded = STANDARD.encode("alex:pass:word");
        let expected = Some(("alex".to_string(), "pass:word".to_string()));
        assert_eq!(read(&format!("Basic {encoded}")), expected);
        assert_eq!(read(&format!("basic {encoded}")), expected);
        for bad in ["Bearer abc", "Basic", "Basic ???", "Basic YWxleA=="] {
            assert_eq!(read(bad), None, "{bad}");
        }
        assert_eq!(basic_credentials(&HeaderMap::new()), None);
    }
}
