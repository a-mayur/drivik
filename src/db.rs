use std::time::Duration;

use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

use crate::crypto::MasterKey;
use crate::storage::Storage;

const MIN_SERVER_VERSION: i32 = 150000;

pub async fn connect(url: &str) -> Result<PgPool, String> {
    let pool = PgPoolOptions::new()
        .max_connections(16)
        .acquire_timeout(Duration::from_secs(10))
        .connect(url)
        .await
        .map_err(|e| format!("cannot connect to Postgres (DRIVIK_DATABASE_URL): {e}"))?;

    let version: i32 = sqlx::query_scalar("SELECT current_setting('server_version_num')::int")
        .fetch_one(&pool)
        .await
        .map_err(|e| format!("cannot read the Postgres version: {e}"))?;
    if version < MIN_SERVER_VERSION {
        return Err(format!(
            "Postgres 15 or newer is required; this server reports version number {version}."
        ));
    }
    let trgm: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pg_available_extensions WHERE name = 'pg_trgm')",
    )
    .fetch_one(&pool)
    .await
    .map_err(|e| format!("cannot list Postgres extensions: {e}"))?;
    if !trgm {
        return Err("The Postgres extension pg_trgm is not installed on this server. It ships with the official postgres images.".into());
    }

    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .map_err(|e| {
            format!("database migration failed: {e}. The database user must own the database.")
        })?;
    Ok(pool)
}

/// Stores a check value on first start, and refuses to start with a different master key afterwards.
pub async fn check_master_key(
    pool: &PgPool,
    key: &MasterKey,
    storage: &Storage,
) -> Result<(), String> {
    let stored: Option<Vec<u8>> = sqlx::query_scalar("SELECT key_check FROM settings WHERE id = 1")
        .fetch_optional(pool)
        .await
        .map_err(|e| format!("cannot read settings: {e}"))?;
    match stored {
        Some(check) if key.verify_key_check(&check) => Ok(()),
        Some(_) => Err("master.key does not match this database. Restore the master.key that was used when this database was created.".into()),
        None => {
            let items: i64 = sqlx::query_scalar("SELECT count(*) FROM versions")
                .fetch_one(pool)
                .await
                .map_err(|e| format!("cannot read versions: {e}"))?;
            if items > 0 {
                return Err("The settings row is missing but files exist. Refusing to start with an unverified master key.".into());
            }
            if storage.has_blobs() {
                return Err("This database is empty but the data folder already holds files. Point DRIVIK_DATABASE_URL at the database those files belong to.".into());
            }
            sqlx::query("INSERT INTO settings (id, key_check) VALUES (1, $1)")
                .bind(key.key_check())
                .execute(pool)
                .await
                .map_err(|e| format!("cannot store the key check: {e}"))?;
            Ok(())
        }
    }
}
