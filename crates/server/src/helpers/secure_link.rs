//! Short-lived signatures for media links.
//!
//! The secret salt is generated once per process start, so links stop working
//! after a restart. A signature covers the album hash, the media hash and the
//! expiry timestamp; the expiry is also sent alongside it and checked on every
//! request.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

/// Media links are valid for 3 to 6 hours, quantized into 3-hour buckets
/// so identical URLs are generated within the same window for browser caching.
pub const TOKEN_TTL_SECONDS: i64 = 6 * 60 * 60;
pub const BUCKET_SECONDS: i64 = TOKEN_TTL_SECONDS / 2;

type HmacSha256 = Hmac<Sha256>;

/// Quantized Unix timestamp for a link issued at `now`.
pub fn expires_at(now: i64) -> i64 {
    (now / BUCKET_SECONDS) * BUCKET_SECONDS + TOKEN_TTL_SECONDS
}

/// Unpadded base64url HMAC-SHA256 of `album_hash:media_hash:exp`.
///
/// The digest is safe to place directly in a query string: it only uses
/// `A-Z`, `a-z`, `0-9`, `-` and `_`.
pub fn token(secret: &[u8], album_hash: &str, media_hash: &str, exp: i64) -> String {
    let mut mac = HmacSha256::new_from_slice(secret).expect("HMAC accepts keys of any length");
    mac.update(format!("{album_hash}:{media_hash}:{exp}").as_bytes());
    URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
}

/// Checks a link token and its expiry.
pub fn verify(
    secret: &[u8],
    album_hash: &str,
    media_hash: &str,
    signature: &str,
    exp: i64,
    now: i64,
) -> bool {
    if exp < now {
        return false;
    }

    signature_matches(secret, album_hash, media_hash, signature, exp)
}

/// Checks only the HMAC signature, ignoring the expiry timestamp.
///
/// Handlers use this before checking `exp` so an expired but authentic link
/// can be reported separately from a forged one.
pub fn signature_matches(
    secret: &[u8],
    album_hash: &str,
    media_hash: &str,
    signature: &str,
    exp: i64,
) -> bool {
    let expected = token(secret, album_hash, media_hash, exp);
    constant_time_eq(expected.as_bytes(), signature.as_bytes())
}

/// Compares two byte strings without an early exit, so a wrong token does not
/// reveal how many leading characters were correct.
fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }

    let mut difference = 0_u8;
    for (left, right) in left.iter().zip(right) {
        difference |= left ^ right;
    }

    difference == 0
}
