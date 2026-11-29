//! Which media formats the server accepts and what each parser can read.
//!
//! The lists are configured with comma-separated environment variables in
//! [`AppConfig::from_env`](super::AppConfig::from_env):
//!
//! ```text
//! SUPPORTED_IMAGE_EXTENSIONS=jpg,png,webp,avif
//! SUPPORTED_ANIMATION_EXTENSIONS=gif,apng
//! SUPPORTED_VECTOR_EXTENSIONS=svg
//! SUPPORTED_AUDIO_EXTENSIONS=mp3,flac,wav
//! SUPPORTED_VIDEO_CONTAINERS=mp4,mkv,webm
//! SUPPORTED_VIDEO_CODECS=h264,h265,av1,vp9
//! ```
//!
//! Entries are case-insensitive, a leading dot is accepted and duplicates are
//! dropped. Unknown codec names are ignored: if the resulting codec list is
//! empty (nothing valid was configured), the built-in default is restored, so
//! a typo can never disable every video. The same fallback applies to an empty
//! extension list. Extension tokens are not restricted to a fixed universe —
//! a syntactically valid extension is accepted, because the header/FFmpeg
//! layers are the only ones that can decide whether the bytes are readable.

use std::path::Path;

use serde::Serialize;

use super::tools::Capabilities;
use crate::models::MediaType;

/// Still-image extensions accepted by default.
pub const DEFAULT_IMAGES: &[&str] = &[
    "jpg", "jpeg", "png", "webp", "bmp", "tif", "tiff", "heic", "heif", "avif",
];
/// Animated-image extensions accepted by default.
pub const DEFAULT_ANIMATIONS: &[&str] = &["gif", "apng"];
/// Vector-image extensions accepted by default.
pub const DEFAULT_VECTORS: &[&str] = &["svg"];
/// Audio extensions accepted by default.
pub const DEFAULT_AUDIO: &[&str] = &["mp3", "flac", "wav", "ogg", "m4a", "aac", "opus", "wma"];
/// Video container extensions accepted by default.
pub const DEFAULT_VIDEO_CONTAINERS: &[&str] = &[
    "mp4", "m4v", "mkv", "mov", "webm", "avi", "mpg", "mpeg", "wmv", "flv",
];
/// Video codecs accepted by default (canonical names).
pub const DEFAULT_VIDEO_CODECS: &[&str] = &[
    "h264", "h265", "av1", "vp9", "vp8", "mpeg4", "mpeg2", "theora", "vc1", "prores", "dnxhd",
    "mjpeg", "h263", "dv", "flv1", "rawvideo",
];

/// Effective allow-lists for the indexer.
///
/// Order is preserved so the startup report and the capabilities endpoint show
/// exactly what was configured.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaSupport {
    pub images: Vec<String>,
    pub animations: Vec<String>,
    pub vectors: Vec<String>,
    pub audio: Vec<String>,
    pub video_containers: Vec<String>,
    pub video_codecs: Vec<String>,
    /// Tokens that were present in `SUPPORTED_VIDEO_CODECS` but are not known.
    /// Not serialized: the effective `video_codecs` list is what matters.
    #[serde(skip)]
    pub ignored_codecs: Vec<String>,
}

impl Default for MediaSupport {
    fn default() -> Self {
        Self {
            images: owned(DEFAULT_IMAGES),
            animations: owned(DEFAULT_ANIMATIONS),
            vectors: owned(DEFAULT_VECTORS),
            audio: owned(DEFAULT_AUDIO),
            video_containers: owned(DEFAULT_VIDEO_CONTAINERS),
            video_codecs: owned(DEFAULT_VIDEO_CODECS),
            ignored_codecs: Vec::new(),
        }
    }
}

impl MediaSupport {
    /// Parses the six optional environment values.
    ///
    /// `None` (variable unset or blank) and "nothing valid" both fall back to
    /// the defaults. Unknown codec names are collected in
    /// [`Self::ignored_codecs`] and skipped.
    pub fn parse(
        images: Option<&str>,
        animations: Option<&str>,
        vectors: Option<&str>,
        audio: Option<&str>,
        video_containers: Option<&str>,
        video_codecs: Option<&str>,
    ) -> Self {
        let mut ignored_codecs = Vec::new();

        Self {
            images: extension_list(images, DEFAULT_IMAGES),
            animations: extension_list(animations, DEFAULT_ANIMATIONS),
            vectors: extension_list(vectors, DEFAULT_VECTORS),
            audio: extension_list(audio, DEFAULT_AUDIO),
            video_containers: extension_list(video_containers, DEFAULT_VIDEO_CONTAINERS),
            video_codecs: codec_list(video_codecs, &mut ignored_codecs),
            ignored_codecs,
        }
    }

    pub fn is_image(&self, extension: &str) -> bool {
        contains(&self.images, extension)
    }

    pub fn is_animation(&self, extension: &str) -> bool {
        contains(&self.animations, extension)
    }

    pub fn is_vector(&self, extension: &str) -> bool {
        contains(&self.vectors, extension)
    }

    pub fn is_audio(&self, extension: &str) -> bool {
        contains(&self.audio, extension)
    }

    pub fn is_video_container(&self, extension: &str) -> bool {
        contains(&self.video_containers, extension)
    }

    /// Checks a canonical codec name against `SUPPORTED_VIDEO_CODECS`.
    pub fn supports_codec(&self, codec: &str) -> bool {
        contains(&self.video_codecs, canonical_codec(codec).unwrap_or(codec))
    }

    /// Maps a file path to the media type the indexer should use.
    ///
    /// The animation list is checked before the still-image list, so an
    /// extension can be moved from one kind to the other by configuration.
    pub fn classify(&self, path: &Path) -> Option<MediaType> {
        let extension = path.extension()?.to_str()?;
        self.classify_extension(extension)
    }

    /// Maps an extension to a media type. Case and a leading dot are ignored.
    pub fn classify_extension(&self, extension: &str) -> Option<MediaType> {
        let extension = extension.trim_start_matches('.').to_ascii_lowercase();

        if self.is_animation(&extension) {
            Some(MediaType::Animated)
        } else if self.is_image(&extension) {
            Some(MediaType::Image)
        } else if self.is_vector(&extension) {
            Some(MediaType::Vector)
        } else if self.is_video_container(&extension) {
            Some(MediaType::Video)
        } else if self.is_audio(&extension) {
            Some(MediaType::Audio)
        } else {
            None
        }
    }

    /// One-line summary printed at startup.
    pub fn report(&self) {
        println!(
            concat!(
                "Support:\n",
                "  images:     {}\n",
                "  vectors:    {}\n",
                "  animations: {}\n",
                "  containers: {}\n",
                "  vcodecs:    {}\n",
                "  audios:     {}",
            ),
            self.images.join(","),
            self.vectors.join(","),
            self.animations.join(","),
            self.video_containers.join(","),
            self.video_codecs.join(","),
            self.audio.join(","),
        );

        for codec in &self.ignored_codecs {
            eprintln!(
                "WARN:    ignoring unsupported video codec `{codec}` in \
                 SUPPORTED_VIDEO_CODECS"
            );
        }
    }

    /// Parser matrix used by `GET /api/v1/capabilities` and the startup
    /// report. `availability` is decided by [`Capabilities`].
    pub fn parsers(&self, capabilities: Capabilities) -> Vec<ParserSupport> {
        vec![
            ParserSupport {
                name: "imagesize",
                kind: "builtin",
                available: true,
                containers: self.images.clone(),
                fields: vec!["width", "height"],
                note: "Reads image headers only; no pixels are decoded.",
            },
            ParserSupport {
                name: "mp4parse",
                kind: "builtin",
                available: true,
                containers: owned(&["mp4", "m4v", "mov"]),
                fields: vec![
                    "width",
                    "height",
                    "duration",
                    "framerate",
                    "frameCount",
                    "rotation",
                ],
                note: "ISO BMFF metadata without FFprobe; HEVC sample entries are not named.",
            },
            ParserSupport {
                name: "matroska",
                kind: "builtin",
                available: true,
                containers: owned(&["mkv", "webm"]),
                fields: vec!["width", "height", "duration", "framerate", "frameCount"],
                note: "MKV/WebM tags and track headers; frame counts are estimates.",
            },
            ParserSupport {
                name: "libvips",
                kind: "native",
                available: capabilities.vips,
                containers: self.images.iter().chain(&self.vectors).cloned().collect(),
                fields: vec!["previews", "vectorDimensions"],
                note: "Renders image and vector previews; cannot decode video.",
            },
            ParserSupport {
                name: "ffprobe",
                kind: "external",
                available: capabilities.ffprobe,
                containers: owned(&["any FFmpeg container"]),
                fields: vec![
                    "width",
                    "height",
                    "duration",
                    "framerate",
                    "frameCount",
                    "codec",
                    "rotation",
                ],
                note: "Fallback for containers and fields not read in-process.",
            },
            ParserSupport {
                name: "ffmpeg",
                kind: "external",
                available: capabilities.ffmpeg,
                containers: owned(&["any FFmpeg container"]),
                fields: vec!["frame", "transcode"],
                note: "Extracts preview frames and produces streaming previews.",
            },
        ]
    }
}

/// One row of the parser matrix.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParserSupport {
    pub name: &'static str,
    /// `builtin` (compiled in), `native` (optional native library) or
    /// `external` (separate program).
    pub kind: &'static str,
    pub available: bool,
    pub containers: Vec<String>,
    pub fields: Vec<&'static str>,
    pub note: &'static str,
}

/// Maps the many spellings used by containers and FFmpeg to the canonical
/// names in `SUPPORTED_VIDEO_CODECS`.
pub fn canonical_codec(value: &str) -> Option<&'static str> {
    let value = value.trim().to_ascii_lowercase();
    let value = value.trim_start_matches('.');

    match value {
        "h264" | "avc" | "avc1" | "avc3" => Some("h264"),
        "h265" | "hevc" | "hvc1" | "hev1" => Some("h265"),
        "av1" | "av01" => Some("av1"),
        "vp9" | "vp09" => Some("vp9"),
        "vp8" => Some("vp8"),
        "mpeg4" | "mp4v" => Some("mpeg4"),
        "mpeg2" | "mpeg2video" | "mp2v" => Some("mpeg2"),
        "theora" => Some("theora"),
        "vc1" | "wmv3" => Some("vc1"),
        "prores" => Some("prores"),
        "dnxhd" | "dnxhr" => Some("dnxhd"),
        "mjpeg" | "jpeg" => Some("mjpeg"),
        "h263" => Some("h263"),
        "dv" | "dvvideo" => Some("dv"),
        "flv1" | "flv" => Some("flv1"),
        "rawvideo" => Some("rawvideo"),
        _ => None,
    }
}

fn extension_list(raw: Option<&str>, defaults: &[&str]) -> Vec<String> {
    let Some(raw) = raw else {
        return owned(defaults);
    };

    let mut seen = std::collections::HashSet::new();
    let list: Vec<String> = raw
        .split(',')
        .filter_map(normalize_extension)
        .filter(|extension| seen.insert(extension.clone()))
        .collect();

    if list.is_empty() {
        owned(defaults)
    } else {
        list
    }
}

fn codec_list(raw: Option<&str>, ignored: &mut Vec<String>) -> Vec<String> {
    let Some(raw) = raw else {
        return owned(DEFAULT_VIDEO_CODECS);
    };

    let mut seen = std::collections::HashSet::new();
    let list: Vec<String> = raw
        .split(',')
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .filter_map(|token| match canonical_codec(token) {
            Some(codec) if seen.insert(codec) => Some(codec.to_string()),
            Some(_) => None,
            None => {
                ignored.push(token.to_string());
                None
            }
        })
        .collect();

    if list.is_empty() {
        owned(DEFAULT_VIDEO_CODECS)
    } else {
        list
    }
}

/// Lowercases an extension and strips an optional leading dot. Only
/// alphanumeric tokens are accepted, so `jpg;rm -rf` cannot become a setting.
fn normalize_extension(value: &str) -> Option<String> {
    let extension = value.trim().trim_start_matches('.').to_ascii_lowercase();
    if extension.is_empty() || !extension.chars().all(|ch| ch.is_ascii_alphanumeric()) {
        return None;
    }

    Some(extension)
}

fn contains(list: &[String], value: &str) -> bool {
    list.iter().any(|item| item == value)
}

fn owned(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_used_for_unset_and_empty_lists() {
        let unset = MediaSupport::parse(None, None, None, None, None, None);
        assert_eq!(unset, MediaSupport::default());

        let empty = MediaSupport::parse(Some(""), Some(" , "), Some("."), Some(""), Some(""), None);
        assert_eq!(empty.images, owned(DEFAULT_IMAGES));
        assert_eq!(empty.animations, owned(DEFAULT_ANIMATIONS));
        assert_eq!(empty.video_codecs, owned(DEFAULT_VIDEO_CODECS));
    }

    #[test]
    fn extensions_are_normalized_and_deduplicated() {
        let support = MediaSupport::parse(
            Some(" .JPG , jpeg, jpg,  png "),
            Some("GIF"),
            Some("svg"),
            Some("mp3"),
            Some("MP4, .mkv"),
            Some("h264"),
        );

        assert_eq!(support.images, vec!["jpg", "jpeg", "png"]);
        assert_eq!(support.animations, vec!["gif"]);
        assert_eq!(support.video_containers, vec!["mp4", "mkv"]);
        assert!(support.is_image("jpg"));
        assert!(support.is_video_container("mkv"));
    }

    #[test]
    fn unknown_codecs_are_skipped_and_an_empty_result_falls_back() {
        let support =
            MediaSupport::parse(None, None, None, None, None, Some("hevc, avc, nope, vp09"));
        assert_eq!(support.video_codecs, vec!["h265", "h264", "vp9"]);
        assert_eq!(support.ignored_codecs, vec!["nope"]);
        assert!(support.supports_codec("hevc"));

        let fallback =
            MediaSupport::parse(None, None, None, None, None, Some("definitely-not-a-codec"));
        assert_eq!(fallback.video_codecs, owned(DEFAULT_VIDEO_CODECS));
        assert_eq!(fallback.ignored_codecs, vec!["definitely-not-a-codec"]);
    }

    #[test]
    fn animations_take_precedence_and_unknown_extensions_are_ignored() {
        let support = MediaSupport::parse(
            Some("gif,jpg"),
            Some("gif"),
            Some("svg"),
            Some("mp3"),
            Some("mp4"),
            None,
        );

        // An extension in both lists is classified as an animation.
        assert_eq!(support.classify_extension("GIF"), Some(MediaType::Animated));
        assert_eq!(
            support.classify_extension(".gif"),
            Some(MediaType::Animated)
        );
        assert_eq!(support.classify_extension("jpg"), Some(MediaType::Image));
        assert_eq!(support.classify_extension("svg"), Some(MediaType::Vector));
        assert_eq!(support.classify_extension("mp4"), Some(MediaType::Video));
        assert_eq!(support.classify_extension("mp3"), Some(MediaType::Audio));
        assert_eq!(support.classify_extension("txt"), None);
    }
}
