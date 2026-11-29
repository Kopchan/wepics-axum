//! `GET /api/v1/capabilities` — detected tools and effective media support.

use axum::http::StatusCode;

use crate::common::{app, parse_v1, send, setup};
use wepics_axum::config::support::MediaSupport;

#[tokio::test]
async fn capabilities_report_tools_media_lists_and_parsers() {
    let (dir, state) = setup().await;
    let app = app(state.clone());

    let (status, headers, body) = send(&app, "/api/v1/capabilities").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers[axum::http::header::CONTENT_TYPE],
        "application/json"
    );

    let json = parse_v1(&body);

    // Tool flags mirror the state used by the request handlers.
    assert_eq!(json["tools"]["vips"], state.capabilities.vips);
    assert_eq!(json["tools"]["ffmpeg"], state.capabilities.ffmpeg);
    assert_eq!(json["tools"]["ffprobe"], state.capabilities.ffprobe);

    // Effective media lists are serialized with their configured names.
    assert!(
        json["media"]["images"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item == "jpg")
    );
    assert!(
        json["media"]["videoContainers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item == "mp4")
    );
    assert!(
        json["media"]["videoCodecs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item == "h264")
    );

    // Every compiled-in parser is listed, even when its tool is missing.
    let names: Vec<&str> = json["parsers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|parser| parser["name"].as_str().unwrap())
        .collect();
    for expected in [
        "imagesize",
        "mp4parse",
        "matroska",
        "libvips",
        "ffprobe",
        "ffmpeg",
    ] {
        assert!(names.contains(&expected), "missing parser {expected}");
    }

    drop(dir);
}

#[tokio::test]
async fn capabilities_show_environment_overrides() {
    let (dir, mut state) = setup().await;

    state.config = std::sync::Arc::new(wepics_axum::config::AppConfig {
        support: MediaSupport::parse(
            Some("png"),
            Some("webp"),
            Some("svg"),
            None,
            Some("mkv"),
            Some("hevc,vp09"),
        ),
        ..(*state.config).clone()
    });

    let app = app(state.clone());
    let (status, _, body) = send(&app, "/api/v1/capabilities").await;
    assert_eq!(status, StatusCode::OK);

    let json = parse_v1(&body);
    assert_eq!(json["media"]["images"], serde_json::json!(["png"]));
    assert_eq!(json["media"]["animations"], serde_json::json!(["webp"]));
    assert_eq!(json["media"]["videoContainers"], serde_json::json!(["mkv"]));
    // Codec spellings are canonicalized in the report.
    assert_eq!(
        json["media"]["videoCodecs"],
        serde_json::json!(["h265", "vp9"])
    );

    drop(dir);
}
