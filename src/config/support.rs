//! Which media formats the server accepts and what each parser can read.
//!
//! The lists live in the `[indexer]` section of `config.toml` and can also be
//! set with the corresponding environment variables:
//!
//! ```text
//! INDEXER_IMAGE_EXTENSIONS=jpg,png,webp,avif
//! INDEXER_ANIMATION_EXTENSIONS=gif,apng,webp,avif
//! INDEXER_VECTOR_EXTENSIONS=svg
//! INDEXER_AUDIO_EXTENSIONS=mp3,flac,wav
//! INDEXER_VIDEO_CONTAINERS=mp4,mkv,webm
//! INDEXER_VIDEO_CODECS=h264,h265,av1,vp9
//! INDEXER_AUDIO_CONTAINERS=mkv,webm
//! INDEXER_SKIP_ANIMATED_EXTENSIONS=avif,webp
//! ```
//!
//! Inside every list, `...` expands to the built-in defaults and `*` accepts
//! any value (for codecs it means "attempt codecs that are not listed").
//!
//! Entries are case-insensitive, a leading dot is accepted and duplicates are
//! dropped. Unknown codec names are kept: the startup report probes FFmpeg for
//! them and marks missing decoders in red. An empty extension list restores the
//! built-in default, so a typo cannot disable every format. Extension tokens
//! are not restricted to a fixed universe — a syntactically valid extension is
//! accepted, because the header/FFmpeg layers are the only ones that can decide
//! whether the bytes are readable.
//!
//! `INDEXER_AUDIO_CONTAINERS` is opt-in: by default an MKV/WebM holding only
//! audio (even with cover art) is skipped. `INDEXER_SKIP_ANIMATED_EXTENSIONS`
//! keeps still files with an extension such as `avif` or `webp`, but drops
//! their animated variants. Both decisions read container headers, not pixels.

use std::path::Path;

use serde::Serialize;

use crate::models::MediaType;

/// Still-image extensions accepted by default.
pub const DEFAULT_IMAGES: &[&str] = &["jpg", "png", "webp", "bmp", "tiff", "heic", "heif", "avif"];
/// Animated-image extensions accepted by default.
///
/// `webp` and `avif` are listed both here and in [`DEFAULT_IMAGES`]: the header
/// decides per file whether it is an animation or a still image. The default
/// skip list is empty, so animated files are indexed rather than dropped.
pub const DEFAULT_ANIMATIONS: &[&str] = &["gif", "apng", "webp", "avif"];
/// Vector-image extensions accepted by default.
pub const DEFAULT_VECTORS: &[&str] = &["svg"];
/// Audio extensions accepted by default.
pub const DEFAULT_AUDIO: &[&str] = &["mp3", "flac", "ogg", "m4a", "aac", "opus"];
/// Video container extensions accepted by default.
pub const DEFAULT_VIDEO_CONTAINERS: &[&str] =
    &["mp4", "m4v", "mkv", "mov", "webm", "avi", "mpg", "mpeg"];
/// Video codecs accepted by default (canonical names).
///
/// `*` means "attempt codecs that are not listed"; FFmpeg support for the
/// concrete names is probed at startup.
pub const DEFAULT_VIDEO_CODECS: &[&str] = &["h264", "h265", "av1", "vp9", "vp8", "*"];

/// Effective allow-lists for the indexer.
///
/// Order is preserved so the startup report shows exactly what was configured.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaSupport {
    pub images: Vec<String>,
    pub animations: Vec<String>,
    pub vectors: Vec<String>,
    pub audio: Vec<String>,
    pub video_containers: Vec<String>,
    pub video_codecs: Vec<String>,
    /// Container extensions that may also be accepted when they hold only
    /// audio (for example `mkv` or `webm`). Empty by default, so audio-only
    /// containers are skipped while containers with a real video track stay.
    pub audio_containers: Vec<String>,
    /// Image extensions whose animated variants should be skipped. Still files
    /// with the same extension are indexed normally.
    pub skip_animated: Vec<String>,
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
            audio_containers: Vec::new(),
            skip_animated: Vec::new(),
        }
    }
}

impl MediaSupport {
    /// Parses the six optional environment values.
    ///
    /// `None` (variable unset or blank) and "nothing valid" both fall back to
    /// the defaults. Unknown codec names are kept and attempted; `...` expands
    /// the defaults and `*` means "accept any codec".
    pub fn parse(
        images: Option<&str>,
        animations: Option<&str>,
        vectors: Option<&str>,
        audio: Option<&str>,
        video_containers: Option<&str>,
        video_codecs: Option<&str>,
    ) -> Self {
        Self {
            images: extension_list(images, DEFAULT_IMAGES),
            animations: extension_list(animations, DEFAULT_ANIMATIONS),
            vectors: extension_list(vectors, DEFAULT_VECTORS),
            audio: extension_list(audio, DEFAULT_AUDIO),
            video_containers: extension_list(video_containers, DEFAULT_VIDEO_CONTAINERS),
            video_codecs: codec_list(video_codecs),
            audio_containers: Vec::new(),
            skip_animated: Vec::new(),
        }
    }

    /// Adds the two opt-in lists: containers accepted as audio-only and image
    /// extensions whose animated variants are skipped.
    pub fn with_extra(
        mut self,
        audio_containers: Option<&str>,
        skip_animated: Option<&str>,
    ) -> Self {
        self.audio_containers = extension_list(audio_containers, &[]);
        self.skip_animated = extension_list(skip_animated, &[]);
        self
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

    /// Whether an audio-only file in this container is accepted.
    pub fn is_audio_container(&self, extension: &str) -> bool {
        contains(&self.audio_containers, extension)
    }

    /// Whether animated variants of this image extension should be skipped.
    pub fn skips_animated(&self, extension: &str) -> bool {
        contains(&self.skip_animated, extension)
    }

    /// Whether the indexer must read the file header before trusting the
    /// extension. This is true only for the opt-in cases: an extension listed
    /// as both image and animation, an animated-skip extension, or a container
    /// that may be accepted as audio-only.
    pub fn needs_content_classification(&self, path: &Path) -> bool {
        let Some(extension) = path.extension().and_then(|value| value.to_str()) else {
            return false;
        };
        let extension = extension.to_ascii_lowercase();

        (self.is_image(&extension) && self.is_animation(&extension))
            || self.skips_animated(&extension)
            || self.is_audio_container(&extension)
    }

    pub fn is_video_container(&self, extension: &str) -> bool {
        contains(&self.video_containers, extension)
    }

    /// Checks a canonical codec name against `INDEXER_VIDEO_CODECS`.
    pub fn supports_codec(&self, codec: &str) -> bool {
        contains(&self.video_codecs, canonical_codec(codec).unwrap_or(codec))
    }

    /// Whether the configured codec list explicitly asks to attempt unknown
    /// codecs.
    pub fn has_wildcard_codec(&self) -> bool {
        contains(&self.video_codecs, "*")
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
        } else if self.is_audio(&extension) || self.is_audio_container(&extension) {
            Some(MediaType::Audio)
        } else {
            None
        }
    }

    /// Containers parsed in-process (`mp4parse` / `matroska`).
    pub fn native_video_containers(&self) -> Vec<String> {
        native_containers(&self.video_containers)
    }

    /// Configured containers that need `ffprobe`.
    pub fn ffprobe_video_containers(&self) -> Vec<String> {
        let native = native_containers(&self.video_containers);
        self.video_containers
            .iter()
            .filter(|extension| !native.contains(extension))
            .cloned()
            .collect()
    }
}

fn native_containers(containers: &[String]) -> Vec<String> {
    containers
        .iter()
        .filter(|extension| {
            matches!(
                extension.as_str(),
                "mp4" | "m4v" | "mov" | "qt" | "mkv" | "webm"
            )
        })
        .cloned()
        .collect()
}

/// Maps the many spellings used by containers and FFmpeg to the canonical
/// names in `INDEXER_VIDEO_CODECS`.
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
    let mut list = Vec::new();

    for token in raw.split(',') {
        let token = token.trim();
        if token == "..." {
            for default in defaults {
                let extension = (*default).to_string();
                if seen.insert(extension.clone()) {
                    list.push(extension);
                }
            }
            continue;
        }
        if token == "*" {
            if seen.insert(token.to_string()) {
                list.push(token.to_string());
            }
            continue;
        }

        let Some(extension) = normalize_extension(token) else {
            continue;
        };
        let aliases = extension_aliases(&extension);
        if aliases.is_empty() {
            if seen.insert(extension.clone()) {
                list.push(extension);
            }
        } else {
            for alias in aliases {
                if seen.insert(alias.to_string()) {
                    list.push(alias.to_string());
                }
            }
        }
    }

    if list.is_empty() {
        owned(defaults)
    } else {
        list
    }
}

/// `jpg`/`jpeg` and `tif`/`tiff` are the same format: configuring either one
/// must index both spellings.
fn extension_aliases(extension: &str) -> &'static [&'static str] {
    match extension {
        "jpg" | "jpeg" => &["jpg", "jpeg"],
        "tif" | "tiff" => &["tif", "tiff"],
        _ => &[],
    }
}

fn codec_list(raw: Option<&str>) -> Vec<String> {
    let Some(raw) = raw else {
        return owned(DEFAULT_VIDEO_CODECS);
    };

    let mut seen = std::collections::HashSet::new();
    let mut list = Vec::new();

    for token in raw
        .split(',')
        .map(str::trim)
        .filter(|token| !token.is_empty())
    {
        if token == "..." {
            for default in DEFAULT_VIDEO_CODECS {
                if seen.insert((*default).to_string()) {
                    list.push((*default).to_string());
                }
            }
            continue;
        }
        if token == "*" {
            if seen.insert(token.to_string()) {
                list.push(token.to_string());
            }
            continue;
        }

        let codec = canonical_codec(token)
            .map(str::to_string)
            .unwrap_or_else(|| token.to_ascii_lowercase());
        if seen.insert(codec.clone()) {
            list.push(codec);
        }
    }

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
    list.iter().any(|item| item == "*" || item == value)
}

/// Collapses aliases for display: `jpeg` becomes `jpg`, `tiff` becomes `tif`.
pub fn display_extensions(values: &[String]) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    values
        .iter()
        .filter_map(|value| {
            let value = match value.as_str() {
                "jpeg" => "jpg",
                "tiff" => "tif",
                other => other,
            };
            seen.insert(value.to_string()).then(|| value.to_string())
        })
        .collect()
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
    fn animated_webp_and_avif_are_indexed_by_default() {
        let support = MediaSupport::default();

        // Both extensions keep both roles, so the header decides per file.
        for extension in ["webp", "avif"] {
            assert!(
                support.is_image(extension),
                "{extension} must stay an image"
            );
            assert!(
                support.is_animation(extension),
                "{extension} must be allowed to be an animation"
            );
            assert!(
                !support.skips_animated(extension),
                "{extension} animations are not skipped by default"
            );
            assert!(
                support.needs_content_classification(Path::new(&format!("a.{extension}"))),
                "{extension} must be classified from its header"
            );
        }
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
    fn codecs_are_canonicalized_and_unknown_names_are_kept() {
        let support =
            MediaSupport::parse(None, None, None, None, None, Some("hevc, avc, nope, vp09"));
        assert_eq!(support.video_codecs, vec!["h265", "h264", "nope", "vp9"]);
        assert!(support.supports_codec("hevc"));
        assert!(support.supports_codec("nope"));

        let explicit =
            MediaSupport::parse(None, None, None, None, None, Some("definitely-not-a-codec"));
        assert_eq!(explicit.video_codecs, vec!["definitely-not-a-codec"]);
    }

    #[test]
    fn spread_tokens_expand_defaults_and_star_keeps_wildcard() {
        let codecs = MediaSupport::parse(None, None, None, None, None, Some("..., h263"));
        assert_eq!(
            codecs.video_codecs,
            vec!["h264", "h265", "av1", "vp9", "vp8", "*", "h263"]
        );
        assert!(codecs.has_wildcard_codec());
        assert!(codecs.supports_codec("anything"));

        let images = MediaSupport::parse(Some("..., png"), None, None, None, None, None);
        assert!(images.is_image("jpg"));
        assert!(images.is_image("png"));

        let star = MediaSupport::parse(Some("*"), None, None, None, None, None);
        assert!(star.is_image("anything"));
    }

    #[test]
    fn jpg_and_tiff_aliases_are_expanded() {
        let support = MediaSupport::parse(Some("jpg,tif"), None, None, None, None, None);
        assert_eq!(support.images, vec!["jpg", "jpeg", "tif", "tiff"]);
        assert!(support.is_image("jpeg"));
        assert!(support.is_image("tiff"));
        assert_eq!(display_extensions(&support.images), vec!["jpg", "tif"]);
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

    #[test]
    fn extra_lists_are_parsed_and_request_content_checks() {
        let support = MediaSupport::parse(
            Some("jpg,avif"),
            Some("gif"),
            Some("svg"),
            Some("mp3"),
            Some("mp4,mkv,webm"),
            None,
        )
        .with_extra(Some("mkv, .WEBM"), Some("avif,webp"));

        assert_eq!(support.audio_containers, vec!["mkv", "webm"]);
        assert_eq!(support.skip_animated, vec!["avif", "webp"]);

        // These extensions depend on the bytes, not only the name.
        assert!(support.needs_content_classification(Path::new("a.avif")));
        assert!(support.needs_content_classification(Path::new("a.mkv")));
        assert!(support.needs_content_classification(Path::new("a.webm")));

        // A plain JPEG and an always-animated GIF are decided by extension.
        assert!(!support.needs_content_classification(Path::new("a.jpg")));
        assert!(!support.needs_content_classification(Path::new("a.gif")));
    }

    #[test]
    fn native_and_ffprobe_containers_are_split() {
        let support = MediaSupport::parse(
            None,
            None,
            None,
            None,
            Some("mp4,mkv,avi,mov"),
            Some("h264"),
        );

        assert_eq!(support.native_video_containers(), vec!["mp4", "mkv", "mov"]);
        assert_eq!(support.ffprobe_video_containers(), vec!["avi"]);
    }
}
