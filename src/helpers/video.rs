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
    // `SUPPORTED_VIDEO_CODECS`, so ask FFprobe when it is installed.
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
    let output = Command::new(ffprobe)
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

/// Extracts one representative frame and returns it as lossless PNG.
///
/// The `thumbnail` filter picks the most representative frame of a short
/// window; when that is unavailable the frame at the fallback timestamp (the
/// second second by default) is used. An attached container picture is the
/// last resort. Runs on a blocking thread: it starts an external process.
pub fn extract_frame(
    ffmpeg: &Path,
    source: &Path,
    duration_sec: Option<f64>,
) -> Result<Vec<u8>, String> {
    let seek = frame_timestamp(duration_sec);
    let mut errors = Vec::new();

    // Significant frame: let FFmpeg score a short run of frames and keep the
    // one that best represents the scene.
    match run_png(ffmpeg, source, seek, Some("thumbnail=100")) {
        Ok(bytes) => return Ok(bytes),
        Err(err) => errors.push(err),
    }

    // Plain frame at the fallback timestamp.
    match run_png(ffmpeg, source, seek, None) {
        Ok(bytes) => return Ok(bytes),
        Err(err) => errors.push(err),
    }

    // Some very short or badly seekable files have no frame at the timestamp.
    if seek > 0.0 {
        match run_png(ffmpeg, source, 0.0, None) {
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

fn run_png(
    ffmpeg: &Path,
    source: &Path,
    seek: f64,
    filter: Option<&str>,
) -> Result<Vec<u8>, String> {
    let mut command = Command::new(ffmpeg);
    command
        .args(["-hide_banner", "-loglevel", "error", "-nostdin"])
        .arg("-ss")
        .arg(format!("{seek:.3}"))
        .arg("-i")
        .arg(source)
        .args(["-map", "0:V:0"]);

    if let Some(filter) = filter {
        command.args(["-vf", filter]);
    }

    command.args([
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

/// Length of a streaming preview, in seconds.
pub const TRANSCODE_SECONDS: u32 = 10;
/// Output frame rate of a streaming preview.
pub const TRANSCODE_FPS: u32 = 30;

/// Starts an FFmpeg process that writes a fragmented MP4 of the first
/// [`TRANSCODE_SECONDS`] seconds to stdout.
///
/// The output is capped at the requested width or height without upscaling,
/// has no audio and runs at a constant [`TRANSCODE_FPS`], mirroring what the
/// thumbnail endpoint produces for still images. Fragmented MP4 lets the
/// player start before the whole clip is encoded.
pub fn spawn_transcode(
    ffmpeg: &Path,
    source: &Path,
    direction: char,
    size: u32,
) -> Result<tokio::process::Child, String> {
    // `-2` keeps the other axis proportional and even; the rounded expression
    // keeps the requested axis even too, which H.264 4:2:0 requires.
    let scale = match direction {
        'w' => format!("scale='trunc(min(iw,{size})/2)*2':-2"),
        'h' => format!("scale=-2:'trunc(min(ih,{size})/2)*2'"),
        _ => return Err("transcode direction must be w or h".to_string()),
    };

    tokio::process::Command::new(ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-nostdin"])
        .arg("-i")
        .arg(source)
        .args([
            "-map",
            "0:V:0",
            "-vf",
            &scale,
            "-t",
            &TRANSCODE_SECONDS.to_string(),
            "-r",
            &TRANSCODE_FPS.to_string(),
            "-an",
            "-sn",
            "-dn",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "23",
            "-pix_fmt",
            "yuv420p",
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
                (denominator != 0.0 && numerator > 0.0).then(|| numerator / denominator)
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
}
