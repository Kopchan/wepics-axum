//! Preview geometry: request parsing and resampling boxes.

use std::path::Path;

use lofty::file::TaggedFileExt;
use vips::{VipsImage, VipsInteresting, VipsSize};

use crate::error::AppError;

/// Sizes exposed when `preview.sizes` is not configured.
pub const DEFAULT_SIZES: &[u32] = crate::config::DEFAULT_PREVIEW_SIZES;

/// WebP encoder settings applied to every preview.
pub const WEBP_SUFFIX: &str = ".webp[Q=90]";

/// Sentinel returned by [`render_cover`] when an audio file has no picture.
pub const NO_COVER: &str = "audio file has no embedded cover";

/// Upper limit
const UNCONSTRAINED: u32 = 10_000_000;

/// Parses `w480` / `q240`; sizes between the allowed steps are snapped up,
/// matching Laravel's redirect behaviour without an extra round-trip. `sizes`
/// comes from `preview.sizes`; an empty list restores the defaults.
pub fn parse_spec(spec: &str, sizes: &[u32]) -> Result<(char, u32), AppError> {
    let mut chars = spec.chars();
    let direction = chars
        .next()
        .ok_or_else(|| AppError::BadRequest("empty preview specifier".into()))?;
    if !matches!(direction, 'w' | 'h' | 'q') {
        return Err(AppError::BadRequest(
            "preview direction must be w, h or q".into(),
        ));
    }

    let requested: u32 = chars
        .as_str()
        .parse()
        .map_err(|_| AppError::BadRequest("invalid preview size".into()))?;
    if requested == 0 {
        return Err(AppError::BadRequest("preview size must be positive".into()));
    }

    let sizes = if sizes.is_empty() {
        DEFAULT_SIZES
    } else {
        sizes
    };
    let size = sizes
        .iter()
        .copied()
        .find(|allowed| *allowed >= requested)
        .unwrap_or_else(|| *sizes.last().expect("sizes are not empty"));

    Ok((direction, size))
}

/// Decodes, resizes and encodes one preview. Runs on a blocking thread because
/// libvips decoding and resampling are CPU-heavy.
pub fn render(
    source: &Path,
    direction: char,
    size: u32,
    source_width: i64,
    source_height: i64,
) -> Result<Vec<u8>, String> {
    crate::config::vips::ensure()?;

    let (source_width, source_height) = known_dimensions(source, source_width, source_height)?;
    let (width, height) = target_box(direction, size, source_width, source_height);

    let image = VipsImage::thumbnail_file(source, width, height, VipsSize::VIPS_SIZE_DOWN)
        .map_err(|err| format!("cannot render `{}`: {err}", source.display()))?;

    let image = if direction == 'q' {
        center_crop(image, size)?
    } else {
        image
    };

    image
        .write_to_buffer(WEBP_SUFFIX)
        .map_err(|err| format!("cannot encode webp: {err}"))
}

/// Renders an audio file's embedded cover art.
///
/// `lofty` keeps the original encoded picture bytes in memory (`Picture::data`),
/// and libvips resizes those bytes directly with `vips_thumbnail_buffer`. No
/// temporary file or decoded bitmap is materialised on disk.
pub fn render_cover(source: &Path, direction: char, size: u32) -> Result<Vec<u8>, String> {
    crate::config::vips::ensure()?;

    let Ok(tagged) = lofty::read_from_path(source) else {
        // A malformed/unreadable audio file has no usable cover either; a 404
        // is more useful to the client than a 500.
        return Err(NO_COVER.to_string());
    };
    let picture = tagged
        .primary_tag()
        .or_else(|| tagged.first_tag())
        .and_then(|tag| tag.pictures().first())
        .ok_or_else(|| NO_COVER.to_string())?;
    let data = picture.data();

    // Header-only read to learn the intrinsic size before choosing the target
    // box; the thumbnail below decodes and resizes in one pass.
    let header =
        VipsImage::from_buffer(data).map_err(|err| format!("cannot read embedded cover: {err}"))?;
    let (width, height) = (header.width().max(1), header.height().max(1));
    drop(header);

    let (target_width, target_height) = target_box(direction, size, width, height);
    let image =
        VipsImage::thumbnail_buffer(data, target_width, target_height, VipsSize::VIPS_SIZE_DOWN)
            .map_err(|err| format!("cannot resize embedded cover: {err}"))?;

    let image = if direction == 'q' {
        center_crop(image, size)?
    } else {
        image
    };

    image
        .write_to_buffer(WEBP_SUFFIX)
        .map_err(|err| format!("cannot encode webp: {err}"))
}

/// Returns the source size, falling back to a header-only read when the index
/// has no dimensions (e.g. rows written before metadata probing).
fn known_dimensions(source: &Path, width: i64, height: i64) -> Result<(u32, u32), String> {
    if width > 0 && height > 0 {
        let width = u32::try_from(width).map_err(|_| "invalid source width".to_string())?;
        let height = u32::try_from(height).map_err(|_| "invalid source height".to_string())?;
        return Ok((width, height));
    }

    let image = VipsImage::from_file(source)
        .map_err(|err| format!("cannot read `{}`: {err}", source.display()))?;
    Ok((image.width().max(1), image.height().max(1)))
}

/// Box passed to `vips_thumbnail`. `DOWN` keeps small originals untouched, so
/// previews never upscale.
pub fn target_box(direction: char, size: u32, width: u32, height: u32) -> (u32, u32) {
    match direction {
        'w' => (size.min(width.max(1)), UNCONSTRAINED),
        'h' => (UNCONSTRAINED, size.min(height.max(1))),
        // Square preview: cover the box, then crop it in the centre.
        _ => {
            let shorter = width.min(height).max(1);
            let target = size.min(shorter);
            (
                scaled(width, target, shorter),
                scaled(height, target, shorter),
            )
        }
    }
}

fn scaled(value: u32, target: u32, total: u32) -> u32 {
    if total == 0 {
        return 1;
    }
    ((u64::from(value) * u64::from(target)) / u64::from(total)).max(1) as u32
}

/// Crops the cover-sized preview to a centre square. Images smaller than the
/// requested size are returned as is, matching the no-upscale rule.
fn center_crop<'a>(image: VipsImage<'a>, size: u32) -> Result<VipsImage<'a>, String> {
    if image.width() < size || image.height() < size {
        return Ok(image);
    }

    image
        .smartcrop(
            size as i32,
            size as i32,
            Some(VipsInteresting::VIPS_INTERESTING_CENTRE),
        )
        .map_err(|err| format!("cannot crop preview: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Minimal PCM WAV header followed by silence.
    fn wav_bytes(seconds: u32) -> Vec<u8> {
        let sample_rate = 8_000u32;
        let channels = 1u16;
        let bits = 8u16;
        let data_len = seconds * sample_rate * u32::from(channels) * u32::from(bits) / 8;
        let byte_rate = sample_rate * u32::from(channels) * u32::from(bits) / 8;
        let block_align = channels * bits / 8;

        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data_len).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&sample_rate.to_le_bytes());
        out.extend_from_slice(&byte_rate.to_le_bytes());
        out.extend_from_slice(&block_align.to_le_bytes());
        out.extend_from_slice(&bits.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_len.to_le_bytes());
        out.resize(44 + data_len as usize, 0);
        out
    }

    #[test]
    fn audio_without_cover_reports_no_cover() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("silence.wav");
        std::fs::write(&path, wav_bytes(1)).unwrap();

        assert_eq!(render_cover(&path, 'w', 144).unwrap_err(), NO_COVER);
    }

    #[test]
    fn audio_cover_is_rendered_to_webp() {
        use lofty::file::{AudioFile, TaggedFileExt};
        use lofty::picture::{MimeType, Picture, PictureType};
        use lofty::tag::{Tag, TagType};

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cover.wav");
        std::fs::write(&path, wav_bytes(1)).unwrap();

        let png = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/icons/color/app24.png"
        ))
        .unwrap();
        let mut tagged = lofty::read_from_path(&path).unwrap();
        let mut tag = Tag::new(TagType::Id3v2);
        tag.push_picture(
            Picture::unchecked(png)
                .pic_type(PictureType::CoverFront)
                .mime_type(MimeType::Png)
                .build(),
        );
        tagged.insert_tag(tag);
        tagged
            .save_to_path(&path, lofty::config::WriteOptions::default())
            .unwrap();

        let webp = render_cover(&path, 'w', 144).unwrap();
        let size = imagesize::blob_size(&webp).unwrap();
        assert_eq!((size.width, size.height), (24, 24));
    }
}
