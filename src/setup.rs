use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::json;
use subtle::ConstantTimeEq;
use uuid::Uuid;

use crate::app::AppState;
use crate::audit::{self, Actor, Client, Outcome};
use crate::auth::{check_display_name, check_password_rules, check_username, hash_password};
use crate::error::{AppError, AppResult};

pub async fn admin_exists(db: &sqlx::PgPool) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE role = 'admin')")
        .fetch_one(db)
        .await
}

pub fn new_setup_code() -> String {
    use rand::Rng;
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut rng = rand::rngs::OsRng;
    let chars: String = (0..16)
        .map(|_| ALPHABET[rng.gen_range(0..ALPHABET.len())] as char)
        .collect();
    format!(
        "{}-{}-{}-{}",
        &chars[0..4],
        &chars[4..8],
        &chars[8..12],
        &chars[12..16]
    )
}

#[derive(Serialize)]
pub struct SetupStatus {
    needed: bool,
}

pub async fn status(State(app): State<AppState>) -> Json<SetupStatus> {
    Json(SetupStatus {
        needed: app
            .setup_code
            .lock()
            .expect("setup lock poisoned")
            .is_some(),
    })
}

#[derive(Deserialize)]
pub struct SetupBody {
    code: String,
    username: String,
    display_name: String,
    password: String,
}

pub async fn create_admin(
    State(app): State<AppState>,
    client: Client,
    Json(body): Json<SetupBody>,
) -> AppResult<StatusCode> {
    let expected = app.setup_code.lock().expect("setup lock poisoned").clone();
    let Some(expected) = expected else {
        return Err(AppError::conflict(
            "SETUP_DONE",
            "Drivik is already set up.",
        ));
    };
    let given = body.code.trim().to_uppercase();
    if !bool::from(given.as_bytes().ct_eq(expected.as_bytes())) {
        audit::record(
            &app.db,
            Actor::Named("setup"),
            &client,
            "setup",
            "",
            Outcome::Denied,
            json!({}),
        )
        .await;
        return Err(AppError::bad_request(
            "WRONG_SETUP_CODE",
            "Wrong setup code. Find it in the container log.",
        ));
    }
    let username = body.username.trim().to_lowercase();
    check_username(&username)?;
    check_display_name(&body.display_name)?;
    check_password_rules(&body.password)?;
    let hash = hash_password(body.password).await?;
    let mut tx = app.db.begin().await?;
    sqlx::query("LOCK TABLE users IN EXCLUSIVE MODE")
        .execute(&mut *tx)
        .await?;
    if sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM users WHERE role = 'admin')")
        .fetch_one(&mut *tx)
        .await?
    {
        return Err(AppError::conflict(
            "SETUP_DONE",
            "Drivik is already set up.",
        ));
    }
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, username, display_name, password_hash, role) VALUES ($1, $2, $3, $4, 'admin')")
        .bind(id)
        .bind(&username)
        .bind(body.display_name.trim())
        .bind(hash)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    *app.setup_code.lock().expect("setup lock poisoned") = None;
    audit::record(
        &app.db,
        Actor::Named(&username),
        &client,
        "setup",
        &username,
        Outcome::Ok,
        json!({}),
    )
    .await;
    tracing::info!("first admin {username} created; setup is closed");
    Ok(StatusCode::CREATED)
}
