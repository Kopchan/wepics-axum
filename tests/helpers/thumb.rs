//! Preview geometry and request parsing.

use wepics_server::helpers::thumb::{DEFAULT_SIZES, parse_spec, target_box};

#[test]
fn spec_parsing_snaps_sizes_up() {
    assert_eq!(parse_spec("w144", DEFAULT_SIZES).unwrap(), ('w', 144));
    assert_eq!(parse_spec("h200", DEFAULT_SIZES).unwrap(), ('h', 240));
    assert_eq!(parse_spec("q5000", DEFAULT_SIZES).unwrap(), ('q', 1080));
    assert!(parse_spec("w0", DEFAULT_SIZES).is_err());
    assert!(parse_spec("x100", DEFAULT_SIZES).is_err());
    assert!(parse_spec("wabc", DEFAULT_SIZES).is_err());
    assert!(parse_spec("", DEFAULT_SIZES).is_err());
}

#[test]
fn custom_sizes_replace_the_defaults() {
    let sizes = [100, 200, 400];
    assert_eq!(parse_spec("w50", &sizes).unwrap(), ('w', 100));
    assert_eq!(parse_spec("w150", &sizes).unwrap(), ('w', 200));
    assert_eq!(parse_spec("w999", &sizes).unwrap(), ('w', 400));
    // An empty list degrades to the built-in steps.
    assert_eq!(parse_spec("w200", &[]).unwrap(), ('w', 240));
}

#[test]
fn default_sizes_are_the_client_steps() {
    assert_eq!(DEFAULT_SIZES, &[144, 240, 360, 480, 720, 1080]);
}

#[test]
fn boxes_keep_aspect_and_never_upscale() {
    // Width-limited: the other axis is left to libvips, which preserves the
    // aspect ratio and never upscales under `VIPS_SIZE_DOWN`.
    let (width, height) = target_box('w', 144, 800, 600);
    assert_eq!(width, 144);
    assert!(height > 1000);

    // Height-limited for the same reason.
    let (width, height) = target_box('h', 240, 800, 600);
    assert!(width > 1000);
    assert_eq!(height, 240);

    // Square: cover 144, then crop.
    assert_eq!(target_box('q', 144, 800, 600), (192, 144));
    // Portrait sources cover the other axis.
    assert_eq!(target_box('q', 144, 600, 800), (144, 192));
    // Small originals stay their original size.
    assert_eq!(target_box('w', 1080, 100, 50).0, 100);
    assert_eq!(target_box('q', 1080, 100, 50), (100, 50));
    // Degenerate metadata never yields a zero-sized box.
    let (width, height) = target_box('w', 144, 0, 0);
    assert_eq!(width, 1);
    assert!(height > 1000);
}
