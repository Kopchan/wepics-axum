//! Shared path resolution for the launcher, installer and server.
//!
//! The resolver has two flavours:
//!
//! * [`installed_paths`] computes the platform layout from [`HostOs`],
//!   [`Scope`], the environment and the backend. It does not touch the
//!   filesystem.
//! * [`resolve_paths`] additionally inspects the executable directory to pick
//!   the all-in-one/portable layout when its markers are present.
//!
//! Everything is driven by explicit arguments so the Windows, Linux and macOS
//! fixtures can be tested on any host.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const APP_NAME: &str = "Wepics";
pub const SERVER_NAME: &str = "Server";
pub const APP_SUBAPP: &str = "App";

pub const SERVER_BINARY_STEM: &str = "wepics-server";
pub const LAUNCHER_BINARY_STEM: &str = "wepics-launcher";
pub const LEGACY_LAUNCHER_BINARY_STEM: &str = "wepics";

pub const SITE_DIR: &str = "site";
pub const LEGACY_SITE_DIR: &str = "public";
pub const SITE_OVERRIDE_DIR: &str = "site-override";
pub const CONFIG_DIR: &str = "config";
pub const LAUNCHER_CONFIG_FILE: &str = "launcher.toml";
pub const SERVER_CONFIG_FILE: &str = "server.toml";
pub const APP_CONFIG_FILE: &str = "app.toml";
pub const LEGACY_SERVER_CONFIG_FILE: &str = "config.toml";

/// Host operating system conventions. Kept explicit so tests can exercise all
/// three layouts regardless of the machine running them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HostOs {
    Windows,
    Linux,
    MacOs,
}

impl HostOs {
    pub fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Linux
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::Linux => "linux",
            Self::MacOs => "macos",
        }
    }

    fn separator(self) -> char {
        match self {
            Self::Windows => '\\',
            Self::Linux | Self::MacOs => '/',
        }
    }

    fn exe_suffix(self) -> &'static str {
        match self {
            Self::Windows => ".exe",
            Self::Linux | Self::MacOs => "",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Scope {
    #[default]
    User,
    System,
}

/// Resolution backend. The last four variants are reserved for sandboxed
/// distributions; they keep the public `AppPaths` shape unchanged.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Backend {
    Portable,
    WindowsKnownFolders,
    Xdg,
    MacLibrary,
    MsixAppx,
    Flatpak,
    Snap,
    MacAppSandbox,
}

impl Backend {
    pub fn is_sandboxed(self) -> bool {
        matches!(
            self,
            Self::MsixAppx | Self::Flatpak | Self::Snap | Self::MacAppSandbox
        )
    }
}

/// Small environment abstraction so path resolution is pure and testable.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Env {
    vars: BTreeMap<String, String>,
}

impl Env {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_map<I, K, V>(vars: I) -> Self
    where
        I: IntoIterator<Item = (K, V)>,
        K: Into<String>,
        V: Into<String>,
    {
        Self {
            vars: vars
                .into_iter()
                .map(|(key, value)| (key.into(), value.into()))
                .collect(),
        }
    }

    pub fn current() -> Self {
        Self {
            vars: std::env::vars().collect(),
        }
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        if let Some(value) = self.vars.get(key) {
            return Some(value.as_str());
        }
        self.vars
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(key))
            .map(|(_, value)| value.as_str())
    }

    pub fn non_empty(&self, key: &str) -> Option<&str> {
        self.get(key)
            .map(str::trim)
            .filter(|value| !value.is_empty())
    }

    pub fn path(&self, key: &str) -> Option<PathBuf> {
        self.non_empty(key).map(PathBuf::from)
    }
}

/// Concrete paths used by the server and the launcher.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AppPaths {
    pub host: HostOs,
    pub scope: Scope,
    pub backend: Backend,
    /// True for the all-in-one/portable folder layout.
    pub portable: bool,
    /// The portable folder (`<app-root>`) when `portable` is true.
    pub portable_root: Option<PathBuf>,
    /// Installation root: the folder containing `Server`/`App` on
    /// Windows/Linux, the `.app` bundle on macOS, or the portable folder.
    pub install_root: PathBuf,
    pub server_bin_dir: PathBuf,
    pub server_binary: PathBuf,
    pub launcher_binary: PathBuf,
    pub tools_dir: PathBuf,
    /// Default site resources (`site/` or `Site/`; legacy `public/` fallback).
    pub default_site_dir: PathBuf,
    pub config_dir: PathBuf,
    pub launcher_config: PathBuf,
    pub server_config: PathBuf,
    pub data_dir: PathBuf,
    pub database_dir: PathBuf,
    pub database_file: PathBuf,
    /// Portable library index exports (`Database/Libraries/index-<id>.db`).
    pub library_exports_dir: PathBuf,
    pub media_dir: PathBuf,
    pub site_override_dir: PathBuf,
    pub certificate_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub runtime_dir: PathBuf,
    pub shim_dir: PathBuf,
    pub applications_dir: Option<PathBuf>,
    pub start_menu_dir: Option<PathBuf>,
    pub autostart_dir: Option<PathBuf>,
    /// Windows uninstall registry key (HKCU/HKLM).
    pub uninstall_registration: Option<String>,
}

impl AppPaths {
    /// Legacy launcher config stored beside the executable in the old
    /// all-in-one layout.
    pub fn legacy_launcher_config(&self) -> Option<PathBuf> {
        self.portable_root
            .as_ref()
            .map(|root| join(self.host, root, &[LAUNCHER_CONFIG_FILE]))
    }

    /// Legacy server config (`data/config/config.toml`) for portable folders.
    pub fn legacy_server_config(&self) -> Option<PathBuf> {
        self.portable_root.as_ref().map(|root| {
            join(
                self.host,
                root,
                &["data", CONFIG_DIR, LEGACY_SERVER_CONFIG_FILE],
            )
        })
    }

    /// Old `public/` directory when the launcher is still running from an old
    /// portable archive.
    pub fn legacy_site_dir(&self) -> Option<PathBuf> {
        self.portable_root
            .as_ref()
            .map(|root| join(self.host, root, &[LEGACY_SITE_DIR]))
    }

    pub fn app_dir(&self) -> PathBuf {
        join(self.host, &self.install_root, &[APP_SUBAPP])
    }

    /// Directory holding the desktop app's roaming configuration.
    ///
    /// Installed layouts keep `Wepics/App` beside `Wepics/Server`; portable
    /// layouts share `<root>/data/config` with the server config.
    pub fn app_config_dir(&self) -> PathBuf {
        if self.portable {
            return self.config_dir.clone();
        }
        sibling_subapp(self.host, &self.config_dir).unwrap_or_else(|| self.config_dir.clone())
    }

    /// Path of the desktop app configuration file (`app.toml`).
    pub fn app_config(&self) -> PathBuf {
        join(self.host, &self.app_config_dir(), &[APP_CONFIG_FILE])
    }

    /// Directory holding the desktop app's log files.
    ///
    /// Installed layouts use `LocalAppData/Wepics/App/Logs` (or the platform
    /// equivalent), beside the server logs; portable layouts share
    /// `<root>/data/logs`.
    pub fn app_logs_dir(&self) -> PathBuf {
        if self.portable {
            return self.logs_dir.clone();
        }
        sibling_subapp(self.host, &self.logs_dir).unwrap_or_else(|| self.logs_dir.clone())
    }

    /// Path of the desktop app session file (`session.json`).
    ///
    /// Windows/macOS keep it under the local app data/state root, Linux user
    /// scope under `$XDG_STATE_HOME/wepics/app`, and portable builds under
    /// `<root>/data/app`.
    pub fn app_session_file(&self) -> PathBuf {
        if self.portable {
            return join(self.host, &self.data_dir, &["app", "session.json"]);
        }
        match self.host {
            HostOs::Windows | HostOs::MacOs => {
                let app_root = sibling_subapp(self.host, &self.data_dir)
                    .unwrap_or_else(|| self.data_dir.clone());
                join(self.host, &app_root, &["State", "session.json"])
            }
            HostOs::Linux => {
                let app_root = if self.scope == Scope::System {
                    sibling_subapp(self.host, &self.data_dir)
                        .unwrap_or_else(|| self.data_dir.clone())
                } else {
                    let logs = self.app_logs_dir();
                    logs.parent()
                        .map(Path::to_path_buf)
                        .unwrap_or(logs)
                };
                join(self.host, &app_root, &["session.json"])
            }
        }
    }
}

/// Replaces the `server`/`Server` component of a path with `app`/`App`,
/// keeping the same case convention.
fn sibling_subapp(host: HostOs, path: &Path) -> Option<PathBuf> {
    let separator = host.separator();
    let text = path.to_string_lossy();
    let mut components: Vec<String> = text.split(separator).map(str::to_string).collect();
    let index = components
        .iter()
        .rposition(|part| part.eq_ignore_ascii_case(SERVER_NAME))?;
    let original = components[index].clone();
    components[index] = if original == original.to_ascii_lowercase() {
        APP_SUBAPP.to_ascii_lowercase()
    } else {
        APP_SUBAPP.to_string()
    };
    Some(PathBuf::from(components.join(&separator.to_string())))
}

/// Computes the installed layout without touching the filesystem.
pub fn installed_paths(host: HostOs, scope: Scope, env: &Env) -> AppPaths {
    match host {
        HostOs::Windows => windows_paths(scope, env),
        HostOs::Linux => linux_paths(scope, env),
        HostOs::MacOs => macos_paths(scope, env),
    }
}

/// Computes the all-in-one/portable layout rooted at `root`.
///
/// Directory names are lowercase kebab-case on every OS, matching the layout
/// documented in `docs/INSTALL_LAYOUT.md`.
pub fn portable_paths(root: &Path, host: HostOs) -> AppPaths {
    let root = root.to_path_buf();
    let suffix = host.exe_suffix();
    let site_exists = fs::metadata(join(host, &root, &[SITE_DIR]))
        .map(|meta| meta.is_dir())
        .unwrap_or(false);
    let legacy_site_exists = fs::metadata(join(host, &root, &[LEGACY_SITE_DIR]))
        .map(|meta| meta.is_dir())
        .unwrap_or(false);
    // Prefer the new `site/` directory, fall back to the legacy `public/`.
    let site_dir = if site_exists || !legacy_site_exists {
        join(host, &root, &[SITE_DIR])
    } else {
        join(host, &root, &[LEGACY_SITE_DIR])
    };

    let data_dir = join(host, &root, &["data"]);
    let config_dir = join(host, &data_dir, &[CONFIG_DIR]);
    let database_dir = join(host, &data_dir, &["database"]);
    let data_media = join(host, &data_dir, &["media"]);
    let legacy_media = join(host, &root, &["media"]);
    // New portable installs keep media under `data/media`; old archives that
    // already have a top-level `media/` folder keep using it.
    let media_dir = if legacy_media.is_dir() && !data_media.is_dir() {
        legacy_media
    } else {
        data_media
    };

    AppPaths {
        host,
        scope: Scope::User,
        backend: Backend::Portable,
        portable: true,
        portable_root: Some(root.clone()),
        install_root: root.clone(),
        server_bin_dir: root.clone(),
        server_binary: join(host, &root, &[&format!("{SERVER_BINARY_STEM}{suffix}")]),
        launcher_binary: join(host, &root, &[&format!("{LAUNCHER_BINARY_STEM}{suffix}")]),
        tools_dir: join(host, &root, &["tools"]),
        default_site_dir: site_dir,
        config_dir: config_dir.clone(),
        launcher_config: join(host, &config_dir, &[LAUNCHER_CONFIG_FILE]),
        server_config: join(host, &config_dir, &[SERVER_CONFIG_FILE]),
        data_dir: data_dir.clone(),
        database_dir: database_dir.clone(),
        database_file: join(host, &database_dir, &["wepics.db"]),
        library_exports_dir: join(host, &database_dir, &["libraries"]),
        media_dir,
        site_override_dir: join(host, &data_dir, &[SITE_OVERRIDE_DIR]),
        certificate_dir: join(host, &data_dir, &["certificate"]),
        cache_dir: join(host, &data_dir, &["cache"]),
        logs_dir: join(host, &data_dir, &["logs"]),
        runtime_dir: join(host, &data_dir, &["run"]),
        shim_dir: join(host, &root, &["shims"]),
        applications_dir: None,
        start_menu_dir: None,
        autostart_dir: None,
        uninstall_registration: None,
    }
}

/// Resolves the development layout when the process runs from the repository
/// root: the server crate owns its local `data/`, `site/` and `tools/` folders
/// under `crates/server`.
pub fn dev_server_paths(cwd: &Path, host: HostOs) -> Option<AppPaths> {
    let server_root = cwd.join("crates").join("server");
    if server_root.join(SITE_DIR).is_dir()
        || server_root.join("data").is_dir()
        || server_root.join("tools").is_dir()
    {
        Some(portable_paths(&server_root, host))
    } else {
        None
    }
}

/// Pure installed layout with an explicit backend override. Sandboxed
/// backends keep the same logical paths; their root variables are supplied by
/// the platform package (for example MSIX's redirected `LOCALAPPDATA`).
pub fn installed_paths_with_backend(
    host: HostOs,
    scope: Scope,
    env: &Env,
    backend: Backend,
) -> AppPaths {
    let mut paths = match backend {
        Backend::Portable => {
            let root = env
                .path("WEPICS_PORTABLE_ROOT")
                .or_else(|| {
                    std::env::current_exe()
                        .ok()
                        .and_then(|exe| exe.parent().map(Path::to_path_buf))
                })
                .unwrap_or_else(|| PathBuf::from("."));
            return portable_paths(&root, host);
        }
        Backend::WindowsKnownFolders | Backend::MsixAppx => windows_paths(scope, env),
        Backend::Xdg | Backend::Flatpak | Backend::Snap => {
            if backend == Backend::Snap {
                snap_paths(scope, env)
            } else {
                linux_paths(scope, env)
            }
        }
        Backend::MacLibrary | Backend::MacAppSandbox => macos_paths(scope, env),
    };
    paths.backend = backend;
    paths
}

/// Resolves the layout for a running executable using the current OS,
/// inferring the scope from the executable's location.
pub fn resolve_paths(exe_path: &Path, env: &Env) -> AppPaths {
    let host = HostOs::current();
    let scope = detect_scope(host, env, exe_path);
    resolve_paths_for(host, scope, exe_path, env)
}

/// Resolves one of the two layouts for an explicit host/scope.
///
/// All-in-one markers beside the executable take precedence over OS config
/// locations, exactly like the config discovery order.
pub fn resolve_paths_for(host: HostOs, scope: Scope, exe_path: &Path, env: &Env) -> AppPaths {
    let installed = installed_paths(host, scope, env);
    let exe_dir = exe_path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));

    if is_macos_bundle_exe(host, exe_dir) {
        // A packaged .app uses the OS Library directories for mutable data
        // but reads resources from its bundle.
        return macos_bundle_paths(host, scope, env, exe_dir, installed);
    }

    if detect_portable(host, scope, env, exe_dir, exe_path, &installed) {
        return portable_paths(exe_dir, host);
    }
    installed
}

/// Infers user versus system scope from an executable path.
pub fn detect_scope(host: HostOs, env: &Env, exe_path: &Path) -> Scope {
    let exe_dir = exe_path.parent().unwrap_or(Path::new(""));
    let system = installed_paths(host, Scope::System, env);
    if eq_path(host, exe_dir, &system.server_bin_dir) {
        return Scope::System;
    }
    match host {
        HostOs::Windows => {
            let text = exe_dir.to_string_lossy().to_ascii_lowercase();
            if text.contains(r"\program files\") || text.starts_with(r"c:\program files") {
                Scope::System
            } else {
                Scope::User
            }
        }
        HostOs::Linux => {
            if exe_dir.starts_with("/usr/") || exe_dir.starts_with("/opt/wepics") {
                Scope::System
            } else {
                Scope::User
            }
        }
        HostOs::MacOs => {
            let text = exe_dir.to_string_lossy();
            if text.starts_with("/Applications/") {
                Scope::System
            } else {
                Scope::User
            }
        }
    }
}

fn windows_paths(scope: Scope, env: &Env) -> AppPaths {
    let host = HostOs::Windows;
    let home = env
        .path("USERPROFILE")
        .or_else(|| {
            let drive = env.non_empty("HOMEDRIVE")?;
            let path = env.non_empty("HOMEPATH")?;
            Some(PathBuf::from(format!("{drive}{path}")))
        })
        .or_else(|| env.path("HOME"))
        .unwrap_or_else(|| PathBuf::from(r"C:\Users\Default"));
    let local_app_data = env
        .path("LOCALAPPDATA")
        .unwrap_or_else(|| join(host, &home, &["AppData", "Local"]));
    let roaming_app_data = env
        .path("APPDATA")
        .unwrap_or_else(|| join(host, &home, &["AppData", "Roaming"]));
    let program_files = env
        .path("ProgramFiles")
        .or_else(|| env.path("ProgramFiles(x86)"))
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));
    let program_data = env
        .path("ProgramData")
        .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));

    let (install_root, data_root, config_root, shim_root) = match scope {
        Scope::User => (
            join(host, &local_app_data, &["Programs", APP_NAME]),
            join(host, &local_app_data, &[APP_NAME, SERVER_NAME]),
            join(host, &roaming_app_data, &[APP_NAME, SERVER_NAME, "Configs"]),
            join(host, &local_app_data, &["Programs", APP_NAME, "Shims"]),
        ),
        Scope::System => (
            join(host, &program_files, &[APP_NAME]),
            join(host, &program_data, &[APP_NAME, SERVER_NAME]),
            join(host, &program_data, &[APP_NAME, SERVER_NAME, "Configs"]),
            join(host, &program_files, &[APP_NAME, "Shims"]),
        ),
    };
    let server_bin_dir = join(host, &install_root, &[SERVER_NAME]);
    let config_dir = config_root;
    let data_dir = data_root;
    let database_dir = join(host, &data_dir, &["Database"]);
    let start_menu_dir = match scope {
        Scope::User => join(
            host,
            &roaming_app_data,
            &["Microsoft", "Windows", "Start Menu", "Programs", APP_NAME],
        ),
        Scope::System => join(
            host,
            &program_data,
            &["Microsoft", "Windows", "Start Menu", "Programs", APP_NAME],
        ),
    };
    let autostart_dir = match scope {
        Scope::User => join(
            host,
            &roaming_app_data,
            &["Microsoft", "Windows", "Start Menu", "Programs", "Startup"],
        ),
        Scope::System => join(
            host,
            &program_data,
            &["Microsoft", "Windows", "Start Menu", "Programs", "Startup"],
        ),
    };
    let uninstall_registration = Some(format!(
        r"{}\Software\Microsoft\Windows\CurrentVersion\Uninstall\Wepics.Server",
        match scope {
            Scope::User => "HKCU",
            Scope::System => "HKLM",
        }
    ));

    AppPaths {
        host,
        scope,
        backend: Backend::WindowsKnownFolders,
        portable: false,
        portable_root: None,
        install_root,
        server_bin_dir: server_bin_dir.clone(),
        server_binary: join(host, &server_bin_dir, &["wepics-server.exe"]),
        launcher_binary: join(host, &server_bin_dir, &["wepics-launcher.exe"]),
        tools_dir: join(host, &server_bin_dir, &["Tools"]),
        default_site_dir: join(host, &server_bin_dir, &["Site"]),
        config_dir: config_dir.clone(),
        launcher_config: join(host, &config_dir, &[LAUNCHER_CONFIG_FILE]),
        server_config: join(host, &config_dir, &[SERVER_CONFIG_FILE]),
        data_dir: data_dir.clone(),
        database_dir: database_dir.clone(),
        database_file: join(host, &database_dir, &["wepics.db"]),
        library_exports_dir: join(host, &database_dir, &["Libraries"]),
        media_dir: join(host, &data_dir, &["Media"]),
        site_override_dir: join(host, &data_dir, &["SiteOverride"]),
        certificate_dir: join(host, &data_dir, &["Certificate"]),
        cache_dir: join(host, &data_dir, &["Cache"]),
        logs_dir: join(host, &data_dir, &["Logs"]),
        runtime_dir: join(host, &data_dir, &["Run"]),
        shim_dir: shim_root,
        applications_dir: None,
        start_menu_dir: Some(start_menu_dir),
        autostart_dir: Some(autostart_dir),
        uninstall_registration,
    }
}

fn linux_paths(scope: Scope, env: &Env) -> AppPaths {
    let host = HostOs::Linux;
    let home = env
        .path("HOME")
        .filter(|path| unix_absolute(path))
        .unwrap_or_else(|| PathBuf::from("."));
    match scope {
        Scope::User => {
            let install_root = join(host, &home, &[".local", "opt", "wepics"]);
            let server_bin_dir = join(host, &install_root, &["server"]);
            let config_home = xdg_dir(host, env, "XDG_CONFIG_HOME", &home, &[".config"]);
            let data_home = xdg_dir(host, env, "XDG_DATA_HOME", &home, &[".local", "share"]);
            let cache_home = xdg_dir(host, env, "XDG_CACHE_HOME", &home, &[".cache"]);
            let state_home = xdg_dir(host, env, "XDG_STATE_HOME", &home, &[".local", "state"]);
            let bin_home = env
                .path("XDG_BIN_HOME")
                .filter(|path| unix_absolute(path))
                .unwrap_or_else(|| join(host, &home, &[".local", "bin"]));
            let runtime = env
                .path("XDG_RUNTIME_DIR")
                .filter(|path| unix_absolute(path))
                .map(|path| join(host, &path, &[&APP_NAME.to_ascii_lowercase(), "server"]))
                .unwrap_or_else(|| {
                    join(
                        host,
                        &state_home,
                        &[&APP_NAME.to_ascii_lowercase(), "run", "server"],
                    )
                });
            let config_dir = join(host, &config_home, &["wepics", "server"]);
            let data_dir = join(host, &data_home, &["wepics", "server"]);
            let database_dir = join(host, &data_dir, &["database"]);
            let cache_dir = join(host, &cache_home, &["wepics", "server"]);
            let logs_dir = join(host, &state_home, &["wepics", "server", "logs"]);
            let applications_dir = join(host, &data_home, &["applications"]);
            let autostart_dir = join(host, &config_home, &["autostart"]);

            AppPaths {
                host,
                scope,
                backend: Backend::Xdg,
                portable: false,
                portable_root: None,
                install_root: install_root.clone(),
                server_bin_dir: server_bin_dir.clone(),
                server_binary: join(host, &server_bin_dir, &["wepics-server"]),
                launcher_binary: join(host, &server_bin_dir, &["wepics-launcher"]),
                tools_dir: join(host, &server_bin_dir, &["tools"]),
                default_site_dir: join(host, &server_bin_dir, &["site"]),
                config_dir: config_dir.clone(),
                launcher_config: join(host, &config_dir, &[LAUNCHER_CONFIG_FILE]),
                server_config: join(host, &config_dir, &[SERVER_CONFIG_FILE]),
                data_dir: data_dir.clone(),
                database_dir: database_dir.clone(),
                database_file: join(host, &database_dir, &["wepics.db"]),
                library_exports_dir: join(host, &database_dir, &["libraries"]),
                media_dir: join(host, &data_dir, &["media"]),
                site_override_dir: join(host, &data_dir, &[SITE_OVERRIDE_DIR]),
                certificate_dir: join(host, &data_dir, &["certificate"]),
                cache_dir,
                logs_dir,
                runtime_dir: runtime,
                shim_dir: bin_home,
                applications_dir: Some(applications_dir),
                start_menu_dir: None,
                autostart_dir: Some(autostart_dir),
                uninstall_registration: None,
            }
        }
        Scope::System => {
            let install_root = PathBuf::from("/usr/libexec/wepics");
            let config_dir = PathBuf::from("/etc/wepics");
            let data_dir = PathBuf::from("/var/lib/wepics");
            let database_dir = join(host, &data_dir, &["database"]);
            AppPaths {
                host,
                scope,
                backend: Backend::Xdg,
                portable: false,
                portable_root: None,
                install_root: install_root.clone(),
                server_bin_dir: install_root.clone(),
                server_binary: join(host, &install_root, &["wepics-server"]),
                launcher_binary: join(host, &install_root, &["wepics-launcher"]),
                tools_dir: join(host, &install_root, &["tools"]),
                default_site_dir: PathBuf::from("/usr/share/wepics/site"),
                config_dir: config_dir.clone(),
                launcher_config: join(host, &config_dir, &[LAUNCHER_CONFIG_FILE]),
                server_config: join(host, &config_dir, &[SERVER_CONFIG_FILE]),
                data_dir: data_dir.clone(),
                database_dir: database_dir.clone(),
                database_file: join(host, &database_dir, &["wepics.db"]),
                library_exports_dir: join(host, &database_dir, &["libraries"]),
                media_dir: join(host, &data_dir, &["media"]),
                site_override_dir: join(host, &data_dir, &[SITE_OVERRIDE_DIR]),
                certificate_dir: join(host, &data_dir, &["certificate"]),
                cache_dir: PathBuf::from("/var/cache/wepics/server"),
                logs_dir: PathBuf::from("/var/log/wepics/server"),
                runtime_dir: PathBuf::from("/run/wepics"),
                shim_dir: PathBuf::from("/usr/bin"),
                applications_dir: Some(PathBuf::from("/usr/share/applications")),
                start_menu_dir: None,
                autostart_dir: Some(PathBuf::from("/etc/xdg/autostart")),
                uninstall_registration: None,
            }
        }
    }
}

fn macos_paths(scope: Scope, env: &Env) -> AppPaths {
    let host = HostOs::MacOs;
    let home = env
        .path("HOME")
        .filter(|path| unix_absolute(path))
        .unwrap_or_else(|| PathBuf::from("."));
    match scope {
        Scope::User => {
            let applications = join(host, &home, &["Applications"]);
            let app = join(host, &applications, &["Wepics Server.app"]);
            macos_bundle_paths_with_app(
                host,
                scope,
                env,
                &home,
                applications,
                app,
                Backend::MacLibrary,
            )
        }
        Scope::System => {
            let applications = PathBuf::from("/Applications");
            let app = join(host, &applications, &["Wepics Server.app"]);
            let mut paths = macos_bundle_paths_with_app(
                host,
                scope,
                env,
                &home,
                applications,
                app,
                Backend::MacLibrary,
            );
            // System data lives under /Library, not the user's Library.
            let support = PathBuf::from("/Library/Application Support/Wepics/Server");
            let config_dir = join(host, &support, &["Configs"]);
            let database_dir = join(host, &support, &["Database"]);
            paths.install_root = PathBuf::from("/Applications");
            paths.default_site_dir =
                PathBuf::from("/Applications/Wepics Server.app/Contents/Resources/Site");
            paths.tools_dir =
                PathBuf::from("/Applications/Wepics Server.app/Contents/Helpers/Tools");
            paths.data_dir = support.clone();
            paths.config_dir = config_dir.clone();
            paths.launcher_config = join(host, &config_dir, &[LAUNCHER_CONFIG_FILE]);
            paths.server_config = join(host, &config_dir, &[SERVER_CONFIG_FILE]);
            paths.database_dir = database_dir.clone();
            paths.database_file = join(host, &database_dir, &["wepics.db"]);
            paths.library_exports_dir = join(host, &database_dir, &["Libraries"]);
            paths.media_dir = join(host, &support, &["Media"]);
            paths.site_override_dir = join(host, &support, &["SiteOverride"]);
            paths.certificate_dir = join(host, &support, &["Certificate"]);
            paths.cache_dir = PathBuf::from("/Library/Caches/Wepics/Server");
            paths.logs_dir = PathBuf::from("/Library/Logs/Wepics/Server");
            paths.runtime_dir = PathBuf::from("/private/var/run/wepics");
            paths.shim_dir = PathBuf::from("/usr/local/bin");
            paths.applications_dir = Some(PathBuf::from("/Applications"));
            paths.autostart_dir = Some(PathBuf::from("/Library/LaunchDaemons"));
            paths
        }
    }
}

fn macos_bundle_paths(
    host: HostOs,
    scope: Scope,
    env: &Env,
    exe_dir: &Path,
    installed: AppPaths,
) -> AppPaths {
    // exe_dir = <bundle>/Contents/MacOS
    let bundle = exe_dir
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or_else(|| exe_dir.to_path_buf());
    let contents = join(host, &bundle, &["Contents"]);
    let mut paths = installed;
    paths.backend = Backend::MacLibrary;
    paths.install_root = bundle;
    paths.server_bin_dir = exe_dir.to_path_buf();
    paths.server_binary = join(host, exe_dir, &["wepics-server"]);
    paths.launcher_binary = join(host, exe_dir, &["wepics-launcher"]);
    paths.tools_dir = join(host, &contents, &["Helpers", "Tools"]);
    paths.default_site_dir = join(host, &contents, &["Resources", "Site"]);
    // Ensure environment is still consulted for user vs system data roots.
    if scope == Scope::User {
        let _ = env;
    }
    paths
}

#[allow(clippy::too_many_arguments)]
fn macos_bundle_paths_with_app(
    host: HostOs,
    scope: Scope,
    env: &Env,
    home: &Path,
    applications: PathBuf,
    app: PathBuf,
    backend: Backend,
) -> AppPaths {
    let bin = join(host, &app, &["Contents", "MacOS"]);
    let tools = join(host, &app, &["Contents", "Helpers", "Tools"]);
    let site = join(host, &app, &["Contents", "Resources", "Site"]);
    let support_root = join(
        host,
        home,
        &["Library", "Application Support", APP_NAME, SERVER_NAME],
    );
    let config_dir = join(host, &support_root, &["Configs"]);
    let database_dir = join(host, &support_root, &["Database"]);
    let cache = join(host, home, &["Library", "Caches", APP_NAME, SERVER_NAME]);
    let logs = join(host, home, &["Library", "Logs", APP_NAME, SERVER_NAME]);
    let runtime = env
        .non_empty("TMPDIR")
        .map(|value| PathBuf::from(value.trim_end_matches(['/', '\\'])))
        .filter(|path| unix_absolute(path))
        .map(|tmp| join(host, &tmp, &["WepicsServer"]))
        .unwrap_or_else(|| PathBuf::from("/tmp/WepicsServer"));
    let launch_agents = join(host, home, &["Library", "LaunchAgents"]);
    let bin_dir = join(host, home, &["bin"]);

    AppPaths {
        host,
        scope,
        backend,
        portable: false,
        portable_root: None,
        install_root: app,
        server_bin_dir: bin.clone(),
        server_binary: join(host, &bin, &["wepics-server"]),
        launcher_binary: join(host, &bin, &["wepics-launcher"]),
        tools_dir: tools,
        default_site_dir: site,
        config_dir: config_dir.clone(),
        launcher_config: join(host, &config_dir, &[LAUNCHER_CONFIG_FILE]),
        server_config: join(host, &config_dir, &[SERVER_CONFIG_FILE]),
        data_dir: support_root.clone(),
        database_dir: database_dir.clone(),
        database_file: join(host, &database_dir, &["wepics.db"]),
        library_exports_dir: join(host, &database_dir, &["Libraries"]),
        media_dir: join(host, &support_root, &["Media"]),
        site_override_dir: join(host, &support_root, &["SiteOverride"]),
        certificate_dir: join(host, &support_root, &["Certificate"]),
        cache_dir: cache,
        logs_dir: logs,
        runtime_dir: runtime,
        shim_dir: bin_dir,
        applications_dir: Some(applications),
        start_menu_dir: None,
        autostart_dir: Some(launch_agents),
        uninstall_registration: None,
    }
}

fn snap_paths(scope: Scope, env: &Env) -> AppPaths {
    let host = HostOs::Linux;
    let home = env
        .path("HOME")
        .filter(|path| unix_absolute(path))
        .unwrap_or_else(|| PathBuf::from("."));
    let installed = linux_paths(scope, env);
    if scope == Scope::System {
        return installed;
    }
    let snap_root = env
        .path("SNAP_USER_COMMON")
        .or_else(|| env.path("SNAP_USER_DATA"))
        .or_else(|| env.path("SNAP"))
        .unwrap_or_else(|| join(host, &home, &["snap", "wepics", "current"]));
    let data_dir = join(host, &snap_root, &["data"]);
    let config_dir = join(host, &snap_root, &["config"]);
    let database_dir = join(host, &data_dir, &["database"]);
    let runtime_dir = env
        .path("XDG_RUNTIME_DIR")
        .filter(|path| unix_absolute(path))
        .map(|path| join(host, &path, &["wepics", "server"]))
        .unwrap_or_else(|| join(host, &snap_root, &["run"]));

    AppPaths {
        host,
        scope,
        backend: Backend::Snap,
        portable: false,
        portable_root: None,
        install_root: env
            .path("SNAP")
            .unwrap_or_else(|| PathBuf::from("/snap/wepics/current")),
        server_bin_dir: installed.server_bin_dir,
        server_binary: installed.server_binary,
        launcher_binary: installed.launcher_binary,
        tools_dir: installed.tools_dir,
        default_site_dir: installed.default_site_dir,
        config_dir: config_dir.clone(),
        launcher_config: join(host, &config_dir, &[LAUNCHER_CONFIG_FILE]),
        server_config: join(host, &config_dir, &[SERVER_CONFIG_FILE]),
        data_dir: data_dir.clone(),
        database_dir: database_dir.clone(),
        database_file: join(host, &database_dir, &["wepics.db"]),
        library_exports_dir: join(host, &database_dir, &["libraries"]),
        media_dir: join(host, &data_dir, &["media"]),
        site_override_dir: join(host, &data_dir, &[SITE_OVERRIDE_DIR]),
        certificate_dir: join(host, &data_dir, &["certificate"]),
        cache_dir: join(host, &snap_root, &["cache"]),
        logs_dir: join(host, &snap_root, &["logs"]),
        runtime_dir,
        shim_dir: join(host, &snap_root, &["bin"]),
        applications_dir: None,
        start_menu_dir: None,
        autostart_dir: None,
        uninstall_registration: None,
    }
}

fn detect_portable(
    host: HostOs,
    _scope: Scope,
    _env: &Env,
    exe_dir: &Path,
    exe_path: &Path,
    installed: &AppPaths,
) -> bool {
    if eq_path(host, exe_dir, &installed.server_bin_dir) {
        return false;
    }

    // Explicit all-in-one config markers.
    let marker_candidates = [
        join(host, exe_dir, &["data", CONFIG_DIR, LAUNCHER_CONFIG_FILE]),
        join(host, exe_dir, &["data", CONFIG_DIR, SERVER_CONFIG_FILE]),
        join(
            host,
            exe_dir,
            &["data", CONFIG_DIR, LEGACY_SERVER_CONFIG_FILE],
        ),
        join(host, exe_dir, &[LAUNCHER_CONFIG_FILE]),
    ];
    if marker_candidates.iter().any(|path| path.is_file()) {
        return true;
    }

    let suffix = host.exe_suffix();
    let has_server = join(host, exe_dir, &[&format!("{SERVER_BINARY_STEM}{suffix}")]).is_file()
        || join(host, exe_dir, &[&format!("{LAUNCHER_BINARY_STEM}{suffix}")]).is_file()
        || join(
            host,
            exe_dir,
            &[&format!("{LEGACY_LAUNCHER_BINARY_STEM}{suffix}")],
        )
        .is_file()
        || exe_path
            .file_name()
            .and_then(|name| name.to_str())
            .map(|name| name.starts_with("wepics"))
            .unwrap_or(false);
    if !has_server {
        return false;
    }

    let has_site = join(host, exe_dir, &[SITE_DIR]).is_dir()
        || join(host, exe_dir, &[LEGACY_SITE_DIR]).is_dir();
    let has_tools_or_data = join(host, exe_dir, &["tools"]).is_dir()
        || join(host, exe_dir, &["shims"]).is_dir()
        || join(host, exe_dir, &["data"]).is_dir();
    has_site || has_tools_or_data
}

fn macos_bundle_exe(host: HostOs, exe_dir: &Path) -> bool {
    host == HostOs::MacOs
        && exe_dir.file_name().and_then(|name| name.to_str()) == Some("MacOS")
        && exe_dir
            .parent()
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            == Some("Contents")
}

fn is_macos_bundle_exe(host: HostOs, exe_dir: &Path) -> bool {
    macos_bundle_exe(host, exe_dir)
}

fn xdg_dir(host: HostOs, env: &Env, variable: &str, home: &Path, fallback: &[&str]) -> PathBuf {
    if let Some(value) = env.path(variable)
        && unix_absolute(&value)
    {
        return value;
    }
    join(host, home, fallback)
}

fn unix_absolute(path: &Path) -> bool {
    path.to_string_lossy().starts_with('/')
}

/// Joins path components using the syntax of `host`, so Windows fixtures look
/// right even when the tests run on a Unix host.
fn join(host: HostOs, base: &Path, parts: &[&str]) -> PathBuf {
    let mut value = base.to_string_lossy().into_owned();
    for part in parts {
        if !value.is_empty() && !value.ends_with(['/', '\\']) {
            value.push(host.separator());
        }
        let trimmed = part.trim_start_matches(['/', '\\']);
        value.push_str(trimmed);
    }
    PathBuf::from(value)
}

fn eq_path(host: HostOs, left: &Path, right: &Path) -> bool {
    if host == HostOs::Windows {
        left.to_string_lossy()
            .eq_ignore_ascii_case(&right.to_string_lossy())
    } else {
        left == right
    }
}

/// Environment variable name for the launcher config override.
pub const LAUNCHER_CONFIG_ENV: &str = "WEPICS_LAUNCHER_CONFIG";

/// Returns the launcher config to read (if any) and where to write changes.
///
/// Discovery order:
/// 1. `WEPICS_LAUNCHER_CONFIG`
/// 2. `<portable>/data/config/launcher.toml`
/// 3. legacy `<portable>/launcher.toml`
/// 4. OS config path
pub fn discover_launcher_config(paths: &AppPaths, env: &Env) -> (Option<PathBuf>, PathBuf) {
    if let Some(explicit) = env.path(LAUNCHER_CONFIG_ENV) {
        return (Some(explicit.clone()), explicit);
    }
    if paths.portable {
        if paths.launcher_config.is_file() {
            return (
                Some(paths.launcher_config.clone()),
                paths.launcher_config.clone(),
            );
        }
        if let Some(legacy) = paths.legacy_launcher_config()
            && legacy.is_file()
        {
            return (Some(legacy.clone()), legacy);
        }
        return (None, paths.launcher_config.clone());
    }
    let read = paths
        .launcher_config
        .is_file()
        .then(|| paths.launcher_config.clone());
    (read, paths.launcher_config.clone())
}

/// Returns the server config to read (if any) and where to create it.
///
/// Discovery order:
/// 1. explicit `--path-config` / `PATH_CONFIG` (handled by the caller)
/// 2. all-in-one `<portable>/data/config/server.toml`
/// 3. legacy `<portable>/data/config/config.toml`
/// 4. OS `server.toml` then legacy `config.toml`
pub fn discover_server_config(paths: &AppPaths) -> (Option<PathBuf>, PathBuf) {
    if paths.portable {
        if paths.server_config.is_file() {
            return (
                Some(paths.server_config.clone()),
                paths.server_config.clone(),
            );
        }
        if let Some(legacy) = paths.legacy_server_config()
            && legacy.is_file()
        {
            return (Some(legacy.clone()), legacy);
        }
        return (None, paths.server_config.clone());
    }
    if paths.server_config.is_file() {
        return (
            Some(paths.server_config.clone()),
            paths.server_config.clone(),
        );
    }
    if let Some(dir) = paths.server_config.parent() {
        let legacy = dir.join(LEGACY_SERVER_CONFIG_FILE);
        if legacy.is_file() {
            return (Some(legacy.clone()), legacy);
        }
    }
    (None, paths.server_config.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> Env {
        Env::from_map(pairs.iter().copied())
    }

    #[test]
    fn windows_user_layout() {
        let e = env(&[
            ("LOCALAPPDATA", r"C:\Users\alice\AppData\Local"),
            ("APPDATA", r"C:\Users\alice\AppData\Roaming"),
        ]);
        let p = installed_paths(HostOs::Windows, Scope::User, &e);
        assert_eq!(p.backend, Backend::WindowsKnownFolders);
        assert_eq!(
            p.server_bin_dir,
            PathBuf::from(r"C:\Users\alice\AppData\Local\Programs\Wepics\Server")
        );
        assert_eq!(
            p.launcher_config,
            PathBuf::from(r"C:\Users\alice\AppData\Roaming\Wepics\Server\Configs\launcher.toml")
        );
        assert_eq!(
            p.data_dir,
            PathBuf::from(r"C:\Users\alice\AppData\Local\Wepics\Server")
        );
        assert_eq!(
            p.media_dir,
            PathBuf::from(r"C:\Users\alice\AppData\Local\Wepics\Server\Media")
        );
        assert_eq!(
            p.site_override_dir,
            PathBuf::from(r"C:\Users\alice\AppData\Local\Wepics\Server\SiteOverride")
        );
        assert_eq!(
            p.shim_dir,
            PathBuf::from(r"C:\Users\alice\AppData\Local\Programs\Wepics\Shims")
        );
        assert_eq!(
            p.app_config(),
            PathBuf::from(r"C:\Users\alice\AppData\Roaming\Wepics\App\Configs\app.toml")
        );
        assert_eq!(
            p.app_logs_dir(),
            PathBuf::from(r"C:\Users\alice\AppData\Local\Wepics\App\Logs")
        );
        assert_eq!(
            p.app_session_file(),
            PathBuf::from(r"C:\Users\alice\AppData\Local\Wepics\App\State\session.json")
        );
        assert!(p.uninstall_registration.unwrap().starts_with("HKCU\\"));
    }

    #[test]
    fn windows_system_layout() {
        let e = env(&[
            ("ProgramFiles", r"C:\Program Files"),
            ("ProgramData", r"C:\ProgramData"),
        ]);
        let p = installed_paths(HostOs::Windows, Scope::System, &e);
        assert_eq!(
            p.server_bin_dir,
            PathBuf::from(r"C:\Program Files\Wepics\Server")
        );
        assert_eq!(
            p.config_dir,
            PathBuf::from(r"C:\ProgramData\Wepics\Server\Configs")
        );
        assert_eq!(p.data_dir, PathBuf::from(r"C:\ProgramData\Wepics\Server"));
        assert_eq!(p.shim_dir, PathBuf::from(r"C:\Program Files\Wepics\Shims"));
        assert!(p.uninstall_registration.unwrap().starts_with("HKLM\\"));
    }

    #[test]
    fn linux_user_layout_and_xdg_overrides() {
        let e = env(&[
            ("HOME", "/home/alice"),
            ("XDG_CONFIG_HOME", "/tmp/cfg"),
            ("XDG_DATA_HOME", "/tmp/data"),
            ("XDG_CACHE_HOME", "/tmp/cache"),
            ("XDG_STATE_HOME", "/tmp/state"),
            ("XDG_RUNTIME_DIR", "/run/user/1000"),
            ("XDG_BIN_HOME", "/tmp/bin"),
        ]);
        let p = installed_paths(HostOs::Linux, Scope::User, &e);
        assert_eq!(p.backend, Backend::Xdg);
        assert_eq!(
            p.install_root,
            PathBuf::from("/home/alice/.local/opt/wepics")
        );
        assert_eq!(
            p.server_bin_dir,
            PathBuf::from("/home/alice/.local/opt/wepics/server")
        );
        assert_eq!(
            p.default_site_dir,
            PathBuf::from("/home/alice/.local/opt/wepics/server/site")
        );
        assert_eq!(p.config_dir, PathBuf::from("/tmp/cfg/wepics/server"));
        assert_eq!(p.data_dir, PathBuf::from("/tmp/data/wepics/server"));
        assert_eq!(p.media_dir, PathBuf::from("/tmp/data/wepics/server/media"));
        assert_eq!(p.cache_dir, PathBuf::from("/tmp/cache/wepics/server"));
        assert_eq!(p.logs_dir, PathBuf::from("/tmp/state/wepics/server/logs"));
        assert_eq!(p.runtime_dir, PathBuf::from("/run/user/1000/wepics/server"));
        assert_eq!(p.shim_dir, PathBuf::from("/tmp/bin"));
        assert_eq!(
            p.app_config(),
            PathBuf::from("/tmp/cfg/wepics/app/app.toml")
        );
        assert_eq!(
            p.app_logs_dir(),
            PathBuf::from("/tmp/state/wepics/app/logs")
        );
        assert_eq!(
            p.app_session_file(),
            PathBuf::from("/tmp/state/wepics/app/session.json")
        );
    }

    #[test]
    fn linux_ignores_relative_xdg_variables() {
        let e = env(&[
            ("HOME", "/home/alice"),
            ("XDG_CONFIG_HOME", "relative/config"),
            ("XDG_DATA_HOME", "relative/data"),
            ("XDG_CACHE_HOME", "relative/cache"),
            ("XDG_STATE_HOME", "relative/state"),
            ("XDG_RUNTIME_DIR", "relative/run"),
            ("XDG_BIN_HOME", "relative/bin"),
        ]);
        let p = installed_paths(HostOs::Linux, Scope::User, &e);
        assert_eq!(
            p.config_dir,
            PathBuf::from("/home/alice/.config/wepics/server")
        );
        assert_eq!(
            p.data_dir,
            PathBuf::from("/home/alice/.local/share/wepics/server")
        );
        assert_eq!(
            p.cache_dir,
            PathBuf::from("/home/alice/.cache/wepics/server")
        );
        assert_eq!(
            p.logs_dir,
            PathBuf::from("/home/alice/.local/state/wepics/server/logs")
        );
        assert_eq!(
            p.app_session_file(),
            PathBuf::from("/home/alice/.local/state/wepics/app/session.json")
        );
        assert_eq!(
            p.runtime_dir,
            PathBuf::from("/home/alice/.local/state/wepics/run/server")
        );
        assert_eq!(p.shim_dir, PathBuf::from("/home/alice/.local/bin"));
    }

    #[test]
    fn linux_system_layout() {
        let p = installed_paths(HostOs::Linux, Scope::System, &env(&[]));
        assert_eq!(p.server_bin_dir, PathBuf::from("/usr/libexec/wepics"));
        assert_eq!(p.default_site_dir, PathBuf::from("/usr/share/wepics/site"));
        assert_eq!(p.config_dir, PathBuf::from("/etc/wepics"));
        assert_eq!(p.data_dir, PathBuf::from("/var/lib/wepics"));
        assert_eq!(p.cache_dir, PathBuf::from("/var/cache/wepics/server"));
        assert_eq!(p.logs_dir, PathBuf::from("/var/log/wepics/server"));
        assert_eq!(p.runtime_dir, PathBuf::from("/run/wepics"));
    }

    #[test]
    fn macos_user_layout() {
        let e = env(&[("HOME", "/Users/alice"), ("TMPDIR", "/var/folders/aa/T/")]);
        let p = installed_paths(HostOs::MacOs, Scope::User, &e);
        assert_eq!(p.backend, Backend::MacLibrary);
        assert_eq!(
            p.install_root,
            PathBuf::from("/Users/alice/Applications/Wepics Server.app")
        );
        assert_eq!(
            p.server_bin_dir,
            PathBuf::from("/Users/alice/Applications/Wepics Server.app/Contents/MacOS")
        );
        assert_eq!(
            p.default_site_dir,
            PathBuf::from("/Users/alice/Applications/Wepics Server.app/Contents/Resources/Site")
        );
        assert_eq!(
            p.tools_dir,
            PathBuf::from("/Users/alice/Applications/Wepics Server.app/Contents/Helpers/Tools")
        );
        assert_eq!(
            p.config_dir,
            PathBuf::from("/Users/alice/Library/Application Support/Wepics/Server/Configs")
        );
        assert_eq!(
            p.cache_dir,
            PathBuf::from("/Users/alice/Library/Caches/Wepics/Server")
        );
        assert_eq!(
            p.logs_dir,
            PathBuf::from("/Users/alice/Library/Logs/Wepics/Server")
        );
        assert_eq!(
            p.runtime_dir,
            PathBuf::from("/var/folders/aa/T/WepicsServer")
        );
        assert_eq!(
            p.app_session_file(),
            PathBuf::from(
                "/Users/alice/Library/Application Support/Wepics/App/State/session.json"
            )
        );
    }

    #[test]
    fn macos_system_layout() {
        let p = installed_paths(HostOs::MacOs, Scope::System, &env(&[]));
        assert_eq!(
            p.server_bin_dir,
            PathBuf::from("/Applications/Wepics Server.app/Contents/MacOS")
        );
        assert_eq!(
            p.default_site_dir,
            PathBuf::from("/Applications/Wepics Server.app/Contents/Resources/Site")
        );
        assert_eq!(
            p.config_dir,
            PathBuf::from("/Library/Application Support/Wepics/Server/Configs")
        );
        assert_eq!(p.cache_dir, PathBuf::from("/Library/Caches/Wepics/Server"));
        assert_eq!(p.logs_dir, PathBuf::from("/Library/Logs/Wepics/Server"));
        assert_eq!(p.runtime_dir, PathBuf::from("/private/var/run/wepics"));
    }

    #[test]
    fn portable_layout_uses_lowercase_names_on_every_host() {
        let dir = tempfile::tempdir().unwrap();
        for host in [HostOs::Windows, HostOs::Linux, HostOs::MacOs] {
            let p = portable_paths(dir.path(), host);
            let sep = host.separator();
            let suffix = host.exe_suffix();
            assert!(p.portable);
            let server = p.server_binary.to_string_lossy();
            assert!(
                server.ends_with(&format!("{sep}wepics-server{suffix}")),
                "{server}"
            );
            let launcher = p.launcher_binary.to_string_lossy();
            assert!(
                launcher.ends_with(&format!("{sep}wepics-launcher{suffix}")),
                "{launcher}"
            );
            for (path, tail) in [
                (&p.config_dir, vec!["data", "config"]),
                (&p.server_config, vec!["data", "config", "server.toml"]),
                (&p.shim_dir, vec!["shims"]),
                (&p.cache_dir, vec!["data", "cache"]),
                (&p.site_override_dir, vec!["data", "site-override"]),
            ] {
                let tail = tail.join(&sep.to_string());
                let value = path.to_string_lossy();
                assert!(
                    value.ends_with(&format!("{sep}{tail}")),
                    "{value} should end with {tail}"
                );
            }
            assert_eq!(
                p.app_session_file(),
                join(host, dir.path(), &["data", "app", "session.json"])
            );
        }
    }

    #[test]
    fn portable_keeps_legacy_public_and_media_when_present() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("public")).unwrap();
        fs::create_dir_all(dir.path().join("media")).unwrap();
        let p = portable_paths(dir.path(), HostOs::Linux);
        assert!(p.default_site_dir.ends_with("public"));
        assert!(p.media_dir.ends_with("media"));
        assert_eq!(p.media_dir, dir.path().join("media"));
    }

    #[test]
    fn portable_new_site_and_data_media_win() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("site")).unwrap();
        fs::create_dir_all(dir.path().join("public")).unwrap();
        fs::create_dir_all(dir.path().join("media")).unwrap();
        fs::create_dir_all(dir.path().join("data").join("media")).unwrap();
        let p = portable_paths(dir.path(), HostOs::Linux);
        assert!(p.default_site_dir.ends_with("site"));
        assert!(p.media_dir.ends_with("data/media"));
    }

    #[test]
    fn resolve_paths_prefers_portable_markers() {
        let dir = tempfile::tempdir().unwrap();
        let exe_dir = dir.path().join("wepics");
        fs::create_dir_all(exe_dir.join("data").join("config")).unwrap();
        fs::write(
            exe_dir.join("data").join("config").join("launcher.toml"),
            "",
        )
        .unwrap();
        let exe = exe_dir.join("wepics-server");
        let e = env(&[("HOME", "/home/alice")]);
        let p = resolve_paths_for(HostOs::Linux, Scope::User, &exe, &e);
        assert!(p.portable);
        assert_eq!(p.portable_root.as_deref(), Some(exe_dir.as_path()));
    }

    #[test]
    fn resolve_paths_uses_os_layout_without_portable_markers() {
        let dir = tempfile::tempdir().unwrap();
        let exe_dir = dir.path().join("usr/libexec/wepics");
        fs::create_dir_all(&exe_dir).unwrap();
        let exe = exe_dir.join("wepics-server");
        let e = env(&[("HOME", "/home/alice")]);
        let p = resolve_paths_for(HostOs::Linux, Scope::User, &exe, &e);
        assert!(!p.portable);
        assert_eq!(
            p.data_dir,
            PathBuf::from("/home/alice/.local/share/wepics/server")
        );
    }

    #[test]
    fn launcher_config_discovery_prefers_new_and_reads_legacy() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = portable_paths(dir.path(), HostOs::Linux);
        let e = Env::new();
        let (read, write) = discover_launcher_config(&p, &e);
        assert_eq!(read, None);
        assert_eq!(write, p.launcher_config);

        let legacy = dir.path().join("launcher.toml");
        fs::write(&legacy, "").unwrap();
        let (read, write) = discover_launcher_config(&p, &e);
        assert_eq!(read, Some(legacy.clone()));
        assert_eq!(write, legacy);

        fs::create_dir_all(p.launcher_config.parent().unwrap()).unwrap();
        fs::write(&p.launcher_config, "").unwrap();
        let (read, write) = discover_launcher_config(&p, &e);
        assert_eq!(read, Some(p.launcher_config.clone()));
        assert_eq!(write, p.launcher_config);
        let _ = &mut p;
    }

    #[test]
    fn server_config_discovery_reads_legacy_config_toml() {
        let dir = tempfile::tempdir().unwrap();
        let p = portable_paths(dir.path(), HostOs::Linux);
        let legacy = dir.path().join("data/config/config.toml");
        fs::create_dir_all(legacy.parent().unwrap()).unwrap();
        fs::write(&legacy, "").unwrap();
        let (read, write) = discover_server_config(&p);
        assert_eq!(read, Some(legacy.clone()));
        assert_eq!(write, legacy);
    }

    #[test]
    fn sandbox_backends_keep_the_same_shape() {
        let e = env(&[
            ("HOME", "/home/alice"),
            ("SNAP", "/snap/wepics/current"),
            ("SNAP_USER_COMMON", "/home/alice/snap/wepics/common"),
            ("LOCALAPPDATA", r"C:\Users\alice\AppData\Local"),
            ("APPDATA", r"C:\Users\alice\AppData\Roaming"),
        ]);
        let flatpak =
            installed_paths_with_backend(HostOs::Linux, Scope::User, &e, Backend::Flatpak);
        assert_eq!(flatpak.backend, Backend::Flatpak);
        assert!(flatpak.backend.is_sandboxed());
        assert_eq!(
            flatpak.data_dir,
            PathBuf::from("/home/alice/.local/share/wepics/server")
        );

        let snap = installed_paths_with_backend(HostOs::Linux, Scope::User, &e, Backend::Snap);
        assert_eq!(snap.backend, Backend::Snap);
        assert_eq!(
            snap.data_dir,
            PathBuf::from("/home/alice/snap/wepics/common/data")
        );

        let msix =
            installed_paths_with_backend(HostOs::Windows, Scope::User, &e, Backend::MsixAppx);
        assert_eq!(msix.backend, Backend::MsixAppx);
        assert!(
            msix.data_dir.to_string_lossy().ends_with("Wepics/Server")
                || msix.data_dir.to_string_lossy().ends_with(r"Wepics\Server")
        );
    }
}
