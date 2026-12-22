use std::fs;
#[cfg(all(unix, not(target_os = "macos")))]
use std::path::Path;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

use crate::config::Layout;
use crate::platform;

pub fn certificate_path(layout: &Layout) -> PathBuf {
    layout.data_dir.join("cert").join("cert.pem")
}

pub fn key_path(layout: &Layout) -> PathBuf {
    layout.data_dir.join("cert").join("key.pem")
}

/// Generate the same localhost certificate the server would generate on first
/// start, if it is not there yet. Used before trusting the certificate and
/// before mounting it into the Docker container.
pub fn ensure_local_certificate(layout: &Layout) -> Result<PathBuf> {
    let cert_path = certificate_path(layout);
    let key_path = key_path(layout);
    if cert_path.is_file() && key_path.is_file() {
        return Ok(cert_path);
    }

    if let Some(parent) = cert_path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("cannot create {}", parent.display()))?;
    }

    let subject_alt_names = vec![
        "localhost".to_string(),
        "127.0.0.1".to_string(),
        "::1".to_string(),
    ];
    let certified_key = rcgen::generate_simple_self_signed(subject_alt_names)?;
    let cert_pem = certified_key.cert.pem();
    let key_pem = certified_key.signing_key.serialize_pem();
    fs::write(&cert_path, cert_pem)
        .with_context(|| format!("cannot write {}", cert_path.display()))?;
    fs::write(&key_path, key_pem)
        .with_context(|| format!("cannot write {}", key_path.display()))?;
    Ok(cert_path)
}

/// Add the generated localhost certificate to the user or system trust store.
pub fn trust_certificate(layout: &Layout, system: bool) -> Result<PathBuf> {
    let cert = ensure_local_certificate(layout)?;

    #[cfg(windows)]
    {
        let mut command = Command::new("certutil");
        platform::hide_console(&mut command);
        if !system {
            command.arg("-user");
        }
        let status = command
            .arg("-addstore")
            .arg("Root")
            .arg(&cert)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .context("cannot run certutil")?;
        if !status.success() {
            bail!(
                "certutil could not add {} to the Windows trust store",
                cert.display()
            );
        }
    }

    #[cfg(target_os = "macos")]
    {
        let keychain = if system {
            PathBuf::from("/Library/Keychains/System.keychain")
        } else {
            let home = std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."));
            home.join("Library")
                .join("Keychains")
                .join("login.keychain-db")
        };
        let status = Command::new("security")
            .args(["add-trusted-cert", "-d", "-r", "trustRoot", "-k"])
            .arg(&keychain)
            .arg(&cert)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .context("cannot run security")?;
        if !status.success() {
            bail!("could not add {} to the macOS trust store", cert.display());
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if system {
            let debian = Path::new("/usr/local/share/ca-certificates");
            let redhat = Path::new("/etc/pki/ca-trust/source/anchors");
            if debian.is_dir() && platform::command_exists("update-ca-certificates") {
                let target = debian.join("wepics.crt");
                fs::copy(&cert, &target)?;
                let status = Command::new("update-ca-certificates")
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .context("cannot run update-ca-certificates")?;
                if !status.success() {
                    bail!("update-ca-certificates failed");
                }
            } else if redhat.is_dir() && platform::command_exists("update-ca-trust") {
                let target = redhat.join("wepics.crt");
                fs::copy(&cert, &target)?;
                let status = Command::new("update-ca-trust")
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .context("cannot run update-ca-trust")?;
                if !status.success() {
                    bail!("update-ca-trust failed");
                }
            } else {
                bail!("no supported system CA update tool was found");
            }
        } else {
            let certutil = platform::command_exists("certutil");
            if !certutil {
                bail!(
                    "certutil (libnss3-tools) is required to trust {}; install it or run `wepics trust-cert --system` as root",
                    cert.display()
                );
            }
            let home = std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."));
            let db = home.join(".pki").join("nssdb");
            fs::create_dir_all(&db)?;
            if !db.join("cert9.db").is_file() {
                let _ = Command::new("certutil")
                    .args(["-N", "--empty-password", "-d"])
                    .arg(format!("sql:{}", db.display()))
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
            let status = Command::new("certutil")
                .args(["-A", "-n", "Wepics", "-t", "C,,", "-i"])
                .arg(&cert)
                .arg("-d")
                .arg(format!("sql:{}", db.display()))
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .context("cannot run certutil")?;
            if !status.success() {
                bail!("certutil could not trust {}", cert.display());
            }
        }
    }

    Ok(cert)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::LauncherConfig;

    #[test]
    fn generates_localhost_certificate_files() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = LauncherConfig::default();
        cfg.native.install_dir = dir.path().to_path_buf();
        let layout = Layout::new(&cfg);
        let cert = ensure_local_certificate(&layout).unwrap();
        assert!(cert.is_file());
        assert!(key_path(&layout).is_file());
        let text = fs::read_to_string(&cert).unwrap();
        assert!(text.contains("BEGIN CERTIFICATE"));
    }
}
