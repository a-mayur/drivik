use std::collections::HashSet;
use std::sync::{Arc, Mutex, RwLock};

use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

use crate::auth::Attempts;
use crate::crypto::MasterKey;
use crate::storage::Storage;

#[derive(Clone, Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct Settings {
    pub trash_days: i32,
    pub audit_days: i32,
    pub session_idle_hours: i32,
    pub link_max_days: i32,
    pub link_password_required: bool,
    pub shrink_enabled: bool,
    pub shrink_default_level: String,
    pub original_policy: String,
    pub original_keep_days: i32,
    pub strip_metadata: bool,
    pub shrink_generic_zstd: bool,
    pub shrink_workers: i32,
    pub hw_accel: String,
    pub webdav_enabled: bool,
    pub version_keep_days: i32,
    pub version_keep_count: i32,
}

pub const SETTINGS_SELECT: &str = "SELECT trash_days, audit_days, session_idle_hours, link_max_days, link_password_required, \
     shrink_enabled, shrink_default_level, original_policy, original_keep_days, strip_metadata, shrink_generic_zstd, \
     shrink_workers, hw_accel, webdav_enabled, version_keep_days, version_keep_count FROM settings WHERE id = 1";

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
        check("link_max_days", self.link_max_days, 1, 365)?;
        check("original_keep_days", self.original_keep_days, 1, 365)?;
        check("version_keep_days", self.version_keep_days, 0, 365)?;
        check("version_keep_count", self.version_keep_count, 1, 100)?;
        check("shrink_workers", self.shrink_workers, 1, 6)?;
        if !crate::shrink::LEVELS.contains(&self.shrink_default_level.as_str()) {
            return Err("shrink_default_level must be low, medium, high or extra.".into());
        }
        if !["keep", "replace", "keep_days"].contains(&self.original_policy.as_str()) {
            return Err("original_policy must be keep, replace or keep_days.".into());
        }
        if crate::shrink::parse_hw(&self.hw_accel).is_none() {
            return Err("hw_accel must be off, vaapi, qsv or nvenc.".into());
        }
        Ok(())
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
    pub login_attempts: Attempts,
    pub busy_uploads: Mutex<HashSet<Uuid>>,
    pub link_attempts: Attempts,
    pub shrink: crate::shrink::Shrinker,
    pub renderers: Arc<tokio::sync::Semaphore>,
    pub previews_seen: Attempts,
    pub dav_refusals: Attempts,
    pub dav_locks: crate::dav::Locks,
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
