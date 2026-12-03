//! Detection of optional runtime tools.
//!
//! FFmpeg and FFprobe are external programs, and libvips is a native library:
//! any of them may be missing on a user's machine. The server still starts and
//! degrades explicitly instead of failing every request, so the capabilities
//! are detected once at startup and reported.

use std::path::Path;
use std::process::{Command, Stdio};

use serde::Serialize;

use crate::helpers::video::VideoEncoder;

/// Which optional pieces of the media pipeline are usable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Capabilities {
    /// libvips loaded and initialized; image previews can be rendered.
    pub vips: bool,
    /// `ffmpeg` runs; frames can be extracted and videos transcoded.
    pub ffmpeg: bool,
    /// `ffprobe` runs; video/animation metadata can be read.
    pub ffprobe: bool,
    /// Encoder selected for streaming previews. `None` means ffmpeg is
    /// unavailable or no H.264 encoder works.
    #[serde(skip)]
    pub encoder: Option<VideoEncoder>,
}

impl Capabilities {
    /// Optimistic defaults for tests and environments where probing at
    /// construction time is undesirable.
    pub const fn assume_available() -> Self {
        Self {
            vips: true,
            ffmpeg: true,
            ffprobe: true,
            encoder: Some(VideoEncoder::Software),
        }
    }

    /// Probes every tool once. Probing is cheap: libvips initialization is
    /// cached process-wide and the binaries only print their version.
    ///
    /// Tools named in `disabled` are forced off without probing, which is what
    /// `TOOLS_DISABLED` uses to reproduce a machine without that tool.
    /// `encoder` is the optional `preview.transcode.encoder` override.
    pub fn detect(
        ffmpeg: &Path,
        ffprobe: &Path,
        disabled: &[String],
        encoder: Option<&str>,
    ) -> Self {
        let forced_off = |tool: &str| disabled.iter().any(|entry| entry == tool);
        let ffmpeg_available = !forced_off("ffmpeg") && binary_available(ffmpeg);

        Self {
            vips: !forced_off("vips") && crate::config::vips::ensure().is_ok(),
            ffmpeg: ffmpeg_available,
            ffprobe: !forced_off("ffprobe") && binary_available(ffprobe),
            encoder: if ffmpeg_available {
                VideoEncoder::detect(ffmpeg, encoder)
            } else {
                None
            },
        }
    }

    /// Prints the individual capabilities in one line, including the tools
    /// that are present when libvips itself is missing.
    pub fn report(&self, disabled: &[String], ffmpeg: &Path, ffprobe: &Path) {
        let status = |tool: &str, available: bool| {
            if disabled.iter().any(|entry| entry == tool) {
                "disabled"
            } else if available {
                "ok"
            } else {
                "missing"
            }
        };

        println!(
            "Tools:    libvips {}, ffprobe {}, ffmpeg {}",
            status("vips", self.vips),
            status("ffprobe", self.ffprobe),
            status("ffmpeg", self.ffmpeg),
        );

        // Spell out what each available tool adds, so a missing tool's warning
        // reads as the exact capability that was lost.
        if self.vips {
            match crate::config::vips::resolved_prefix() {
                Some(prefix) => println!(
                    "  libvips  {}  {} (still/vector previews, frame resizing)",
                    vips::version_string(),
                    prefix.display()
                ),
                None => println!(
                    "  libvips  {} (still/vector previews, frame resizing)",
                    vips::version_string()
                ),
            }
        }
        if self.ffmpeg {
            match binary_version(ffmpeg) {
                Some(version) => println!(
                    "  ffmpeg   {}  {} (frames and transcodes)",
                    version,
                    ffmpeg.display()
                ),
                None => println!("  ffmpeg   {} (frames and transcodes)", ffmpeg.display()),
            }
        }
        if self.ffprobe {
            match binary_version(ffprobe) {
                Some(version) => println!(
                    "  ffprobe  {}  {} (non-native metadata)",
                    version,
                    ffprobe.display()
                ),
                None => println!("  ffprobe  {} (non-native metadata)", ffprobe.display()),
            }
        }
        match self.encoder {
            Some(encoder) => println!(
                "  encoder  {} ({}{})",
                encoder.name(),
                encoder.label(),
                if encoder.is_hardware() {
                    ", hardware, ~2x software bitrate"
                } else {
                    ""
                }
            ),
            None if self.ffmpeg => {
                println!("  encoder  none (no usable H.264 encoder; transcodes redirect)")
            }
            None => {}
        }

        if disabled.iter().any(|entry| entry == "vips") {
            eprintln!(
                "Warning:  libvips is disabled by TOOLS_DISABLED; image/vector previews redirect \
                 to the original and video/animation previews require an exported frame."
            );
        } else if !self.vips {
            eprintln!(
                "Warning:  libvips is missing; image/vector previews redirect to the original \
                 and video/animation previews require an exported frame."
            );
        }
        if disabled.iter().any(|entry| entry == "ffmpeg") {
            eprintln!(
                "Warning:  ffmpeg is disabled by TOOLS_DISABLED; video frames cannot be extracted \
                 and transcodes redirect to the original."
            );
        } else if !self.ffmpeg {
            eprintln!(
                "Warning:  ffmpeg is missing; video frames cannot be extracted and transcodes \
                 redirect to the original."
            );
        }
        if disabled.iter().any(|entry| entry == "ffprobe") {
            eprintln!(
                "Warning:  ffprobe is disabled by TOOLS_DISABLED; MP4/MKV/WebM metadata is read \
                 in-process, other video containers are skipped."
            );
        } else if !self.ffprobe {
            eprintln!(
                "Warning:  ffprobe is missing; MP4/MKV/WebM metadata is read in-process, \
                 other video containers are skipped."
            );
        }
        if self.ffmpeg && self.encoder.is_none() {
            eprintln!(
                "Warning:  no usable H.264 encoder was found; streaming previews redirect to \
                 the original. Set preview.transcode.encoder to an encoder name to override detection."
            );
        }
    }
}

impl Default for Capabilities {
    fn default() -> Self {
        Self::assume_available()
    }
}

/// Runs `<binary> -version`. Any successful exit means the tool works, even if
/// the wrapper prints to stderr.
fn binary_available(binary: &Path) -> bool {
    Command::new(binary)
        .arg("-version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

/// First line of `<binary> -version`, reported alongside its path at startup.
/// `None` means the binary runs but does not print a version, so the report
/// falls back to showing only the path.
fn binary_version(binary: &Path) -> Option<String> {
    let output = Command::new(binary)
        .arg("-version")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    String::from_utf8(output.stdout).ok().and_then(|text| {
        text.lines().next().and_then(|line| {
            let line = line.trim();
            if line.is_empty() {
                return None;
            }
            // `ffmpeg -version` prints `ffmpeg version <ver> Copyright …`;
            // keep only the `<ver>` token for a compact startup line.
            let version = if let Some(index) = line.find(" version ") {
                let rest = &line[index + " version ".len()..];
                rest.split_whitespace().next().unwrap_or(rest)
            } else {
                line
            };
            Some(version.to_owned())
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn disabled_tools_are_forced_off_without_probing() {
        let missing = PathBuf::from("definitely-not-a-real-media-tool");
        let capabilities = Capabilities::detect(
            &missing,
            &missing,
            &[
                "vips".to_string(),
                "ffmpeg".to_string(),
                "ffprobe".to_string(),
            ],
            None,
        );

        assert!(!capabilities.vips);
        assert!(!capabilities.ffmpeg);
        assert!(!capabilities.ffprobe);
        assert!(capabilities.encoder.is_none());
    }

    #[test]
    fn assume_available_is_the_default() {
        assert_eq!(Capabilities::default(), Capabilities::assume_available());
    }
}
