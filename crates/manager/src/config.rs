use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use wepics_paths::{
    AppPaths, Env, HostOs, Scope, detect_scope, discover_launcher_config, installed_paths,
    portable_paths, resolve_paths, resolve_paths_for,
};

/// How the server is started. Exactly one engine is active at a time.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum EngineMode {
    #[default]
    Native,
    Docker,
}

/// Where the media library lives: inside the install data layout or in a
/// folder chosen by the user (for example `~/Pictures/Wepics`).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum MediaLocation {
    #[default]
    Internal,
    External,
    /// Virtual Library backed by `media_sources` / `album_sources`.
    Library,
}

impl fmt::Display for MediaLocation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Internal => f.write_str("internal"),
            Self::External => f.write_str("external"),
            Self::Library => f.write_str("library"),
        }
    }
}

/// Where the SQLite metadata database lives.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum DatabaseLocation {
    /// Inside the server data directory, as before.
    #[default]
    Internal,
    /// `<media>/.wepics/wepics.db`.
    Inside,
    /// `<parent>/<media-name>.wepics/wepics.db`.
    Beside,
}

impl fmt::Display for DatabaseLocation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Internal => f.write_str("internal"),
            Self::Inside => f.write_str("inside"),
            Self::Beside => f.write_str("beside"),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StorageConfig {
    pub media: MediaLocation,
    pub database: DatabaseLocation,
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
    pub storage: StorageConfig,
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
    /// Empty means the platform default data root from `wepics-paths`.
    pub data: PathBuf,
    /// Empty means the platform default media folder.
    pub media: PathBuf,
    /// Default site resources; empty means the platform default (`site/` or `Site/`).
    #[serde(alias = "public")]
    pub site: PathBuf,
}

impl Default for NativeConfig {
    fn default() -> Self {
        Self {
            install_dir: PathBuf::new(),
            binary: PathBuf::new(),
            data: PathBuf::new(),
            media: PathBuf::new(),
            site: PathBuf::new(),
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

/// Base application directory, used only as a fallback when the executable
/// directory is unavailable and for standalone helpers.
pub fn home_dir() -> PathBuf {
    if let Some(value) = std::env::var_os("WEPICS_LAUNCHER_HOME") {
        return PathBuf::from(value);
    }
    let host = HostOs::current();
    let env = Env::current();
    installed_paths(host, Scope::User, &env).data_dir
}

fn current_env() -> Env {
    Env::current()
}

fn current_exe() -> Option<PathBuf> {
    std::env::current_exe().ok()
}

fn current_paths() -> AppPaths {
    let env = current_env();
    let host = HostOs::current();
    match current_exe() {
        Some(exe) => {
            let paths = resolve_paths(&exe, &env);
            if !paths.portable
                && let Ok(cwd) = std::env::current_dir()
                && let Some(dev) = wepics_paths::dev_server_paths(&cwd, host)
            {
                return dev;
            }
            paths
        }
        None => installed_paths(host, Scope::User, &env),
    }
}

/// Launcher config target path for the current installation.
///
/// Loading additionally reads the legacy `<app-root>/launcher.toml` fallback;
/// [`launcher_config_discovery`] returns both the file to read and the file to
/// write when changes are saved.
pub fn config_path() -> PathBuf {
    launcher_config_discovery().1
}

/// Returns `(file to read, file to write)` for the current launcher.
pub fn launcher_config_discovery() -> (Option<PathBuf>, PathBuf) {
    let env = current_env();
    let paths = current_paths();
    discover_launcher_config(&paths, &env)
}

pub fn error_log_path() -> PathBuf {
    current_paths().logs_dir.join("launcher-error.log")
}

fn default_install_dir_for(scope: Scope) -> PathBuf {
    installed_paths(HostOs::current(), scope, &current_env()).server_bin_dir
}

/// Default user install directory: `<LocalAppData>/Programs/Wepics/Server` on
/// Windows, `~/.local/opt/wepics/server` on Linux and
/// `~/Applications/Wepics Server.app/Contents/MacOS` on macOS.
pub fn default_install_dir() -> PathBuf {
    default_install_dir_for(Scope::User)
}

pub fn system_install_dir() -> PathBuf {
    default_install_dir_for(Scope::System)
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
        "wepics-launcher.exe"
    } else {
        "wepics-launcher"
    }
}

pub fn legacy_launcher_name() -> &'static str {
    if cfg!(windows) {
        "wepics.exe"
    } else {
        "wepics"
    }
}

pub fn legacy_server_config_name() -> &'static str {
    "config.toml"
}

impl LauncherConfig {
    pub fn load() -> Result<Self> {
        let (read, write) = launcher_config_discovery();
        Self::load_from(&read.unwrap_or(write))
    }

    pub fn load_from(path: &Path) -> Result<Self> {
        if !path.is_file() {
            return Ok(Self::default());
        }
        let text = fs::read_to_string(path)
            .with_context(|| format!("cannot read launcher config {}", path.display()))?;
        toml::from_str(&text)
            .with_context(|| format!("cannot parse launcher config {}", path.display()))
    }

    pub fn save(&self) -> Result<PathBuf> {
        self.save_to(&config_path())
    }

    pub fn save_to(&self, path: &Path) -> Result<PathBuf> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("cannot create {}", parent.display()))?;
        }
        let text = toml::to_string_pretty(self).context("cannot serialize launcher config")?;
        fs::write(path, text)
            .with_context(|| format!("cannot write launcher config {}", path.display()))?;
        Ok(path.to_path_buf())
    }

    pub fn to_toml(&self) -> Result<String> {
        toml::to_string_pretty(self).context("cannot serialize launcher config")
    }
}

/// Concrete paths used by one engine.
#[derive(Clone, Debug)]
pub struct Layout {
    pub paths: AppPaths,
    pub config_path: PathBuf,
    pub server_config_path: PathBuf,
    pub install_dir: PathBuf,
    pub server_binary: PathBuf,
    pub launcher_binary_path: PathBuf,
    pub site_dir: PathBuf,
    pub site_override_dir: PathBuf,
    pub data_dir: PathBuf,
    pub tools_dir: PathBuf,
    pub media_dir: PathBuf,
    pub database_path: PathBuf,
    pub certificate_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub runtime_dir: PathBuf,
    pub shim_dir: PathBuf,
    pub uppercase_dirs: bool,
    pub compose_file: PathBuf,
    pub pid_file: PathBuf,
    pub tray_pid_file: PathBuf,
    pub console_log: PathBuf,
}

fn path_eq(host: HostOs, left: &Path, right: &Path) -> bool {
    if host == HostOs::Windows {
        normalize_case(left) == normalize_case(right)
    } else {
        left == right
    }
}

fn normalize_case(path: &Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .to_ascii_lowercase()
}

fn first_existing(candidates: &[PathBuf]) -> Option<PathBuf> {
    candidates.iter().find(|path| path.exists()).cloned()
}

fn installed_base_for(host: HostOs, env: &Env, install_dir: &Path) -> Option<AppPaths> {
    let user = installed_paths(host, Scope::User, env);
    if path_eq(host, install_dir, &user.server_bin_dir) {
        return Some(user);
    }
    let system = installed_paths(host, Scope::System, env);
    if path_eq(host, install_dir, &system.server_bin_dir) {
        return Some(system);
    }
    None
}

fn mac_bundle_paths_from_app(host: HostOs, app: &Path, base: AppPaths) -> (AppPaths, PathBuf) {
    let bin = absolute(app, Path::new("Contents").join("MacOS").as_path());
    let tools = absolute(
        app,
        Path::new("Contents")
            .join("Helpers")
            .join("Tools")
            .as_path(),
    );
    let site = absolute(
        app,
        Path::new("Contents")
            .join("Resources")
            .join("Site")
            .as_path(),
    );
    let mut paths = base;
    paths.install_root = app.to_path_buf();
    paths.server_bin_dir = bin.clone();
    paths.server_binary = bin.join(binary_name());
    paths.launcher_binary = bin.join(launcher_name());
    paths.tools_dir = tools;
    paths.default_site_dir = site;
    let _ = host;
    (paths, bin)
}

fn is_mac_bundle_exe_dir(host: HostOs, dir: &Path) -> bool {
    host == HostOs::MacOs
        && dir.file_name().and_then(|name| name.to_str()) == Some("MacOS")
        && dir
            .parent()
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            == Some("Contents")
}

impl Layout {
    pub fn new(cfg: &LauncherConfig) -> Self {
        let host = HostOs::current();
        let env = current_env();
        let exe = current_exe();
        let explicit_install_dir = !cfg.native.install_dir.as_os_str().is_empty();

        let derived = if explicit_install_dir {
            let install_dir = cfg.native.install_dir.clone();
            if host == HostOs::MacOs
                && install_dir
                    .extension()
                    .and_then(|value| value.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
            {
                let base = installed_paths(host, Scope::User, &env);
                let (paths, _) = mac_bundle_paths_from_app(host, &install_dir, base);
                paths
            } else if let Some(base) = installed_base_for(host, &env, &install_dir) {
                base
            } else {
                // Custom installation directories behave like the all-in-one
                // layout rooted at that folder. This keeps old NSIS/user
                // installs and test tempdirs self-contained.
                portable_paths(&install_dir, host)
            }
        } else if let Some(exe_path) = exe.as_deref() {
            let scope = detect_scope(host, &env, exe_path);
            let paths = resolve_paths_for(host, scope, exe_path, &env);
            if !paths.portable
                && let Ok(cwd) = std::env::current_dir()
                && let Some(dev) = wepics_paths::dev_server_paths(&cwd, host)
            {
                dev
            } else {
                paths
            }
        } else {
            installed_paths(host, Scope::User, &env)
        };

        let mut paths = derived;
        let server_bin_dir = paths.server_bin_dir.clone();
        let server_binary = if cfg.native.binary.as_os_str().is_empty() {
            server_bin_dir.join(binary_name())
        } else {
            absolute(&server_bin_dir, &cfg.native.binary)
        };
        let launcher_candidate = server_bin_dir.join(launcher_name());
        let legacy_launcher = server_bin_dir.join(legacy_launcher_name());
        let launcher_binary_path = if launcher_candidate.is_file() || !legacy_launcher.is_file() {
            launcher_candidate
        } else {
            legacy_launcher
        };

        let is_mac_bundle = host == HostOs::MacOs && is_mac_bundle_exe_dir(host, &server_bin_dir);
        let upper_case = !paths.portable && matches!(host, HostOs::Windows | HostOs::MacOs);
        let tools_candidates = if upper_case {
            [server_bin_dir.join("Tools"), server_bin_dir.join("tools")]
        } else {
            [server_bin_dir.join("tools"), server_bin_dir.join("Tools")]
        };
        let tools_dir = first_existing(&tools_candidates).unwrap_or_else(|| {
            if is_mac_bundle {
                paths.tools_dir.clone()
            } else if upper_case {
                server_bin_dir.join("Tools")
            } else {
                server_bin_dir.join("tools")
            }
        });

        let site_dir = if !cfg.native.site.as_os_str().is_empty() {
            let raw = cfg.native.site.as_path();
            let raw_text = raw.to_string_lossy();
            if (raw_text == "site" || raw_text == "public") && !server_bin_dir.join(raw).exists() {
                paths.default_site_dir.clone()
            } else {
                absolute(&server_bin_dir, raw)
            }
        } else {
            let candidates = if upper_case {
                [
                    server_bin_dir.join("Site"),
                    server_bin_dir.join("site"),
                    server_bin_dir.join("public"),
                ]
            } else {
                [
                    server_bin_dir.join("site"),
                    server_bin_dir.join("public"),
                    server_bin_dir.join("Site"),
                ]
            };
            first_existing(&candidates).unwrap_or_else(|| paths.default_site_dir.clone())
        };

        let data_dir = if cfg.native.data.as_os_str().is_empty() {
            paths.data_dir.clone()
        } else {
            absolute(&server_bin_dir, &cfg.native.data)
        };
        let custom_data_root =
            !cfg.native.data.as_os_str().is_empty() && !path_eq(host, &data_dir, &paths.data_dir);
        let upper_subdirs =
            !paths.portable && matches!(host, HostOs::Windows | HostOs::MacOs) && !custom_data_root;
        let style_dir =
            |lower: &str, upper: &str| data_dir.join(if upper_subdirs { upper } else { lower });

        let media_dir = if cfg.native.media.as_os_str().is_empty() {
            if cfg.native.data.as_os_str().is_empty() {
                paths.media_dir.clone()
            } else {
                style_dir("media", "Media")
            }
        } else {
            absolute(&server_bin_dir, &cfg.native.media)
        };

        let (cache_dir, logs_dir, runtime_dir, certificate_dir, site_override_dir) =
            if custom_data_root {
                let legacy_cert = data_dir.join("cert");
                let cert_dir =
                    if legacy_cert.is_dir() && !style_dir("certificate", "Certificate").exists() {
                        legacy_cert
                    } else {
                        style_dir("certificate", "Certificate")
                    };
                (
                    style_dir("cache", "Cache"),
                    style_dir("logs", "Logs"),
                    style_dir("run", "Run"),
                    cert_dir,
                    style_dir("site-override", "SiteOverride"),
                )
            } else {
                (
                    paths.cache_dir.clone(),
                    paths.logs_dir.clone(),
                    paths.runtime_dir.clone(),
                    paths.certificate_dir.clone(),
                    paths.site_override_dir.clone(),
                )
            };

        let database_path =
            database_path_for_style(&data_dir, &media_dir, cfg.storage.database, upper_subdirs);
        let compose_file = if cfg.docker.compose_file.as_os_str().is_empty()
            || cfg.docker.compose_file == Path::new("compose.yaml")
        {
            if paths.portable {
                paths
                    .portable_root
                    .as_ref()
                    .map(|root| root.join("compose.yaml"))
                    .unwrap_or_else(|| server_bin_dir.join("compose.yaml"))
            } else if server_bin_dir.join("compose.yaml").is_file() {
                server_bin_dir.join("compose.yaml")
            } else {
                data_dir.join("compose.yaml")
            }
        } else {
            absolute(&server_bin_dir, &cfg.docker.compose_file)
        };

        let config_path = {
            let mut discovery_paths = paths.clone();
            discovery_paths.server_bin_dir = server_bin_dir.clone();
            discovery_paths.launcher_config = discovery_paths
                .config_dir
                .join(wepics_paths::LAUNCHER_CONFIG_FILE);
            if paths.portable {
                discovery_paths.portable_root = Some(server_bin_dir.clone());
                discovery_paths.launcher_config = server_bin_dir
                    .join("data")
                    .join("config")
                    .join(wepics_paths::LAUNCHER_CONFIG_FILE);
            }
            let (_read, write) = discover_launcher_config(&discovery_paths, &env);
            write
        };

        let new_server_config = if paths.portable {
            server_bin_dir
                .join("data")
                .join("config")
                .join(wepics_paths::SERVER_CONFIG_FILE)
        } else {
            paths.server_config.clone()
        };

        paths.install_root = if paths.portable {
            paths
                .portable_root
                .clone()
                .unwrap_or_else(|| server_bin_dir.clone())
        } else if is_mac_bundle {
            server_bin_dir
                .parent()
                .and_then(Path::parent)
                .map(Path::to_path_buf)
                .unwrap_or_else(|| paths.install_root.clone())
        } else {
            paths.install_root.clone()
        };
        paths.server_bin_dir = server_bin_dir.clone();
        paths.server_binary = server_binary.clone();
        paths.launcher_binary = launcher_binary_path.clone();
        paths.tools_dir = tools_dir.clone();
        paths.default_site_dir = site_dir.clone();
        paths.config_dir = config_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| paths.config_dir.clone());
        paths.launcher_config = config_path.clone();
        paths.server_config = new_server_config.clone();
        paths.data_dir = data_dir.clone();
        paths.media_dir = media_dir.clone();
        paths.site_override_dir = site_override_dir.clone();
        paths.certificate_dir = certificate_dir.clone();
        paths.cache_dir = cache_dir.clone();
        paths.logs_dir = logs_dir.clone();
        paths.runtime_dir = runtime_dir.clone();
        paths.database_file = database_path.clone();

        let pid_file = runtime_dir.join("wepics.pid");
        let tray_pid_file = runtime_dir.join("tray.pid");
        let console_log = logs_dir.join("launcher-console.log");
        let shim_dir = paths.shim_dir.clone();

        Self {
            paths,
            config_path,
            server_config_path: new_server_config,
            install_dir: server_bin_dir,
            server_binary,
            launcher_binary_path,
            site_dir,
            site_override_dir,
            data_dir,
            tools_dir,
            media_dir,
            database_path,
            certificate_dir,
            cache_dir,
            logs_dir,
            runtime_dir,
            shim_dir,
            uppercase_dirs: upper_subdirs,
            compose_file,
            pid_file,
            tray_pid_file,
            console_log,
        }
    }

    /// Resolves the SQLite path for another media/database choice using this
    /// layout's directory casing.
    pub fn database_path_for(&self, media: &Path, location: DatabaseLocation) -> PathBuf {
        database_path_for_style(&self.data_dir, media, location, self.uppercase_dirs)
    }

    pub fn server_config(&self) -> PathBuf {
        if self.server_config_path.is_file() {
            return self.server_config_path.clone();
        }
        let mut legacy = Vec::new();
        if self.paths.portable {
            if let Some(path) = self.paths.legacy_server_config() {
                legacy.push(path);
            }
        } else if let Some(parent) = self.server_config_path.parent() {
            legacy.push(parent.join(legacy_server_config_name()));
        }
        legacy.push(
            self.data_dir
                .join("config")
                .join(legacy_server_config_name()),
        );
        legacy
            .into_iter()
            .find(|path| path.is_file())
            .unwrap_or_else(|| self.server_config_path.clone())
    }

    pub fn docker_media_dir(&self) -> PathBuf {
        // Docker uses the same media folder as the native install.
        self.media_dir.clone()
    }

    /// The launcher itself, used for autostart entries.
    pub fn launcher_binary(&self) -> PathBuf {
        std::env::current_exe().unwrap_or_else(|_| self.launcher_binary_path.clone())
    }

    pub fn ensure_runtime_dirs(&self) -> Result<()> {
        let mut dirs: Vec<&Path> = vec![
            &self.data_dir,
            &self.media_dir,
            &self.cache_dir,
            &self.logs_dir,
            &self.runtime_dir,
            &self.certificate_dir,
            &self.site_override_dir,
        ];
        if let Some(parent) = self.database_path.parent() {
            dirs.push(parent);
        }
        for dir in dirs {
            fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
        }
        Ok(())
    }
}

/// Resolved database file path for a data root, media root and storage choice.
pub fn database_path_for(data: &Path, media: &Path, location: DatabaseLocation) -> PathBuf {
    database_path_for_style(data, media, location, false)
}

fn database_path_for_style(
    data: &Path,
    media: &Path,
    location: DatabaseLocation,
    uppercase_dirs: bool,
) -> PathBuf {
    match location {
        DatabaseLocation::Internal => data
            .join(if uppercase_dirs {
                "Database"
            } else {
                "database"
            })
            .join("wepics.db"),
        DatabaseLocation::Inside => media.join(".wepics").join("wepics.db"),
        DatabaseLocation::Beside => {
            let parent = media.parent().unwrap_or_else(|| Path::new(""));
            let name = media
                .file_name()
                .and_then(|value| value.to_str())
                .filter(|value| !value.is_empty())
                .unwrap_or("media");
            parent.join(format!("{name}.wepics")).join("wepics.db")
        }
    }
}

/// The default internal media folder for an install.
pub fn internal_media_dir(cfg: &LauncherConfig) -> PathBuf {
    let mut cfg = cfg.clone();
    cfg.native.media = PathBuf::new();
    Layout::new(&cfg).media_dir
}

fn absolute(base: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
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
    fn storage_defaults_to_internal_and_round_trips() {
        let mut cfg = LauncherConfig::default();
        assert_eq!(cfg.storage.media, MediaLocation::Internal);
        assert_eq!(cfg.storage.database, DatabaseLocation::Internal);
        cfg.storage.media = MediaLocation::External;
        cfg.storage.database = DatabaseLocation::Inside;
        let text = cfg.to_toml().unwrap();
        let parsed: LauncherConfig = toml::from_str(&text).unwrap();
        assert_eq!(parsed.storage.media, MediaLocation::External);
        assert_eq!(parsed.storage.database, DatabaseLocation::Inside);
    }

    #[test]
    fn database_path_follows_the_storage_choice() {
        let data = Path::new("/srv/wepics/data");
        let media = Path::new("/home/me/Pictures/Wepics");
        assert_eq!(
            database_path_for(data, media, DatabaseLocation::Internal),
            PathBuf::from("/srv/wepics/data/database/wepics.db")
        );
        assert_eq!(
            database_path_for(data, media, DatabaseLocation::Inside),
            PathBuf::from("/home/me/Pictures/Wepics/.wepics/wepics.db")
        );
        assert_eq!(
            database_path_for(data, media, DatabaseLocation::Beside),
            PathBuf::from("/home/me/Pictures/Wepics.wepics/wepics.db")
        );
    }

    #[test]
    fn old_configs_without_storage_stay_internal() {
        let parsed: LauncherConfig = toml::from_str("[engine]\nmode = \"native\"\n").unwrap();
        assert_eq!(parsed.storage.media, MediaLocation::Internal);
        assert_eq!(parsed.storage.database, DatabaseLocation::Internal);
    }

    #[test]
    fn empty_install_dir_uses_the_resolved_server_binary() {
        let cfg = LauncherConfig::default();
        let layout = Layout::new(&cfg);
        assert!(layout.server_binary.ends_with(binary_name()));
        assert!(layout.paths.portable || layout.paths.backend != wepics_paths::Backend::Portable);
    }

    #[test]
    fn portable_layout_uses_data_config_and_site_override() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = LauncherConfig::default();
        cfg.native.install_dir = dir.path().to_path_buf();
        let layout = Layout::new(&cfg);
        assert!(layout.paths.portable);
        assert_eq!(
            layout.server_config(),
            dir.path().join("data").join("config").join("server.toml")
        );
        assert_eq!(
            layout.config_path,
            dir.path().join("data").join("config").join("launcher.toml")
        );
        assert_eq!(layout.data_dir, dir.path().join("data"));
        assert_eq!(layout.site_dir, dir.path().join("site"));
        assert_eq!(layout.site_override_dir, dir.path().join("data").join("site-override"));
        assert_eq!(layout.shim_dir, dir.path().join("shims"));
    }
}
