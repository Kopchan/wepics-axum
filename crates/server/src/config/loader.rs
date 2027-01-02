//! The three configuration layers: `server.toml`, environment, command line.
//!
//! Every layer is parsed into the same [`Overrides`] shape, so a key has one
//! name everywhere. Layers are merged from lowest to highest priority and then
//! resolved into [`AppConfig`].

use std::error::Error;
use std::fmt::Display;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use serde::Deserialize;

use super::log::{self, LogOverrides};
use super::support::MediaSupport;
use super::{
    AppConfig, AuthConfig, BootstrapAdmin, CONFIG_DIR, CacheConfig, DEFAULT_BIND_ATTEMPTS,
    DEFAULT_CACHE_DIR, DEFAULT_CERTIFICATE_DIR, DEFAULT_CONFIG_FILE, DEFAULT_DATABASE_DIR,
    DEFAULT_HTTP_PORT, DEFAULT_HTTPS_PORT, DEFAULT_LOGS_DIR, DEFAULT_PREVIEW_SIZES,
    DEFAULT_RUNTIME_DIR, DEFAULT_SITE_DIR, DEFAULT_SITE_OVERRIDE_DIR, DEFAULT_STATIC_RECHECK_MS,
    DEFAULT_TRANSCODE_SECONDS, IndexerConfig, LEGACY_CONFIG_FILE, LEGACY_SITE_DIR, LibraryMode,
    MediaConfig, MediaSourceConfig, PathConfig, PreviewConfig, PreviewSchedulerConfig, ServeConfig,
    ToolsConfig, TranscodeConfig, default_rest_concurrency,
};
use wepics_paths::{
    AppPaths, Env, HostOs, Scope, detect_scope, installed_paths, portable_paths, resolve_paths_for,
};

/// Partial values from one layer. `None` means "not set here".
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Overrides {
    serve: ServeOverrides,
    path: PathOverrides,
    media: MediaOverrides,
    indexer: IndexerOverrides,
    preview: PreviewOverrides,
    tools: ToolsOverrides,
    cache: CacheOverrides,
    auth: AuthOverrides,
    log: LogOverrides,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum ModesInput {
    List(Vec<String>),
    One(String),
}

impl ModesInput {
    fn as_text(&self) -> String {
        match self {
            Self::List(items) => items.join(","),
            Self::One(text) => text.clone(),
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct ServeOverrides {
    host: Option<String>,
    http_port: Option<u32>,
    https_port: Option<u32>,
    modes: Option<ModesInput>,
    bind_attempts: Option<u16>,
    rest_concurrency: Option<u32>,
    public_url: Option<String>,
    tls_cert: Option<PathBuf>,
    tls_key: Option<PathBuf>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct PathOverrides {
    config: Option<PathBuf>,
    data: Option<PathBuf>,
    media: Option<PathBuf>,
    cache: Option<PathBuf>,
    #[serde(alias = "public")]
    site: Option<PathBuf>,
    site_override: Option<PathBuf>,
    certificate: Option<PathBuf>,
    logs: Option<PathBuf>,
    runtime: Option<PathBuf>,
    database: Option<PathBuf>,
    database_url: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct MediaOverrides {
    mode: Option<String>,
    root_name: Option<String>,
    sources_root: Option<PathBuf>,
    sources: Option<Vec<MediaSourceOverrides>>,
}

#[derive(Debug, Clone, Deserialize)]
struct MediaSourceOverrides {
    id: String,
    path: PathBuf,
    #[serde(rename = "type", default = "default_source_type")]
    kind: String,
    #[serde(default = "default_true")]
    enabled: bool,
    #[serde(default)]
    virtual_parent: String,
}

fn default_source_type() -> String {
    "folder".to_string()
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct IndexerOverrides {
    image_extensions: Option<Vec<String>>,
    animation_extensions: Option<Vec<String>>,
    vector_extensions: Option<Vec<String>>,
    audio_extensions: Option<Vec<String>>,
    video_containers: Option<Vec<String>>,
    video_codecs: Option<Vec<String>>,
    audio_containers: Option<Vec<String>>,
    skip_animated_extensions: Option<Vec<String>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct PreviewOverrides {
    sizes: Option<Vec<u32>>,
    transcode: TranscodeOverrides,
    scheduler: SchedulerOverrides,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct TranscodeOverrides {
    enabled: Option<bool>,
    encoder: Option<String>,
    time: Option<u32>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct SchedulerOverrides {
    max_jobs: Option<u32>,
    image_jobs: Option<u32>,
    frame_jobs: Option<u32>,
    transcode_jobs: Option<u32>,
    ffmpeg_threads: Option<u32>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct ToolsOverrides {
    ffmpeg: Option<PathBuf>,
    ffprobe: Option<PathBuf>,
    vips_home: Option<PathBuf>,
    disabled: Option<Vec<String>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct CacheOverrides {
    static_recheck_ms: Option<u64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct AuthOverrides {
    allow_signup: Option<bool>,
    token_days: Option<u32>,
    bootstrap_admin_login: Option<String>,
    bootstrap_admin_password: Option<String>,
    bootstrap_admin_nickname: Option<String>,
}

#[derive(Debug, Clone)]
struct PathDefaults {
    data: PathBuf,
    media: PathBuf,
    cache: PathBuf,
    site: PathBuf,
    site_override: PathBuf,
    database: PathBuf,
    certificate: PathBuf,
    logs: PathBuf,
    runtime: PathBuf,
    uppercase_dirs: bool,
}

impl PathDefaults {
    fn from_app_paths(paths: &AppPaths) -> Self {
        Self {
            data: paths.data_dir.clone(),
            media: paths.media_dir.clone(),
            cache: paths.cache_dir.clone(),
            site: paths.default_site_dir.clone(),
            site_override: paths.site_override_dir.clone(),
            database: paths.database_file.clone(),
            certificate: paths.certificate_dir.clone(),
            logs: paths.logs_dir.clone(),
            runtime: paths.runtime_dir.clone(),
            uppercase_dirs: !paths.portable
                && matches!(paths.host, HostOs::Windows | HostOs::MacOs),
        }
    }

    /// Relative defaults used by unit tests and standalone helpers.
    #[cfg(test)]
    fn relative(base: &Path) -> Self {
        let data = resolve_path(base, PathBuf::from(super::DEFAULT_DATA_DIR));
        Self {
            media: data.join("media"),
            cache: data.join(DEFAULT_CACHE_DIR),
            site: resolve_path(base, PathBuf::from(DEFAULT_SITE_DIR)),
            site_override: data.join(DEFAULT_SITE_OVERRIDE_DIR),
            database: data.join(DEFAULT_DATABASE_DIR).join("wepics.db"),
            certificate: data.join(DEFAULT_CERTIFICATE_DIR),
            logs: data.join(DEFAULT_LOGS_DIR),
            runtime: data.join(DEFAULT_RUNTIME_DIR),
            data,
            uppercase_dirs: false,
        }
    }
}

impl Overrides {
    /// Applies `higher` on top of `self`.
    fn overlay(&mut self, higher: Self) {
        self.serve.overlay(higher.serve);
        self.path.overlay(higher.path);
        self.media.overlay(higher.media);
        self.indexer.overlay(higher.indexer);
        self.preview.overlay(higher.preview);
        self.tools.overlay(higher.tools);
        self.cache.overlay(higher.cache);
        self.auth.overlay(higher.auth);
        self.log.overlay(higher.log);
    }

    #[cfg(test)]
    fn resolve(self, base: &Path, config_path: PathBuf) -> Result<AppConfig, Box<dyn Error>> {
        let defaults = PathDefaults::relative(base);
        self.resolve_with_defaults(base, config_path, &defaults)
    }

    fn resolve_with_defaults(
        self,
        base: &Path,
        config_path: PathBuf,
        defaults: &PathDefaults,
    ) -> Result<AppConfig, Box<dyn Error>> {
        let explicit_data = non_empty_path("path.data", self.path.data)?;
        let custom_data = explicit_data.is_some();
        let data = match explicit_data {
            Some(path) => resolve_path(base, path),
            None => defaults.data.clone(),
        };
        let data_sub = |lower: &str, upper: &str| {
            data.join(if defaults.uppercase_dirs {
                upper
            } else {
                lower
            })
        };

        let media = match non_empty_path("path.media", self.path.media)? {
            Some(path) => resolve_path(base, path),
            None if custom_data => data_sub("media", "Media"),
            None => defaults.media.clone(),
        };
        let cache = match non_empty_path("path.cache", self.path.cache)? {
            Some(path) => resolve_path(base, path),
            None if custom_data => data_sub(DEFAULT_CACHE_DIR, "Cache"),
            None => defaults.cache.clone(),
        };
        let site = match non_empty_path("path.site", self.path.site)? {
            Some(path) => resolve_path(base, path),
            None => defaults.site.clone(),
        };
        let site_override = match non_empty_path("path.site_override", self.path.site_override)? {
            Some(path) => resolve_path(base, path),
            None if custom_data => data_sub(DEFAULT_SITE_OVERRIDE_DIR, "SiteOverride"),
            None => defaults.site_override.clone(),
        };
        let database = match non_empty_path("path.database", self.path.database)? {
            Some(path) => resolve_path(base, path),
            None if custom_data => data.join(DEFAULT_DATABASE_DIR).join("wepics.db"),
            None => defaults.database.clone(),
        };
        let certificate = match non_empty_path("path.certificate", self.path.certificate)? {
            Some(path) => resolve_path(base, path),
            None if custom_data => data_sub(DEFAULT_CERTIFICATE_DIR, "Certificate"),
            None => defaults.certificate.clone(),
        };
        let logs = match non_empty_path("path.logs", self.path.logs)? {
            Some(path) => resolve_path(base, path),
            None if custom_data => data_sub(DEFAULT_LOGS_DIR, "Logs"),
            None => defaults.logs.clone(),
        };
        let runtime = match non_empty_path("path.runtime", self.path.runtime)? {
            Some(path) => resolve_path(base, path),
            None if custom_data => data_sub(DEFAULT_RUNTIME_DIR, "Run"),
            None => defaults.runtime.clone(),
        };

        let support = MediaSupport::parse(
            extension_setting(
                "indexer.image_extensions",
                self.indexer.image_extensions,
                false,
            )?
            .as_deref(),
            extension_setting(
                "indexer.animation_extensions",
                self.indexer.animation_extensions,
                false,
            )?
            .as_deref(),
            extension_setting(
                "indexer.vector_extensions",
                self.indexer.vector_extensions,
                false,
            )?
            .as_deref(),
            extension_setting(
                "indexer.audio_extensions",
                self.indexer.audio_extensions,
                false,
            )?
            .as_deref(),
            extension_setting(
                "indexer.video_containers",
                self.indexer.video_containers,
                false,
            )?
            .as_deref(),
            list_setting("indexer.video_codecs", self.indexer.video_codecs, false)?.as_deref(),
        )
        .with_extra(
            extension_setting(
                "indexer.audio_containers",
                self.indexer.audio_containers,
                true,
            )?
            .as_deref(),
            extension_setting(
                "indexer.skip_animated_extensions",
                self.indexer.skip_animated_extensions,
                true,
            )?
            .as_deref(),
        );

        let log = self.log.resolve(base, &logs)?;
        let auth = self.auth.resolve()?;
        let media_config = self.media.resolve(base)?;

        Ok(AppConfig {
            serve: ServeConfig {
                host: host_setting(self.serve.host)?,
                http_port: port_setting(
                    "serve.http_port",
                    self.serve.http_port,
                    DEFAULT_HTTP_PORT,
                )?,
                https_port: port_setting(
                    "serve.https_port",
                    self.serve.https_port,
                    DEFAULT_HTTPS_PORT,
                )?,
                modes: match self.serve.modes {
                    Some(input) => crate::config::ServeModes::parse(&input.as_text())
                        .map_err(|err| format!("serve.modes: {err}"))?,
                    None => crate::config::ServeModes::default(),
                },
                bind_attempts: positive_u16(
                    "serve.bind_attempts",
                    self.serve.bind_attempts,
                    DEFAULT_BIND_ATTEMPTS,
                )?,
                rest_concurrency: positive_optional_u32(
                    "serve.rest_concurrency",
                    self.serve.rest_concurrency,
                )?
                .unwrap_or_else(default_rest_concurrency),
                public_url: self
                    .serve
                    .public_url
                    .map(|url| url.trim_end_matches('/').to_string())
                    .filter(|url| !url.is_empty()),
                tls_cert: optional_path(self.serve.tls_cert).map(|path| resolve_path(base, path)),
                tls_key: optional_path(self.serve.tls_key).map(|path| resolve_path(base, path)),
            },
            path: PathConfig {
                config: config_path,
                data,
                media,
                cache,
                site,
                site_override,
                database,
                database_url: self
                    .path
                    .database_url
                    .map(|url| url.trim().to_string())
                    .filter(|url| !url.is_empty()),
                certificate,
                logs,
                runtime,
                uppercase_dirs: defaults.uppercase_dirs,
            },
            media: media_config,
            indexer: IndexerConfig { support },
            preview: PreviewConfig {
                sizes: size_setting(self.preview.sizes)?,
                transcode: TranscodeConfig {
                    enabled: self.preview.transcode.enabled.unwrap_or(true),
                    encoder: self
                        .preview
                        .transcode
                        .encoder
                        .map(|value| value.trim().to_string())
                        .filter(|value| !value.is_empty()),
                    seconds: positive_u32(
                        "preview.transcode.time",
                        self.preview.transcode.time,
                        DEFAULT_TRANSCODE_SECONDS,
                    )?,
                },
                scheduler: PreviewSchedulerConfig {
                    max_jobs: positive_optional_u32(
                        "preview.scheduler.max_jobs",
                        self.preview.scheduler.max_jobs,
                    )?,
                    image_jobs: positive_optional_u32(
                        "preview.scheduler.image_jobs",
                        self.preview.scheduler.image_jobs,
                    )?,
                    frame_jobs: positive_optional_u32(
                        "preview.scheduler.frame_jobs",
                        self.preview.scheduler.frame_jobs,
                    )?,
                    transcode_jobs: positive_optional_u32(
                        "preview.scheduler.transcode_jobs",
                        self.preview.scheduler.transcode_jobs,
                    )?,
                    ffmpeg_threads: positive_optional_u32(
                        "preview.scheduler.ffmpeg_threads",
                        self.preview.scheduler.ffmpeg_threads,
                    )?,
                },
            },
            tools: ToolsConfig {
                ffmpeg: match optional_path(self.tools.ffmpeg) {
                    Some(path) => resolve_tool_path(base, path),
                    None => resolve_tool("ffmpeg"),
                },
                ffprobe: match optional_path(self.tools.ffprobe) {
                    Some(path) => resolve_tool_path(base, path),
                    None => resolve_tool("ffprobe"),
                },
                vips_home: optional_path(self.tools.vips_home).map(|path| resolve_path(base, path)),
                disabled: tool_list(self.tools.disabled.as_deref()),
            },
            cache: CacheConfig {
                static_recheck: std::time::Duration::from_millis(
                    self.cache
                        .static_recheck_ms
                        .unwrap_or(DEFAULT_STATIC_RECHECK_MS),
                ),
            },
            auth,
            log,
        })
    }
}

impl MediaOverrides {
    fn overlay(&mut self, higher: Self) {
        overlay(&mut self.mode, higher.mode);
        overlay(&mut self.root_name, higher.root_name);
        overlay(&mut self.sources_root, higher.sources_root);
        overlay(&mut self.sources, higher.sources);
    }

    fn resolve(self, base: &Path) -> Result<MediaConfig, Box<dyn Error>> {
        let root_name = self
            .root_name
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "Library".to_string());
        let mut sources = Vec::new();
        for source in self.sources.unwrap_or_default() {
            let id = source.id.trim().to_string();
            if id.is_empty()
                || id == "."
                || id == ".."
                || id
                    .chars()
                    .any(|ch| !(ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.')))
            {
                return Err(format!(
                    "media.sources id `{}` must be a safe identifier (letters, digits, '.', '-', '_')",
                    source.id
                )
                .into());
            }
            let kind = source.kind.trim().to_ascii_lowercase();
            if kind != "folder" && kind != "file" {
                return Err(format!(
                    "media source `{id}` has unsupported type `{}` (expected folder or file)",
                    source.kind
                )
                .into());
            }
            let path = expand_tilde(&source.path);
            sources.push(MediaSourceConfig {
                id,
                path: resolve_path(base, path),
                kind,
                enabled: source.enabled,
                virtual_parent: source.virtual_parent.trim().trim_matches('/').to_string(),
            });
        }
        let mode = match self
            .mode
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            None => {
                if sources.is_empty() {
                    LibraryMode::Legacy
                } else {
                    LibraryMode::Library
                }
            }
            Some("legacy" | "path" | "filesystem") => LibraryMode::Legacy,
            Some("library" | "virtual") => LibraryMode::Library,
            Some(other) => {
                return Err(format!(
                    "media.mode `{other}` is invalid (expected legacy or library)"
                )
                .into());
            }
        };
        Ok(MediaConfig {
            mode,
            root_name,
            sources_root: optional_path(self.sources_root).map(|path| resolve_path(base, path)),
            sources,
        })
    }
}

impl ServeOverrides {
    fn overlay(&mut self, higher: Self) {
        overlay(&mut self.host, higher.host);
        overlay(&mut self.http_port, higher.http_port);
        overlay(&mut self.https_port, higher.https_port);
        overlay(&mut self.modes, higher.modes);
        overlay(&mut self.bind_attempts, higher.bind_attempts);
        overlay(&mut self.rest_concurrency, higher.rest_concurrency);
        overlay(&mut self.public_url, higher.public_url);
        overlay(&mut self.tls_cert, higher.tls_cert);
        overlay(&mut self.tls_key, higher.tls_key);
    }
}

impl PathOverrides {
    fn overlay(&mut self, higher: Self) {
        overlay(&mut self.config, higher.config);
        overlay(&mut self.data, higher.data);
        overlay(&mut self.media, higher.media);
        overlay(&mut self.cache, higher.cache);
        overlay(&mut self.site, higher.site);
        overlay(&mut self.site_override, higher.site_override);
        overlay(&mut self.certificate, higher.certificate);
        overlay(&mut self.logs, higher.logs);
        overlay(&mut self.runtime, higher.runtime);
        overlay(&mut self.database, higher.database);
        overlay(&mut self.database_url, higher.database_url);
    }
}

impl IndexerOverrides {
    fn overlay(&mut self, higher: Self) {
        overlay(&mut self.image_extensions, higher.image_extensions);
        overlay(&mut self.animation_extensions, higher.animation_extensions);
        overlay(&mut self.vector_extensions, higher.vector_extensions);
        overlay(&mut self.audio_extensions, higher.audio_extensions);
        overlay(&mut self.video_containers, higher.video_containers);
        overlay(&mut self.video_codecs, higher.video_codecs);
        overlay(&mut self.audio_containers, higher.audio_containers);
        overlay(
            &mut self.skip_animated_extensions,
            higher.skip_animated_extensions,
        );
    }
}

impl PreviewOverrides {
    fn overlay(&mut self, higher: Self) {
        overlay(&mut self.sizes, higher.sizes);
        self.transcode.overlay(higher.transcode);
        self.scheduler.overlay(higher.scheduler);
    }
}

impl TranscodeOverrides {
    fn overlay(&mut self, higher: Self) {
        overlay(&mut self.enabled, higher.enabled);
        overlay(&mut self.encoder, higher.encoder);
        overlay(&mut self.time, higher.time);
    }
}

impl SchedulerOverrides {
    fn overlay(&mut self, higher: Self) {
        overlay(&mut self.max_jobs, higher.max_jobs);
        overlay(&mut self.image_jobs, higher.image_jobs);
        overlay(&mut self.frame_jobs, higher.frame_jobs);
        overlay(&mut self.transcode_jobs, higher.transcode_jobs);
        overlay(&mut self.ffmpeg_threads, higher.ffmpeg_threads);
    }
}

impl ToolsOverrides {
    fn overlay(&mut self, higher: Self) {
        overlay(&mut self.ffmpeg, higher.ffmpeg);
        overlay(&mut self.ffprobe, higher.ffprobe);
        overlay(&mut self.vips_home, higher.vips_home);
        overlay(&mut self.disabled, higher.disabled);
    }
}

impl CacheOverrides {
    fn overlay(&mut self, higher: Self) {
        overlay(&mut self.static_recheck_ms, higher.static_recheck_ms);
    }
}

impl AuthOverrides {
    fn overlay(&mut self, higher: Self) {
        overlay(&mut self.allow_signup, higher.allow_signup);
        overlay(&mut self.token_days, higher.token_days);
        overlay(
            &mut self.bootstrap_admin_login,
            higher.bootstrap_admin_login,
        );
        overlay(
            &mut self.bootstrap_admin_password,
            higher.bootstrap_admin_password,
        );
        overlay(
            &mut self.bootstrap_admin_nickname,
            higher.bootstrap_admin_nickname,
        );
    }

    fn resolve(self) -> Result<AuthConfig, Box<dyn Error>> {
        let bootstrap_admin = match (self.bootstrap_admin_login, self.bootstrap_admin_password) {
            (None, None) => None,
            (Some(login), Some(password)) => {
                let nickname = self
                    .bootstrap_admin_nickname
                    .map(|nickname| nickname.trim().to_string())
                    .filter(|nickname| !nickname.is_empty())
                    .unwrap_or_else(|| login.clone());
                Some(BootstrapAdmin {
                    login,
                    password,
                    nickname,
                })
            }
            _ => {
                return Err("auth.bootstrap_admin_login and auth.bootstrap_admin_password must be set together".into());
            }
        };

        Ok(AuthConfig {
            allow_signup: self.allow_signup.unwrap_or(true),
            token_days: positive_u32("auth.token_days", self.token_days, 30)?,
            bootstrap_admin,
        })
    }
}

fn overlay<T>(lower: &mut Option<T>, higher: Option<T>) {
    if higher.is_some() {
        *lower = higher;
    }
}

/// Loads `server.toml` (or legacy `config.toml`), then the environment, then
/// the command line.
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
        .unwrap_or_else(|| paths.server_bin_dir.clone());

    let data_override = cli.path.data.clone().or_else(|| env.path.data.clone());
    let has_data_override = data_override.is_some();
    let data = match data_override {
        Some(path) if path.as_os_str().is_empty() => {
            return Err("path.data must not be empty".into());
        }
        Some(path) => resolve_path(&base, path),
        None => paths.data_dir.clone(),
    };

    let config_override = cli.path.config.clone().or_else(|| env.path.config.clone());
    let config_path = match config_override {
        Some(path) if path.as_os_str().is_empty() => {
            return Err("path.config must not be empty".into());
        }
        Some(path) => resolve_path(&base, path),
        None if has_data_override => {
            let dir = data.join(CONFIG_DIR);
            let new = dir.join(DEFAULT_CONFIG_FILE);
            if new.is_file() {
                new
            } else {
                let legacy = dir.join(LEGACY_CONFIG_FILE);
                if legacy.is_file() { legacy } else { new }
            }
        }
        None => {
            let (read, write) = wepics_paths::discover_server_config(&paths);
            read.unwrap_or(write)
        }
    };

    ensure_config_file(&config_path)?;
    let mut merged = read_config(&config_path)?;
    merged.overlay(env);
    merged.overlay(cli);
    merged.path.config = Some(config_path.clone());

    let defaults = PathDefaults::from_app_paths(&paths);
    merged.resolve_with_defaults(&base, config_path, &defaults)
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
        let installed_exe = exe_dir.is_some_and(|dir| dir == paths.server_bin_dir);
        if !installed_exe
            && let Ok(cwd) = std::env::current_dir()
        {
            if let Some(paths) = wepics_paths::dev_server_paths(&cwd, host) {
                return paths;
            }
            if cwd.join(DEFAULT_SITE_DIR).is_dir() || cwd.join(LEGACY_SITE_DIR).is_dir() {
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
        // Another process created it between the check and `open`.
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => return Ok(()),
        Err(err) => return Err(format!("cannot create `{}`: {err}", path.display()).into()),
    };

    file.write_all(default_config(path).as_bytes())?;
    Ok(())
}

fn read_config(path: &Path) -> Result<Overrides, Box<dyn Error>> {
    let text = fs::read_to_string(path)
        .map_err(|err| format!("cannot read `{}`: {err}", path.display()))?;

    toml::from_str(&text)
        .map_err(|err| format!("invalid configuration in `{}`: {err}", path.display()).into())
}

/// Contents of a new `server.toml`.
fn default_config(path: &Path) -> String {
    let support = MediaSupport::default();

    format!(
        r#"# Wepics Server configuration.
# Priority: this file < environment < command line.
# Every key has the same name in all three layers, uppercased and joined by
# underscores for the environment, dashed for the command line:
#   serve.http_port -> SERVE_HTTP_PORT -> --serve-http-port

[serve]
host = "0.0.0.0"
http_port = {http_port}
https_port = {https_port}
modes = ["rest", "ipc"]
bind_attempts = {bind_attempts}
# Max concurrent REST API/preview requests; local IPC bypasses this limit.
# rest_concurrency = 4
# public_url = "https://gallery.example.com"
# tls_cert = "data/certificate/cert.pem"
# tls_key = "data/certificate/key.pem"

[path]
# This file: {config}; its location is set by --path-config / PATH_CONFIG.
# Relative paths resolve against the application root; installed layouts use
# absolute OS defaults from the shared path resolver.
# data = "data"
# media = "data/media"
# cache = "data/cache"
# site = "site"
# site_override = "data/site-override"
# certificate = "data/certificate"
# logs = "data/logs"
# runtime = "data/run"
# database = "data/database/wepics.db"
# database_url = "sqlite://data/database/wepics.db"

# [media]
# mode = "library"          # legacy | library (default: library when sources are listed)
# root_name = "Library"     # name of the virtual root album
# sources_root = "/sources" # Docker remap: source id -> <sources_root>/<id>
#
# [[media.sources]]
# id = "pictures"
# path = "~/Pictures"
# type = "folder"           # folder | file
# enabled = true
# virtual_parent = ""       # optional virtual album path under the root

[indexer]
# "..." expands to the built-in defaults for that list.
# "*" accepts any value and makes the server attempt it.
image_extensions = {images}
animation_extensions = {animations}
vector_extensions = {vectors}
audio_extensions = {audio}
video_containers = {video_containers}
video_codecs = {video_codecs}
# audio_containers = ["mkv", "webm"]
# skip_animated_extensions = ["avif", "webp"]

[preview]
sizes = {sizes}

[preview.transcode]
enabled = true
# encoder = "libx264"
time = {transcode_time}

# [preview.scheduler]
# Adaptive defaults depend on the number of logical CPUs. Uncomment individual
# keys to override their limits (values must be greater than 0).
# max_jobs = 2
# image_jobs = 2
# frame_jobs = 1
# transcode_jobs = 1
# ffmpeg_threads = 1

[tools]
# ffmpeg = "tools/ffmpeg/ffmpeg"
# ffprobe = "tools/ffmpeg/ffprobe"
# vips_home = "tools/vips"
# disabled = ["ffmpeg"]

[cache]
static_recheck_ms = {static_recheck}

[auth]
# Open registration for ordinary users.
allow_signup = true
# Bearer token lifetime, in days.
token_days = 30
# Created on first start when the database has no administrator yet.
# bootstrap_admin_login = "admin"
# bootstrap_admin_password = "change-me"
# bootstrap_admin_nickname = "Admin"

{log}"#,
        config = path.display(),
        http_port = DEFAULT_HTTP_PORT,
        https_port = DEFAULT_HTTPS_PORT,
        bind_attempts = DEFAULT_BIND_ATTEMPTS,
        images = toml_array(&support.images),
        animations = toml_array(&support.animations),
        vectors = toml_array(&support.vectors),
        audio = toml_array(&support.audio),
        video_containers = toml_array(&support.video_containers),
        video_codecs = toml_array(&support.video_codecs),
        sizes = size_array(DEFAULT_PREVIEW_SIZES),
        transcode_time = DEFAULT_TRANSCODE_SECONDS,
        static_recheck = DEFAULT_STATIC_RECHECK_MS,
        log = log::DEFAULT_TOML,
    )
}

fn toml_array(values: &[String]) -> String {
    let items: Vec<String> = values.iter().map(|value| toml_string(value)).collect();
    format!("[{}]", items.join(", "))
}

fn size_array(values: &[u32]) -> String {
    let items: Vec<String> = values.iter().map(u32::to_string).collect();
    format!("[{}]", items.join(", "))
}

fn toml_string(value: &str) -> String {
    let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

/// Admin commands only need the storage flags from the command line; their own
/// options are parsed by `auth::admin_create_command`.
fn admin_overrides(args: &[String], start: usize) -> Overrides {
    let mut overrides = Overrides::default();
    let mut index = start;
    while index < args.len() {
        let argument = &args[index];
        index += 1;
        let (flag, inline) = match argument.split_once('=') {
            Some((flag, value)) => (flag, Some(value.to_string())),
            None => (argument.as_str(), None),
        };
        let mut value = || {
            inline
                .clone()
                .or_else(|| {
                    let value = args.get(index)?.clone();
                    index += 1;
                    Some(value)
                })
                .map(PathBuf::from)
        };
        match flag {
            "--path-config" => overrides.path.config = value(),
            "--path-data" => overrides.path.data = value(),
            "--path-media" => overrides.path.media = value(),
            "--path-cache" => overrides.path.cache = value(),
            "--path-site" | "--path-public" => overrides.path.site = value(),
            "--path-site-override" => overrides.path.site_override = value(),
            "--path-certificate" => overrides.path.certificate = value(),
            "--path-logs" => overrides.path.logs = value(),
            "--path-runtime" => overrides.path.runtime = value(),
            "--path-database" => overrides.path.database = value(),
            "--path-database-url" => {
                overrides.path.database_url = inline.clone().or_else(|| {
                    let value = args.get(index)?.clone();
                    index += 1;
                    Some(value)
                });
            }
            "--login" | "--password" | "--nickname" if inline.is_none() => {
                index += 1;
            }
            _ => {}
        }
    }
    overrides
}

fn env_overrides() -> Result<Overrides, Box<dyn Error>> {
    Ok(Overrides {
        serve: ServeOverrides {
            host: env_string("SERVE_HOST"),
            http_port: env_number("SERVE_HTTP_PORT")?,
            https_port: env_number("SERVE_HTTPS_PORT")?,
            modes: env_string("SERVE_MODES").map(ModesInput::One),
            bind_attempts: env_number("SERVE_BIND_ATTEMPTS")?,
            rest_concurrency: env_number("SERVE_REST_CONCURRENCY")?,
            public_url: env_string("SERVE_PUBLIC_URL"),
            tls_cert: env_path("SERVE_TLS_CERT"),
            tls_key: env_path("SERVE_TLS_KEY"),
        },
        path: PathOverrides {
            config: env_path("PATH_CONFIG"),
            data: env_path("PATH_DATA"),
            media: env_path("PATH_MEDIA"),
            cache: env_path("PATH_CACHE"),
            site: env_path("PATH_SITE").or_else(|| env_path("PATH_PUBLIC")),
            site_override: env_path("PATH_SITE_OVERRIDE"),
            certificate: env_path("PATH_CERTIFICATE"),
            logs: env_path("PATH_LOGS"),
            runtime: env_path("PATH_RUNTIME"),
            database: env_path("PATH_DATABASE"),
            database_url: env_string("PATH_DATABASE_URL"),
        },
        media: MediaOverrides {
            mode: env_string("MEDIA_MODE"),
            root_name: env_string("MEDIA_ROOT_NAME"),
            sources_root: env_path("MEDIA_SOURCES_ROOT"),
            sources: None,
        },
        indexer: IndexerOverrides {
            image_extensions: env_list("INDEXER_IMAGE_EXTENSIONS"),
            animation_extensions: env_list("INDEXER_ANIMATION_EXTENSIONS"),
            vector_extensions: env_list("INDEXER_VECTOR_EXTENSIONS"),
            audio_extensions: env_list("INDEXER_AUDIO_EXTENSIONS"),
            video_containers: env_list("INDEXER_VIDEO_CONTAINERS"),
            video_codecs: env_list("INDEXER_VIDEO_CODECS"),
            audio_containers: env_list("INDEXER_AUDIO_CONTAINERS"),
            skip_animated_extensions: env_list("INDEXER_SKIP_ANIMATED_EXTENSIONS"),
        },
        preview: PreviewOverrides {
            sizes: env_sizes("PREVIEW_SIZES")?,
            transcode: TranscodeOverrides {
                enabled: env_bool("PREVIEW_TRANSCODE_ENABLED")?,
                encoder: env_string("PREVIEW_TRANSCODE_ENCODER"),
                time: env_number("PREVIEW_TRANSCODE_TIME")?,
            },
            scheduler: SchedulerOverrides {
                max_jobs: env_number("PREVIEW_SCHEDULER_MAX_JOBS")?,
                image_jobs: env_number("PREVIEW_SCHEDULER_IMAGE_JOBS")?,
                frame_jobs: env_number("PREVIEW_SCHEDULER_FRAME_JOBS")?,
                transcode_jobs: env_number("PREVIEW_SCHEDULER_TRANSCODE_JOBS")?,
                ffmpeg_threads: env_number("PREVIEW_SCHEDULER_FFMPEG_THREADS")?,
            },
        },
        tools: ToolsOverrides {
            ffmpeg: env_path("TOOLS_FFMPEG"),
            ffprobe: env_path("TOOLS_FFPROBE"),
            vips_home: env_path("TOOLS_VIPS_HOME"),
            disabled: env_list("TOOLS_DISABLED"),
        },
        cache: CacheOverrides {
            static_recheck_ms: env_number("CACHE_STATIC_RECHECK_MS")?,
        },
        auth: AuthOverrides {
            allow_signup: env_bool("AUTH_ALLOW_SIGNUP")?,
            token_days: env_number("AUTH_TOKEN_DAYS")?,
            bootstrap_admin_login: env_string("AUTH_BOOTSTRAP_ADMIN_LOGIN"),
            bootstrap_admin_password: env_string("AUTH_BOOTSTRAP_ADMIN_PASSWORD"),
            bootstrap_admin_nickname: env_string("AUTH_BOOTSTRAP_ADMIN_NICKNAME"),
        },
        log: log::env_overrides()?,
    })
}

fn parse_cli() -> Result<Overrides, Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // `admin create ...` is a separate command handled by `main`; the server
    // configuration ignores it and still loads server.toml and the environment.
    let admin_start = match (
        args.first().map(String::as_str),
        args.get(1).map(String::as_str),
    ) {
        (Some("admin"), _) => Some(2),
        (Some("cli"), Some("admin")) => Some(3),
        _ => None,
    };
    if let Some(start) = admin_start {
        return Ok(admin_overrides(&args, start));
    }
    let mut overrides = Overrides::default();
    let mut index = 0;

    while index < args.len() {
        let argument = &args[index];
        index += 1;

        if argument == "--help" || argument == "-h" {
            print!("{HELP}");
            std::process::exit(0);
        }
        if argument == "--version" || argument == "-V" {
            println!("wepics-server {}", env!("CARGO_PKG_VERSION"));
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
            "--serve-host" => {
                overrides.serve.host = Some(cli_string(&mut index, &args, flag, inline)?)
            }
            "--serve-http-port" => {
                overrides.serve.http_port = Some(cli_number(&mut index, &args, flag, inline)?)
            }
            "--serve-https-port" => {
                overrides.serve.https_port = Some(cli_number(&mut index, &args, flag, inline)?)
            }
            "--serve-modes" => {
                overrides.serve.modes = Some(ModesInput::One(cli_string(
                    &mut index, &args, flag, inline,
                )?))
            }
            "--serve-bind-attempts" => {
                overrides.serve.bind_attempts = Some(cli_number(&mut index, &args, flag, inline)?)
            }
            "--serve-rest-concurrency" => {
                overrides.serve.rest_concurrency =
                    Some(cli_number(&mut index, &args, flag, inline)?)
            }
            "--serve-public-url" => {
                overrides.serve.public_url = Some(cli_string(&mut index, &args, flag, inline)?)
            }
            "--serve-tls-cert" => {
                overrides.serve.tls_cert =
                    Some(PathBuf::from(cli_string(&mut index, &args, flag, inline)?))
            }
            "--serve-tls-key" => {
                overrides.serve.tls_key =
                    Some(PathBuf::from(cli_string(&mut index, &args, flag, inline)?))
            }
            "--path-config" => {
                overrides.path.config =
                    Some(PathBuf::from(cli_string(&mut index, &args, flag, inline)?))
            }
            "--path-data" => {
                overrides.path.data =
                    Some(PathBuf::from(cli_string(&mut index, &args, flag, inline)?))
            }
            "--path-media" => {
                overrides.path.media =
                    Some(PathBuf::from(cli_string(&mut index, &args, flag, inline)?))
            }
            "--path-cache" => {
                overrides.path.cache =
                    Some(PathBuf::from(cli_string(&mut index, &args, flag, inline)?))
            }
            "--path-site" | "--path-public" => {
                overrides.path.site =
                    Some(PathBuf::from(cli_string(&mut index, &args, flag, inline)?))
            }
            "--path-site-override" => {
                overrides.path.site_override =
                    Some(PathBuf::from(cli_string(&mut index, &args, flag, inline)?))
            }
            "--path-certificate" => {
                overrides.path.certificate =
                    Some(PathBuf::from(cli_string(&mut index, &args, flag, inline)?))
            }
            "--path-logs" => {
                overrides.path.logs =
                    Some(PathBuf::from(cli_string(&mut index, &args, flag, inline)?))
            }
            "--path-runtime" => {
                overrides.path.runtime =
                    Some(PathBuf::from(cli_string(&mut index, &args, flag, inline)?))
            }
            "--path-database" => {
                overrides.path.database =
                    Some(PathBuf::from(cli_string(&mut index, &args, flag, inline)?))
            }
            "--path-database-url" => {
                overrides.path.database_url = Some(cli_string(&mut index, &args, flag, inline)?)
            }
            "--media-mode" => {
                overrides.media.mode = Some(cli_string(&mut index, &args, flag, inline)?)
            }
            "--media-root-name" => {
                overrides.media.root_name = Some(cli_string(&mut index, &args, flag, inline)?)
            }
            "--media-sources-root" => {
                overrides.media.sources_root =
                    Some(PathBuf::from(cli_string(&mut index, &args, flag, inline)?))
            }
            "--indexer-image-extensions" => {
                overrides.indexer.image_extensions =
                    Some(cli_list(&mut index, &args, flag, inline)?)
            }
            "--indexer-animation-extensions" => {
                overrides.indexer.animation_extensions =
                    Some(cli_list(&mut index, &args, flag, inline)?)
            }
            "--indexer-vector-extensions" => {
                overrides.indexer.vector_extensions =
                    Some(cli_list(&mut index, &args, flag, inline)?)
            }
            "--indexer-audio-extensions" => {
                overrides.indexer.audio_extensions =
                    Some(cli_list(&mut index, &args, flag, inline)?)
            }
            "--indexer-video-containers" => {
                overrides.indexer.video_containers =
                    Some(cli_list(&mut index, &args, flag, inline)?)
            }
            "--indexer-video-codecs" => {
                overrides.indexer.video_codecs = Some(cli_list(&mut index, &args, flag, inline)?)
            }
            "--indexer-audio-containers" => {
                overrides.indexer.audio_containers =
                    Some(cli_list(&mut index, &args, flag, inline)?)
            }
            "--indexer-skip-animated-extensions" => {
                overrides.indexer.skip_animated_extensions =
                    Some(cli_list(&mut index, &args, flag, inline)?)
            }
            "--preview-sizes" => {
                overrides.preview.sizes = Some(cli_sizes(&mut index, &args, flag, inline)?)
            }
            "--preview-transcode-enabled" => {
                overrides.preview.transcode.enabled =
                    Some(cli_bool(&mut index, &args, flag, inline)?)
            }
            "--preview-transcode-encoder" => {
                overrides.preview.transcode.encoder =
                    Some(cli_string(&mut index, &args, flag, inline)?)
            }
            "--preview-transcode-time" => {
                overrides.preview.transcode.time =
                    Some(cli_number(&mut index, &args, flag, inline)?)
            }
            "--preview-scheduler-max-jobs" => {
                overrides.preview.scheduler.max_jobs =
                    Some(cli_number(&mut index, &args, flag, inline)?)
            }
            "--preview-scheduler-image-jobs" => {
                overrides.preview.scheduler.image_jobs =
                    Some(cli_number(&mut index, &args, flag, inline)?)
            }
            "--preview-scheduler-frame-jobs" => {
                overrides.preview.scheduler.frame_jobs =
                    Some(cli_number(&mut index, &args, flag, inline)?)
            }
            "--preview-scheduler-transcode-jobs" => {
                overrides.preview.scheduler.transcode_jobs =
                    Some(cli_number(&mut index, &args, flag, inline)?)
            }
            "--preview-scheduler-ffmpeg-threads" => {
                overrides.preview.scheduler.ffmpeg_threads =
                    Some(cli_number(&mut index, &args, flag, inline)?)
            }
            "--tools-ffmpeg" => {
                overrides.tools.ffmpeg =
                    Some(PathBuf::from(cli_string(&mut index, &args, flag, inline)?))
            }
            "--tools-ffprobe" => {
                overrides.tools.ffprobe =
                    Some(PathBuf::from(cli_string(&mut index, &args, flag, inline)?))
            }
            "--tools-vips-home" => {
                overrides.tools.vips_home =
                    Some(PathBuf::from(cli_string(&mut index, &args, flag, inline)?))
            }
            "--tools-disabled" => {
                overrides.tools.disabled = Some(cli_list(&mut index, &args, flag, inline)?)
            }
            "--cache-static-recheck-ms" => {
                overrides.cache.static_recheck_ms =
                    Some(cli_number(&mut index, &args, flag, inline)?)
            }
            "--auth-allow-signup" => {
                overrides.auth.allow_signup = Some(cli_bool(&mut index, &args, flag, inline)?)
            }
            "--auth-token-days" => {
                overrides.auth.token_days = Some(cli_number(&mut index, &args, flag, inline)?)
            }
            "--auth-bootstrap-admin-login" => {
                overrides.auth.bootstrap_admin_login =
                    Some(cli_string(&mut index, &args, flag, inline)?)
            }
            "--auth-bootstrap-admin-password" => {
                overrides.auth.bootstrap_admin_password =
                    Some(cli_string(&mut index, &args, flag, inline)?)
            }
            "--auth-bootstrap-admin-nickname" => {
                overrides.auth.bootstrap_admin_nickname =
                    Some(cli_string(&mut index, &args, flag, inline)?)
            }
            "--log-level" => {
                overrides.log.level = Some(cli_number(&mut index, &args, flag, inline)?)
            }
            "--log-format" => {
                overrides.log.format = Some(cli_number(&mut index, &args, flag, inline)?)
            }
            "--log-rotate" => {
                overrides.log.rotate = Some(cli_number(&mut index, &args, flag, inline)?)
            }
            "--log-ansi" => overrides.log.ansi = Some(cli_number(&mut index, &args, flag, inline)?),
            "--log-on-error" => {
                overrides.log.on_error = Some(cli_number(&mut index, &args, flag, inline)?)
            }
            "--log-default" => {
                overrides.log.default = Some(cli_list(&mut index, &args, flag, inline)?)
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

const HELP: &str = "\
Wepics Server

Usage: wepics-server [OPTIONS]

Configuration is layered (lowest to highest priority):
  server.toml < environment < command line

The default file is server.toml; legacy config.toml is read as a fallback.
The file is created on first start.

Options:
  --serve-host <IP>                Bind IP address (SERVE_HOST), default 0.0.0.0
  --serve-http-port <PORT>         HTTP port (SERVE_HTTP_PORT), default 33680
  --serve-https-port <PORT>        HTTPS port (SERVE_HTTPS_PORT), default 33643
  --serve-modes <LIST>             Transports: rest, ipc or both (SERVE_MODES), default both
  --serve-bind-attempts <N>        Port probes when busy (SERVE_BIND_ATTEMPTS)
  --serve-rest-concurrency <N>     Max concurrent REST requests (SERVE_REST_CONCURRENCY)
  --serve-public-url <URL>         Canonical origin for OG tags (SERVE_PUBLIC_URL)
  --serve-tls-cert <PATH>          Certificate (SERVE_TLS_CERT)
  --serve-tls-key <PATH>           Private key (SERVE_TLS_KEY)

  --path-config <PATH>             Config file location (PATH_CONFIG)
  --path-data <PATH>               Data root (PATH_DATA), default data
  --path-media <PATH>              Media library (PATH_MEDIA)
  --path-cache <PATH>              Preview cache (PATH_CACHE)
  --path-site <PATH>               Built frontend (PATH_SITE), default site
  --path-site-override <PATH>      User site overrides (PATH_SITE_OVERRIDE)
  --path-certificate <PATH>        TLS certificate dir (PATH_CERTIFICATE)
  --path-logs <PATH>               File log directory (PATH_LOGS)
  --path-runtime <PATH>            Runtime/PID directory (PATH_RUNTIME)
  --path-database <PATH>           SQLite file (PATH_DATABASE)
  --path-database-url <URL>        SQLite URL (PATH_DATABASE_URL)

  --media-mode <MODE>              legacy | library (MEDIA_MODE)
  --media-root-name <NAME>         Virtual library root name (MEDIA_ROOT_NAME)
  --media-sources-root <PATH>      Remap sources under this folder (MEDIA_SOURCES_ROOT)

  --indexer-image-extensions <LIST>      INDEXER_IMAGE_EXTENSIONS
  --indexer-animation-extensions <LIST>  INDEXER_ANIMATION_EXTENSIONS
  --indexer-vector-extensions <LIST>     INDEXER_VECTOR_EXTENSIONS
  --indexer-audio-extensions <LIST>      INDEXER_AUDIO_EXTENSIONS
  --indexer-video-containers <LIST>      INDEXER_VIDEO_CONTAINERS
  --indexer-video-codecs <LIST>          INDEXER_VIDEO_CODECS
  --indexer-audio-containers <LIST>      INDEXER_AUDIO_CONTAINERS
  --indexer-skip-animated-extensions <LIST>  INDEXER_SKIP_ANIMATED_EXTENSIONS

  Lists accept \"...\" to include the defaults and \"*\" to accept any value.

  --preview-sizes <LIST>           Allowed sizes (PREVIEW_SIZES)
  --preview-transcode-enabled <BOOL>  PREVIEW_TRANSCODE_ENABLED
  --preview-transcode-encoder <NAME>  PREVIEW_TRANSCODE_ENCODER
  --preview-transcode-time <SECONDS>  PREVIEW_TRANSCODE_TIME
  --preview-scheduler-max-jobs <N>    PREVIEW_SCHEDULER_MAX_JOBS
  --preview-scheduler-image-jobs <N>  PREVIEW_SCHEDULER_IMAGE_JOBS
  --preview-scheduler-frame-jobs <N>  PREVIEW_SCHEDULER_FRAME_JOBS
  --preview-scheduler-transcode-jobs <N>  PREVIEW_SCHEDULER_TRANSCODE_JOBS
  --preview-scheduler-ffmpeg-threads <N>  PREVIEW_SCHEDULER_FFMPEG_THREADS

  --tools-ffmpeg <PATH>            FFmpeg binary (TOOLS_FFMPEG)
  --tools-ffprobe <PATH>           FFprobe binary (TOOLS_FFPROBE)
  --tools-vips-home <PATH>         libvips prefix (TOOLS_VIPS_HOME)
  --tools-disabled <LIST>          Force tools off (TOOLS_DISABLED)

  --cache-static-recheck-ms <MS>   CACHE_STATIC_RECHECK_MS

  --auth-allow-signup <BOOL>       Open registration (AUTH_ALLOW_SIGNUP)
  --auth-token-days <DAYS>         Token lifetime (AUTH_TOKEN_DAYS)
  --auth-bootstrap-admin-login <LOGIN>      AUTH_BOOTSTRAP_ADMIN_LOGIN
  --auth-bootstrap-admin-password <PASSWORD> AUTH_BOOTSTRAP_ADMIN_PASSWORD
  --auth-bootstrap-admin-nickname <NAME>    AUTH_BOOTSTRAP_ADMIN_NICKNAME

  --log-level <LEVEL>              off|error|warn|info|debug|trace (LOG_LEVEL)
  --log-format <FORMAT>            text|json (LOG_FORMAT)
  --log-rotate <WHEN>              never|hourly|daily (LOG_ROTATE)
  --log-ansi <WHEN>                auto|always|never (LOG_ANSI)
  --log-on-error <MODE>            warn|fail (LOG_ON_ERROR)
  --log-default <LIST>             Default sinks (LOG_DEFAULT)
  --log-sink <NAME>.<FIELD>=<V>    Sink override (LOG_SINK__NAME__FIELD)
  --log-module <NAME>.<FIELD>=<V>  Module override (LOG_MODULE__NAME__FIELD)

  Sink fields: type, level, format, rotate, ansi, file, filename.
  Module fields: level, sinks.

  -h, --help                       Show this help
  -V, --version                    Show the version
";

fn cli_string(
    index: &mut usize,
    args: &[String],
    flag: &str,
    inline: Option<String>,
) -> Result<String, Box<dyn Error>> {
    inline
        .or_else(|| {
            let value = args.get(*index)?;
            *index += 1;
            Some(value.clone())
        })
        .ok_or_else(|| format!("{flag} needs a value").into())
}

fn cli_number<T: FromStr>(
    index: &mut usize,
    args: &[String],
    flag: &str,
    inline: Option<String>,
) -> Result<T, Box<dyn Error>>
where
    T::Err: Display,
{
    let value = cli_string(index, args, flag, inline)?;
    value
        .parse()
        .map_err(|err| format!("invalid {flag} `{value}`: {err}").into())
}

fn cli_bool(
    index: &mut usize,
    args: &[String],
    flag: &str,
    inline: Option<String>,
) -> Result<bool, Box<dyn Error>> {
    if let Some(value) = inline {
        return parse_bool(&value)
            .ok_or_else(|| format!("invalid {flag} `{value}` (use true or false)").into());
    }

    // A bare flag means true; a following value may say false.
    match args.get(*index) {
        Some(value) if !value.starts_with("--") => {
            *index += 1;
            parse_bool(value)
                .ok_or_else(|| format!("invalid {flag} `{value}` (use true or false)").into())
        }
        _ => Ok(true),
    }
}

fn cli_list(
    index: &mut usize,
    args: &[String],
    flag: &str,
    inline: Option<String>,
) -> Result<Vec<String>, Box<dyn Error>> {
    Ok(split_list(&cli_string(index, args, flag, inline)?))
}

fn cli_sizes(
    index: &mut usize,
    args: &[String],
    flag: &str,
    inline: Option<String>,
) -> Result<Vec<u32>, Box<dyn Error>> {
    let value = cli_string(index, args, flag, inline)?;
    parse_sizes(&value).map_err(|err| format!("invalid {flag} `{value}`: {err}").into())
}

fn env_string(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn env_path(name: &str) -> Option<PathBuf> {
    env_string(name).map(PathBuf::from)
}

fn env_list(name: &str) -> Option<Vec<String>> {
    env_string(name).map(|value| split_list(&value))
}

fn env_number<T: FromStr>(name: &str) -> Result<Option<T>, Box<dyn Error>>
where
    T::Err: Display,
{
    match env_string(name) {
        Some(value) => value
            .parse()
            .map(Some)
            .map_err(|err| format!("invalid {name} `{value}`: {err}").into()),
        None => Ok(None),
    }
}

fn env_sizes(name: &str) -> Result<Option<Vec<u32>>, Box<dyn Error>> {
    match env_string(name) {
        Some(value) => parse_sizes(&value)
            .map(Some)
            .map_err(|err| format!("invalid {name} `{value}`: {err}").into()),
        None => Ok(None),
    }
}

fn env_bool(name: &str) -> Result<Option<bool>, Box<dyn Error>> {
    match env_string(name) {
        Some(value) => parse_bool(&value)
            .map(Some)
            .ok_or_else(|| format!("invalid {name} `{value}` (use true or false)").into()),
        None => Ok(None),
    }
}

fn split_list(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(|item| item.trim().to_string())
        .filter(|item| !item.is_empty())
        .collect()
}

fn parse_sizes(raw: &str) -> Result<Vec<u32>, String> {
    let mut sizes = Vec::new();
    for item in split_list(raw) {
        let size: u32 = item
            .parse()
            .map_err(|err| format!("`{item}` is not a number: {err}"))?;
        sizes.push(size);
    }
    Ok(sizes)
}

fn host_setting(value: Option<String>) -> Result<String, Box<dyn Error>> {
    match value {
        Some(host) => {
            let host = host.trim();
            if host.is_empty() {
                return Err("serve.host must not be empty; omit it to use 0.0.0.0".into());
            }
            host.parse::<std::net::IpAddr>().map_err(|_| {
                format!(
                    "serve.host must be a valid IP address (for example 0.0.0.0 or ::), \
                     got `{host}`"
                )
            })?;
            Ok(host.to_string())
        }
        None => Ok("0.0.0.0".to_string()),
    }
}

fn port_setting(key: &str, value: Option<u32>, default: u16) -> Result<u16, Box<dyn Error>> {
    match value {
        Some(port) if port == 0 || port > u32::from(u16::MAX) => {
            Err(format!("{key} must be between 1 and 65535").into())
        }
        Some(port) => Ok(port as u16),
        None => Ok(default),
    }
}

fn positive_u16(key: &str, value: Option<u16>, default: u16) -> Result<u16, Box<dyn Error>> {
    match value {
        Some(0) => Err(format!("{key} must be greater than 0").into()),
        Some(value) => Ok(value),
        None => Ok(default),
    }
}

fn positive_u32(key: &str, value: Option<u32>, default: u32) -> Result<u32, Box<dyn Error>> {
    match value {
        Some(0) => Err(format!("{key} must be greater than 0").into()),
        Some(value) => Ok(value),
        None => Ok(default),
    }
}

fn positive_optional_u32(key: &str, value: Option<u32>) -> Result<Option<u32>, Box<dyn Error>> {
    match value {
        Some(0) => Err(format!("{key} must be greater than 0").into()),
        other => Ok(other),
    }
}

/// Required path: an explicitly empty value is a mistake, not a default.
fn non_empty_path(key: &str, value: Option<PathBuf>) -> Result<Option<PathBuf>, Box<dyn Error>> {
    match value {
        Some(path) if path.as_os_str().is_empty() => Err(format!("{key} must not be empty").into()),
        other => Ok(other),
    }
}

/// Optional path: an empty value means "not set" (for example an empty
/// `tls_cert` or `tools.ffmpeg`).
fn optional_path(value: Option<PathBuf>) -> Option<PathBuf> {
    value.filter(|path| !path.as_os_str().is_empty())
}

/// Validates a comma-separated list setting.
fn list_setting(
    key: &str,
    values: Option<Vec<String>>,
    allow_empty: bool,
) -> Result<Option<String>, Box<dyn Error>> {
    let Some(values) = values else {
        return Ok(None);
    };

    let mut cleaned = Vec::with_capacity(values.len());
    for value in values {
        let value = value.trim();
        if value.is_empty() {
            return Err(format!("{key} must not contain empty entries").into());
        }
        cleaned.push(value.to_string());
    }

    if cleaned.is_empty() && !allow_empty {
        return Err(format!("{key} must not be empty; remove it to use defaults").into());
    }

    Ok(Some(cleaned.join(",")))
}

/// Like [`list_setting`], but every entry must be a plain extension.
fn extension_setting(
    key: &str,
    values: Option<Vec<String>>,
    allow_empty: bool,
) -> Result<Option<String>, Box<dyn Error>> {
    let Some(values) = values else {
        return Ok(None);
    };

    let mut cleaned = Vec::with_capacity(values.len());
    for value in values {
        let value = value.trim();
        if value == "..." || value == "*" {
            cleaned.push(value.to_string());
            continue;
        }
        let extension = value.trim_start_matches('.');
        if extension.is_empty() {
            return Err(format!("{key} must not contain empty entries").into());
        }
        if !extension.chars().all(|ch| ch.is_ascii_alphanumeric()) {
            return Err(format!(
                "{key} contains an invalid extension `{value}` (use letters and digits)"
            )
            .into());
        }
        cleaned.push(value.to_string());
    }

    if cleaned.is_empty() && !allow_empty {
        return Err(format!("{key} must not be empty; remove it to use defaults").into());
    }

    Ok(Some(cleaned.join(",")))
}

/// Positive, sorted and deduplicated preview sizes. An explicitly empty list or
/// a zero entry is an error; omit `preview.sizes` to use the defaults.
fn size_setting(sizes: Option<Vec<u32>>) -> Result<Vec<u32>, Box<dyn Error>> {
    let Some(mut sizes) = sizes else {
        return Ok(DEFAULT_PREVIEW_SIZES.to_vec());
    };

    if sizes.is_empty() {
        return Err("preview.sizes must not be empty; remove it to use defaults".into());
    }
    if sizes.contains(&0) {
        return Err("preview.sizes entries must be greater than 0".into());
    }

    sizes.sort_unstable();
    sizes.dedup();
    Ok(sizes)
}

/// Parses `TOOLS_DISABLED`. Unknown entries are ignored with a warning so a
/// typo cannot silently disable the wrong thing.
fn tool_list(raw: Option<&[String]>) -> Vec<String> {
    let Some(raw) = raw else {
        return Vec::new();
    };

    let mut seen = std::collections::HashSet::new();
    raw.iter()
        .filter_map(|token| {
            let token = token.trim().to_ascii_lowercase();
            let tool = match token.as_str() {
                "libvips" | "vips" => "vips".to_string(),
                "ffmpeg" => "ffmpeg".to_string(),
                "ffprobe" => "ffprobe".to_string(),
                "" => return None,
                _ => {
                    eprintln!("Warning:  ignoring unknown TOOLS_DISABLED entry `{token}`");
                    return None;
                }
            };

            seen.insert(tool.clone()).then_some(tool)
        })
        .collect()
}

pub(crate) fn parse_bool(value: &str) -> Option<bool> {
    match value.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

/// Locates a bundled media tool.
///
/// Lookup order: next to the executable (`tools/ffmpeg/`, `ffmpeg/`,
/// `ffmpeg/bin/`, `bin/`), then platform resource directories (`../Resources`
/// on macOS, `../lib` on Linux), then the working directory, and finally the
/// bare name on `PATH`. A packaged build ships `tools/ffmpeg/ffmpeg` beside
/// the server, while development keeps using the system installation.
pub(crate) fn resolve_tool(name: &str) -> PathBuf {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let mut dirs: Vec<PathBuf> = Vec::new();

    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        dirs.push(dir.to_path_buf());
        dirs.push(dir.join("bin"));
        dirs.push(dir.join("ffmpeg"));
        dirs.push(dir.join("ffmpeg").join("bin"));
        dirs.push(dir.join("tools"));
        dirs.push(dir.join("tools").join("ffmpeg"));
        dirs.push(dir.join("tools").join("ffmpeg").join("bin"));
        // App bundles and Linux packages keep resources one level above the
        // binary: macOS in `Contents/Resources`, Deb in `usr/lib`.
        if let Some(contents) = dir.parent() {
            dirs.push(contents.join("Resources"));
            dirs.push(contents.join("Resources").join("bin"));
            dirs.push(contents.join("Resources").join("ffmpeg").join("bin"));
            dirs.push(contents.join("Resources").join("tools").join("ffmpeg"));
            dirs.push(contents.join("lib"));
            dirs.push(contents.join("lib").join("ffmpeg").join("bin"));
            dirs.push(contents.join("lib").join("tools").join("ffmpeg"));
        }
    }

    let cwd = std::env::current_dir().unwrap_or_default();
    let server_root = cwd.join("crates").join("server");
    for base in [&cwd, &server_root] {
        dirs.push(base.join("bin"));
        dirs.push(base.join("ffmpeg"));
        dirs.push(base.join("tools").join("ffmpeg"));
        dirs.push(base.join("tools").join("ffmpeg").join("bin"));
        dirs.push(base.join("tools").join("vips").join("bin"));
    }

    for dir in dirs {
        let candidate = dir.join(&file);
        if candidate.is_file() {
            return candidate;
        }
    }

    PathBuf::from(name)
}

pub(super) fn expand_tilde(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if text == "~" {
        return user_home();
    }
    if let Some(rest) = text.strip_prefix("~/").or_else(|| text.strip_prefix("~\\")) {
        return user_home().join(rest);
    }
    path.to_path_buf()
}

fn user_home() -> PathBuf {
    #[cfg(windows)]
    if let Some(value) = std::env::var_os("USERPROFILE") {
        return PathBuf::from(value);
    }
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub(super) fn resolve_path(base: &Path, path: PathBuf) -> PathBuf {
    if path.is_absolute() {
        path
    } else {
        base.join(path)
    }
}

/// Like [`resolve_path`], but leaves a bare executable name alone so the
/// `PATH` fallback keeps working.
fn resolve_tool_path(base: &Path, path: PathBuf) -> PathBuf {
    if path.is_absolute() || path.components().count() == 1 {
        path
    } else {
        base.join(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn higher_layers_win() {
        let file = Overrides {
            serve: ServeOverrides {
                http_port: Some(8080),
                host: Some("127.0.0.1".to_string()),
                ..ServeOverrides::default()
            },
            preview: PreviewOverrides {
                sizes: Some(vec![100]),
                ..PreviewOverrides::default()
            },
            ..Overrides::default()
        };
        let env = Overrides {
            serve: ServeOverrides {
                http_port: Some(9090),
                ..ServeOverrides::default()
            },
            ..Overrides::default()
        };
        let cli = Overrides {
            preview: PreviewOverrides {
                transcode: TranscodeOverrides {
                    time: Some(20),
                    ..TranscodeOverrides::default()
                },
                ..PreviewOverrides::default()
            },
            ..Overrides::default()
        };

        let mut merged = file;
        merged.overlay(env);
        merged.overlay(cli);
        let config = merged
            .resolve(Path::new(""), PathBuf::from("config.toml"))
            .unwrap();

        assert_eq!(config.serve.http_port, 9090);
        assert_eq!(config.serve.host, "127.0.0.1");
        assert_eq!(config.preview.sizes, vec![100]);
        assert_eq!(config.preview.transcode.seconds, 20);
    }

    #[test]
    fn media_sources_enable_library_mode() {
        let text = r#"
[media]
root_name = "My Library"

[[media.sources]]
id = "pictures"
path = "/tmp/pictures"
type = "folder"
enabled = true
virtual_parent = "Albums"
"#;
        let overrides: Overrides = toml::from_str(text).unwrap();
        let config = overrides
            .resolve(Path::new(""), PathBuf::from("config.toml"))
            .unwrap();
        assert_eq!(config.media.mode, LibraryMode::Library);
        assert_eq!(config.media.root_name, "My Library");
        assert_eq!(config.media.sources.len(), 1);
        assert_eq!(config.media.sources[0].id, "pictures");
        assert_eq!(config.media.sources[0].virtual_parent, "Albums");
        assert!(config.media.sources[0].enabled);
    }

    #[test]
    fn generated_config_parses_with_logging_defaults() {
        let text = default_config(Path::new("config.toml"));
        assert!(text.contains("[log]"));
        assert!(text.contains("[log.sinks.stderr]"));
        assert!(
            text.contains(
                "Modules: core, http, access, db, indexer, thumbnail, transcode, storage"
            )
        );
        assert!(text.contains("format = \"tabbed\""));

        let overrides: Overrides = toml::from_str(&text).unwrap();
        let config = overrides
            .resolve(Path::new(""), PathBuf::from("config.toml"))
            .unwrap();

        assert_eq!(config.log.level, crate::config::log::Level::Info);
        assert_eq!(
            config.log.default,
            vec!["stderr".to_string(), "app_file".to_string()]
        );
        assert_eq!(
            config.log.modules["access"].sinks,
            vec!["access_file".to_string()]
        );
        assert_eq!(
            config.log.sinks["access_file"].format,
            crate::config::log::Format::Tabbed
        );
    }

    #[test]
    fn sizes_are_validated_sorted_and_deduplicated() {
        assert_eq!(
            size_setting(Some(vec![720, 144, 720])).unwrap(),
            vec![144, 720]
        );
        assert_eq!(size_setting(None).unwrap(), DEFAULT_PREVIEW_SIZES.to_vec());
        assert!(size_setting(Some(Vec::new())).is_err());
        assert!(size_setting(Some(vec![0, 144])).is_err());
    }

    #[test]
    fn zero_size_is_kept_for_validation() {
        assert_eq!(parse_sizes("144,0").unwrap(), vec![144, 0]);
    }

    #[test]
    fn empty_and_zero_settings_are_rejected() {
        assert!(host_setting(Some("   ".to_string())).is_err());
        assert!(host_setting(Some("localhost".to_string())).is_err());
        assert_eq!(
            host_setting(Some("127.0.0.1".to_string())).unwrap(),
            "127.0.0.1"
        );
        assert_eq!(host_setting(Some("::1".to_string())).unwrap(), "::1");

        assert!(port_setting("serve.http_port", Some(0), 1).is_err());
        assert!(port_setting("serve.http_port", Some(70_000), 1).is_err());
        assert_eq!(
            port_setting("serve.http_port", Some(65_535), 1).unwrap(),
            65_535
        );
        assert!(positive_u16("serve.bind_attempts", Some(0), 1).is_err());
        assert!(positive_u32("preview.transcode.time", Some(0), 10).is_err());
        assert!(non_empty_path("path.data", Some(PathBuf::new())).is_err());
        assert!(list_setting("indexer.image_extensions", Some(Vec::new()), false).is_err());
        assert!(list_setting("indexer.video_codecs", Some(vec!["".to_string()]), false).is_err());
        assert!(
            extension_setting(
                "indexer.image_extensions",
                Some(vec!["jp g".to_string()]),
                false
            )
            .is_err()
        );
        assert!(
            extension_setting(
                "indexer.image_extensions",
                Some(vec!["...".to_string(), "*".to_string()]),
                false
            )
            .is_ok()
        );

        // Empty optional lists and paths mean "not set", not an error.
        assert_eq!(
            list_setting("indexer.audio_containers", Some(Vec::new()), true).unwrap(),
            Some(String::new())
        );
        assert_eq!(optional_path(Some(PathBuf::new())), None);
    }

    #[test]
    fn default_file_contains_every_group() {
        let text = default_config(Path::new("data/config/config.toml"));

        for section in [
            "[serve]",
            "[path]",
            "[indexer]",
            "[preview]",
            "[preview.transcode]",
            "[preview.scheduler]",
            "[tools]",
            "[cache]",
        ] {
            assert!(text.contains(section), "missing {section}");
        }
        assert!(text.contains("http_port = 33680"));
        assert!(text.contains("sizes = [144, 240, 360, 480, 720, 1080]"));
        assert!(text.contains("time = 10"));
    }

    #[test]
    fn default_file_is_valid_toml() {
        let text = default_config(Path::new("data/config/config.toml"));
        let parsed: Overrides = toml::from_str(&text).unwrap();

        assert_eq!(parsed.serve.http_port, Some(u32::from(DEFAULT_HTTP_PORT)));
        assert_eq!(
            parsed.preview.transcode.time,
            Some(DEFAULT_TRANSCODE_SECONDS)
        );
        assert_eq!(parsed.preview.sizes.as_deref(), Some(DEFAULT_PREVIEW_SIZES));
    }

    #[test]
    fn disabled_tools_are_normalized_and_unknown_entries_ignored() {
        let raw = split_list("FFmpeg, libvips,ffprobe,ffmpeg, nope");
        assert_eq!(tool_list(Some(&raw)), vec!["ffmpeg", "vips", "ffprobe"]);
        assert!(tool_list(None).is_empty());
        assert!(tool_list(Some(&split_list(" , "))).is_empty());
    }

    #[test]
    fn scheduler_limits_parse_and_reject_zero() {
        let raw = r#"
[preview.scheduler]
max_jobs = 2
image_jobs = 1
frame_jobs = 1
transcode_jobs = 1
ffmpeg_threads = 1
"#;
        let parsed: Overrides = toml::from_str(raw).unwrap();
        assert_eq!(parsed.preview.scheduler.max_jobs, Some(2));
        assert_eq!(parsed.preview.scheduler.transcode_jobs, Some(1));
        assert_eq!(parsed.preview.scheduler.ffmpeg_threads, Some(1));

        assert!(positive_optional_u32("preview.scheduler.max_jobs", Some(0)).is_err());
        assert_eq!(
            positive_optional_u32("preview.scheduler.max_jobs", Some(2)).unwrap(),
            Some(2)
        );
        assert_eq!(
            positive_optional_u32("preview.scheduler.max_jobs", None).unwrap(),
            None
        );
    }
}
