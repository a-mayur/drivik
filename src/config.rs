use std::net::SocketAddr;
use std::path::PathBuf;

pub struct Config {
    pub database_url: String,
    pub data_dir: PathBuf,
    pub config_dir: PathBuf,
    pub bind: SocketAddr,
    pub tls_cert: Option<PathBuf>,
    pub tls_key: Option<PathBuf>,
    pub tls_names: Vec<String>,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let database_url = required("DRIVIK_DATABASE_URL")?;
        let bind_raw = optional("DRIVIK_BIND").unwrap_or_else(|| "0.0.0.0:8443".into());
        let bind = bind_raw.parse().map_err(|_| {
            format!("DRIVIK_BIND is not a valid address: {bind_raw:?} (expected e.g. 0.0.0.0:8443)")
        })?;
        let tls_cert = optional("DRIVIK_TLS_CERT").map(PathBuf::from);
        let tls_key = optional("DRIVIK_TLS_KEY").map(PathBuf::from);
        if tls_cert.is_some() != tls_key.is_some() {
            return Err("Set both DRIVIK_TLS_CERT and DRIVIK_TLS_KEY, or neither (a self-signed certificate is used then).".into());
        }
        let tls_names = optional("DRIVIK_TLS_NAMES")
            .map(|v| {
                v.split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        Ok(Self {
            database_url,
            data_dir: PathBuf::from(optional("DRIVIK_DATA_DIR").unwrap_or_else(|| "/data".into())),
            config_dir: PathBuf::from(
                optional("DRIVIK_CONFIG_DIR").unwrap_or_else(|| "/config".into()),
            ),
            bind,
            tls_cert,
            tls_key,
            tls_names,
        })
    }
}

fn optional(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

fn required(name: &str) -> Result<String, String> {
    optional(name).ok_or_else(|| format!("{name} is required."))
}
