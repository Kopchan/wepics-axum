//! Which configured extensions and codecs the installed tools can actually use.
//!
//! The checks are deliberately conservative and cheap: `imagesize`, `lofty`,
//! `mp4parse` and `matroska` expose fixed format sets, while `ffmpeg` and
//! `libvips` are asked once at startup. When a probe is unavailable the static
//! fallback keeps the report useful instead of marking everything unsupported.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use crate::config::AppConfig;
use crate::config::support::canonical_codec;
use crate::config::tools::Capabilities;

/// Extensions readable by `imagesize` with its default feature set.
const IMAGESIZE_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "png", "apng", "webp", "gif", "bmp", "tif", "tiff", "heic", "heif", "avif",
    "hdr", "ico", "jxl", "exr", "psd", "qoi", "tga", "pnm", "pbm", "pgm", "ppm", "pam", "dds",
    "ktx2", "vtf", "ff",
];

/// Audio extensions understood by `lofty`.
const LOFTY_EXTENSIONS: &[&str] = &[
    "mp3", "mp2", "mp1", "flac", "wav", "ogg", "oga", "opus", "m4a", "m4b", "mp4", "aac", "ape",
    "wv", "aiff", "aif", "mpc", "spx",
];

/// Containers parsed in-process by `mp4parse` or `matroska`.
const NATIVE_VIDEO_EXTENSIONS: &[&str] = &["mp4", "m4v", "mov", "qt", "mkv", "webm", "m4a", "m4b"];

/// Fallback when the libvips command cannot be queried.
const VIPS_FALLBACK_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "jpe", "jfif", "png", "webp", "gif", "tif", "tiff", "heic", "heif", "avif",
    "svg", "svgz", "v", "vips",
];

/// Effective tool capabilities for configuration validation.
#[derive(Debug, Clone, Default)]
pub struct ToolSupport {
    /// Tests use this to accept every configured name.
    all: bool,
    imagesize: HashSet<String>,
    lofty: HashSet<String>,
    native_video: HashSet<String>,
    vips: HashSet<String>,
    ffmpeg_demuxers: HashSet<String>,
    /// FFmpeg video decoder names (`h264`, `hevc`, `libdav1d`, ...).
    ffmpeg_decoders: HashSet<String>,
}

impl ToolSupport {
    /// Accepts everything; used by report tests and as a safe fallback.
    pub fn all_supported() -> Self {
        Self {
            all: true,
            ..Self::default()
        }
    }

    /// Rejects every concrete name; used by tests for the unsupported markers.
    pub fn none_supported() -> Self {
        Self::default()
    }

    /// Probes the tools that are available.
    pub fn detect(config: &AppConfig, capabilities: Capabilities) -> Self {
        let mut support = Self {
            all: false,
            imagesize: set(IMAGESIZE_EXTENSIONS),
            lofty: set(LOFTY_EXTENSIONS),
            native_video: set(NATIVE_VIDEO_EXTENSIONS),
            vips: set(VIPS_FALLBACK_EXTENSIONS),
            ffmpeg_demuxers: HashSet::new(),
            ffmpeg_decoders: HashSet::new(),
        };

        if capabilities.vips
            && let Some(suffixes) = query_vips(config)
        {
            support.vips = suffixes;
        }

        if capabilities.ffmpeg {
            if let Some(decoders) = query_ffmpeg_decoders(&config.tools.ffmpeg) {
                support.ffmpeg_decoders = decoders;
            }
            if let Some(demuxers) = query_ffmpeg_demuxers(&config.tools.ffmpeg) {
                support.ffmpeg_demuxers = demuxers;
            }
        }

        support
    }

    pub fn imagesize(&self, extension: &str) -> bool {
        self.all || extension == "*" || self.imagesize.contains(extension)
    }

    pub fn lofty(&self, extension: &str) -> bool {
        self.all || extension == "*" || self.lofty.contains(extension)
    }

    pub fn native_video(&self, extension: &str) -> bool {
        self.all || extension == "*" || self.native_video.contains(extension)
    }

    pub fn vips(&self, extension: &str) -> bool {
        self.all || extension == "*" || self.vips.contains(extension)
    }

    pub fn ffmpeg_container(&self, extension: &str) -> bool {
        if self.all || extension == "*" {
            return true;
        }
        let demuxers = ffmpeg_demuxers(extension);
        if self.ffmpeg_demuxers.is_empty() {
            return !demuxers.is_empty();
        }
        if demuxers.is_empty() {
            return self.ffmpeg_demuxers.contains(extension);
        }
        demuxers
            .iter()
            .any(|demuxer| self.ffmpeg_demuxers.contains(*demuxer))
    }

    pub fn codec(&self, codec: &str) -> bool {
        if self.all || codec == "*" {
            return true;
        }

        let codec = canonical_codec(codec).unwrap_or(codec);
        let names = decoder_names(codec);
        if names.is_empty() {
            return self.ffmpeg_decoders.contains(codec);
        }
        names
            .iter()
            .any(|name| self.ffmpeg_decoders.contains(*name))
    }
}

fn set(values: &[&str]) -> HashSet<String> {
    values.iter().map(|value| (*value).to_string()).collect()
}

fn query_ffmpeg_decoders(ffmpeg: &Path) -> Option<HashSet<String>> {
    let output = command(ffmpeg, &["-hide_banner", "-decoders"])?;
    let mut decoders = HashSet::new();

    for line in output.lines() {
        let line = line.trim_start();
        if !line.starts_with('V') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(flags) = parts.next() else {
            continue;
        };
        if !flags.starts_with('V') {
            continue;
        }
        if let Some(name) = parts.next() {
            decoders.insert(name.to_string());
        }
    }

    (!decoders.is_empty()).then_some(decoders)
}

fn query_ffmpeg_demuxers(ffmpeg: &Path) -> Option<HashSet<String>> {
    let output = command(ffmpeg, &["-hide_banner", "-formats"])?;
    let mut demuxers = HashSet::new();

    for line in output.lines() {
        let line = line.trim_start();
        if !line.starts_with('D') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(_flags) = parts.next() else {
            continue;
        };
        let Some(names) = parts.next() else {
            continue;
        };
        for name in names.split(',') {
            if !name.is_empty() {
                demuxers.insert(name.to_string());
            }
        }
    }

    (!demuxers.is_empty()).then_some(demuxers)
}

/// Asks `vips -l VipsForeign` which suffixes the file loaders accept.
fn query_vips(config: &AppConfig) -> Option<HashSet<String>> {
    let binary = vips_binary(config)?;
    let output = command(&binary, &["-l", "VipsForeign"])?;
    let mut suffixes = HashSet::new();

    for line in output.lines() {
        let mut rest = line;
        while let Some(open) = rest.find('(') {
            let tail = &rest[open + 1..];
            let Some(close) = tail.find(')') else {
                break;
            };
            let content = &tail[..close];
            if content.starts_with('.') {
                for suffix in content.split(',') {
                    let suffix = suffix.trim().trim_start_matches('.').to_ascii_lowercase();
                    if !suffix.is_empty() && suffix.chars().all(|ch| ch.is_ascii_alphanumeric()) {
                        suffixes.insert(suffix);
                    }
                }
            }
            rest = &tail[close + 1..];
        }
    }

    (!suffixes.is_empty()).then_some(suffixes)
}

fn vips_binary(config: &AppConfig) -> Option<PathBuf> {
    let file = format!("vips{}", std::env::consts::EXE_SUFFIX);
    let mut dirs = Vec::new();

    if let Some(home) = &config.tools.vips_home {
        dirs.push(home.clone());
        dirs.push(home.join("bin"));
    }
    if let Some(prefix) = crate::config::vips::resolved_prefix() {
        dirs.push(prefix.clone());
        dirs.push(prefix.join("bin"));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        dirs.push(dir.join("tools").join("vips"));
        dirs.push(dir.join("tools").join("vips").join("bin"));
    }
    if let Ok(cwd) = std::env::current_dir() {
        let server_root = cwd.join("crates").join("server");
        for base in [&cwd, &server_root] {
            dirs.push(base.join("tools").join("vips"));
            dirs.push(base.join("tools").join("vips").join("bin"));
        }
    }

    for dir in dirs {
        let candidate = dir.join(&file);
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    Some(PathBuf::from("vips"))
}

fn command(binary: &Path, args: &[&str]) -> Option<String> {
    let output = crate::helpers::process::hidden_command(binary)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }

    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    Some(text)
}

fn decoder_names(codec: &str) -> &'static [&'static str] {
    match codec {
        "h264" => &["h264"],
        "h265" => &["hevc"],
        "av1" => &["av1", "libdav1d", "libaom-av1", "av1_cuvid"],
        "vp9" => &["vp9"],
        "vp8" => &["vp8"],
        "mpeg4" => &["mpeg4"],
        "mpeg2" => &["mpeg2video"],
        "theora" => &["theora"],
        "vc1" => &["vc1"],
        "prores" => &["prores"],
        "dnxhd" => &["dnxhd"],
        "mjpeg" => &["mjpeg"],
        "h263" => &["h263", "h263p"],
        "dv" => &["dvvideo"],
        "flv1" => &["flv"],
        "rawvideo" => &["rawvideo"],
        _ => &[],
    }
}

fn ffmpeg_demuxers(extension: &str) -> &'static [&'static str] {
    match extension {
        "mp4" | "m4v" | "mov" | "qt" | "m4a" | "m4b" => &["mov", "mp4", "m4a", "3gp", "3g2", "mj2"],
        "mkv" | "webm" => &["matroska", "webm"],
        "avi" => &["avi"],
        "mpg" | "mpeg" | "m2v" => &["mpeg", "mpegvideo", "mpegts"],
        "wmv" | "asf" => &["asf"],
        "flv" => &["flv"],
        "gif" => &["gif"],
        "apng" => &["apng"],
        "webp" => &["webp_pipe", "image2", "img2"],
        "avif" => &["avif", "mov", "mp4"],
        "ogg" | "oga" | "opus" | "spx" => &["ogg"],
        "wav" => &["wav"],
        "mp3" | "mp2" | "mp1" => &["mp3"],
        "aac" => &["aac"],
        "flac" => &["flac"],
        _ => &[],
    }
}
