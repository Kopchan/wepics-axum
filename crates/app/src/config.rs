//! Layered configuration for the desktop app.
//!
//! Values are layered, from lowest to highest priority:
//!
//! 1. `app.toml` (created with documented defaults when missing),
//! 2. environment variables (`APP_MODE`, `SERVER_URL`, `PATH_LOGS`, `LOG_*`),
//! 3. command-line flags (`--app-mode`, `--server-url`, `--path-logs`, ...).
//!
//! The file lives beside the server's `server.toml` in `Wepics/App/Configs`
//! and the default logs directory is `Wepics/App/Logs`; portable installations
//! share `<root>/data/config` and `<root>/data/logs`.

use std::error::Error;
use std::fmt::Display;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use serde::Deserialize;

use crate::logging::config::{self as log, LogConfig, LogOverrides};
use wepics_paths::{
    AppPaths, Env, HostOs, Scope, detect_scope, installed_paths, portable_paths, resolve_paths_for,
};

pub(crate) const DEFAULT_HTTP_PORT: u16 = 33680;
pub(crate) const DEFAULT_REMOTE_URL: &str = "https://localhost:33643";
pub(crate) const DEFAULT_ALBUM: &str = "good";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AppMode {
    /// Local server over IPC only; no HTTP fallback.
    Local,
    /// Remote server over REST/HTTPS.
    Remote,
}

impl AppMode {
    pub(crate) fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "local" | "ipc" => Ok(Self::Local),
            "remote" | "rest" | "https" | "http" => Ok(Self::Remote),
            other => Err(format!(
                "unknown app.mode `{other}`; expected `local` or `remote`"
            )),
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct AppSettings {
    pub(crate) mode: AppMode,
    pub(crate) album: String,
}

#[derive(Debug, Clone)]
pub(crate) struct ServerConfig {
    pub(crate) http_port: u16,
    pub(crate) url: String,
    pub(crate) video_url: String,
    pub(crate) insecure: bool,
    pub(crate) endpoint: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct PathConfig {
    pub(crate) config: PathBuf,
    pub(crate) logs: PathBuf,
    pub(crate) runtime: PathBuf,
    pub(crate) session: PathBuf,
}

#[derive(Debug, Clone)]
pub(crate) struct AppConfig {
    pub(crate) app: AppSettings,
    pub(crate) server: ServerConfig,
    pub(crate) path: PathConfig,
    pub(crate) log: LogConfig,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct FileOverrides {
    app: AppOverrides,
    server: ServerOverrides,
    path: PathOverrides,
    log: LogOverrides,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct AppOverrides {
    mode: Option<String>,
    album: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct ServerOverrides {
    http_port: Option<u32>,
    url: Option<String>,
    video_url: Option<String>,
    insecure: Option<bool>,
    endpoint: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct PathOverrides {
    config: Option<PathBuf>,
    logs: Option<PathBuf>,
    runtime: Option<PathBuf>,
    session: Option<PathBuf>,
}

impl FileOverrides {
    fn overlay(&mut self, higher: Self) {
        overlay(&mut self.app.mode, higher.app.mode);
        overlay(&mut self.app.album, higher.app.album);
        overlay(&mut self.server.http_port, higher.server.http_port);
        overlay(&mut self.server.url, higher.server.url);
        overlay(&mut self.server.video_url, higher.server.video_url);
        overlay(&mut self.server.insecure, higher.server.insecure);
        overlay(&mut self.server.endpoint, higher.server.endpoint);
        overlay(&mut self.path.config, higher.path.config);
        overlay(&mut self.path.logs, higher.path.logs);
        overlay(&mut self.path.runtime, higher.path.runtime);
        overlay(&mut self.path.session, higher.path.session);
        self.log.overlay(higher.log);
    }
}

fn overlay<T>(lower: &mut Option<T>, higher: Option<T>) {
    if higher.is_some() {
        *lower = higher;
    }
}

/// Loads `app.toml`, then the environment, then the command line.
pub(crate) fn load() -> Result<AppConfig, Box<dyn Error>> {
    let cli = parse_cli()?;
    let env = env_overrides()?;
    let process_env = Env::current();
    let host = HostOs::current();
    let exe = std::env::current_exe().ok();
    let paths = runtime_paths(exe.as_deref(), &process_env, host);
    let base = paths
        .portable_root
        .clone()
        .unwrap_or_else(|| paths.app_dir());

    let config_override = cli.path.config.clone().or_else(|| env.path.config.clone());
    let config_path = match config_override {
        Some(path) if path.as_os_str().is_empty() => {
            return Err("path.config must not be empty".into());
        }
        Some(path) => log::resolve_path(&base, path),
        None => paths.app_config(),
    };

    ensure_config_file(&config_path)?;
    let mut merged = read_config(&config_path)?;
    merged.overlay(env);
    merged.overlay(cli);
    merged.path.config = Some(config_path.clone());

    resolve(merged, &base, &paths)
}

fn resolve(
    overrides: FileOverrides,
    base: &Path,
    paths: &AppPaths,
) -> Result<AppConfig, Box<dyn Error>> {
    let mode = match non_empty_string("app.mode", overrides.app.mode)? {
        Some(value) => AppMode::parse(&value)?,
        None => AppMode::Local,
    };
    let album = match non_empty_string("app.album", overrides.app.album)? {
        Some(value) => value.trim_matches('/').to_string(),
        None => DEFAULT_ALBUM.to_string(),
    };
    if album.is_empty() {
        return Err("app.album must not be empty".into());
    }

    let http_port = match overrides.server.http_port {
        Some(port) if (1..=u16::MAX as u32).contains(&port) => port as u16,
        Some(port) => return Err(format!("server.http_port {port} is out of range").into()),
        None => DEFAULT_HTTP_PORT,
    };
    let url = match non_empty_string("server.url", overrides.server.url)? {
        Some(value) => trim_base_url(&value),
        None => DEFAULT_REMOTE_URL.to_string(),
    };
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(format!("server.url `{url}` must start with http:// or https://").into());
    }
    let video_url = match non_empty_string("server.video_url", overrides.server.video_url)? {
        Some(value) => {
            let value = trim_base_url(&value);
            if !(value.starts_with("http://") || value.starts_with("https://")) {
                return Err(format!(
                    "server.video_url `{value}` must start with http:// or https://"
                )
                .into());
            }
            value
        }
        None => url.clone(),
    };
    let endpoint = non_empty_string("server.endpoint", overrides.server.endpoint)?
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());

    let logs = match non_empty_path("path.logs", overrides.path.logs)? {
        Some(path) => log::resolve_path(base, path),
        None => paths.app_logs_dir(),
    };
    let runtime = match non_empty_path("path.runtime", overrides.path.runtime)? {
        Some(path) => log::resolve_path(base, path),
        None => paths.runtime_dir.clone(),
    };
    let session = match non_empty_path("path.session", overrides.path.session)? {
        Some(path) => log::resolve_path(base, path),
        None => paths.app_session_file(),
    };

    let log = overrides.log.resolve(base, &logs)?;

    let config = match overrides.path.config {
        Some(path) => log::resolve_path(base, path),
        None => paths.app_config(),
    };

    Ok(AppConfig {
        app: AppSettings { mode, album },
        server: ServerConfig {
            http_port,
            url,
            video_url,
            insecure: overrides.server.insecure.unwrap_or(false),
            endpoint,
        },
        path: PathConfig {
            config,
            logs,
            runtime,
            session,
        },
        log,
    })
}

fn trim_base_url(value: &str) -> String {
    value.trim().trim_end_matches('/').to_string()
}

fn non_empty_string(key: &str, value: Option<String>) -> Result<Option<String>, Box<dyn Error>> {
    match value {
        Some(value) if value.trim().is_empty() => Err(format!("{key} must not be empty").into()),
        Some(value) => Ok(Some(value.trim().to_string())),
        None => Ok(None),
    }
}

fn non_empty_path(key: &str, value: Option<PathBuf>) -> Result<Option<PathBuf>, Box<dyn Error>> {
    match value {
        Some(path) if path.as_os_str().is_empty() => Err(format!("{key} must not be empty").into()),
        other => Ok(other),
    }
}

fn runtime_paths(exe: Option<&Path>, env: &Env, host: HostOs) -> AppPaths {
    let paths = match exe {
        Some(exe) => {
            let scope = detect_scope(host, env, exe);
            resolve_paths_for(host, scope, exe, env)
        }
        None => installed_paths(host, Scope::User, env),
    };
    if !paths.portable {
        let exe_dir = exe.and_then(Path::parent);
        let installed_exe =
            exe_dir.is_some_and(|dir| dir == paths.server_bin_dir || dir == paths.app_dir());
        if !installed_exe
            && let Ok(cwd) = std::env::current_dir()
        {
            if let Some(paths) = wepics_paths::dev_server_paths(&cwd, host) {
                return paths;
            }
            if cwd.join(wepics_paths::SITE_DIR).is_dir()
                || cwd.join(wepics_paths::LEGACY_SITE_DIR).is_dir()
            {
                return portable_paths(&cwd, host);
            }
        }
    }
    paths
}

fn ensure_config_file(path: &Path) -> Result<(), Box<dyn Error>> {
    if path.is_file() {
        return Ok(());
    }

    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }

    let mut file = match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => return Ok(()),
        Err(err) => return Err(format!("cannot create `{}`: {err}", path.display()).into()),
    };

    file.write_all(default_config(path).as_bytes())?;
    Ok(())
}

fn read_config(path: &Path) -> Result<FileOverrides, Box<dyn Error>> {
    let text = fs::read_to_string(path)
        .map_err(|err| format!("cannot read `{}`: {err}", path.display()))?;

    toml::from_str(&text)
        .map_err(|err| format!("invalid configuration in `{}`: {err}", path.display()).into())
}

fn default_config(path: &Path) -> String {
    format!(
        r#"# Wepics App configuration.
# Priority: this file < environment < command line.
# Every key has the same name in all three layers, uppercased and joined by
# underscores for the environment, dashed for the command line:
#   server.http_port -> SERVER_HTTP_PORT -> --server-http-port

[app]
# local  = local Wepics server over named pipe / Unix socket only (no HTTP)
# remote = remote Wepics server over REST/HTTPS
mode = "local"
album = "good"

[server]
# Local mode uses the IPC endpoint derived from the server HTTP port.
http_port = {http_port}
# endpoint = "\\.\pipe\wepics-server-{http_port}"  # explicit IPC endpoint
# Remote mode:
url = "{url}"
# video_url = "{url}"
insecure = false

[path]
# This file: {config}; its location is set by --path-config / PATH_CONFIG.
# Relative paths resolve against the application root; installed layouts use
# absolute OS defaults from the shared path resolver.
# logs = "{logs}"
# runtime = "{runtime}"  # server runtime directory for the Unix socket
# session = "{session}"  # open tabs/windows and view preferences

{log}"#,
        http_port = DEFAULT_HTTP_PORT,
        url = DEFAULT_REMOTE_URL,
        config = path.display(),
        logs = "data/logs",
        runtime = "data/run",
        session = "data/app/session.json",
        log = log::DEFAULT_TOML,
    )
}

fn env_overrides() -> Result<FileOverrides, Box<dyn Error>> {
    let mode = match env_string("APP_MODE") {
        Some(value) => Some(value),
        None => legacy_mode_env()?,
    };
    let insecure = match env_bool("SERVER_INSECURE")? {
        Some(value) => Some(value),
        None => env_bool("WEPICS_INSECURE")?,
    };
    let http_port = env_number("SERVER_HTTP_PORT")?.or(match env_string("WEPICS_HTTP_PORT") {
        Some(value) => Some(parse_port(&value)?),
        None => None,
    });

    Ok(FileOverrides {
        app: AppOverrides {
            mode,
            album: env_string("APP_ALBUM").or_else(|| env_string("WEPICS_ALBUM")),
        },
        server: ServerOverrides {
            http_port,
            url: env_string("SERVER_URL").or_else(|| env_string("WEPICS_URL")),
            video_url: env_string("SERVER_VIDEO_URL").or_else(|| env_string("WEPICS_VIDEO_URL")),
            insecure,
            endpoint: env_string("SERVER_ENDPOINT")
                .or_else(|| env_string(wepics_protocol::ENDPOINT_ENV)),
        },
        path: PathOverrides {
            config: env_path("PATH_CONFIG"),
            logs: env_path("PATH_LOGS"),
            runtime: env_path("PATH_RUNTIME"),
            session: env_path("PATH_SESSION"),
        },
        log: log::env_overrides()?,
    })
}

/// Whether the user explicitly requested an initial album (env or CLI).
/// An explicit album overrides a restored session on startup.
pub(crate) fn album_overridden() -> bool {
    let env = Env::current();
    env.non_empty("APP_ALBUM").is_some()
        || env.non_empty("WEPICS_ALBUM").is_some()
        || std::env::args().skip(1).any(|arg| {
            arg == "--app-album" || arg.starts_with("--app-album=")
        })
}

fn legacy_mode_env() -> Result<Option<String>, Box<dyn Error>> {
    let Some(value) = env_string("WEPICS_LOCAL") else {
        return Ok(None);
    };
    let local = match value.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => true,
        "0" | "false" | "no" | "off" => false,
        _ => return Err(format!("invalid WEPICS_LOCAL `{value}`").into()),
    };
    Ok(Some(if local { "local" } else { "remote" }.to_string()))
}

fn parse_port(value: &str) -> Result<u32, Box<dyn Error>> {
    value
        .parse::<u32>()
        .map_err(|err| format!("invalid server.http_port `{value}`: {err}").into())
}

fn env_string(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn env_path(key: &str) -> Option<PathBuf> {
    env_string(key).map(PathBuf::from)
}

fn env_number<T>(key: &str) -> Result<Option<T>, Box<dyn Error>>
where
    T: FromStr,
    T::Err: Display,
{
    match env_string(key) {
        Some(value) => value
            .parse::<T>()
            .map(Some)
            .map_err(|err| format!("invalid {key} `{value}`: {err}").into()),
        None => Ok(None),
    }
}

fn env_bool(key: &str) -> Result<Option<bool>, Box<dyn Error>> {
    match env_string(key) {
        Some(value) => match value.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => Ok(Some(true)),
            "0" | "false" | "no" | "off" => Ok(Some(false)),
            _ => Err(format!("invalid {key} `{value}`; expected true/false").into()),
        },
        None => Ok(None),
    }
}

fn parse_cli() -> Result<FileOverrides, Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut overrides = FileOverrides::default();
    let mut index = 0;

    while index < args.len() {
        let argument = &args[index];
        index += 1;

        if argument == "--help" || argument == "-h" {
            print!("{HELP}");
            std::process::exit(0);
        }
        if argument == "--version" || argument == "-V" {
            println!("wepics {}", env!("CARGO_PKG_VERSION"));
            std::process::exit(0);
        }

        let (flag, inline) = match argument.split_once('=') {
            Some((flag, value)) => (flag, Some(value.to_string())),
            None => (argument.as_str(), None),
        };
        if !flag.starts_with("--") {
            return Err(format!("unexpected argument `{argument}`; use --help").into());
        }

        match flag {
            "--app-mode" => {
                overrides.app.mode = Some(cli_string(&mut index, &args, flag, inline)?);
            }
            "--app-album" => {
                overrides.app.album = Some(cli_string(&mut index, &args, flag, inline)?);
            }
            "--server-http-port" => {
                overrides.server.http_port = Some(cli_number(&mut index, &args, flag, inline)?);
            }
            "--server-url" => {
                overrides.server.url = Some(cli_string(&mut index, &args, flag, inline)?);
            }
            "--server-video-url" => {
                overrides.server.video_url = Some(cli_string(&mut index, &args, flag, inline)?);
            }
            "--server-insecure" => {
                overrides.server.insecure = Some(cli_bool(&mut index, &args, flag, inline)?);
            }
            "--server-endpoint" => {
                overrides.server.endpoint = Some(cli_string(&mut index, &args, flag, inline)?);
            }
            "--path-config" => {
                overrides.path.config =
                    Some(PathBuf::from(cli_string(&mut index, &args, flag, inline)?));
            }
            "--path-logs" => {
                overrides.path.logs =
                    Some(PathBuf::from(cli_string(&mut index, &args, flag, inline)?));
            }
            "--path-runtime" => {
                overrides.path.runtime =
                    Some(PathBuf::from(cli_string(&mut index, &args, flag, inline)?));
            }
            "--path-session" => {
                overrides.path.session =
                    Some(PathBuf::from(cli_string(&mut index, &args, flag, inline)?));
            }
            "--log-level" => {
                overrides.log.level = Some(cli_parse(&mut index, &args, flag, inline)?);
            }
            "--log-format" => {
                overrides.log.format = Some(cli_parse(&mut index, &args, flag, inline)?);
            }
            "--log-rotate" => {
                overrides.log.rotate = Some(cli_parse(&mut index, &args, flag, inline)?);
            }
            "--log-ansi" => {
                overrides.log.ansi = Some(cli_parse(&mut index, &args, flag, inline)?);
            }
            "--log-on-error" => {
                overrides.log.on_error = Some(cli_parse(&mut index, &args, flag, inline)?);
            }
            "--log-default" => {
                overrides.log.default = Some(cli_list(&mut index, &args, flag, inline)?);
            }
            "--log-sink" => {
                let value = cli_string(&mut index, &args, flag, inline)?;
                log::apply_cli_sink(&mut overrides.log, &value)?;
            }
            "--log-module" => {
                let value = cli_string(&mut index, &args, flag, inline)?;
                log::apply_cli_module(&mut overrides.log, &value)?;
            }
            _ => return Err(format!("unknown option `{flag}`; use --help").into()),
        }
    }

    Ok(overrides)
}

fn cli_value(
    index: &mut usize,
    args: &[String],
    flag: &str,
    inline: Option<String>,
) -> Result<String, Box<dyn Error>> {
    if let Some(value) = inline {
        return Ok(value);
    }
    let value = args
        .get(*index)
        .ok_or_else(|| format!("{flag} needs a value"))?
        .clone();
    *index += 1;
    Ok(value)
}

fn cli_string(
    index: &mut usize,
    args: &[String],
    flag: &str,
    inline: Option<String>,
) -> Result<String, Box<dyn Error>> {
    let value = cli_value(index, args, flag, inline)?;
    if value.is_empty() {
        return Err(format!("{flag} must not be empty").into());
    }
    Ok(value)
}

fn cli_number<T>(
    index: &mut usize,
    args: &[String],
    flag: &str,
    inline: Option<String>,
) -> Result<T, Box<dyn Error>>
where
    T: FromStr,
    T::Err: Display,
{
    let value = cli_value(index, args, flag, inline)?;
    value
        .parse::<T>()
        .map_err(|err| format!("invalid `{flag}` value `{value}`: {err}").into())
}

fn cli_parse<T>(
    index: &mut usize,
    args: &[String],
    flag: &str,
    inline: Option<String>,
) -> Result<T, Box<dyn Error>>
where
    T: FromStr,
    T::Err: Display,
{
    cli_number(index, args, flag, inline)
}

fn cli_bool(
    index: &mut usize,
    args: &[String],
    flag: &str,
    inline: Option<String>,
) -> Result<bool, Box<dyn Error>> {
    let value = cli_value(index, args, flag, inline)?;
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        _ => Err(format!("invalid `{flag}` value `{value}`; expected true/false").into()),
    }
}

fn cli_list(
    index: &mut usize,
    args: &[String],
    flag: &str,
    inline: Option<String>,
) -> Result<Vec<String>, Box<dyn Error>> {
    let value = cli_value(index, args, flag, inline)?;
    let list: Vec<String> = value
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_string)
        .collect();
    if list.is_empty() {
        return Err(format!("`{flag}` must not be empty").into());
    }
    Ok(list)
}

const HELP: &str = "\
Wepics App

Usage:
  wepics [OPTIONS]

Options:
  --app-mode <MODE>                local|remote (APP_MODE)
  --app-album <ALBUM>              Initial album (APP_ALBUM)
  --server-http-port <PORT>        Local server port for IPC (SERVER_HTTP_PORT)
  --server-endpoint <PATH>         Explicit IPC endpoint (SERVER_ENDPOINT)
  --server-url <URL>               Remote server base URL (SERVER_URL)
  --server-video-url <URL>         Remote video base URL (SERVER_VIDEO_URL)
  --server-insecure <BOOL>         Skip TLS verification in remote mode (SERVER_INSECURE)
  --path-config <PATH>             Configuration file (PATH_CONFIG)
  --path-logs <PATH>               Log directory (PATH_LOGS)
  --path-runtime <PATH>            Server runtime directory for IPC (PATH_RUNTIME)
  --path-session <PATH>            Session file path (PATH_SESSION)
  --log-level <LEVEL>              off|error|warn|info|debug|trace (LOG_LEVEL)
  --log-format <FORMAT>            text|json (LOG_FORMAT)
  --log-rotate <WHEN>              never|hourly|daily (LOG_ROTATE)
  --log-ansi <WHEN>                auto|always|never (LOG_ANSI)
  --log-on-error <MODE>            warn|fail (LOG_ON_ERROR)
  --log-default <LIST>             Default sinks (LOG_DEFAULT)
  --log-sink <NAME>.<FIELD>=<V>    Sink override (LOG_SINK__NAME__FIELD)
  --log-module <NAME>.<FIELD>=<V>  Module override (LOG_MODULE__NAME__FIELD)
  -h, --help                       Show this help
  -V, --version                    Show the version
";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_template_parses() {
        let text = default_config(Path::new("C:/tmp/app.toml"));
        let parsed: FileOverrides = toml::from_str(&text).unwrap();
        assert_eq!(parsed.app.mode.as_deref(), Some("local"));
        assert_eq!(parsed.app.album.as_deref(), Some("good"));
        assert_eq!(parsed.server.http_port, Some(33680));
        assert_eq!(
            parsed.server.url.as_deref(),
            Some("https://localhost:33643")
        );
        assert_eq!(
            parsed.log.sinks["app_file"].filename.as_deref(),
            Some("wepics-app.log")
        );
    }

    #[test]
    fn modes_accept_server_transport_aliases() {
        assert_eq!(AppMode::parse("local").unwrap(), AppMode::Local);
        assert_eq!(AppMode::parse("ipc").unwrap(), AppMode::Local);
        assert_eq!(AppMode::parse("remote").unwrap(), AppMode::Remote);
        assert_eq!(AppMode::parse("rest").unwrap(), AppMode::Remote);
        assert!(AppMode::parse("other").is_err());
    }
}
