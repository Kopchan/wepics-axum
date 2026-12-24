//! Effective server ports and conflict resolution.
//!
//! Installed layouts keep the standard HTTP/HTTPS ports unless the user
//! changes them. When a port is occupied we classify the owner:
//!
//! * our own running server (same executable/installation),
//! * another Wepics Server instance,
//! * an unrelated process.

use std::fs;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

use crate::config::{LauncherConfig, Layout};
use crate::platform::{self, PortOwner};
use crate::{storage, tui, ui};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EffectivePorts {
    pub http: u16,
    pub https: u16,
    pub bind_attempts: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConflictKind {
    OwnServer,
    OtherWepics,
    Foreign,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortConflict {
    pub port: u16,
    pub kind: ConflictKind,
    pub owner: Option<PortOwner>,
}

impl PortConflict {
    pub fn describe(&self) -> String {
        match &self.owner {
            Some(owner) => owner.describe(),
            None => "unknown process".to_string(),
        }
    }

    pub fn headline(&self) -> String {
        match self.kind {
            ConflictKind::OwnServer => {
                format!(
                    "Port {} is used by this Wepics Server ({})",
                    self.port,
                    self.describe()
                )
            }
            ConflictKind::OtherWepics => format!(
                "Port {} is used by another Wepics Server ({})",
                self.port,
                self.describe()
            ),
            ConflictKind::Foreign => {
                format!(
                    "Port {} is used by another process ({})",
                    self.port,
                    self.describe()
                )
            }
        }
    }
}

/// Reads `[serve]` ports from `server.toml` when present, falling back to the
/// launcher config. `server.toml` wins so manual edits there take effect.
pub fn effective_ports(cfg: &LauncherConfig, layout: &Layout) -> EffectivePorts {
    let mut ports = EffectivePorts {
        http: cfg.server.http_port,
        https: cfg.server.https_port,
        bind_attempts: 1,
    };
    let path = layout.server_config();
    let Ok(text) = fs::read_to_string(path) else {
        return ports;
    };
    let Ok(value) = toml::from_str::<toml::Table>(&text) else {
        return ports;
    };
    let Some(serve) = value.get("serve").and_then(toml::Value::as_table) else {
        return ports;
    };
    if let Some(port) = serve
        .get("http_port")
        .and_then(toml::Value::as_integer)
        .and_then(|value| u16::try_from(value).ok())
        .filter(|value| *value > 0)
    {
        ports.http = port;
    }
    if let Some(port) = serve
        .get("https_port")
        .and_then(toml::Value::as_integer)
        .and_then(|value| u16::try_from(value).ok())
        .filter(|value| *value > 0)
    {
        ports.https = port;
    }
    if let Some(attempts) = serve
        .get("bind_attempts")
        .and_then(toml::Value::as_integer)
        .and_then(|value| u16::try_from(value).ok())
        .filter(|value| *value > 0)
    {
        ports.bind_attempts = attempts;
    }
    ports
}

pub fn validate_port_pair(http: u16, https: u16) -> Result<()> {
    if http == 0 || https == 0 {
        bail!("ports must be between 1 and 65535");
    }
    if http == https {
        bail!("HTTP and HTTPS ports must be different");
    }
    Ok(())
}

/// Writes the ports into `server.toml` (creating it from `cfg` if missing).
pub fn sync_server_ports(
    cfg: &LauncherConfig,
    layout: &Layout,
    http: u16,
    https: u16,
) -> Result<()> {
    validate_port_pair(http, https)?;
    let path = layout.server_config();
    if path.is_file() {
        let text =
            fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
        let updated = storage::set_toml_section_keys(
            &text,
            "serve",
            &[
                ("http_port", http.to_string()),
                ("https_port", https.to_string()),
                ("bind_attempts", "1".to_string()),
            ],
        );
        if updated != text {
            fs::write(&path, updated)
                .with_context(|| format!("cannot write {}", path.display()))?;
        }
    } else {
        let mut temp = cfg.clone();
        temp.server.http_port = http;
        temp.server.https_port = https;
        crate::setup::write_server_config(&temp, layout)?;
    }
    Ok(())
}

/// Persists ports to both `launcher.toml` and `server.toml`.
pub fn write_ports(cfg: &mut LauncherConfig, layout: &Layout, http: u16, https: u16) -> Result<()> {
    validate_port_pair(http, https)?;
    sync_server_ports(cfg, layout, http, https)?;
    cfg.server.http_port = http;
    cfg.server.https_port = https;
    cfg.save_to(&layout.config_path)?;
    Ok(())
}

/// Returns all non-free ports for the given pair.
pub fn check_conflicts_with_ports(
    cfg: &LauncherConfig,
    layout: &Layout,
    http: u16,
    https: u16,
) -> Vec<PortConflict> {
    let own_pid = own_pid(cfg, layout);
    let mut conflicts = Vec::new();
    for port in [http, https] {
        if !platform::port_in_use(port) {
            continue;
        }
        let owner = platform::port_owner(port);
        let kind = classify_owner(&owner, layout, own_pid);
        conflicts.push(PortConflict { port, kind, owner });
    }
    conflicts
}

pub fn check_conflicts(cfg: &LauncherConfig, layout: &Layout) -> Vec<PortConflict> {
    let ports = effective_ports(cfg, layout);
    check_conflicts_with_ports(cfg, layout, ports.http, ports.https)
}

fn own_pid(_cfg: &LauncherConfig, layout: &Layout) -> Option<u32> {
    let text = fs::read_to_string(&layout.pid_file).ok()?;
    let pid: u32 = text.trim().parse().ok()?;
    platform::process_alive(pid).then_some(pid)
}

fn classify_owner(
    owner: &Option<PortOwner>,
    layout: &Layout,
    own_pid: Option<u32>,
) -> ConflictKind {
    match owner {
        Some(owner) if owner.is_wepics_server() => {
            if Some(owner.pid) == own_pid || owner_matches_layout(owner, layout) {
                ConflictKind::OwnServer
            } else {
                ConflictKind::OtherWepics
            }
        }
        Some(_) => {
            if own_pid.is_some() {
                ConflictKind::OwnServer
            } else {
                ConflictKind::Foreign
            }
        }
        None => {
            if own_pid.is_some() {
                ConflictKind::OwnServer
            } else {
                ConflictKind::Foreign
            }
        }
    }
}

pub fn owner_matches_layout(owner: &PortOwner, layout: &Layout) -> bool {
    let Some(path) = &owner.path else {
        return false;
    };
    same_path(path, &layout.server_binary)
}

fn same_path(left: &Path, right: &Path) -> bool {
    let left = left.canonicalize().unwrap_or_else(|_| left.to_path_buf());
    let right = right.canonicalize().unwrap_or_else(|_| right.to_path_buf());
    if cfg!(windows) {
        left.to_string_lossy()
            .eq_ignore_ascii_case(&right.to_string_lossy())
    } else {
        left == right
    }
}

/// Resolves a conflict in the shared configuration wizard without writing
/// files yet (the wizard persists everything in `apply`).
pub fn resolve_for_configure(cfg: &mut LauncherConfig, layout: &Layout) -> Result<()> {
    if !ui::interactive() {
        let conflicts =
            check_conflicts_with_ports(cfg, layout, cfg.server.http_port, cfg.server.https_port);
        if let Some(conflict) = conflicts
            .into_iter()
            .find(|conflict| conflict.kind != ConflictKind::OwnServer)
        {
            bail!(
                "{}; stop that process or choose different ports in the configuration",
                conflict.headline()
            );
        }
        return Ok(());
    }

    loop {
        let conflicts =
            check_conflicts_with_ports(cfg, layout, cfg.server.http_port, cfg.server.https_port);
        let Some(conflict) = conflicts
            .into_iter()
            .find(|conflict| conflict.kind != ConflictKind::OwnServer)
        else {
            return Ok(());
        };

        let options = conflict_options(conflict.kind);
        let choice = tui::select(&conflict.headline(), &options, 0)?;
        match choice_action(conflict.kind, choice) {
            ConflictAction::StopOwner => {
                stop_conflicting_owner(&conflict)?;
                wait_until_free(conflict.port)?;
            }
            ConflictAction::CustomPorts => {
                prompt_ports(
                    cfg,
                    layout,
                    cfg.server.http_port,
                    cfg.server.https_port,
                    false,
                )?;
            }
            ConflictAction::Cancel => bail!(tui::CANCELLED),
        }
    }
}

/// Resolves a conflict before starting the server from the CLI/menu.
pub fn resolve_for_start(cfg: &mut LauncherConfig, layout: &Layout) -> Result<bool> {
    let ports = effective_ports(cfg, layout);
    cfg.server.http_port = ports.http;
    cfg.server.https_port = ports.https;
    if !ui::interactive() {
        let conflicts = check_conflicts_with_ports(cfg, layout, ports.http, ports.https);
        if let Some(conflict) = conflicts
            .into_iter()
            .find(|conflict| conflict.kind != ConflictKind::OwnServer)
        {
            bail!(
                "{}; stop that process or choose different ports with `wepics setup`",
                conflict.headline()
            );
        }
        return Ok(true);
    }

    loop {
        let conflicts =
            check_conflicts_with_ports(cfg, layout, cfg.server.http_port, cfg.server.https_port);
        let Some(conflict) = conflicts
            .into_iter()
            .find(|conflict| conflict.kind != ConflictKind::OwnServer)
        else {
            return Ok(true);
        };

        let options = conflict_options(conflict.kind);
        let choice = tui::select(&conflict.headline(), &options, 0)?;
        match choice_action(conflict.kind, choice) {
            ConflictAction::StopOwner => {
                stop_conflicting_owner(&conflict)?;
                wait_until_free(conflict.port)?;
            }
            ConflictAction::CustomPorts => {
                prompt_ports(
                    cfg,
                    layout,
                    cfg.server.http_port,
                    cfg.server.https_port,
                    true,
                )?;
            }
            ConflictAction::Cancel => return Ok(false),
        }
    }
}

/// Resolves a port conflict from the tray using native warning dialogs.
pub fn resolve_for_tray(cfg: &mut LauncherConfig, layout: &Layout) -> Result<bool> {
    let ports = effective_ports(cfg, layout);
    cfg.server.http_port = ports.http;
    cfg.server.https_port = ports.https;
    loop {
        let conflicts = check_conflicts_with_ports(cfg, layout, ports.http, ports.https);
        let Some(conflict) = conflicts
            .into_iter()
            .find(|conflict| conflict.kind != ConflictKind::OwnServer)
        else {
            return Ok(true);
        };
        match conflict.kind {
            ConflictKind::OtherWepics => {
                let message = format!(
                    "{}\n\nStop that server and start this Wepics Server?\n\nChoose No to cancel. To run both servers, change the port in Configuration.",
                    conflict.headline()
                );
                if platform::confirm_warning("Wepics Server", &message) {
                    stop_conflicting_owner(&conflict)?;
                    wait_until_free(conflict.port)?;
                    continue;
                }
                return Ok(false);
            }
            ConflictKind::Foreign => {
                let message = format!(
                    "{}\n\nChange the Wepics Server port in Configuration, then start the server again.",
                    conflict.headline()
                );
                platform::show_warning("Wepics Server", &message);
                return Ok(false);
            }
            ConflictKind::OwnServer => return Ok(true),
        }
    }
}

fn conflict_options(kind: ConflictKind) -> Vec<String> {
    match kind {
        ConflictKind::OtherWepics => vec![
            "Stop the other Wepics Server and use these ports".to_string(),
            "Use different ports".to_string(),
            "Cancel".to_string(),
        ],
        ConflictKind::Foreign => vec!["Use different ports".to_string(), "Cancel".to_string()],
        ConflictKind::OwnServer => vec!["Continue".to_string()],
    }
}

enum ConflictAction {
    StopOwner,
    CustomPorts,
    Cancel,
}

fn choice_action(kind: ConflictKind, choice: usize) -> ConflictAction {
    match (kind, choice) {
        (ConflictKind::OtherWepics, 0) => ConflictAction::StopOwner,
        (ConflictKind::OtherWepics, 1) => ConflictAction::CustomPorts,
        (ConflictKind::Foreign, 0) => ConflictAction::CustomPorts,
        _ => ConflictAction::Cancel,
    }
}

fn stop_conflicting_owner(conflict: &PortConflict) -> Result<()> {
    let Some(owner) = &conflict.owner else {
        bail!("cannot determine which process owns port {}", conflict.port);
    };
    if !owner.is_wepics_server() {
        bail!(
            "refusing to stop a non-Wepics process on port {} ({})",
            conflict.port,
            owner.describe()
        );
    }
    platform::terminate(owner.pid)
}

fn wait_until_free(port: u16) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        if !platform::port_in_use(port) {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(150));
    }
    bail!("port {port} is still busy after stopping its process")
}

fn prompt_ports(
    cfg: &mut LauncherConfig,
    layout: &Layout,
    current_http: u16,
    current_https: u16,
    persist: bool,
) -> Result<()> {
    let mut http = current_http;
    let mut https = current_https;
    loop {
        let http_raw = tui::input("HTTP port", &http.to_string())?;
        let https_raw = tui::input("HTTPS port", &https.to_string())?;
        let parsed_http = match http_raw.trim().parse::<u16>() {
            Ok(port) if port > 0 => port,
            _ => {
                tui::warning("HTTP port must be between 1 and 65535");
                continue;
            }
        };
        let parsed_https = match https_raw.trim().parse::<u16>() {
            Ok(port) if port > 0 => port,
            _ => {
                tui::warning("HTTPS port must be between 1 and 65535");
                continue;
            }
        };
        if parsed_http == parsed_https {
            tui::warning("HTTP and HTTPS ports must be different");
            continue;
        }
        if platform::port_in_use(parsed_http) {
            tui::warning(&format!("Port {parsed_http} is already in use"));
            http = parsed_http;
            continue;
        }
        if platform::port_in_use(parsed_https) {
            tui::warning(&format!("Port {parsed_https} is already in use"));
            https = parsed_https;
            continue;
        }
        http = parsed_http;
        https = parsed_https;
        break;
    }
    if persist {
        write_ports(cfg, layout, http, https)?;
    } else {
        cfg.server.http_port = http;
        cfg.server.https_port = https;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn port_pair_validation() {
        assert!(validate_port_pair(33680, 33643).is_ok());
        assert!(validate_port_pair(0, 33643).is_err());
        assert!(validate_port_pair(33680, 33680).is_err());
    }

    #[test]
    fn server_config_ports_win_over_launcher_values() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = LauncherConfig::default();
        cfg.native.install_dir = dir.path().to_path_buf();
        let layout = Layout::new(&cfg);
        let path = layout.server_config();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            "[serve]\nhttp_port = 40080\nhttps_port = 40043\nbind_attempts = 5\n",
        )
        .unwrap();
        let ports = effective_ports(&cfg, &layout);
        assert_eq!(ports.http, 40080);
        assert_eq!(ports.https, 40043);
        assert_eq!(ports.bind_attempts, 5);
    }
}
