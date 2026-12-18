//! `/api/v1/setups` - public reference data.

use axum::http::StatusCode;

use crate::common::{app, parse_v1, send, setup};

#[tokio::test]
async fn setups_exposes_the_seeded_age_rating_entities() {
    let (dir, state) = setup().await;
    let app = app(state);

    let (status, _, body) = send(&app, "/api/v1/setups").await;
    assert_eq!(status, StatusCode::OK);

    let body = parse_v1(&body);
    let ratings = body["setups"]["ageRatings"].as_array().unwrap();
    assert_eq!(ratings.len(), 5);
    assert_eq!(ratings[0]["code"], "G");
    assert_eq!(ratings[0]["level"], 10);
    assert_eq!(ratings[0]["preset"], "show");
    assert_eq!(ratings[2]["code"], "R15");
    assert_eq!(ratings[2]["preset"], "blur");
    assert_eq!(ratings[4]["code"], "R18G");
    assert_eq!(ratings[4]["level"], 50);
    assert_eq!(ratings[4]["preset"], "hide");
    assert_eq!(ratings[4]["color"], "#9e16ff");
    assert!(ratings[4]["id"].as_i64().is_some());

    drop(dir);
}

#[tokio::test]
async fn ratings_collection_returns_the_entities_in_level_order() {
    let (dir, state) = setup().await;
    let app = app(state);

    let (status, _, body) = send(&app, "/api/v1/setups/ratings").await;
    assert_eq!(status, StatusCode::OK);

    let ratings = parse_v1(&body);
    let ratings = ratings.as_array().unwrap();
    assert_eq!(ratings.len(), 5);
    assert_eq!(ratings[0]["code"], "G");
    assert_eq!(ratings[1]["code"], "PG12");
    assert_eq!(ratings[2]["code"], "R15");
    assert_eq!(ratings[3]["code"], "R18");
    assert_eq!(ratings[4]["code"], "R18G");
    assert_eq!(ratings[4]["level"], 50);

    drop(dir);
}
