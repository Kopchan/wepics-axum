use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// How the server is started. Exactly one engine is active at a time.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum EngineMode {
    #[default]
    Native,
    Docker,
}

impl fmt::Display for EngineMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Native => f.write_str("native"),
            Self::Docker => f.write_str("docker"),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LauncherConfig {
    pub engine: EngineConfig,
    pub server: ServerConfig,
    pub native: NativeConfig,
    pub docker: DockerConfig,
    pub startup: StartupConfig,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct EngineConfig {
    pub mode: EngineMode,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            mode: EngineMode::Native,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerConfig {
    pub http_port: u16,
    pub https_port: u16,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            http_port: 33680,
            https_port: 33643,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct NativeConfig {
    /// Empty means "the default install directory", unless the launcher itself
    /// is running from a portable folder next to `wepics-server`.
    pub install_dir: PathBuf,
    /// Empty means `<install_dir>/wepics-server[.exe]`.
    pub binary: PathBuf,
    pub data: PathBuf,
    pub media: PathBuf,
    pub public: PathBuf,
}

impl Default for NativeConfig {
    fn default() -> Self {
        Self {
            install_dir: PathBuf::new(),
            binary: PathBuf::new(),
            data: PathBuf::from("data"),
            media: PathBuf::from("media"),
            public: PathBuf::from("public"),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct DockerConfig {
    pub image: String,
    pub container: String,
    pub project: String,
    pub compose_file: PathBuf,
    pub data_volume: String,
    pub media: PathBuf,
}

impl Default for DockerConfig {
    fn default() -> Self {
        Self {
            image: "ghcr.io/kopchan/wepics-server:latest".to_string(),
            container: "wepics-server".to_string(),
            project: "wepics-server".to_string(),
            compose_file: PathBuf::from("compose.yaml"),
            data_volume: "wepics-data".to_string(),
            media: PathBuf::from("media"),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct StartupConfig {
    pub enabled: bool,
    pub with_tray: bool,
    #[serde(default)]
    pub engine: EngineMode,
}

impl Default for StartupConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            with_tray: true,
            engine: EngineMode::Native,
        }
    }
}

/// Directory that holds the launcher's own configuration.
pub fn home_dir() -> PathBuf {
    if let Some(value) = std::env::var_os("WEPICS_LAUNCHER_HOME") {
        return PathBuf::from(value);
    }

    #[cfg(windows)]
    {
        if let Some(value) = std::env::var_os("APPDATA") {
            return PathBuf::from(value).join("Wepics");
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Some(value) = std::env::var_os("HOME") {
            return PathBuf::from(value)
                .join("Library")
                .join("Application Support")
                .join("Wepics");
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(value) = std::env::var_os("XDG_CONFIG_HOME") {
            return PathBuf::from(value).join("wepics");
        }
        if let Some(value) = std::env::var_os("HOME") {
            return PathBuf::from(value).join(".config").join("wepics");
        }
    }

    PathBuf::from(".wepics")
}

pub fn config_path() -> PathBuf {
    if let Some(value) = std::env::var_os("WEPICS_LAUNCHER_CONFIG") {
        return PathBuf::from(value);
    }
    home_dir().join("launcher.toml")
}

/// Default install root for `wepics install`.
pub fn default_install_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(value) = std::env::var_os("LOCALAPPDATA") {
            return PathBuf::from(value).join("Wepics Server");
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Some(value) = std::env::var_os("HOME") {
            return PathBuf::from(value)
                .join("Library")
                .join("Application Support")
                .join("Wepics Server");
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(value) = std::env::var_os("XDG_DATA_HOME") {
            return PathBuf::from(value).join("wepics");
        }
        if let Some(value) = std::env::var_os("HOME") {
            return PathBuf::from(value)
                .join(".local")
                .join("share")
                .join("wepics");
        }
    }

    PathBuf::from("wepics-server")
}

pub fn binary_name() -> &'static str {
    if cfg!(windows) {
        "wepics-server.exe"
    } else {
        "wepics-server"
    }
}

pub fn launcher_name() -> &'static str {
    if cfg!(windows) {
        "wepics.exe"
    } else {
        "wepics"
    }
}

impl LauncherConfig {
    pub fn load() -> Result<Self> {
        let path = config_path();
        if !path.is_file() {
            return Ok(Self::default());
        }
        let text = fs::read_to_string(&path)
            .with_context(|| format!("cannot read launcher config {}", path.display()))?;
        toml::from_str(&text)
            .with_context(|| format!("cannot parse launcher config {}", path.display()))
    }

    pub fn save(&self) -> Result<PathBuf> {
        let path = config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("cannot create {}", parent.display()))?;
        }
        let text = toml::to_string_pretty(self).context("cannot serialize launcher config")?;
        fs::write(&path, text)
            .with_context(|| format!("cannot write launcher config {}", path.display()))?;
        Ok(path)
    }

    pub fn to_toml(&self) -> Result<String> {
        toml::to_string_pretty(self).context("cannot serialize launcher config")
    }
}

/// Concrete paths used by one engine.
#[derive(Clone, Debug)]
pub struct Layout {
    pub config_path: PathBuf,
    pub install_dir: PathBuf,
    pub server_binary: PathBuf,
    pub data_dir: PathBuf,
    pub public_dir: PathBuf,
    pub tools_dir: PathBuf,
    pub media_dir: PathBuf,
    pub compose_file: PathBuf,
    pub pid_file: PathBuf,
    pub tray_pid_file: PathBuf,
    pub console_log: PathBuf,
}

impl Layout {
    pub fn new(cfg: &LauncherConfig) -> Self {
        let install_dir = resolve_install_dir(cfg);
        let server_binary = if cfg.native.binary.as_os_str().is_empty() {
            install_dir.join(binary_name())
        } else {
            absolute(&install_dir, &cfg.native.binary)
        };
        // A macOS app bundle is read-only (and usually under /Applications), so
        // its default writable roots belong in Application Support.
        let storage_root = if is_macos_app_bundle(&install_dir) {
            default_install_dir()
        } else {
            install_dir.clone()
        };
        let data_dir = resolve_writable(&install_dir, &storage_root, &cfg.native.data);
        let public_dir = resolve_resource(&install_dir, &cfg.native.public);
        let tools_dir = resolve_resource(&install_dir, Path::new("tools"));
        let media_dir = resolve_writable(&install_dir, &storage_root, &cfg.native.media);
        let compose_file = resolve_writable(&install_dir, &storage_root, &cfg.docker.compose_file);

        Self {
            config_path: config_path(),
            install_dir,
            server_binary,
            data_dir: data_dir.clone(),
            public_dir,
            tools_dir,
            media_dir,
            compose_file,
            pid_file: data_dir.join("run").join("wepics.pid"),
            tray_pid_file: data_dir.join("run").join("tray.pid"),
            console_log: data_dir.join("logs").join("launcher-console.log"),
        }
    }

    pub fn server_config(&self) -> PathBuf {
        self.data_dir.join("config").join("config.toml")
    }

    pub fn docker_media_dir(&self) -> PathBuf {
        // Docker uses the same media folder as the native install.
        self.media_dir.clone()
    }

    /// The launcher itself, used for autostart entries.
    pub fn launcher_binary(&self) -> PathBuf {
        std::env::current_exe().unwrap_or_else(|_| self.install_dir.join(launcher_name()))
    }

    pub fn ensure_runtime_dirs(&self) -> Result<()> {
        for dir in [
            &self.data_dir,
            &self.media_dir,
            self.pid_file.parent().unwrap_or(&self.data_dir),
            self.tray_pid_file.parent().unwrap_or(&self.data_dir),
            self.console_log.parent().unwrap_or(&self.data_dir),
        ] {
            fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
        }
        Ok(())
    }
}

fn resolve_install_dir(cfg: &LauncherConfig) -> PathBuf {
    if !cfg.native.install_dir.as_os_str().is_empty() {
        return cfg.native.install_dir.clone();
    }

    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
        && parent.join(binary_name()).is_file()
        && (parent.join("public").is_dir()
            || parent
                .parent()
                .map(|bundle| bundle.join("Resources").join("public").is_dir())
                .unwrap_or(false))
    {
        return parent.to_path_buf();
    }

    default_install_dir()
}

fn absolute(base: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

/// Resources live next to the binary in portable layouts, but inside
/// `Contents/Resources` in a macOS app bundle. Prefer whichever exists.
/// Default `data`, `media` and `compose.yaml` live beside the executable for
/// portable installs, but in Application Support for macOS app bundles.
fn resolve_writable(install_dir: &Path, storage_root: &Path, path: &Path) -> PathBuf {
    if is_macos_app_bundle(install_dir) && path == Path::new("data") {
        return storage_root.join("data");
    }
    if is_macos_app_bundle(install_dir) && path == Path::new("media") {
        return storage_root.join("media");
    }
    if is_macos_app_bundle(install_dir) && path == Path::new("compose.yaml") {
        return storage_root.join("compose.yaml");
    }
    absolute(install_dir, path)
}

fn is_macos_app_bundle(install_dir: &Path) -> bool {
    cfg!(target_os = "macos")
        && install_dir.file_name().and_then(|name| name.to_str()) == Some("MacOS")
        && install_dir
            .parent()
            .and_then(|content| content.file_name())
            .and_then(|name| name.to_str())
            == Some("Contents")
}

fn resolve_resource(install_dir: &Path, path: &Path) -> PathBuf {
    let direct = absolute(install_dir, path);
    if direct.exists() {
        return direct;
    }
    if let Some(parent) = install_dir.parent() {
        let bundled = parent.join("Resources").join(path);
        if bundled.exists() {
            return bundled;
        }
    }
    direct
}

/// The release asset name used by the project's release workflow.
pub fn release_asset(version: &str, os: &str, arch: &str) -> String {
    let extension = if os == "windows" { "zip" } else { "tar.gz" };
    format!("wepics-server_{version}_portable_{os}_{arch}.{extension}")
}

pub fn target_platform() -> (&'static str, &'static str) {
    let os = if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    };
    (os, arch)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_asset_matches_the_workflow() {
        assert_eq!(
            release_asset("0.2.1", "windows", "x64"),
            "wepics-server_0.2.1_portable_windows_x64.zip"
        );
        assert_eq!(
            release_asset("0.2.1", "linux", "arm64"),
            "wepics-server_0.2.1_portable_linux_arm64.tar.gz"
        );
    }

    #[test]
    fn config_round_trips() {
        let mut cfg = LauncherConfig::default();
        cfg.engine.mode = EngineMode::Docker;
        cfg.startup.with_tray = true;
        let text = cfg.to_toml().unwrap();
        let parsed: LauncherConfig = toml::from_str(&text).unwrap();
        assert_eq!(parsed.engine.mode, EngineMode::Docker);
        assert!(parsed.startup.with_tray);
    }

    #[test]
    fn empty_install_dir_prefers_the_portable_sibling() {
        let cfg = LauncherConfig::default();
        let layout = Layout::new(&cfg);
        assert!(layout.server_binary.ends_with(binary_name()));
        assert!(layout.data_dir.ends_with("data"));
    }
}
