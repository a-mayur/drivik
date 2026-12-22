use std::net::SocketAddr;

use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::header::USER_AGENT;
use axum::http::request::Parts;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use crate::auth::User;

#[derive(Clone, Debug, Default)]
pub struct Client {
    pub ip: Option<String>,
    pub user_agent: Option<String>,
}

impl<S: Send + Sync> FromRequestParts<S> for Client {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        let ip = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|c| c.0.ip().to_string());
        let user_agent = parts
            .headers
            .get(USER_AGENT)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.chars().take(300).collect());
        Ok(Self { ip, user_agent })
    }
}

pub enum Actor<'a> {
    User(&'a User),
    Named(&'a str),
    /// A visitor using a share link.
    Link(Uuid),
    System,
}

pub enum Outcome {
    Ok,
    Denied,
    Failed,
}

impl Outcome {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Denied => "denied",
            Self::Failed => "failed",
        }
    }
}

pub async fn record(
    db: &PgPool,
    actor: Actor<'_>,
    client: &Client,
    action: &str,
    target: &str,
    outcome: Outcome,
    details: Value,
) {
    let (actor_id, label): (Option<Uuid>, String) = match actor {
        Actor::User(u) => (Some(u.id), u.username.clone()),
        Actor::Named(n) => (None, n.to_string()),
        Actor::Link(id) => (None, format!("link {}", &id.simple().to_string()[..8])),
        Actor::System => (None, "system".into()),
    };
    let result = sqlx::query(
        "INSERT INTO audit_log (actor_id, actor, ip, user_agent, action, target, result, details) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(actor_id)
    .bind(&label)
    .bind(&client.ip)
    .bind(&client.user_agent)
    .bind(action)
    .bind(target)
    .bind(outcome.as_str())
    .bind(details)
    .execute(db)
    .await;
    if let Err(e) = result {
        tracing::error!(action, "cannot write audit log: {e}");
    }
}
