//! OpenAPI document and Swagger UI tests.

use axum::http::StatusCode;

use crate::common::{app, send, setup};

#[tokio::test]
async fn openapi_spec_covers_paths_schemas_and_filters() {
    let (_dir, state) = setup().await;
    let app = app(state);

    let (status, headers, body) = send(&app, "/api/openapi.json").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers
            .get("content-type")
            .and_then(|value| value.to_str().ok()),
        Some("application/json")
    );

    let spec: serde_json::Value = serde_json::from_slice(&body).expect("valid OpenAPI JSON");
    assert_eq!(spec["openapi"], "3.1.0");
    assert_eq!(spec["info"]["title"], "Wepics Server API");
    assert!(
        spec["info"].get("license").is_none(),
        "empty license must be removed"
    );

    for path in [
        "/api/v1/album/{hash}",
        "/api/v1/album/{hash}/childs",
        "/api/v1/album/{hash}/media",
        "/api/v1/album/{hash}/media/{media}",
        "/api/v1/album/{hash}/media/{media}/transcode",
        "/api/v1/album/{hash}/index",
        "/api/v1/album/{hash}/index/events",
        "/api/v1/index/events",
        "/api/v1/index/status",
        "/api/v1/setups",
        "/api/v1/setups/ratings",
        "/file/v1/{album_hash}/{media_hash}",
        "/thumb/v1/{album_hash}/{media_hash}/{spec}",
        "/transc/v1/{album_hash}/{media_hash}/{spec}",
        "/api/v1/auth/signup",
        "/api/v1/auth/login",
        "/api/v1/auth/logout",
        "/api/v1/users",
        "/api/v1/users/audit",
        "/api/v1/users/me",
        "/api/v1/album/{hash}/access",
        "/api/v1/tags",
        "/api/v1/tags/recent",
        "/api/v1/tags/{id}",
        "/api/v1/album/{album}/media/{media}/tag",
    ] {
        assert!(spec["paths"][path].is_object(), "missing path {path}");
    }

    let media_params = spec["paths"]["/api/v1/album/{hash}/media"]["get"]["parameters"]
        .as_array()
        .expect("media parameters");
    for name in [
        "filter",
        "exclude",
        "type",
        "nest",
        "sort",
        "limit",
        "page",
        "created_after",
        "created_before",
        "offset",
        "show_hidden",
    ] {
        assert!(
            media_params
                .iter()
                .any(|parameter| parameter["name"] == name),
            "missing query parameter {name}"
        );
    }

    let filter_description = media_params
        .iter()
        .find(|parameter| parameter["name"] == "filter")
        .and_then(|parameter| parameter["description"].as_str())
        .expect("filter description");
    for needle in [
        "Danbooru-style",
        "pixels",
        "duration:30~5%",
        "type:img/vid",
        "100...200",
        "`K`/`M`/`G`",
    ] {
        assert!(
            filter_description.contains(needle),
            "filter description is missing {needle:?}"
        );
    }

    let exclude_description = media_params
        .iter()
        .find(|parameter| parameter["name"] == "exclude")
        .and_then(|parameter| parameter["description"].as_str())
        .expect("exclude description");
    assert!(exclude_description.contains("subtree"));

    let album_params = spec["paths"]["/api/v1/album/{hash}"]["get"]["parameters"]
        .as_array()
        .expect("album parameters");
    let mfilter = album_params
        .iter()
        .find(|parameter| parameter["name"] == "mfilter")
        .expect("mfilter parameter");
    assert_eq!(mfilter["description"], filter_description);

    let media_item = &spec["components"]["schemas"]["MediaItem"]["properties"];
    assert!(media_item["ratingLevel"].is_object());
    assert!(media_item["frameCount"].is_object());

    assert!(
        spec["paths"]["/api/v1/album/{hash}/index"]["post"].is_object(),
        "index POST must be documented"
    );
    assert!(
        spec["paths"]["/api/v1/album/{hash}/media/{media}"]["patch"].is_object(),
        "media PATCH must be documented"
    );
    assert!(
        spec["paths"]["/api/v1/album/{hash}/media/{media}/transcode"]["get"].is_object(),
        "transcode estimate GET must be documented"
    );
    assert!(media_item["hidden"].is_object());
    assert!(spec["components"]["schemas"]["MediaPatch"].is_object());

    let media_types = spec["components"]["schemas"]["MediaType"]["enum"]
        .as_array()
        .expect("media types");
    assert!(media_types.iter().any(|value| value == "image"));
    assert!(media_types.iter().any(|value| value == "animated"));
}

#[tokio::test]
async fn swagger_ui_is_served_under_api_docs() {
    let (_dir, state) = setup().await;
    let app = app(state);

    let (status, headers, _) = send(&app, "/api/docs").await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(
        headers
            .get("location")
            .and_then(|value| value.to_str().ok()),
        Some("/api/docs/")
    );

    let (status, _, body) = send(&app, "/api/docs/").await;
    assert_eq!(status, StatusCode::OK);
    let html = String::from_utf8_lossy(&body);
    assert!(html.contains("swagger-ui"), "unexpected Swagger UI page");
}
