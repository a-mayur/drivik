use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

use crate::crypto::MasterKey;
use crate::storage::Storage;

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct Settings {
    pub trash_days: i32,
    pub audit_days: i32,
    pub session_idle_hours: i32,
    pub link_max_days: i32,
    pub link_password_required: bool,
}

impl Settings {
    pub fn validate(&self) -> Result<(), String> {
        let check = |name: &str, v: i32, min: i32, max: i32| {
            if (min..=max).contains(&v) {
                Ok(())
            } else {
                Err(format!("{name} must be between {min} and {max}."))
            }
        };
        check("trash_days", self.trash_days, 1, 365)?;
        check("audit_days", self.audit_days, 30, 3650)?;
        check("session_idle_hours", self.session_idle_hours, 1, 168)?;
        check("link_max_days", self.link_max_days, 1, 365)
    }
}

pub struct App {
    pub db: PgPool,
    pub master: MasterKey,
    pub storage: Storage,
    pub settings: RwLock<Settings>,
    pub setup_code: Mutex<Option<String>>,
    pub tls_self_signed: bool,
    pub dummy_hash: String,
    pub login_attempts: Mutex<HashMap<String, (u32, Instant)>>,
    pub busy_uploads: Mutex<HashSet<Uuid>>,
    pub link_attempts: Mutex<HashMap<String, (u32, Instant)>>,
}

pub type AppState = Arc<App>;

impl App {
    pub fn settings(&self) -> Settings {
        self.settings
            .read()
            .expect("settings lock poisoned")
            .clone()
    }
}
