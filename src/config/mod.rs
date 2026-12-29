//! Runtime configuration for the server.
//!
//! Values are layered, from lowest to highest priority:
//!
//! 1. `server.toml` (legacy fallback `config.toml`; created with documented
//!    defaults when it is missing),
//! 2. environment variables (`SERVE_HTTP_PORT`, `PATH_DATA`, ...),
//! 3. command-line flags (`--serve-http-port`, `--path-data`, ...).
//!
//! All three layers use the same key names. A key such as `serve.http_port`
//! maps to `SERVE_HTTP_PORT` and to `--serve-http-port`; `preview.transcode.time`
//! maps to `PREVIEW_TRANSCODE_TIME` and `--preview-transcode-time`. The
//! effective values are collected in [`AppConfig`], the only object the rest of
//! the server reads.
//!
//! The default file is grouped as follows:
//!
//! ```toml
//! [serve]
//! host = "0.0.0.0"
//! http_port = 33680
//! https_port = 33643
//!
//! [path]
//! # defaults are resolved from the installation layout
//! # data = "data"
//! # site = "site"
//!
//! [indexer]
//! image_extensions = ["jpg", "png"]
//!
//! [preview]
//! sizes = [144, 240, 360, 480, 720, 1080]
//!
//! [preview.transcode]
//! enabled = true
//! time = 10
//!
//! [preview.scheduler]
//! # Omitted keys use adaptive defaults from the logical CPU count.
//! # max_jobs = 2
//! # image_jobs = 2
//! # frame_jobs = 1
//! # transcode_jobs = 1
//! # ffmpeg_threads = 1
//!
//! [tools]
//! # ffmpeg = "tools/ffmpeg/ffmpeg"
//!
//! [cache]
//! static_recheck_ms = 5000
//!
//! [log]
//! level = "info"
//! default = ["stderr", "app_file"]
//!
//! [log.sinks.stderr]
//! type = "stderr"
//! level = "warn"
//!
//! [log.sinks.app_file]
//! type = "file"
//! filename = "wepics.log"
//!
//! [log.modules.access]
//! sinks = ["access_file"]
//! ```
//!
//! The built-in log modules are `core`, `http`, `access`, `db`, `indexer`,
//! `thumbnail`, `transcode` and `storage`; `preview` is an alias for
//! `thumbnail` + `transcode`.
//!
//! Relative paths are resolved against the same base as the defaults: the
//! application root in the all-in-one layout, or the working directory during
//! development. Installed layouts get absolute defaults from `wepics-paths`.
//!
//! All storage defaults hang off a single root folder, [`PathConfig::data`]
//! (`PATH_DATA`, `data` by default):
//!
//! ```text
//! <data>/media              PATH_MEDIA
//! <cache>/                  PATH_CACHE (previews + compressed site)
//! <cache>/site              precompressed static files (.br / .gz)
//! <cache>/frames/v1         extracted video/animation frames (lossless PNG)
//! <data>/database/wepics.db PATH_DATABASE
//! <certificate>/cert.pem    SERVE_TLS_CERT, generated when missing
//! <certificate>/key.pem     SERVE_TLS_KEY, generated when missing
//! <config>/server.toml      PATH_CONFIG
//! <logs>/                   app_file, access_file (LOG_*)
//! ```

mod loader;
pub mod log;
pub mod port;
pub mod probe;
pub mod report;
pub mod support;
pub mod tls;
pub mod tools;
pub mod vips;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use support::MediaSupport;

/// Root for everything the server writes when `PATH_DATA` is not set.
///
/// The value is baked in at build time, so a branded/portable build can ship
/// with its own folder without any runtime configuration:
///
/// ```text
/// cargo build --release --config 'env.WEPICS_DATA_DIR="wepics-data"'
/// ```
///
/// A relative value is still resolved against the working directory (or the
/// executable's directory in an installed layout), exactly like `PATH_DATA`.
pub const DEFAULT_DATA_DIR: &str = match option_env!("WEPICS_DATA_DIR") {
    Some(dir) if !dir.is_empty() => dir,
    _ => "data",
};
pub const DEFAULT_SITE_DIR: &str = "site";
pub const LEGACY_SITE_DIR: &str = "public";
pub const DEFAULT_SITE_OVERRIDE_DIR: &str = "site-override";
pub const DEFAULT_CERTIFICATE_DIR: &str = "certificate";
pub const DEFAULT_CACHE_DIR: &str = "cache";
pub const DEFAULT_LOGS_DIR: &str = "logs";
pub const DEFAULT_RUNTIME_DIR: &str = "run";
pub const CONFIG_DIR: &str = "config";
pub const DEFAULT_CONFIG_FILE: &str = "server.toml";
pub const LEGACY_CONFIG_FILE: &str = "config.toml";
pub const DEFAULT_DATABASE_DIR: &str = "database";
pub const DEFAULT_LIBRARY_EXPORTS_DIR: &str = "libraries";
pub const DEFAULT_HTTP_PORT: u16 = 33680;
pub const DEFAULT_HTTPS_PORT: u16 = 33643;
pub const DEFAULT_BIND_ATTEMPTS: u16 = 1;
/// Extra SQLite connections kept outside the REST concurrency limit so local
/// IPC metadata requests never wait for a REST reader.
pub const LOCAL_DB_CONNECTIONS: u32 = 4;
pub const DEFAULT_TRANSCODE_SECONDS: u32 = 10;
pub const DEFAULT_STATIC_RECHECK_MS: u64 = 5000;

/// Sizes exposed by the client unless `preview.sizes` overrides them.
pub const DEFAULT_PREVIEW_SIZES: &[u32] = &[144, 240, 360, 480, 720, 1080];

/// Adaptive REST concurrency cap that leaves local IPC headroom.
pub fn default_rest_concurrency() -> u32 {
    let cores = std::thread::available_parallelism()
        .map(|cores| cores.get())
        .unwrap_or(1);
    if cores <= 2 {
        1
    } else {
        ((cores / 2) as u32).clamp(2, 8)
    }
}

/// Enabled network transports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServeModes {
    /// HTTP/HTTPS, REST API and web UI.
    pub rest: bool,
    /// Local named pipe (Windows) or Unix domain socket.
    pub ipc: bool,
}

impl Default for ServeModes {
    fn default() -> Self {
        Self {
            rest: true,
            ipc: true,
        }
    }
}

impl ServeModes {
    pub const REST_ONLY: Self = Self {
        rest: true,
        ipc: false,
    };
    pub const IPC_ONLY: Self = Self {
        rest: false,
        ipc: true,
    };

    /// Parses `rest`, `ipc`, `both` or a comma/space separated list.
    pub fn parse(raw: &str) -> Result<Self, String> {
        let mut modes = Self {
            rest: false,
            ipc: false,
        };
        let mut any = false;
        for part in raw
            .split([',', ' ', ';'])
            .map(str::trim)
            .filter(|part| !part.is_empty())
        {
            any = true;
            match part.to_ascii_lowercase().as_str() {
                "rest" | "http" | "https" => modes.rest = true,
                "ipc" | "pipe" | "socket" => modes.ipc = true,
                "both" | "all" => {
                    modes.rest = true;
                    modes.ipc = true;
                }
                other => return Err(format!("unknown serve mode `{other}`")),
            }
        }
        if !any || (!modes.rest && !modes.ipc) {
            return Err("serve.modes must include rest and/or ipc".into());
        }
        Ok(modes)
    }

    pub fn names(self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.rest {
            out.push("rest");
        }
        if self.ipc {
            out.push("ipc");
        }
        out
    }
}

/// HTTP/HTTPS listeners and public URL settings.
#[derive(Debug, Clone)]
pub struct ServeConfig {
    /// Interface to bind, for example `0.0.0.0`, `127.0.0.1` or `::`.
    pub host: String,
    pub http_port: u16,
    pub https_port: u16,
    /// Enabled transports; default is both REST and local IPC.
    pub modes: ServeModes,
    /// How many ports to probe when the configured one is busy.
    pub bind_attempts: u16,
    /// Maximum concurrent REST API/preview handlers. Local IPC bypasses this
    /// gate and always has reserved capacity.
    pub rest_concurrency: u32,
    /// Public origin for canonical/OG URLs. When unset, the request host wins.
    pub public_url: Option<String>,
    /// Certificate paths. They are only used when both files exist; otherwise
    /// the defaults under `path.data/cert` are used.
    pub tls_cert: Option<PathBuf>,
    pub tls_key: Option<PathBuf>,
}

impl ServeConfig {
    /// SQLite pool size: REST capacity plus connections reserved for local IPC.
    pub fn db_max_connections(&self) -> u32 {
        self.rest_concurrency.saturating_add(LOCAL_DB_CONNECTIONS)
    }

    pub fn http_addr(&self) -> Result<SocketAddr, String> {
        socket_addr(&self.host, self.http_port)
    }

    pub fn https_addr(&self) -> Result<SocketAddr, String> {
        socket_addr(&self.host, self.https_port)
    }
}

fn socket_addr(host: &str, port: u16) -> Result<SocketAddr, String> {
    let host = host.trim();
    let host = if host.is_empty() { "0.0.0.0" } else { host };
    // `host:port` is ambiguous for IPv6; the brackets make it parseable.
    let text = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };

    text.parse()
        .map_err(|err| format!("invalid listen address `{text}`: {err}"))
}

/// Filesystem layout.
#[derive(Debug, Clone)]
pub struct PathConfig {
    /// Location of the loaded `server.toml` (or legacy `config.toml`).
    pub config: PathBuf,
    /// Root for writable server state (database, media, certificates, logs
    /// unless overridden separately).
    pub data: PathBuf,
    pub media: PathBuf,
    pub cache: PathBuf,
    /// Built frontend resources (`site/` or `Site/`; legacy `public/`).
    pub site: PathBuf,
    /// User overrides of files in [`Self::site`].
    pub site_override: PathBuf,
    /// SQLite file used when `database_url` is not set.
    pub database: PathBuf,
    /// Explicit SQLite connection string. When `None`, [`Self::database`] is
    /// used instead, which avoids URL-escaping issues with Windows paths.
    pub database_url: Option<String>,
    /// Directory for generated/configured TLS certificates.
    pub certificate: PathBuf,
    /// Directory for file log sinks.
    pub logs: PathBuf,
    /// Runtime directory for PID files and future sockets.
    pub runtime: PathBuf,
    /// Installed Windows/macOS layouts use UpperCamelCase cache subfolders.
    pub uppercase_dirs: bool,
}

/// Whether the library uses the single `path.media` root or the virtual tree
/// defined by `media_sources` / `album_sources`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LibraryMode {
    /// One filesystem root at `path.media` (the original behaviour).
    #[default]
    Legacy,
    /// Virtual `Library` tree backed by rows in `media_sources` and
    /// `album_sources`.
    Library,
}

/// A source declared in `[[media.sources]]`.
#[derive(Debug, Clone)]
pub struct MediaSourceConfig {
    pub id: String,
    pub path: PathBuf,
    /// `folder` or `file`.
    pub kind: String,
    pub enabled: bool,
    /// Optional virtual parent album path (for example `Photos/Trips`).
    pub virtual_parent: String,
}

#[derive(Debug, Clone)]
pub struct MediaConfig {
    pub mode: LibraryMode,
    /// Name of the virtual root album; defaults to `Library`.
    pub root_name: String,
    /// Optional remapping root for Docker (`/sources`): when set, a media
    /// source is resolved as `<sources_root>/<id>` instead of its host path.
    pub sources_root: Option<PathBuf>,
    pub sources: Vec<MediaSourceConfig>,
}

impl Default for MediaConfig {
    fn default() -> Self {
        Self {
            mode: LibraryMode::Legacy,
            root_name: "Library".to_string(),
            sources_root: None,
            sources: Vec::new(),
        }
    }
}

/// Which media formats the indexer accepts.
#[derive(Debug, Clone)]
pub struct IndexerConfig {
    pub support: MediaSupport,
}

/// Static preview sizes and the streaming transcode settings.
#[derive(Debug, Clone)]
pub struct PreviewConfig {
    /// Ascending, deduplicated and non-empty; a request for a size between two
    /// steps snaps up to the next one.
    pub sizes: Vec<u32>,
    pub transcode: TranscodeConfig,
    pub scheduler: PreviewSchedulerConfig,
}

/// Optional overrides for the adaptive preview priority scheduler.
///
/// `None` means "derive from the number of logical CPUs". Scheduler limits are
/// in concurrently running preview jobs; `ffmpeg_threads` caps FFmpeg's own
/// decoder/filter/encoder thread count.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PreviewSchedulerConfig {
    pub max_jobs: Option<u32>,
    pub image_jobs: Option<u32>,
    pub frame_jobs: Option<u32>,
    pub transcode_jobs: Option<u32>,
    pub ffmpeg_threads: Option<u32>,
}

impl PreviewSchedulerConfig {
    /// FFmpeg thread cap used for frame extraction and video transcodes.
    pub fn effective_ffmpeg_threads(&self) -> u32 {
        self.ffmpeg_threads.unwrap_or_else(|| {
            let cores = std::thread::available_parallelism()
                .map(|cores| cores.get())
                .unwrap_or(1);
            if cores <= 2 { 1 } else { 2 }
        })
    }
}

#[derive(Debug, Clone)]
pub struct TranscodeConfig {
    /// Whether `/transc/v1` may produce streaming video previews. When false
    /// the route answers `501 Not Implemented`.
    pub enabled: bool,
    /// Optional encoder override. `None` auto-detects a hardware encoder and
    /// falls back to a software one.
    pub encoder: Option<String>,
    /// Length of a generated clip, in seconds.
    pub seconds: u32,
}

/// External media tools.
#[derive(Debug, Clone)]
pub struct ToolsConfig {
    /// `ffmpeg` executable used to extract frames and transcode videos.
    pub ffmpeg: PathBuf,
    /// `ffprobe` executable used to read video/animation metadata.
    pub ffprobe: PathBuf,
    /// Prefix libvips is pointed at (the directory holding `lib/libvips*`).
    /// `None` auto-detects the bundled prefix or falls back to the system
    /// installation, exactly like the ffmpeg binaries fall back to `PATH`.
    pub vips_home: Option<PathBuf>,
    /// Tools forced off even when they are installed (`vips`, `ffmpeg`,
    /// `ffprobe`).
    pub disabled: Vec<String>,
}

/// Static frontend cache settings.
#[derive(Debug, Clone)]
pub struct CacheConfig {
    /// How long a precompressed static entry is trusted before the source
    /// `mtime` is checked again. `0` re-checks every request.
    pub static_recheck: Duration,
}

/// Authentication and registration settings.
#[derive(Debug, Clone)]
pub struct AuthConfig {
    /// Whether `POST /api/v1/auth/signup` is open to new users.
    pub allow_signup: bool,
    /// Lifetime of a bearer token, in days.
    pub token_days: u32,
    /// Optional administrator created on first start when the database has no
    /// administrator yet.
    pub bootstrap_admin: Option<BootstrapAdmin>,
}

#[derive(Debug, Clone)]
pub struct BootstrapAdmin {
    pub login: String,
    pub password: String,
    pub nickname: String,
}

/// Effective configuration after merging the file, environment and CLI.
#[derive(Debug, Clone)]
pub struct AppConfig {
    pub serve: ServeConfig,
    pub path: PathConfig,
    pub media: MediaConfig,
    pub indexer: IndexerConfig,
    pub preview: PreviewConfig,
    pub tools: ToolsConfig,
    pub cache: CacheConfig,
    pub auth: AuthConfig,
    pub log: log::LogConfig,
}

impl AppConfig {
    /// Pure defaults, without touching the file, environment or CLI. Useful for
    /// tests.
    pub fn defaults() -> Self {
        let data = PathBuf::from(DEFAULT_DATA_DIR);

        Self {
            serve: ServeConfig {
                host: "0.0.0.0".to_string(),
                http_port: DEFAULT_HTTP_PORT,
                https_port: DEFAULT_HTTPS_PORT,
                modes: ServeModes::default(),
                bind_attempts: DEFAULT_BIND_ATTEMPTS,
                rest_concurrency: default_rest_concurrency(),
                public_url: None,
                tls_cert: None,
                tls_key: None,
            },
            path: PathConfig {
                config: PathBuf::from(CONFIG_DIR).join(DEFAULT_CONFIG_FILE),
                media: data.join("media"),
                cache: data.join("cache"),
                site: PathBuf::from(DEFAULT_SITE_DIR),
                site_override: PathBuf::from(DEFAULT_SITE_OVERRIDE_DIR),
                database: data.join("database").join("wepics.db"),
                database_url: None,
                certificate: data.join(DEFAULT_CERTIFICATE_DIR),
                logs: data.join(DEFAULT_LOGS_DIR),
                runtime: data.join(DEFAULT_RUNTIME_DIR),
                uppercase_dirs: false,
                data,
            },
            media: MediaConfig::default(),
            indexer: IndexerConfig {
                support: MediaSupport::default(),
            },
            preview: PreviewConfig {
                sizes: DEFAULT_PREVIEW_SIZES.to_vec(),
                transcode: TranscodeConfig {
                    enabled: true,
                    encoder: None,
                    seconds: DEFAULT_TRANSCODE_SECONDS,
                },
                scheduler: PreviewSchedulerConfig::default(),
            },
            tools: ToolsConfig {
                ffmpeg: PathBuf::from("ffmpeg"),
                ffprobe: PathBuf::from("ffprobe"),
                vips_home: None,
                disabled: Vec::new(),
            },
            cache: CacheConfig {
                static_recheck: Duration::from_millis(DEFAULT_STATIC_RECHECK_MS),
            },
            auth: AuthConfig {
                allow_signup: true,
                token_days: 30,
                bootstrap_admin: None,
            },
            log: log::LogConfig::defaults(),
        }
    }

    /// Loads the three layers: `server.toml`, environment, command line.
    ///
    /// The configuration file is created with documented defaults when it does
    /// not exist. The path can be changed with `--path-config` or
    /// `PATH_CONFIG`.
    pub fn load() -> Result<Self, Box<dyn std::error::Error>> {
        loader::load()
    }

    /// Directory with precompressed copies of [`PathConfig::site`].
    ///
    /// Mirrors the frontend tree: `site/assets/app.js` becomes
    /// `<cache>/site/assets/app.js.br` and `...app.js.gz`.
    pub fn compressed_site_dir(&self) -> PathBuf {
        self.path.cache.join(if self.path.uppercase_dirs {
            "Site"
        } else {
            "site"
        })
    }

    /// Legacy alias kept for call sites that still use the old name.
    pub fn compressed_public_dir(&self) -> PathBuf {
        self.compressed_site_dir()
    }

    pub fn default_tls_cert(&self) -> PathBuf {
        self.path.certificate.join("cert.pem")
    }

    pub fn default_tls_key(&self) -> PathBuf {
        self.path.certificate.join("key.pem")
    }

    /// Certificate/key pair that should be served.
    ///
    /// Custom paths win only when both files exist. Otherwise the defaults
    /// under `path.data/cert` are used (and generated by [`tls::load`] if they
    /// are missing).
    pub fn tls_paths(&self) -> (PathBuf, PathBuf) {
        match (&self.serve.tls_cert, &self.serve.tls_key) {
            (Some(cert), Some(key)) if cert.is_file() && key.is_file() => {
                (cert.clone(), key.clone())
            }
            _ => (self.default_tls_cert(), self.default_tls_key()),
        }
    }

    /// True when the configuration points at certificates that are not there
    /// (or only one of the two paths is set).
    pub fn tls_custom_paths_missing(&self) -> bool {
        let custom = self.serve.tls_cert.is_some() || self.serve.tls_key.is_some();
        let usable = matches!(
            (&self.serve.tls_cert, &self.serve.tls_key),
            (Some(cert), Some(key)) if cert.is_file() && key.is_file()
        );

        custom && !usable
    }

    fn cache_subdir(&self, lower: &str, upper: &str) -> PathBuf {
        self.path.cache.join(if self.path.uppercase_dirs {
            upper
        } else {
            lower
        })
    }

    /// Root directory used to store previews.
    pub fn thumb_dir(&self) -> PathBuf {
        self.cache_subdir("thumbs", "Thumbs").join("v1")
    }

    /// Directory holding original-size frames extracted from videos and
    /// animations. Other preview sizes are derived from these files.
    pub fn frames_dir(&self) -> PathBuf {
        self.cache_subdir("frames", "Frames").join("v1")
    }

    /// Root directory used to store cached video transcodes.
    pub fn transcode_dir(&self) -> PathBuf {
        self.cache_subdir("transc", "Transc").join("v1")
    }

    /// Directory used by sinks that specify `filename` instead of `file`.
    pub fn log_dir(&self) -> PathBuf {
        self.path.logs.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_share_one_data_root() {
        let config = AppConfig::defaults();
        let root = PathBuf::from(DEFAULT_DATA_DIR);

        assert_eq!(config.path.data, root);
        assert_eq!(config.path.media, root.join("media"));
        assert_eq!(config.path.cache, root.join("cache"));
        assert_eq!(
            config.path.database,
            root.join("database").join("wepics.db")
        );
        assert_eq!(
            config.compressed_site_dir(),
            root.join("cache").join("site")
        );
        assert_eq!(
            config.frames_dir(),
            root.join("cache").join("frames").join("v1")
        );
        assert_eq!(
            config.default_tls_cert(),
            root.join("certificate").join("cert.pem")
        );
        assert_eq!(config.preview.sizes, DEFAULT_PREVIEW_SIZES.to_vec());
    }

    #[test]
    fn boolean_values_accept_common_spellings() {
        assert_eq!(loader::parse_bool("TRUE"), Some(true));
        assert_eq!(loader::parse_bool("on"), Some(true));
        assert_eq!(loader::parse_bool("0"), Some(false));
        assert_eq!(loader::parse_bool("Off"), Some(false));
        assert_eq!(loader::parse_bool("maybe"), None);
    }

    #[test]
    fn missing_tool_falls_back_to_its_path_name() {
        assert_eq!(
            loader::resolve_tool("definitely-not-a-real-media-tool"),
            PathBuf::from("definitely-not-a-real-media-tool")
        );
    }

    #[test]
    fn missing_custom_certificates_fall_back_to_defaults() {
        let mut config = AppConfig::defaults();
        config.path.data = PathBuf::from("wepics-data");
        config.path.certificate = PathBuf::from("wepics-data").join("certificate");
        config.serve.tls_cert = Some(PathBuf::from("definitely/not/here/cert.pem"));
        config.serve.tls_key = Some(PathBuf::from("definitely/not/here/key.pem"));

        let (cert, key) = config.tls_paths();
        assert_eq!(
            cert,
            PathBuf::from("wepics-data")
                .join("certificate")
                .join("cert.pem")
        );
        assert_eq!(
            key,
            PathBuf::from("wepics-data")
                .join("certificate")
                .join("key.pem")
        );
        assert!(config.tls_custom_paths_missing());
    }

    #[test]
    fn addresses_combine_host_and_port() {
        let mut config = AppConfig::defaults();
        config.serve.host = "127.0.0.1".to_string();
        config.serve.http_port = 8080;
        assert_eq!(
            config.serve.http_addr().unwrap(),
            SocketAddr::from(([127, 0, 0, 1], 8080))
        );

        config.serve.host = "::1".to_string();
        config.serve.https_port = 8443;
        assert_eq!(
            config.serve.https_addr().unwrap(),
            SocketAddr::from(([0, 0, 0, 0, 0, 0, 0, 1], 8443))
        );
    }

    #[test]
    fn serve_modes_default_to_both_and_parse_aliases() {
        assert_eq!(
            ServeModes::default(),
            ServeModes {
                rest: true,
                ipc: true
            }
        );
        assert_eq!(ServeModes::parse("rest").unwrap(), ServeModes::REST_ONLY);
        assert_eq!(ServeModes::parse("ipc").unwrap(), ServeModes::IPC_ONLY);
        assert_eq!(ServeModes::parse("both").unwrap(), ServeModes::default());
        assert_eq!(
            ServeModes::parse("rest, ipc").unwrap(),
            ServeModes::default()
        );
        assert!(ServeModes::parse("").is_err());
        assert!(ServeModes::parse("ipc,bogus").is_err());
    }
}
