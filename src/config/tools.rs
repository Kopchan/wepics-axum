//! Detection of optional runtime tools.
//!
//! FFmpeg and FFprobe are external programs, and libvips is a native library:
//! any of them may be missing on a user's machine. The server still starts and
//! degrades explicitly instead of failing every request, so the capabilities
//! are detected once at startup and reported.

use std::path::Path;
use std::process::{Command, Stdio};

use serde::Serialize;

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
}

impl Capabilities {
    /// Optimistic defaults for tests and environments where probing at
    /// construction time is undesirable.
    pub const fn assume_available() -> Self {
        Self {
            vips: true,
            ffmpeg: true,
            ffprobe: true,
        }
    }

    /// Probes every tool once. Probing is cheap: libvips initialization is
    /// cached process-wide and the binaries only print their version.
    ///
    /// Tools named in `disabled` are forced off without probing, which is what
    /// `DISABLED_TOOLS` uses to reproduce a machine without that tool.
    pub fn detect(ffmpeg: &Path, ffprobe: &Path, disabled: &[String]) -> Self {
        let forced_off = |tool: &str| disabled.iter().any(|entry| entry == tool);

        Self {
            vips: !forced_off("vips") && crate::config::vips::ensure().is_ok(),
            ffmpeg: !forced_off("ffmpeg") && binary_available(ffmpeg),
            ffprobe: !forced_off("ffprobe") && binary_available(ffprobe),
        }
    }

    /// Prints the individual capabilities in one line, including the tools
    /// that are present when libvips itself is missing.
    pub fn report(&self, disabled: &[String]) {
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
            "Tools:    libvips {}, ffmpeg {}, ffprobe {}",
            status("vips", self.vips),
            status("ffmpeg", self.ffmpeg),
            status("ffprobe", self.ffprobe)
        );

        // Spell out what each available tool adds, so a missing tool's warning
        // reads as the exact capability that was lost.
        if self.vips {
            println!("  libvips  renders still/vector previews and resizes extracted frames");
        }
        if self.ffmpeg {
            println!("  ffmpeg   extracts video/animation frames and transcodes previews");
        }
        if self.ffprobe {
            println!("  ffprobe  reads non-native containers, codec names and animation timing");
        }

        if disabled.iter().any(|entry| entry == "vips") {
            eprintln!(
                "Warning:  libvips is disabled by DISABLED_TOOLS; image/vector previews redirect \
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
                "Warning:  ffmpeg is disabled by DISABLED_TOOLS; video frames cannot be extracted \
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
                "Warning:  ffprobe is disabled by DISABLED_TOOLS; MP4/MKV/WebM metadata is read \
                 in-process, other video containers are skipped."
            );
        } else if !self.ffprobe {
            eprintln!(
                "Warning:  ffprobe is missing; MP4/MKV/WebM metadata is read in-process, \
                 other video containers are skipped."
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
        );

        assert!(!capabilities.vips);
        assert!(!capabilities.ffmpeg);
        assert!(!capabilities.ffprobe);
    }

    #[test]
    fn assume_available_is_the_default() {
        assert_eq!(Capabilities::default(), Capabilities::assume_available());
    }
}
