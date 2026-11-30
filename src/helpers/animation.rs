//! Content checks for formats that can be either still or animated.
//!
//! Extensions alone cannot tell an animated WebP/AVIF from a still one, and a
//! Matroska file may contain only audio. These helpers read container headers
//! (never pixels) so the indexer can apply the configured allow/skip lists.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// Whether `path` contains an animation.
///
/// Returns `None` when the extension has no cheap header check. Callers should
/// then fall back to extension-based classification.
pub fn detect(path: &Path, extension: &str) -> Option<bool> {
    match extension
        .trim_start_matches('.')
        .to_ascii_lowercase()
        .as_str()
    {
        "webp" => webp(path),
        "avif" | "heic" | "heif" => heif(path),
        "png" | "apng" => png(path),
        "gif" => gif(path),
        _ => None,
    }
}

/// RIFF/WebP: the `VP8X` flags byte marks an animation, and `ANIM`/`ANMF`
/// chunks are only present in animated files.
fn webp(path: &Path) -> Option<bool> {
    let mut file = File::open(path).ok()?;
    let mut header = [0_u8; 12];
    file.read_exact(&mut header).ok()?;
    if &header[0..4] != b"RIFF" || &header[8..12] != b"WEBP" {
        return None;
    }

    let length = u64::from(u32::from_le_bytes(header[4..8].try_into().ok()?)).checked_add(8)?;
    let mut position = 12_u64;

    while position + 8 <= length {
        file.seek(SeekFrom::Start(position)).ok()?;
        let mut chunk = [0_u8; 8];
        file.read_exact(&mut chunk).ok()?;
        let size = u64::from(u32::from_le_bytes(chunk[4..8].try_into().ok()?));

        match &chunk[0..4] {
            b"ANIM" | b"ANMF" => return Some(true),
            b"VP8X" => {
                let mut flags = [0_u8; 1];
                file.read_exact(&mut flags).ok()?;
                return Some(flags[0] & 0x02 != 0);
            }
            b"VP8 " | b"VP8L" => return Some(false),
            _ => {}
        }

        position = position
            .checked_add(8)?
            .checked_add(size)?
            .checked_add(size & 1)?;
    }

    Some(false)
}

/// ISO BMFF still images (AVIF/HEIC/HEIF): an `avis`/`msf1` brand or a top-level
/// `moov` box means the file is an image sequence.
fn heif(path: &Path) -> Option<bool> {
    let mut file = File::open(path).ok()?;
    let mut header = [0_u8; 8];
    file.read_exact(&mut header).ok()?;
    let size = u32::from_be_bytes(header[0..4].try_into().ok()?);
    if &header[4..8] != b"ftyp" || !(16..=4096).contains(&size) {
        return None;
    }

    let mut payload = vec![0_u8; usize::try_from(size - 8).ok()?];
    file.read_exact(&mut payload).ok()?;

    // Major brand, minor version, then a list of compatible brands.
    let major = payload.get(0..4)?;
    if is_animation_brand(major) {
        return Some(true);
    }
    for brand in payload.get(8..).unwrap_or_default().as_chunks::<4>().0 {
        if is_animation_brand(brand) {
            return Some(true);
        }
    }

    // A few writers omit the brand but still store an image sequence in `moov`.
    has_top_level_box(&mut file, b"moov").or(Some(false))
}

fn is_animation_brand(brand: &[u8]) -> bool {
    brand == b"avis" || brand == b"msf1"
}

/// PNG/APNG: `acTL` before the first `IDAT` marks an animated PNG.
fn png(path: &Path) -> Option<bool> {
    let mut file = File::open(path).ok()?;
    let mut signature = [0_u8; 8];
    file.read_exact(&mut signature).ok()?;
    if signature != *b"\x89PNG\r\n\x1a\n" {
        return None;
    }

    let length = file.metadata().ok()?.len();
    let mut position = 8_u64;

    while position + 12 <= length {
        file.seek(SeekFrom::Start(position)).ok()?;
        let mut header = [0_u8; 8];
        file.read_exact(&mut header).ok()?;
        let size = u64::from(u32::from_be_bytes(header[0..4].try_into().ok()?));

        match &header[4..8] {
            b"acTL" => return Some(true),
            b"IDAT" | b"IEND" => return Some(false),
            _ => {}
        }

        // Chunk header + data + CRC.
        position = position.checked_add(8)?.checked_add(size)?.checked_add(4)?;
    }

    Some(false)
}

/// GIF: two image descriptors mean at least two frames.
fn gif(path: &Path) -> Option<bool> {
    let mut file = File::open(path).ok()?;
    let mut header = [0_u8; 13];
    file.read_exact(&mut header).ok()?;
    if &header[0..6] != b"GIF87a" && &header[0..6] != b"GIF89a" {
        return None;
    }

    if header[10] & 0x80 != 0 {
        skip_color_table(&mut file, header[10])?;
    }

    let mut frames = 0_u32;
    loop {
        let mut introducer = [0_u8; 1];
        file.read_exact(&mut introducer).ok()?;

        match introducer[0] {
            0x3B => return Some(frames > 1),
            0x21 => {
                let mut label = [0_u8; 1];
                file.read_exact(&mut label).ok()?;
                skip_sub_blocks(&mut file)?;
            }
            0x2C => {
                frames += 1;
                if frames > 1 {
                    return Some(true);
                }

                let mut descriptor = [0_u8; 9];
                file.read_exact(&mut descriptor).ok()?;
                if descriptor[8] & 0x80 != 0 {
                    skip_color_table(&mut file, descriptor[8])?;
                }

                // LZW minimum code size, then the image data sub-blocks.
                let mut minimum = [0_u8; 1];
                file.read_exact(&mut minimum).ok()?;
                skip_sub_blocks(&mut file)?;
            }
            _ => return None,
        }
    }
}

fn skip_color_table(file: &mut File, packed: u8) -> Option<()> {
    let entries = 1_u64 << (u32::from(packed & 0x07) + 1);
    file.seek(SeekFrom::Current(i64::try_from(entries * 3).ok()?))
        .ok()?;
    Some(())
}

fn skip_sub_blocks(file: &mut File) -> Option<()> {
    loop {
        let mut size = [0_u8; 1];
        file.read_exact(&mut size).ok()?;
        if size[0] == 0 {
            return Some(());
        }
        file.seek(SeekFrom::Current(i64::from(size[0]))).ok()?;
    }
}

/// Whether a top-level ISO BMFF box with `wanted` type exists.
fn has_top_level_box(file: &mut File, wanted: &[u8; 4]) -> Option<bool> {
    let length = file.metadata().ok()?.len();
    let mut position = 0_u64;

    while position + 8 <= length {
        file.seek(SeekFrom::Start(position)).ok()?;
        let mut header = [0_u8; 8];
        file.read_exact(&mut header).ok()?;

        let short_size = u32::from_be_bytes(header[0..4].try_into().ok()?);
        let (size, header_len) = match short_size {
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
        if &header[4..8] == wanted {
            return Some(true);
        }

        position += size;
    }

    Some(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(name: &str, bytes: &[u8]) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        (dir, path)
    }

    fn riff_webp(flags: u8) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&22_u32.to_le_bytes());
        bytes.extend_from_slice(b"WEBP");
        bytes.extend_from_slice(b"VP8X");
        bytes.extend_from_slice(&10_u32.to_le_bytes());
        bytes.push(flags);
        bytes.extend_from_slice(&[0_u8; 9]);
        bytes
    }

    #[test]
    fn webp_animation_flag_is_read() {
        let (_dir, animated) = write("a.webp", &riff_webp(0x02));
        let (_dir2, still) = write("b.webp", &riff_webp(0x00));

        assert_eq!(webp(&animated), Some(true));
        assert_eq!(webp(&still), Some(false));
    }

    #[test]
    fn avif_brand_and_moov_mark_animation() {
        let mut animated = Vec::new();
        animated.extend_from_slice(&16_u32.to_be_bytes());
        animated.extend_from_slice(b"ftyp");
        animated.extend_from_slice(b"avis");
        animated.extend_from_slice(&0_u32.to_be_bytes());
        let (_dir, animated_path) = write("a.avif", &animated);

        let mut still = Vec::new();
        still.extend_from_slice(&16_u32.to_be_bytes());
        still.extend_from_slice(b"ftyp");
        still.extend_from_slice(b"avif");
        still.extend_from_slice(&0_u32.to_be_bytes());
        let (_dir2, still_path) = write("b.avif", &still);

        assert_eq!(heif(&animated_path), Some(true));
        assert_eq!(heif(&still_path), Some(false));
    }

    #[test]
    fn png_actl_marks_animation() {
        let mut animated = Vec::new();
        animated.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        animated.extend_from_slice(&8_u32.to_be_bytes());
        animated.extend_from_slice(b"acTL");
        animated.extend_from_slice(&[0_u8; 8]);
        animated.extend_from_slice(&[0_u8; 4]);
        let (_dir, animated_path) = write("a.png", &animated);

        let mut still = Vec::new();
        still.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        still.extend_from_slice(&0_u32.to_be_bytes());
        still.extend_from_slice(b"IDAT");
        still.extend_from_slice(&[0_u8; 4]);
        let (_dir2, still_path) = write("b.png", &still);

        assert_eq!(png(&animated_path), Some(true));
        assert_eq!(png(&still_path), Some(false));
    }
}
