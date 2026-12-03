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
//! Entries are case-insensitive, a leading dot is accepted and duplicates are
//! dropped. Unknown codec names are ignored: if the resulting codec list is
//! empty (nothing valid was configured), the built-in default is restored, so
//! a typo can never disable every video. The same fallback applies to an empty
//! extension list. Extension tokens are not restricted to a fixed universe —
//! a syntactically valid extension is accepted, because the header/FFmpeg
//! layers are the only ones that can decide whether the bytes are readable.
//!
//! `INDEXER_AUDIO_CONTAINERS` is opt-in: by default an MKV/WebM holding only
//! audio (even with cover art) is skipped. `INDEXER_SKIP_ANIMATED_EXTENSIONS`
//! keeps still files with an extension such as `avif` or `webp`, but drops
//! their animated variants. Both decisions read container headers, not pixels.

use std::path::Path;

use serde::Serialize;

use super::tools::Capabilities;
use crate::models::MediaType;

/// Still-image extensions accepted by default.
pub const DEFAULT_IMAGES: &[&str] = &[
    "jpg", "jpeg", "png", "webp", "bmp", "tif", "tiff", "heic", "heif", "avif",
];
/// Animated-image extensions accepted by default.
///
/// `webp` and `avif` are listed both here and in [`DEFAULT_IMAGES`]: the header
/// decides per file whether it is an animation or a still image. The default
/// skip list is empty, so animated files are indexed rather than dropped.
pub const DEFAULT_ANIMATIONS: &[&str] = &["gif", "apng", "webp", "avif"];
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
    /// Tokens that were present in `INDEXER_VIDEO_CODECS` but are not known.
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
            audio_containers: Vec::new(),
            skip_animated: Vec::new(),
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
            audio_containers: Vec::new(),
            skip_animated: Vec::new(),
            ignored_codecs,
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

    /// What can be indexed, previewed and transcoded with the detected tools.
    ///
    /// The lines are kept separate from printing so the rules are testable.
    pub fn report_lines(
        &self,
        capabilities: Capabilities,
        transcode_enabled: bool,
        transcode_seconds: u32,
    ) -> Vec<String> {
        let native = native_containers(&self.video_containers);
        let ffprobe_only: Vec<String> = self
            .video_containers
            .iter()
            .filter(|extension| !native.contains(extension))
            .cloned()
            .collect();

        let mut lines = Vec::new();

        // 1. What the indexer may store. A tool is mentioned next to the
        //    formats it can actually read.
        lines.push("Index:".to_string());
        push_row(&mut lines, "images", &self.images, "imagesize");
        if capabilities.vips {
            push_row(&mut lines, "vectors", &self.vectors, "libvips");
        } else {
            push_row(
                &mut lines,
                "vectors",
                &self.vectors,
                "indexed without dimensions (libvips missing)",
            );
        }
        push_row(
            &mut lines,
            "animations",
            &self.animations,
            if capabilities.ffprobe {
                "imagesize; timing and frame count from ffprobe"
            } else {
                "imagesize; timing unavailable without ffprobe"
            },
        );
        push_row(&mut lines, "audio", &self.audio, "lofty");
        push_row(&mut lines, "video", &native, "mp4parse/matroska");

        // FFprobe is what makes the configured non-native containers (AVI,
        // MPEG, WMV, ...) readable, and what names codecs the built-ins skip.
        if capabilities.ffprobe {
            push_row(
                &mut lines,
                "+ffprobe",
                &ffprobe_only,
                "extra containers; also names codecs the built-ins cannot",
            );
        } else {
            push_row(&mut lines, "skipped", &ffprobe_only, "needs ffprobe");
        }

        push_row(
            &mut lines,
            "codecs",
            &self.video_codecs,
            "recognized codecs; unknown names are kept",
        );
        push_row(
            &mut lines,
            "skip",
            &self.skip_animated,
            "animated variants are not indexed",
        );
        push_row(
            &mut lines,
            "audio-only",
            &self.audio_containers,
            "accepted as audio when the container has no video track",
        );

        // 2. Static previews. Images and vectors need libvips; video stills
        //    need ffmpeg to decode a frame, which is why codecs are listed too.
        lines.push("Stills:".to_string());
        if capabilities.vips {
            push_row(&mut lines, "images", &self.images, "libvips");
            push_row(&mut lines, "vectors", &self.vectors, "libvips");
        } else {
            push_note(
                &mut lines,
                "libvips missing: images/vectors redirect to the original",
            );
        }
        match (capabilities.vips, capabilities.ffmpeg) {
            (true, true) => push_row(
                &mut lines,
                "animations",
                &self.animations,
                "ffmpeg frame; resized by libvips",
            ),
            (false, true) => push_row(
                &mut lines,
                "animations",
                &self.animations,
                "ffmpeg frame served as PNG (libvips missing)",
            ),
            (true, false) => push_row(
                &mut lines,
                "animations",
                &self.animations,
                "first frame via libvips (ffmpeg missing)",
            ),
            (false, false) => {}
        }
        if capabilities.ffmpeg {
            push_row(
                &mut lines,
                "video",
                &self.video_containers,
                if capabilities.vips {
                    "ffmpeg frame; resized by libvips"
                } else {
                    "ffmpeg frame served as PNG (libvips missing)"
                },
            );
            push_row(
                &mut lines,
                "codecs",
                &self.video_codecs,
                "decoded by ffmpeg; unknown codecs are attempted",
            );
            push_note(
                &mut lines,
                "video stills decode a frame, so codec support matters",
            );
        } else {
            push_note(&mut lines, "ffmpeg missing: video stills are unavailable");
        }

        // 3. Streaming video previews. The route has its own switch and also
        //    needs ffmpeg; both cases are reported explicitly.
        lines.push("Transcode:".to_string());
        if !transcode_enabled {
            push_note(
                &mut lines,
                "disabled by preview.transcode.enabled = false (the route returns 501)",
            );
        } else if !capabilities.ffmpeg {
            push_note(
                &mut lines,
                "ffmpeg missing (the route redirects to the original)",
            );
        } else if let Some(encoder) = capabilities.encoder {
            let codec = format!(
                "ffmpeg -> H.264 MP4 via {} ({})",
                encoder.name(),
                encoder.label()
            );
            push_row(&mut lines, "animations", &self.animations, &codec);
            push_row(&mut lines, "video", &self.video_containers, &codec);
            push_row(
                &mut lines,
                "codecs",
                &self.video_codecs,
                "decoded by ffmpeg; unknown codecs are attempted",
            );
            push_note(
                &mut lines,
                format!(
                    "first {} s, {} fps, no audio{}",
                    transcode_seconds,
                    crate::helpers::video::TRANSCODE_FPS,
                    if encoder.is_hardware() {
                        ", hardware bitrate target is 2x the software baseline"
                    } else {
                        ""
                    }
                ),
            );
        } else {
            push_note(
                &mut lines,
                "no usable H.264 encoder (the route redirects to the original)",
            );
        }

        lines
    }

    /// Prints the three capability reports and configuration warnings.
    pub fn report(
        &self,
        capabilities: Capabilities,
        transcode_enabled: bool,
        transcode_seconds: u32,
    ) {
        for line in self.report_lines(capabilities, transcode_enabled, transcode_seconds) {
            println!("{line}");
        }

        for codec in &self.ignored_codecs {
            eprintln!(
                "WARN:    ignoring unsupported video codec `{codec}` in \
                 INDEXER_VIDEO_CODECS"
            );
        }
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

/// Adds a `label: items [source]` row. Empty lists are omitted so the report
/// only shows capabilities that actually exist.
fn push_row(lines: &mut Vec<String>, label: &str, items: &[String], note: &str) {
    if items.is_empty() {
        return;
    }

    let note = if note.is_empty() {
        String::new()
    } else {
        format!("  [{note}]")
    };
    lines.push(format!("  {label:<12} {}{note}", items.join(",")));
}

/// Adds a free-form explanatory line.
fn push_note(lines: &mut Vec<String>, note: impl Into<String>) {
    lines.push(format!("  {:<12} {}", "note", note.into()));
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
    fn report_names_the_tool_behind_each_capability() {
        let support =
            MediaSupport::parse(None, None, None, None, Some("mp4,mkv,avi"), Some("h264"));
        let lines = support
            .report_lines(Capabilities::assume_available(), true, 10)
            .join("\n");

        assert!(lines.starts_with("Index:"));
        assert!(lines.contains("Stills:"));
        assert!(lines.contains("Transcode:"));
        // Built-in parsers cover MP4/MKV; ffprobe adds the rest.
        assert!(lines.contains("mp4,mkv"));
        assert!(lines.contains("+ffprobe"));
        assert!(lines.contains("avi"));
        assert!(lines.contains("imagesize"));
        assert!(lines.contains("lofty"));
        assert!(lines.contains("libvips"));
        assert!(lines.contains("ffmpeg"));
        // Streaming previews name the selected encoder.
        assert!(lines.contains("libx264"));
    }

    #[test]
    fn report_degrades_without_ffprobe_and_libvips() {
        let support = MediaSupport::parse(None, None, None, None, Some("mp4,avi"), Some("h264"));
        let capabilities = Capabilities {
            vips: false,
            ffmpeg: true,
            ffprobe: false,
            encoder: Some(crate::helpers::video::VideoEncoder::Software),
        };
        let lines = support.report_lines(capabilities, true, 10).join("\n");

        // AVI is configured but cannot be indexed without ffprobe.
        assert!(lines.contains("skipped"));
        assert!(lines.contains("needs ffprobe"));
        // Stills still work for animations/video through ffmpeg, but images
        // redirect to the original without libvips.
        assert!(lines.contains("redirect to the original"));
        assert!(lines.contains("served as PNG"));
    }

    #[test]
    fn report_marks_disabled_transcoding() {
        let support = MediaSupport::default();
        let lines = support
            .report_lines(Capabilities::assume_available(), false, 10)
            .join("\n");

        assert!(lines.contains("preview.transcode.enabled = false"));
        assert!(lines.contains("501"));
    }

    #[test]
    fn report_redirects_without_an_h264_encoder() {
        let support = MediaSupport::default();
        let capabilities = Capabilities {
            vips: true,
            ffmpeg: true,
            ffprobe: true,
            encoder: None,
        };
        let lines = support.report_lines(capabilities, true, 10).join("\n");

        assert!(lines.contains("no usable H.264 encoder"));
        assert!(lines.contains("redirects to the original"));
    }
}
