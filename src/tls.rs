use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use axum_server::tls_rustls::RustlsConfig;

use crate::config::Config;

pub struct Tls {
    pub config: RustlsConfig,
    pub self_signed: bool,
}

pub async fn load(config: &Config) -> Result<Tls, String> {
    let (cert, key, self_signed) = match (&config.tls_cert, &config.tls_key) {
        (Some(cert), Some(key)) => (cert.clone(), key.clone(), false),
        _ => {
            let dir = config.config_dir.join("tls");
            let (cert, key) = (dir.join("cert.pem"), dir.join("key.pem"));
            if !cert.exists() || !key.exists() {
                generate(&dir, &cert, &key, &config.tls_names)?;
            }
            (cert, key, true)
        }
    };
    let rustls = RustlsConfig::from_pem_file(&cert, &key)
        .await
        .map_err(|e| {
            format!(
                "cannot load TLS certificate {} / key {}: {e}",
                cert.display(),
                key.display()
            )
        })?;
    Ok(Tls {
        config: rustls,
        self_signed,
    })
}

pub fn self_signed_cert_path(config: &Config) -> PathBuf {
    config.config_dir.join("tls").join("cert.pem")
}

fn generate(
    dir: &Path,
    cert_path: &Path,
    key_path: &Path,
    extra_names: &[String],
) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let mut names = vec!["localhost".to_string()];
    if let Ok(host) = std::fs::read_to_string("/etc/hostname") {
        let host = host.trim();
        if !host.is_empty() {
            names.push(host.to_string());
        }
    }
    names.extend(extra_names.iter().cloned());
    let mut params = rcgen::CertificateParams::new(names.clone())
        .map_err(|e| format!("invalid TLS name: {e}"))?;
    params
        .distinguished_name
        .push(rcgen::DnType::CommonName, "Drivik");
    params.not_before = rcgen::date_time_ymd(2024, 1, 1);
    params.not_after = rcgen::date_time_ymd(2036, 1, 1);
    let key = rcgen::KeyPair::generate().map_err(|e| format!("cannot generate TLS key: {e}"))?;
    let cert = params
        .self_signed(&key)
        .map_err(|e| format!("cannot create TLS certificate: {e}"))?;
    std::fs::write(cert_path, cert.pem())
        .map_err(|e| format!("cannot write {}: {e}", cert_path.display()))?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(key_path)
        .map_err(|e| format!("cannot write {}: {e}", key_path.display()))?;
    file.write_all(key.serialize_pem().as_bytes())
        .map_err(|e| format!("cannot write {}: {e}", key_path.display()))?;
    tracing::warn!(
        "created a self-signed TLS certificate for {}. Browsers will warn until it is trusted.",
        names.join(", ")
    );
    Ok(())
}
