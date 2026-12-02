//! Runtime configuration for the server.
//!
//! This is the only module that reads environment variables. Every other
//! module receives [`AppConfig`] through
//! [`AppState::config`](crate::state::AppState::config), so adding a new
//! setting means adding one field here (and, if needed, one default) instead
//! of threading a new value through handlers.
//!
//! All storage defaults hang off a single root folder, [`AppConfig::data_dir`]
//! (`DATA_DIR`, `data` by default). Moving everything is just
//! `DATA_DIR=wepics-data`:
//!
//! ```text
//! data/media              MEDIA_DIR
//! data/cache              CACHE_DIR (previews + compressed frontend)
//! data/cache/public       precompressed static files (.br / .gz)
//! data/cache/frames/v1    extracted video/animation frames (lossless PNG)
//! data/database/wepics.db DATABASE_FILE
//! data/cert/cert.pem      TLS_CERT, generated when missing
//! data/cert/key.pem       TLS_KEY,  generated when missing
//! ```
//!
//! | Variable | Meaning | Default |
//! | --- | --- | --- |
//! | `DATA_DIR` | root for everything the server writes | `data`, baked at build time via `WEPICS_DATA_DIR` |
//! | `DATABASE_URL` | full SQLite URL, overrides `DATABASE_FILE` | — |
//! | `DATABASE_FILE` | SQLite file | `{DATA_DIR}/database/wepics.db` |
//! | `MEDIA_DIR` | photo/video library | `{DATA_DIR}/media` |
//! | `CACHE_DIR` | previews and compressed frontend | `{DATA_DIR}/cache` |
//! | `PUBLIC_DIR` | built frontend | `public` |
//! | `ADDR` | HTTP address | `0.0.0.0:33680` |
//! | `HTTPS_ADDR` | HTTPS address | `0.0.0.0:33643` |
//! | `TLS_CERT` / `TLS_KEY` | certificate pair, used only when both exist | `{DATA_DIR}/cert/*.pem` |
//! | `PUBLIC_URL` | canonical origin for OG tags, request host otherwise | — |
//! | `BIND_ATTEMPTS` | ports to probe when the configured one is busy | `100` |
//! | `FFMPEG_BIN` | `ffmpeg` executable used for frames/transcodes | bundled next to the executable, then `PATH` |
//! | `FFPROBE_BIN` | `ffprobe` executable used for video metadata | bundled next to the executable, then `PATH` |
//! | `VIPSHOME` | libvips prefix — the directory holding `lib/libvips*` | bundled prefix auto-detected, then the system install |
//! | `SUPPORTED_IMAGE_EXTENSIONS` | still images to index, comma-separated | `jpg,jpeg,png,webp,bmp,tif,tiff,heic,heif,avif` |
//! | `SUPPORTED_ANIMATION_EXTENSIONS` | animated images to index | `gif,apng,webp,avif` |
//! | `SUPPORTED_VECTOR_EXTENSIONS` | vector images to index | `svg` |
//! | `SUPPORTED_AUDIO_EXTENSIONS` | audio files to index | `mp3,flac,wav,ogg,m4a,aac,opus,wma` |
//! | `SUPPORTED_VIDEO_CONTAINERS` | video containers to index | `mp4,m4v,mkv,mov,webm,avi,mpg,mpeg,wmv,flv` |
//! | `SUPPORTED_VIDEO_CODECS` | video codecs to index | `h264,h265,av1,vp9,vp8,mpeg4,mpeg2,theora,vc1,prores,dnxhd,mjpeg,h263,dv,flv1,rawvideo` |
//! | `SUPPORTED_AUDIO_CONTAINERS` | containers accepted when they hold only audio | — |
//! | `SKIP_ANIMATED_EXTENSIONS` | image extensions whose animated variants are skipped | — |
//! | `DISABLED_TOOLS` | force tools off for testing degradation (`vips,ffmpeg,ffprobe`) | — |
//! | `TRANSCODE_ENABLED` | serve streaming video previews under `/transc/v1` | `true` |
//! | `TRANSCODE_ENCODER` | force an H.264 encoder (`h264_nvenc`, `h264_qsv`, `h264_amf`, `h264_mf`, `h264_videotoolbox`, `libx264`, `libopenh264`, `none`) | auto-detect |
//! | `STATIC_CACHE_RECHECK_MS` | how long a precompressed static file is trusted before re-checking its `mtime` | `5000` |
//!
//! Media lists are comma-separated; unknown codecs are ignored and an empty
//! result restores the default. See [`support`] for the exact rules and the
//! three capability reports printed at startup.
//!
//! Relative `DATA_DIR` and `PUBLIC_DIR` defaults live beside the executable
//! in an installed build, and in the working directory during development.

pub mod port;
pub mod support;
pub mod tls;
pub mod tools;
pub mod vips;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use support::MediaSupport;

/// Root for everything the server writes when `DATA_DIR` is not set.
///
/// The value is baked in at build time, so a branded/portable build can ship
/// with its own folder without any runtime configuration:
///
/// ```text
/// cargo build --release --config 'env.WEPICS_DATA_DIR="wepics-data"'
/// ```
///
/// A relative value is still resolved against the working directory (or the
/// executable's directory in an installed layout), exactly like `DATA_DIR`.
pub const DEFAULT_DATA_DIR: &str = match option_env!("WEPICS_DATA_DIR") {
    Some(dir) if !dir.is_empty() => dir,
    _ => "data",
};
const DEFAULT_PUBLIC_DIR: &str = "public";
const DEFAULT_BIND_ATTEMPTS: u16 = 100;

#[derive(Debug, Clone)]
pub struct AppConfig {
    /// Root for everything the server writes (media, cache, database, certs).
    pub data_dir: PathBuf,
    /// Explicit SQLite connection string. When `None`, [`Self::database_file`]
    /// is used instead, which avoids URL-escaping issues with Windows paths.
    pub database_url: Option<String>,
    /// SQLite file used when `DATABASE_URL` is not set.
    pub database_file: PathBuf,
    pub media_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub public_dir: PathBuf,
    pub http_addr: SocketAddr,
    pub https_addr: SocketAddr,
    /// Certificate paths from the environment. They are only used when both
    /// files exist; otherwise the defaults under `data_dir/cert` are used.
    pub tls_cert: Option<PathBuf>,
    pub tls_key: Option<PathBuf>,
    /// Public origin for canonical/OG URLs. When unset, the request host wins.
    pub public_url: Option<String>,
    /// How many ports to probe when the configured one is busy.
    pub bind_attempts: u16,
    /// `ffmpeg` executable used to extract frames and transcode videos.
    pub ffmpeg_bin: PathBuf,
    /// `ffprobe` executable used to read video/animation metadata.
    pub ffprobe_bin: PathBuf,
    /// Prefix libvips is pointed at (the directory holding `lib/libvips*`).
    /// `None` auto-detects the bundled prefix or falls back to the system
    /// installation, exactly like the ffmpeg binaries fall back to `PATH`.
    pub vips_home: Option<PathBuf>,
    /// Extension/container/codec allow-lists used by the indexer.
    pub support: MediaSupport,
    /// Tools forced off by `DISABLED_TOOLS`, even when they are installed.
    pub disabled_tools: Vec<String>,
    /// Whether `/transc/v1` may produce streaming video previews. When false
    /// the route answers `501 Not Implemented`.
    pub transcode_enabled: bool,
    /// Optional `TRANSCODE_ENCODER` override. `None` auto-detects a hardware
    /// encoder and falls back to a software one.
    pub transcode_encoder: Option<String>,
    /// How long a precompressed static entry is trusted before the source
    /// `mtime` is checked again. `0` re-checks every request.
    pub static_cache_recheck: Duration,
}

impl AppConfig {
    /// Pure defaults, without touching the environment. Useful for tests.
    pub fn defaults() -> Self {
        let data_dir = PathBuf::from(DEFAULT_DATA_DIR);

        Self {
            database_url: None,
            database_file: data_dir.join("database").join("wepics.db"),
            media_dir: data_dir.join("media"),
            cache_dir: data_dir.join("cache"),
            public_dir: PathBuf::from(DEFAULT_PUBLIC_DIR),
            http_addr: SocketAddr::from(([0, 0, 0, 0], 33680)),
            https_addr: SocketAddr::from(([0, 0, 0, 0], 33643)),
            tls_cert: None,
            tls_key: None,
            public_url: None,
            bind_attempts: DEFAULT_BIND_ATTEMPTS,
            ffmpeg_bin: PathBuf::from("ffmpeg"),
            ffprobe_bin: PathBuf::from("ffprobe"),
            vips_home: None,
            support: MediaSupport::default(),
            disabled_tools: Vec::new(),
            transcode_enabled: true,
            transcode_encoder: None,
            static_cache_recheck: Duration::from_secs(5),
            data_dir,
        }
    }

    /// Reads every supported environment variable. The only place env is read.
    ///
    /// Relative defaults (`data`, `public`) are resolved against the working
    /// directory when it holds the frontend (development), otherwise against
    /// the executable's directory (the installed layout, where the installer
    /// puts `public` next to the binary). Explicit environment paths are used
    /// as given.
    pub fn from_env() -> Result<Self, Box<dyn std::error::Error>> {
        let defaults = Self::defaults();
        let base = base_dir();
        let data_dir = env_path("DATA_DIR").unwrap_or_else(|| base.join(DEFAULT_DATA_DIR));

        let image_extensions = env_string("SUPPORTED_IMAGE_EXTENSIONS");
        let animation_extensions = env_string("SUPPORTED_ANIMATION_EXTENSIONS");
        let vector_extensions = env_string("SUPPORTED_VECTOR_EXTENSIONS");
        let audio_extensions = env_string("SUPPORTED_AUDIO_EXTENSIONS");
        let video_containers = env_string("SUPPORTED_VIDEO_CONTAINERS");
        let video_codecs = env_string("SUPPORTED_VIDEO_CODECS");
        let audio_containers = env_string("SUPPORTED_AUDIO_CONTAINERS");
        let skip_animated = env_string("SKIP_ANIMATED_EXTENSIONS");
        let support = MediaSupport::parse(
            image_extensions.as_deref(),
            animation_extensions.as_deref(),
            vector_extensions.as_deref(),
            audio_extensions.as_deref(),
            video_containers.as_deref(),
            video_codecs.as_deref(),
        )
        .with_extra(audio_containers.as_deref(), skip_animated.as_deref());

        Ok(Self {
            database_url: env_string("DATABASE_URL"),
            database_file: env_path("DATABASE_FILE")
                .unwrap_or_else(|| data_dir.join("database").join("wepics.db")),
            media_dir: env_path("MEDIA_DIR").unwrap_or_else(|| data_dir.join("media")),
            cache_dir: env_path("CACHE_DIR").unwrap_or_else(|| data_dir.join("cache")),
            public_dir: env_path("PUBLIC_DIR").unwrap_or_else(|| base.join(DEFAULT_PUBLIC_DIR)),
            http_addr: env_addr("ADDR", defaults.http_addr)?,
            https_addr: env_addr("HTTPS_ADDR", defaults.https_addr)?,
            tls_cert: env_path("TLS_CERT"),
            tls_key: env_path("TLS_KEY"),
            public_url: env_string("PUBLIC_URL")
                .map(|url| url.trim_end_matches('/').to_owned())
                .filter(|url| !url.is_empty()),
            bind_attempts: env_number("BIND_ATTEMPTS").unwrap_or(defaults.bind_attempts),
            ffmpeg_bin: env_path("FFMPEG_BIN").unwrap_or_else(|| resolve_tool("ffmpeg")),
            ffprobe_bin: env_path("FFPROBE_BIN").unwrap_or_else(|| resolve_tool("ffprobe")),
            vips_home: env_path("VIPSHOME"),
            support,
            disabled_tools: tool_list(env_string("DISABLED_TOOLS").as_deref()),
            transcode_enabled: env_bool("TRANSCODE_ENABLED").unwrap_or(defaults.transcode_enabled),
            transcode_encoder: env_string("TRANSCODE_ENCODER"),
            static_cache_recheck: env_number("STATIC_CACHE_RECHECK_MS")
                .map(Duration::from_millis)
                .unwrap_or(defaults.static_cache_recheck),
            data_dir,
        })
    }

    /// Directory with precompressed copies of [`Self::public_dir`].
    ///
    /// Mirrors the frontend tree: `public/assets/app.js` becomes
    /// `cache/public/assets/app.js.br` and `...app.js.gz`.
    pub fn compressed_public_dir(&self) -> PathBuf {
        self.cache_dir.join("public")
    }

    pub fn default_tls_cert(&self) -> PathBuf {
        self.data_dir.join("cert").join("cert.pem")
    }

    pub fn default_tls_key(&self) -> PathBuf {
        self.data_dir.join("cert").join("key.pem")
    }

    /// Certificate/key pair that should be served.
    ///
    /// Custom paths from the environment win only when both files exist.
    /// Otherwise the defaults under `data_dir/cert` are used (and generated by
    /// [`tls::load`] if they are missing).
    pub fn tls_paths(&self) -> (PathBuf, PathBuf) {
        match (&self.tls_cert, &self.tls_key) {
            (Some(cert), Some(key)) if cert.is_file() && key.is_file() => {
                (cert.clone(), key.clone())
            }
            _ => (self.default_tls_cert(), self.default_tls_key()),
        }
    }

    /// True when the environment points at certificates that are not there
    /// (or only one of the two paths is set).
    pub fn tls_custom_paths_missing(&self) -> bool {
        let custom = self.tls_cert.is_some() || self.tls_key.is_some();
        let usable = matches!(
            (&self.tls_cert, &self.tls_key),
            (Some(cert), Some(key)) if cert.is_file() && key.is_file()
        );

        custom && !usable
    }

    /// Root directory used to store previews.
    pub fn thumb_dir(&self) -> PathBuf {
        self.cache_dir.join("thumbs").join("v1")
    }

    /// Directory holding original-size frames extracted from videos and
    /// animations. Other preview sizes are derived from these files.
    pub fn frames_dir(&self) -> PathBuf {
        self.cache_dir.join("frames").join("v1")
    }

    /// Root directory used to store cached video transcodes.
    pub fn transcode_dir(&self) -> PathBuf {
        self.cache_dir.join("transc").join("v1")
    }
}

fn env_string(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

/// Parses `DISABLED_TOOLS`. Unknown entries are ignored with a warning so a
/// typo cannot silently disable the wrong thing.
fn tool_list(raw: Option<&str>) -> Vec<String> {
    let Some(raw) = raw else {
        return Vec::new();
    };

    let mut seen = std::collections::HashSet::new();
    raw.split(',')
        .filter_map(|token| {
            let token = token.trim().to_ascii_lowercase();
            let tool = match token.as_str() {
                "libvips" | "vips" => "vips".to_string(),
                "ffmpeg" => "ffmpeg".to_string(),
                "ffprobe" => "ffprobe".to_string(),
                "" => return None,
                _ => {
                    eprintln!("Warning:  ignoring unknown DISABLED_TOOLS entry `{token}`");
                    return None;
                }
            };

            seen.insert(tool.clone()).then_some(tool)
        })
        .collect()
}

fn env_path(name: &str) -> Option<PathBuf> {
    env_string(name).map(PathBuf::from)
}

/// Locates a bundled media tool.
///
/// Lookup order: next to the executable (`tools/ffmpeg/`, `ffmpeg/`,
/// `ffmpeg/bin/`, `bin/`), then platform resource directories (`../Resources`
/// on macOS, `../lib` on Linux), then the working directory, and finally the
/// bare name on `PATH`. A packaged build ships `tools/ffmpeg/ffmpeg` beside
/// the server, while development keeps using the system installation.
fn resolve_tool(name: &str) -> PathBuf {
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
    dirs.push(cwd.join("bin"));
    dirs.push(cwd.join("ffmpeg"));
    dirs.push(cwd.join("runtime").join("ffmpeg"));
    dirs.push(cwd.join("runtime").join("tools").join("ffmpeg"));
    dirs.push(cwd.join("runtime").join("tools").join("ffmpeg").join("bin"));
    dirs.push(cwd.join("tools").join("ffmpeg"));
    dirs.push(cwd.join("tools").join("ffmpeg").join("bin"));
    dirs.push(cwd.join("tools").join("vips").join("bin"));

    for dir in dirs {
        let candidate = dir.join(&file);
        if candidate.is_file() {
            return candidate;
        }
    }

    PathBuf::from(name)
}

/// Reads a boolean environment variable. An unrecognized value is ignored with
/// a warning, so a typo cannot silently turn a feature on or off.
fn env_bool(name: &str) -> Option<bool> {
    env_string(name).and_then(|value| match parse_bool(&value) {
        Some(parsed) => Some(parsed),
        None => {
            eprintln!("Warning:  ignoring invalid {name} `{value}` (use true or false)");
            None
        }
    })
}

fn parse_bool(value: &str) -> Option<bool> {
    match value.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

/// Directory relative defaults hang off.
///
/// Returns an empty path (so joins stay relative) when the working directory
/// already contains the frontend, which is how `cargo run` and the tests
/// work. The installed layout instead keeps `public` beside the executable,
/// so relative defaults are anchored there.
fn base_dir() -> PathBuf {
    if Path::new(DEFAULT_PUBLIC_DIR).is_dir() {
        return PathBuf::new();
    }

    let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    else {
        return PathBuf::new();
    };

    if dir.join(DEFAULT_PUBLIC_DIR).is_dir() {
        return dir;
    }

    // macOS .app: Contents/MacOS/<exe> -> Contents/Resources/public.
    let resources = dir.join("..").join("Resources");
    if resources.join(DEFAULT_PUBLIC_DIR).is_dir() {
        return resources;
    }

    PathBuf::new()
}

fn env_number<T: std::str::FromStr>(name: &str) -> Option<T> {
    env_string(name)?.parse().ok()
}

fn env_addr(name: &str, default: SocketAddr) -> Result<SocketAddr, Box<dyn std::error::Error>> {
    match env_string(name) {
        Some(value) => value
            .parse()
            .map_err(|err| format!("invalid {name} `{value}`: {err}").into()),
        None => Ok(default),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_share_one_data_root() {
        let config = AppConfig::defaults();
        let root = PathBuf::from(DEFAULT_DATA_DIR);

        assert_eq!(config.data_dir, root);
        assert_eq!(config.media_dir, root.join("media"));
        assert_eq!(config.cache_dir, root.join("cache"));
        assert_eq!(
            config.database_file,
            root.join("database").join("wepics.db")
        );
        assert_eq!(
            config.compressed_public_dir(),
            root.join("cache").join("public")
        );
        assert_eq!(
            config.frames_dir(),
            root.join("cache").join("frames").join("v1")
        );
        assert_eq!(
            config.default_tls_cert(),
            root.join("cert").join("cert.pem")
        );
    }

    #[test]
    fn disabled_tools_are_normalized_and_unknown_entries_ignored() {
        assert_eq!(
            tool_list(Some("FFmpeg, libvips,ffprobe,ffmpeg, nope")),
            vec!["ffmpeg", "vips", "ffprobe"]
        );
        assert!(tool_list(None).is_empty());
        assert!(tool_list(Some(" , ")).is_empty());
    }

    #[test]
    fn boolean_values_accept_common_spellings() {
        assert_eq!(parse_bool("TRUE"), Some(true));
        assert_eq!(parse_bool("on"), Some(true));
        assert_eq!(parse_bool("0"), Some(false));
        assert_eq!(parse_bool("Off"), Some(false));
        assert_eq!(parse_bool("maybe"), None);
    }

    #[test]
    fn missing_tool_falls_back_to_its_path_name() {
        assert_eq!(
            resolve_tool("definitely-not-a-real-media-tool"),
            PathBuf::from("definitely-not-a-real-media-tool")
        );
    }

    #[test]
    fn missing_custom_certificates_fall_back_to_defaults() {
        let mut config = AppConfig::defaults();
        config.data_dir = PathBuf::from("wepics-data");
        config.tls_cert = Some(PathBuf::from("definitely/not/here/cert.pem"));
        config.tls_key = Some(PathBuf::from("definitely/not/here/key.pem"));

        let (cert, key) = config.tls_paths();
        assert_eq!(
            cert,
            PathBuf::from("wepics-data").join("cert").join("cert.pem")
        );
        assert_eq!(
            key,
            PathBuf::from("wepics-data").join("cert").join("key.pem")
        );
        assert!(config.tls_custom_paths_missing());
    }
}
