use axum_server::tls_rustls::RustlsConfig;
use std::path::PathBuf;

use super::AppConfig;

/// Where the certificate served at startup came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TlsStatus {
    /// An existing certificate pair was loaded.
    Loaded,
    /// A self-signed pair was generated because none existed.
    Generated,
    /// Custom paths were configured but unreadable, so the default pair was
    /// used instead.
    Fallback,
}

/// Details reported next to the `TLS:` startup line.
#[derive(Debug, Clone)]
pub struct TlsInfo {
    pub cert_path: PathBuf,
    pub status: TlsStatus,
}

/// Loads the configured certificate pair, generating a self-signed one at the
/// default location when it is missing.
///
/// Paths come from [`AppConfig::tls_paths`]: custom `TLS_CERT`/`TLS_KEY` are
/// used only when both files exist; otherwise the pair under
/// `data/cert/{cert,key}.pem` is used and generated on first start.
pub async fn load(cfg: &AppConfig) -> Result<(RustlsConfig, TlsInfo), Box<dyn std::error::Error>> {
    let fallback = cfg.tls_custom_paths_missing();
    let (cert_path, key_path) = cfg.tls_paths();

    if cert_path.is_file() && key_path.is_file() {
        let status = if fallback {
            TlsStatus::Fallback
        } else {
            TlsStatus::Loaded
        };
        let config = RustlsConfig::from_pem_file(&cert_path, &key_path).await?;
        return Ok((config, TlsInfo { cert_path, status }));
    }

    if let Some(dir) = cert_path.parent() {
        tokio::fs::create_dir_all(dir).await?;
    }

    let subject_alt_names = vec![
        "localhost".to_string(),
        "127.0.0.1".to_string(),
        "::1".to_string(),
    ];
    let certified_key = rcgen::generate_simple_self_signed(subject_alt_names)?;

    let cert_pem = certified_key.cert.pem();
    let key_pem = certified_key.signing_key.serialize_pem();

    tokio::fs::write(&cert_path, &cert_pem).await?;
    tokio::fs::write(&key_path, &key_pem).await?;

    let config = RustlsConfig::from_pem(cert_pem.into_bytes(), key_pem.into_bytes()).await?;
    Ok((
        config,
        TlsInfo {
            cert_path,
            status: if fallback {
                TlsStatus::Fallback
            } else {
                TlsStatus::Generated
            },
        },
    ))
}
