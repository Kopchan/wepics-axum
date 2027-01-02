//! Video and animation probing.
//!
//! Metadata is first read in-process: `mp4parse` handles ISO BMFF (MP4/M4V/
//! MOV) and `matroska` handles MKV/WebM, so those containers do not need an
//! external `ffprobe`. Everything else, plus any file the in-process parser
//! cannot open, falls back to `ffprobe` when it is available.
//!
//! Decoding video still needs a codec stack that libvips does not provide, so
//! one preview frame and streaming transcodes are produced by `ffmpeg`. Both
//! binaries are configured in [`AppConfig`](crate::config::AppConfig), so an
//! installation can point at a bundled copy instead of relying on `PATH`.

use std::fs::File;
use std::io::{BufReader, Cursor, Read, Seek, SeekFrom};
use std::path::Path;
use std::process::{Command, Stdio};

use crate::helpers::process::{
    ProcessPriority, hide_console, hide_tokio_console, lower_command_priority,
    lower_tokio_command_priority,
};

use matroska::Settings as MatroskaSettings;
use mp4parse::{CodecType, SampleEntry};

/// Metadata read from a video or animated image stream.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VideoMeta {
    /// Coded frame width, after applying container rotation.
    pub width: i64,
    /// Coded frame height, after applying container rotation.
    pub height: i64,
    /// Seconds. `None` when the container does not report a usable duration.
    pub duration_sec: Option<f64>,
    /// Frames per second. `None` for a single-frame stream.
    pub framerate: Option<f64>,
    /// Total frames. Estimated from duration and framerate when the container
    /// does not store an exact count.
    pub frame_count: Option<i64>,
    /// Canonical codec name (`h264`, `h265`, `av1`, ...), when known.
    pub codec: Option<String>,
    /// Whether the selected stream is real video. `false` means FFprobe only
    /// found an attached cover picture, which must not make an audio-only
    /// container look like a video.
    pub has_video_stream: bool,
}

impl VideoMeta {
    /// Smallest shape that still describes something renderable.
    pub fn has_dimensions(&self) -> bool {
        self.width > 0 && self.height > 0
    }
}

/// H.264 encoder used for streaming previews.
///
/// Hardware encoders are preferred on every platform. The software entries are
/// only fallbacks: an LGPL FFmpeg build usually has `h264_mf` on Windows and a
/// vendor encoder elsewhere, but no `libx264` (which is GPL).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoEncoder {
    /// NVIDIA NVENC (`h264_nvenc`).
    Nvenc,
    /// Intel Quick Sync (`h264_qsv`).
    Qsv,
    /// AMD AMF (`h264_amf`).
    Amf,
    /// Apple VideoToolbox (`h264_videotoolbox`).
    VideoToolbox,
    /// Windows Media Foundation (`h264_mf`), hardware or hybrid.
    MediaFoundation,
    /// `libx264`, present only in GPL builds.
    Software,
    /// Cisco OpenH264 (`libopenh264`), BSD and patent-encumbered.
    OpenH264,
}

impl VideoEncoder {
    /// FFmpeg encoder name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Nvenc => "h264_nvenc",
            Self::Qsv => "h264_qsv",
            Self::Amf => "h264_amf",
            Self::VideoToolbox => "h264_videotoolbox",
            Self::MediaFoundation => "h264_mf",
            Self::Software => "libx264",
            Self::OpenH264 => "libopenh264",
        }
    }

    /// Human-readable label for startup reports.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Nvenc => "NVIDIA NVENC",
            Self::Qsv => "Intel Quick Sync",
            Self::Amf => "AMD AMF",
            Self::VideoToolbox => "Apple VideoToolbox",
            Self::MediaFoundation => "Windows Media Foundation",
            Self::Software => "libx264 (software)",
            Self::OpenH264 => "OpenH264 (software)",
        }
    }

    pub const fn is_hardware(self) -> bool {
        !matches!(self, Self::Software | Self::OpenH264)
    }

    /// Parses a `preview.transcode.encoder` value.
    pub fn from_name(value: &str) -> Option<Self> {
        let value = value.trim().to_ascii_lowercase();
        match value.as_str() {
            "h264_nvenc" | "nvenc" | "nvidia" => Some(Self::Nvenc),
            "h264_qsv" | "qsv" | "intel" => Some(Self::Qsv),
            "h264_amf" | "amf" | "amd" => Some(Self::Amf),
            "h264_videotoolbox" | "videotoolbox" | "apple" => Some(Self::VideoToolbox),
            "h264_mf" | "mf" | "mediafoundation" => Some(Self::MediaFoundation),
            "libx264" | "x264" | "software" => Some(Self::Software),
            "libopenh264" | "openh264" => Some(Self::OpenH264),
            _ => None,
        }
    }

    /// Picks the first encoder that can actually encode a tiny frame.
    ///
    /// `forced` is the optional `preview.transcode.encoder` value. An unknown or
    /// unusable name is reported and ignored, so a typo falls back to
    /// auto-detection instead of silently disabling transcodes.
    pub fn detect(ffmpeg: &Path, forced: Option<&str>) -> Option<Self> {
        let forced = forced
            .map(str::trim)
            .filter(|value| !value.is_empty() && !value.eq_ignore_ascii_case("auto"));

        if let Some(value) = forced {
            if value.eq_ignore_ascii_case("none") {
                return None;
            }

            match Self::from_name(value) {
                Some(encoder) if encoder.probe(ffmpeg) => return Some(encoder),
                Some(encoder) => tracing::warn!(
                    "preview.transcode.encoder={value} ({}) is not usable on this machine; \
                     falling back to auto-detection",
                    encoder.name()
                ),
                None => tracing::warn!(
                    "ignoring unknown preview.transcode.encoder `{value}`; falling back to \
                     auto-detection"
                ),
            }
        }

        Self::candidates()
            .iter()
            .copied()
            .find(|encoder| encoder.probe(ffmpeg))
    }

    /// Encoders tried in order, most desirable first.
    fn candidates() -> &'static [Self] {
        #[cfg(target_os = "windows")]
        const CANDIDATES: &[VideoEncoder] = &[
            VideoEncoder::Nvenc,
            VideoEncoder::Qsv,
            VideoEncoder::Amf,
            VideoEncoder::MediaFoundation,
            VideoEncoder::Software,
            VideoEncoder::OpenH264,
        ];
        #[cfg(target_os = "macos")]
        const CANDIDATES: &[VideoEncoder] = &[
            VideoEncoder::VideoToolbox,
            VideoEncoder::Software,
            VideoEncoder::OpenH264,
        ];
        #[cfg(all(unix, not(target_os = "macos")))]
        const CANDIDATES: &[VideoEncoder] = &[
            VideoEncoder::Nvenc,
            VideoEncoder::Qsv,
            VideoEncoder::Software,
            VideoEncoder::OpenH264,
        ];
        #[cfg(not(any(windows, unix)))]
        const CANDIDATES: &[VideoEncoder] = &[VideoEncoder::Software, VideoEncoder::OpenH264];

        CANDIDATES
    }

    /// Runs a one-frame encode into the null muxer.
    ///
    /// The probe uses the same encoder arguments as a real transcode, so an
    /// option that the installed FFmpeg does not understand rejects the
    /// encoder now instead of failing every preview later. The frame is
    /// 640x360 because NVENC rejects very small inputs.
    fn probe(self, ffmpeg: &Path) -> bool {
        let mut command = Command::new(ffmpeg);
        hide_console(&mut command);
        command.args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostdin",
            "-f",
            "lavfi",
            "-i",
            "color=c=black:s=640x360:r=30:d=0.2",
        ]);
        command.args(self.args(1_000));
        command
            .args(["-frames:v", "1", "-an", "-sn", "-dn", "-f", "null", "-"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
    }

    /// Target bitrate for one output size, in kbit/s.
    ///
    /// Hardware encoders trade compression efficiency for speed, so their
    /// target is twice the software baseline. The value is only a starting
    /// point; `-maxrate` and `-bufsize` bound the peaks.
    pub fn target_bitrate_kbps(self, width: u32, height: u32) -> u32 {
        const BITS_PER_PIXEL: f64 = 0.11;

        let baseline =
            (f64::from(width) * f64::from(height) * f64::from(TRANSCODE_FPS) * BITS_PER_PIXEL
                / 1000.0)
                .round()
                .clamp(400.0, 20_000.0) as u32;

        if self.is_hardware() {
            baseline.saturating_mul(2).min(40_000)
        } else {
            baseline
        }
    }

    /// Encoder-specific FFmpeg arguments.
    fn args(self, bitrate_kbps: u32) -> Vec<String> {
        let bitrate = format!("{bitrate_kbps}k");
        let maxrate = format!("{}k", bitrate_kbps.saturating_mul(3) / 2);
        let bufsize = format!("{}k", bitrate_kbps.saturating_mul(3));

        let mut args = vec!["-c:v".to_string(), self.name().to_string()];

        match self {
            Self::Software => {
                for arg in ["-preset", "veryfast", "-crf", "23", "-pix_fmt", "yuv420p"] {
                    args.push(arg.to_string());
                }
            }
            Self::OpenH264 => {
                args.extend([
                    "-b:v".to_string(),
                    bitrate,
                    "-pix_fmt".to_string(),
                    "yuv420p".to_string(),
                ]);
            }
            Self::Nvenc => {
                for arg in ["-preset", "p5", "-tune", "hq", "-rc", "vbr"] {
                    args.push(arg.to_string());
                }
                args.extend(rate_args(&bitrate, &maxrate, &bufsize));
                for arg in ["-pix_fmt", "yuv420p"] {
                    args.push(arg.to_string());
                }
            }
            Self::Qsv => {
                for arg in ["-preset", "medium"] {
                    args.push(arg.to_string());
                }
                args.extend(rate_args(&bitrate, &maxrate, &bufsize));
                for arg in ["-pix_fmt", "nv12"] {
                    args.push(arg.to_string());
                }
            }
            Self::Amf => {
                for arg in ["-quality", "quality", "-rc", "vbr_peak"] {
                    args.push(arg.to_string());
                }
                args.extend(rate_args(&bitrate, &maxrate, &bufsize));
                for arg in ["-pix_fmt", "yuv420p"] {
                    args.push(arg.to_string());
                }
            }
            Self::VideoToolbox => {
                args.extend(rate_args(&bitrate, &maxrate, &bufsize));
                for arg in ["-pix_fmt", "yuv420p"] {
                    args.push(arg.to_string());
                }
            }
            Self::MediaFoundation => {
                for arg in ["-rate_control", "pc_vbr"] {
                    args.push(arg.to_string());
                }
                args.extend(rate_args(&bitrate, &maxrate, &bufsize));
                for arg in ["-pix_fmt", "yuv420p"] {
                    args.push(arg.to_string());
                }
            }
        }

        // A two-second GOP keeps the fragmented MP4 starting quickly.
        args.extend(["-g".to_string(), (TRANSCODE_FPS * 2).to_string()]);
        args
    }
}

fn rate_args(bitrate: &str, maxrate: &str, bufsize: &str) -> Vec<String> {
    vec![
        "-b:v".to_string(),
        bitrate.to_string(),
        "-maxrate".to_string(),
        maxrate.to_string(),
        "-bufsize".to_string(),
        bufsize.to_string(),
    ]
}

/// Reads metadata without starting a process, for containers that have a
/// compiled-in parser.
///
/// Returns `None` when the extension is not handled in-process or the file is
/// malformed; callers may then use [`probe`] as a fallback.
pub fn probe_native(source: &Path) -> Option<VideoMeta> {
    let extension = source
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)?;

    match extension.as_str() {
        "mp4" | "m4v" | "mov" | "qt" => probe_mp4(source),
        "mkv" | "webm" => probe_matroska(source),
        _ => None,
    }
}

/// Whether [`probe_native`] has a parser for this file's extension.
pub fn has_native_probe(source: &Path) -> bool {
    source
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "mp4" | "m4v" | "mov" | "qt" | "mkv" | "webm"
            )
        })
}

/// Whether a container has a real video track.
///
/// Used before indexing to tell an audio-only MKV/WebM (possibly carrying cover
/// art) from a video. Cover art is an attachment in Matroska, so it does not
/// count as a video track. Returns `None` when the extension has no in-process
/// header parser.
pub fn native_has_video(source: &Path) -> Option<bool> {
    let extension = source
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)?;

    match extension.as_str() {
        "mp4" | "m4v" | "mov" | "qt" => {
            let box_bytes = read_moov_box(source)?;
            let context = mp4parse::read_mp4(&mut Cursor::new(box_bytes)).ok()?;
            Some(
                context
                    .tracks
                    .iter()
                    .any(|track| track.track_type == mp4parse::TrackType::Video),
            )
        }
        "mkv" | "webm" => {
            let file = File::open(source).ok()?;
            let parsed = matroska::Matroska::open(BufReader::new(file)).ok()?;
            Some(matroska_video_track(&parsed).is_some())
        }
        _ => None,
    }
}

/// The first real video track in a Matroska file.
///
/// Cover art is exposed by FFmpeg as a single-frame image track (PNG/MJPEG)
/// with neither a frame duration nor the default flag. Such a track belongs to
/// an audio file and must not make it look like a video.
fn matroska_video_track(parsed: &matroska::Matroska) -> Option<&matroska::Track> {
    parsed
        .tracks
        .iter()
        .find(|track| track.tracktype == matroska::Tracktype::Video && !matroska_cover_art(track))
}

fn matroska_cover_art(track: &matroska::Track) -> bool {
    if track.default_duration.is_some() || track.default {
        return false;
    }

    matches!(
        track.codec_id.to_ascii_lowercase().as_str(),
        "v_png" | "v_mjpeg" | "v_bmp"
    )
}

/// In-process metadata first, `ffprobe` only when the native parser cannot
/// produce usable dimensions or cannot name the codec.
pub fn probe_hybrid(ffprobe: &Path, ffprobe_available: bool, source: &Path) -> Option<VideoMeta> {
    let native = probe_native(source).filter(|meta| meta.has_dimensions());

    // Without a codec the result cannot be checked against
    // `INDEXER_VIDEO_CODECS`, so ask FFprobe when it is installed.
    let conclusive = native
        .as_ref()
        .is_some_and(|meta| meta.codec.is_some() || !ffprobe_available);
    if conclusive {
        return native;
    }

    if ffprobe_available && let Some(meta) = probe(ffprobe, source) {
        return Some(meta);
    }

    native
}

/// Largest `moov` box loaded into memory. A real one is a few hundred kilobytes
/// even for hours of video; anything larger is treated as unreadable.
const MAX_MOOV_BYTES: u64 = 64 * 1024 * 1024;

/// Reads the `moov` box of an ISO BMFF file without touching the media payload.
///
/// `mp4parse::read_mp4` skips boxes by reading through them, which would read
/// the whole movie a second time just to find metadata at the end. Seeking over
/// top-level boxes avoids that and lets the indexer hash the file only once.
fn read_moov_box(source: &Path) -> Option<Vec<u8>> {
    let mut file = File::open(source).ok()?;
    let length = file.metadata().ok()?.len();
    let mut position = 0_u64;

    while position + 8 <= length {
        file.seek(SeekFrom::Start(position)).ok()?;
        let mut header = [0_u8; 8];
        file.read_exact(&mut header).ok()?;

        let short_size = u32::from_be_bytes(header[..4].try_into().ok()?);
        let (size, header_len) = match short_size {
            // A zero size means "up to the end of the file".
            0 => (length - position, 8),
            1 => {
                let mut large = [0_u8; 8];
                file.read_exact(&mut large).ok()?;
                (u64::from_be_bytes(large), 16)
            }
            size => (u64::from(size), 8),
        };

        if size < header_len || size > length - position {
            return None;
        }

        if &header[4..8] == b"moov" {
            if size > MAX_MOOV_BYTES {
                return None;
            }

            let mut bytes = vec![0_u8; usize::try_from(size).ok()?];
            file.seek(SeekFrom::Start(position)).ok()?;
            file.read_exact(&mut bytes).ok()?;
            return Some(bytes);
        }

        position += size;
    }

    None
}

fn probe_mp4(source: &Path) -> Option<VideoMeta> {
    let box_bytes = read_moov_box(source)?;
    let context = mp4parse::read_mp4(&mut Cursor::new(box_bytes)).ok()?;

    let track = context
        .tracks
        .iter()
        .find(|track| track.track_type == mp4parse::TrackType::Video)?;

    let sample = track
        .stsd
        .as_ref()?
        .descriptions
        .iter()
        .find_map(|entry| match entry {
            SampleEntry::Video(sample) => Some(sample),
            _ => None,
        })?;

    let mut width = i64::from(sample.width);
    let mut height = i64::from(sample.height);

    // A phone video stores landscape frames plus a 90°/270° matrix; preview
    // and transcode display it upright, so metadata must match.
    if let Some(header) = &track.tkhd
        && is_quarter_turn(&header.matrix)
    {
        std::mem::swap(&mut width, &mut height);
    }

    let timescale = track
        .timescale
        .map(|value| value.0)
        .filter(|value| *value > 0);
    let duration_sec = track
        .duration
        .zip(timescale)
        .map(|(duration, timescale)| duration.0 as f64 / timescale as f64)
        .filter(|duration| duration.is_finite() && *duration > 0.0);

    let frame_count = track
        .stts
        .as_ref()
        .map(|stts| {
            stts.samples
                .iter()
                .map(|sample| u64::from(sample.sample_count))
                .sum::<u64>()
        })
        .filter(|count| *count > 0)
        .and_then(|count| i64::try_from(count).ok());

    let framerate = duration_sec
        .zip(frame_count)
        .map(|(duration, frames)| frames as f64 / duration)
        .or_else(|| {
            // A constant-rate stream can be measured from one sample delta.
            track
                .stts
                .as_ref()
                .and_then(|stts| stts.samples.iter().find(|sample| sample.sample_delta > 0))
                .zip(timescale)
                .map(|(sample, timescale)| timescale as f64 / f64::from(sample.sample_delta))
        })
        .filter(|rate| rate.is_finite() && *rate > 0.0);

    Some(VideoMeta {
        width,
        height,
        duration_sec,
        framerate,
        frame_count,
        codec: sample_codec(sample.codec_type),
        has_video_stream: true,
    })
}

fn probe_matroska(source: &Path) -> Option<VideoMeta> {
    let file = File::open(source).ok()?;
    let parsed = matroska::Matroska::open(BufReader::new(file)).ok()?;

    let track = matroska_video_track(&parsed)?;

    let video = match &track.settings {
        MatroskaSettings::Video(video) => video,
        _ => return None,
    };

    let width = i64::try_from(video.display_width.unwrap_or(video.pixel_width)).ok()?;
    let height = i64::try_from(video.display_height.unwrap_or(video.pixel_height)).ok()?;

    let duration_sec = parsed
        .info
        .duration
        .map(|duration| duration.as_secs_f64())
        .filter(|duration| duration.is_finite() && *duration > 0.0);

    let framerate = track
        .default_duration
        .map(|duration| 1.0 / duration.as_secs_f64())
        .filter(|rate| rate.is_finite() && *rate > 0.0);

    // Matroska does not store a frame count; duration and frame duration only
    // provide an estimate.
    let frame_count = duration_sec
        .zip(framerate)
        .map(|(duration, rate)| (duration * rate).round() as i64)
        .filter(|count| *count > 0);

    Some(VideoMeta {
        width,
        height,
        duration_sec,
        framerate,
        frame_count,
        codec: matroska_codec(&track.codec_id),
        has_video_stream: true,
    })
}

/// Whether a 16.16 fixed-point transform rotates by a quarter turn.
fn is_quarter_turn(matrix: &mp4parse::Matrix) -> bool {
    let a = f64::from(matrix.a) / 65_536.0;
    let b = f64::from(matrix.b) / 65_536.0;
    let degrees = b.atan2(a).to_degrees().rem_euclid(360.0);

    (degrees.round() as i64) % 180 == 90
}

/// Canonical name for the codecs `mp4parse` recognizes.
fn sample_codec(codec: CodecType) -> Option<String> {
    let canonical = match codec {
        CodecType::H264 => "h264",
        CodecType::MP4V => "mpeg4",
        CodecType::AV1 => "av1",
        CodecType::VP9 => "vp9",
        CodecType::VP8 => "vp8",
        CodecType::H263 => "h263",
        _ => return None,
    };

    Some(canonical.to_string())
}

/// Canonical name for a Matroska `CodecID` such as `V_MPEG4/ISO/AVC`.
fn matroska_codec(codec_id: &str) -> Option<String> {
    let canonical = match codec_id.to_ascii_lowercase().as_str() {
        "v_mpeg4/iso/avc" | "v_mpeg4/avc" => "h264",
        "v_mpegh/iso/hevc" | "v_mpegh/hevc" => "h265",
        "v_av1" => "av1",
        "v_vp9" => "vp9",
        "v_vp8" => "vp8",
        "v_mpeg4/iso/asp" | "v_mpeg4/iso/sp" | "v_mpeg4/asp" => "mpeg4",
        "v_mpeg2" => "mpeg2",
        "v_theora" => "theora",
        "v_mjpeg" => "mjpeg",
        "v_h263" => "h263",
        "v_flv1" => "flv1",
        "v_prores" => "prores",
        "v_uncompressed" => "rawvideo",
        _ => return None,
    };

    Some(canonical.to_string())
}

/// Reads width, height, duration, framerate and frame count from a video or
/// animation. A missing or unusable `ffprobe` is not an error: the file is
/// simply indexed without video metadata.
pub fn probe(ffprobe: &Path, source: &Path) -> Option<VideoMeta> {
    let mut command = Command::new(ffprobe);
    hide_console(&mut command);
    let output = command
        .args([
            "-v",
            "error",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
        ])
        .arg(source)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }

    parse_probe(&output.stdout)
}

/// Parses the JSON emitted by `ffprobe -show_format -show_streams`.
///
/// Split from [`probe`] so the decoding rules are testable without a binary.
pub fn parse_probe(json: &[u8]) -> Option<VideoMeta> {
    let value: serde_json::Value = serde_json::from_slice(json).ok()?;
    let streams = value.get("streams")?.as_array()?;
    let real_video = streams.iter().find(|stream| {
        stream.get("codec_type").and_then(|kind| kind.as_str()) == Some("video")
            && !is_attached_picture(stream)
    });
    let stream = real_video.or_else(|| {
        streams
            .iter()
            .find(|stream| stream.get("codec_type").and_then(|kind| kind.as_str()) == Some("video"))
    })?;
    let has_video_stream = real_video.is_some();

    let mut width = integer(stream.get("width")).unwrap_or(0);
    let mut height = integer(stream.get("height")).unwrap_or(0);

    // A phone video is stored as landscape frames plus a rotation flag. Preview
    // and transcode both display it upright, so metadata must match.
    if matches!(
        rotation(stream).map(|value| value.rem_euclid(360.0) as i64),
        Some(90 | 270)
    ) {
        std::mem::swap(&mut width, &mut height);
    }

    let duration_sec = number(
        value
            .get("format")
            .and_then(|format| format.get("duration")),
    )
    .or_else(|| number(stream.get("duration")))
    .filter(|duration| *duration > 0.0);

    let framerate = number(stream.get("avg_frame_rate"))
        .or_else(|| number(stream.get("r_frame_rate")))
        .filter(|rate| *rate > 0.0);

    let frame_count = integer(stream.get("nb_frames"))
        .filter(|count| *count > 0)
        .or_else(|| {
            duration_sec
                .zip(framerate)
                .map(|(duration, rate)| (duration * rate).round() as i64)
                .filter(|count| *count > 0)
        });

    // Only names the support lists know are stored; an exotic codec is left
    // unknown so it is never rejected by mistake.
    let codec = stream
        .get("codec_name")
        .and_then(serde_json::Value::as_str)
        .and_then(crate::config::support::canonical_codec)
        .map(str::to_string);

    Some(VideoMeta {
        width,
        height,
        duration_sec,
        framerate,
        frame_count,
        codec,
        has_video_stream,
    })
}

/// Extracts one frame and returns it as lossless PNG.
///
/// We deliberately decode only the single frame at the seek timestamp instead
/// of running FFmpeg's `thumbnail=100` scanner: that scanner decodes up to a
/// hundred frames through the source, which is far too much I/O when the
/// original lives on a slow NAS. One frame at the target timestamp is fast and
/// predictable; only if that fails do we retry at the start of the clip.
pub fn extract_frame(
    ffmpeg: &Path,
    source: &Path,
    duration_sec: Option<f64>,
    threads: u32,
) -> Result<Vec<u8>, String> {
    let seek = frame_timestamp(duration_sec);
    let threads = threads.max(1);
    let mut errors = Vec::new();

    match run_png(ffmpeg, source, seek, threads) {
        Ok(bytes) => return Ok(bytes),
        Err(err) => errors.push(err),
    }

    // Some very short or badly seekable files have no frame at the timestamp.
    if seek > 0.0 {
        match run_png(ffmpeg, source, 0.0, threads) {
            Ok(bytes) => return Ok(bytes),
            Err(err) => errors.push(err),
        }
    }

    Err(format!(
        "cannot extract a frame from `{}`: {}",
        source.display(),
        errors.join("; ")
    ))
}

/// Timestamp used when no significant frame can be selected.
///
/// The second second is the product default; very short clips fall back to the
/// middle so that at least one frame exists.
pub fn frame_timestamp(duration_sec: Option<f64>) -> f64 {
    match duration_sec {
        Some(duration) if duration > 2.0 => 2.0,
        Some(duration) if duration > 0.0 => duration / 2.0,
        _ => 0.0,
    }
}

fn run_png(ffmpeg: &Path, source: &Path, seek: f64, threads: u32) -> Result<Vec<u8>, String> {
    let mut command = Command::new(ffmpeg);
    hide_console(&mut command);
    lower_command_priority(&mut command, ProcessPriority::BelowNormal);
    let threads = threads.max(1).to_string();
    command
        .args(["-hide_banner", "-loglevel", "error", "-nostdin"])
        .args(["-filter_threads", &threads])
        .args(["-threads", &threads])
        .arg("-ss")
        .arg(format!("{seek:.3}"))
        .arg("-i")
        .arg(source)
        .args(["-threads", &threads])
        .args([
            "-map",
            "0:V:0",
            "-frames:v",
            "1",
            "-an",
            "-sn",
            "-dn",
            "-f",
            "image2pipe",
            "-c:v",
            "png",
            "pipe:1",
        ]);

    let output = command
        .stdin(Stdio::null())
        .output()
        .map_err(|err| format!("cannot run `{}`: {err}", ffmpeg.display()))?;

    if !output.status.success() {
        return Err(stderr_message(&output.stderr));
    }
    if output.stdout.is_empty() {
        return Err("ffmpeg produced no frame".to_string());
    }

    Ok(output.stdout)
}

/// Output frame rate of a streaming preview.
pub const TRANSCODE_FPS: u32 = 30;

/// What to encode for one streaming preview request.
pub struct TranscodeRequest<'a> {
    pub source: &'a Path,
    pub direction: char,
    pub size: u32,
    /// Stored source dimensions, used only to estimate the output bitrate.
    /// `0` falls back to a 16:9 aspect ratio.
    pub source_width: i64,
    pub source_height: i64,
    /// Clip length in seconds (`preview.transcode.time`).
    pub seconds: u32,
    pub encoder: VideoEncoder,
    /// FFmpeg decode/filter/encode thread cap (`preview.scheduler.ffmpeg_threads`).
    pub threads: u32,
}

/// Output size after capping one axis and keeping both axes even.
///
/// H.264 4:2:0 requires even dimensions. The result mirrors the FFmpeg scale
/// filter, which is important because the same values drive the bitrate guess.
pub fn scaled_dimensions(
    direction: char,
    size: u32,
    source_width: i64,
    source_height: i64,
) -> (u32, u32) {
    let limit = size.max(2);
    let (width, height) = if source_width > 0 && source_height > 0 {
        (source_width as f64, source_height as f64)
    } else {
        // A large 16:9 frame makes the requested cap decide the output size.
        (1600.0, 900.0)
    };

    match direction {
        'w' => {
            let out_width = even(width.min(f64::from(limit)) as u32);
            let out_height = even((height * f64::from(out_width) / width).round() as u32);
            (out_width, out_height)
        }
        'h' => {
            let out_height = even(height.min(f64::from(limit)) as u32);
            let out_width = even((width * f64::from(out_height) / height).round() as u32);
            (out_width, out_height)
        }
        _ => (even(limit), even(limit)),
    }
}

fn even(value: u32) -> u32 {
    (value.max(2) / 2) * 2
}

/// Output size and target bitrate for one streaming preview request.
pub fn transcode_estimate(
    encoder: VideoEncoder,
    direction: char,
    size: u32,
    source_width: i64,
    source_height: i64,
) -> (u32, u32, u32) {
    let (width, height) = scaled_dimensions(direction, size, source_width, source_height);
    let bitrate = encoder.target_bitrate_kbps(width, height);
    (width, height, bitrate)
}

/// Starts an FFmpeg process that writes a fragmented MP4 of the first
/// `request.seconds` seconds to stdout.
///
/// The output is capped at the requested width or height without upscaling,
/// has no audio and runs at a constant [`TRANSCODE_FPS`], mirroring what the
/// thumbnail endpoint produces for still images. Hardware encoders receive a
/// bitrate target (roughly twice the software baseline) because their
/// compression efficiency is lower.
pub fn spawn_transcode(
    ffmpeg: &Path,
    request: &TranscodeRequest<'_>,
) -> Result<tokio::process::Child, String> {
    // `-2` keeps the other axis proportional and even; the rounded expression
    // keeps the requested axis even too, which H.264 4:2:0 requires.
    let scale = match request.direction {
        'w' => format!("scale='trunc(min(iw,{})/2)*2':-2", request.size),
        'h' => format!("scale=-2:'trunc(min(ih,{})/2)*2'", request.size),
        _ => return Err("transcode direction must be w or h".to_string()),
    };

    let (_, _, bitrate) = transcode_estimate(
        request.encoder,
        request.direction,
        request.size,
        request.source_width,
        request.source_height,
    );

    let mut command = tokio::process::Command::new(ffmpeg);
    hide_tokio_console(&mut command);
    lower_tokio_command_priority(&mut command, ProcessPriority::Idle);
    let threads = request.threads.max(1).to_string();
    command
        .args(["-hide_banner", "-loglevel", "error", "-nostdin"])
        .args(["-filter_threads", &threads])
        .args(["-threads", &threads])
        .arg("-i")
        .arg(request.source)
        .args(["-threads", &threads])
        .args([
            "-map",
            "0:V:0",
            "-vf",
            &scale,
            "-t",
            &request.seconds.to_string(),
            "-r",
            &TRANSCODE_FPS.to_string(),
            "-an",
            "-sn",
            "-dn",
        ])
        .args(request.encoder.args(bitrate))
        .args([
            "-movflags",
            "frag_keyframe+empty_moov+default_base_moof",
            "-f",
            "mp4",
            "pipe:1",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // The child belongs to the background job, not to the HTTP response:
        // a viewer that disconnects must not stop the encode, because the
        // finished clip is still cached. If the job task itself is cancelled
        // (runtime shutdown), the process must not outlive it.
        .kill_on_drop(true)
        .spawn()
        .map_err(|err| format!("cannot run `{}`: {err}", ffmpeg.display()))
}

fn stderr_message(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    let text = text.trim();
    if text.is_empty() {
        "ffmpeg failed without a message".to_string()
    } else {
        text.to_string()
    }
}

fn is_attached_picture(stream: &serde_json::Value) -> bool {
    stream
        .get("disposition")
        .and_then(|disposition| disposition.get("attached_pic"))
        .and_then(serde_json::Value::as_i64)
        == Some(1)
}

/// Container rotation in degrees, if the stream declares one.
fn rotation(stream: &serde_json::Value) -> Option<f64> {
    stream
        .get("side_data_list")
        .and_then(serde_json::Value::as_array)
        .and_then(|entries| {
            entries
                .iter()
                .find_map(|entry| number(entry.get("rotation")))
        })
        .or_else(|| {
            stream
                .get("tags")
                .and_then(|tags| tags.get("rotate"))
                .and_then(serde_json::Value::as_str)
                .and_then(|value| value.parse().ok())
        })
}

fn integer(value: Option<&serde_json::Value>) -> Option<i64> {
    match value? {
        serde_json::Value::Number(number) => number.as_i64(),
        serde_json::Value::String(text) => text.parse().ok(),
        _ => None,
    }
}

/// FFprobe reports rates as `"30000/1001"` strings, durations as decimal
/// strings.
fn number(value: Option<&serde_json::Value>) -> Option<f64> {
    match value? {
        serde_json::Value::Number(number) => number.as_f64(),
        serde_json::Value::String(text) => text
            .split_once('/')
            .map(|(numerator, denominator)| {
                let numerator: f64 = numerator.parse().ok()?;
                let denominator: f64 = denominator.parse().ok()?;
                (denominator != 0.0 && numerator > 0.0).then_some(numerator / denominator)
            })
            .unwrap_or_else(|| text.parse().ok()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rates_durations_and_rotates_portrait_video() {
        let json = br#"{
            "streams": [{
                "codec_type": "video",
                "width": 1920,
                "height": 1080,
                "avg_frame_rate": "30000/1001",
                "nb_frames": "601",
                "duration": "20.02",
                "side_data_list": [{ "rotation": -90 }]
            }],
            "format": { "duration": "20.020000" }
        }"#;

        let meta = parse_probe(json).unwrap();
        assert_eq!(meta.width, 1080);
        assert_eq!(meta.height, 1920);
        assert_eq!(meta.duration_sec, Some(20.02));
        assert_eq!(meta.frame_count, Some(601));
        assert!((meta.framerate.unwrap() - 29.97).abs() < 0.01);
    }

    #[test]
    fn estimates_missing_frame_count() {
        let json = br#"{
            "streams": [{
                "codec_type": "video",
                "width": 640,
                "height": 480,
                "r_frame_rate": "25/1",
                "duration": "3.0"
            }]
        }"#;

        let meta = parse_probe(json).unwrap();
        assert_eq!(meta.frame_count, Some(75));
    }

    #[test]
    fn prefers_real_video_over_attached_cover() {
        let json = br#"{
            "streams": [
                {
                    "codec_type": "video",
                    "width": 600,
                    "height": 600,
                    "disposition": { "attached_pic": 1 }
                },
                {
                    "codec_type": "video",
                    "width": 1280,
                    "height": 720,
                    "avg_frame_rate": "24/1",
                    "nb_frames": "48",
                    "duration": "2"
                }
            ],
            "format": { "duration": "2" }
        }"#;

        let meta = parse_probe(json).unwrap();
        assert_eq!((meta.width, meta.height), (1280, 720));
        assert_eq!(meta.frame_count, Some(48));
        assert!(meta.has_video_stream);
    }

    #[test]
    fn falls_back_to_attached_preview_when_there_is_no_video_stream() {
        let json = br#"{
            "streams": [{
                "codec_type": "video",
                "width": 320,
                "height": 320,
                "disposition": { "attached_pic": 1 }
            }]
        }"#;

        let meta = parse_probe(json).unwrap();
        assert_eq!((meta.width, meta.height), (320, 320));
        assert!(
            !meta.has_video_stream,
            "cover art alone must not look like a video"
        );
    }

    #[test]
    fn frame_timestamp_uses_second_second_then_midpoint() {
        assert_eq!(frame_timestamp(Some(10.0)), 2.0);
        assert_eq!(frame_timestamp(Some(1.0)), 0.5);
        assert_eq!(frame_timestamp(None), 0.0);
    }

    #[test]
    fn scaled_dimensions_cap_one_axis_and_stay_even() {
        assert_eq!(scaled_dimensions('h', 144, 1280, 720), (256, 144));
        assert_eq!(scaled_dimensions('w', 320, 1280, 720), (320, 180));
        assert_eq!(scaled_dimensions('h', 9999, 320, 240), (320, 240));
        // Unknown dimensions fall back to 16:9 instead of a zero bitrate.
        assert_eq!(scaled_dimensions('h', 144, 0, 0), (256, 144));
        // Odd sizes are rounded down to the nearest even value.
        assert_eq!(scaled_dimensions('h', 145, 1280, 720), (256, 144));
    }

    #[test]
    fn hardware_bitrate_is_twice_the_software_baseline() {
        let software = VideoEncoder::Software.target_bitrate_kbps(1280, 720);
        let hardware = VideoEncoder::Nvenc.target_bitrate_kbps(1280, 720);

        assert_eq!(hardware, software * 2);
        assert!(hardware > software);
    }

    #[test]
    fn transcode_estimate_matches_scaled_dimensions_and_encoder() {
        let (width, height) = scaled_dimensions('h', 240, 1000, 360);
        let (out_width, out_height, bitrate) =
            transcode_estimate(VideoEncoder::Nvenc, 'h', 240, 1000, 360);
        assert_eq!((out_width, out_height), (width, height));
        assert_eq!(
            bitrate,
            VideoEncoder::Nvenc.target_bitrate_kbps(width, height)
        );

        let (width, height, bitrate) =
            transcode_estimate(VideoEncoder::Software, 'h', 240, 1000, 358);
        assert_eq!((width, height), scaled_dimensions('h', 240, 1000, 358));
        assert_eq!(
            bitrate,
            VideoEncoder::Software.target_bitrate_kbps(width, height)
        );
    }

    #[test]
    fn encoder_arguments_name_the_expected_codec() {
        let nvenc = VideoEncoder::Nvenc.args(6_000);
        assert!(nvenc.windows(2).any(|pair| pair == ["-c:v", "h264_nvenc"]));
        assert!(nvenc.windows(2).any(|pair| pair == ["-b:v", "6000k"]));

        let software = VideoEncoder::Software.args(3_000);
        assert!(software.windows(2).any(|pair| pair == ["-c:v", "libx264"]));
        assert!(software.windows(2).any(|pair| pair == ["-crf", "23"]));
    }
}
