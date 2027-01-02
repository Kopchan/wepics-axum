//! `filter`/`mfilter` and `exclude`/`mexclude` tests.

use axum::http::StatusCode;
use chrono::Utc;
use sqlx::SqlitePool;

use crate::common::{
    NewMedia, app, at, insert_child, insert_media, insert_typed_media, parse_v1, root_album_id,
    send, setup, v1_names,
};
use wepics_server::models::MediaType;

#[tokio::test]
async fn media_filters_by_meta_values() {
    let (_dir, state) = setup().await;
    let root_id = root_album_id(&state).await;

    insert_typed_media(
        &state.db,
        root_id,
        "small.jpg",
        "small",
        MediaType::Image,
        800,
        600,
        Some(at(1)),
        1_000,
    )
    .await;

    insert_typed_media(
        &state.db,
        root_id,
        "big.png",
        "big",
        MediaType::Image,
        2000,
        1000,
        None,
        2_000_000,
    )
    .await;

    insert_typed_media(
        &state.db,
        root_id,
        "still.webp",
        "still",
        MediaType::Image,
        400,
        400,
        None,
        500,
    )
    .await;

    insert_typed_media(
        &state.db,
        root_id,
        "clip.mp4",
        "clip",
        MediaType::Video,
        1920,
        1080,
        Some(at(2)),
        5_000_000,
    )
    .await;

    set_meta(
        &state.db,
        "clip",
        Some(30.0),
        Some(25.0),
        Some(750),
        Some(3),
    )
    .await;

    let app = app(state);

    assert_eq!(
        names(&app, "filter=width:%3E=1920").await,
        vec!["big.png", "clip.mp4"]
    );
    assert_eq!(
        names(&app, "filter=resolution:1500..").await,
        vec!["big.png", "clip.mp4"]
    );
    assert_eq!(
        names(&app, "filter=resolution:..1000").await,
        vec!["small.jpg", "still.webp"]
    );
    assert_eq!(
        names(&app, "filter=shortside:1000..").await,
        vec!["big.png", "clip.mp4"]
    );
    assert_eq!(
        names(&app, "filter=shortside:..500").await,
        vec!["still.webp"]
    );
    assert_eq!(
        names(&app, "filter=resolution:1500..,shortside:900..").await,
        vec!["big.png", "clip.mp4"]
    );
    assert_eq!(
        names(&app, "filter=pixels:%3E1M").await,
        vec!["big.png", "clip.mp4"]
    );
    assert_eq!(
        names(&app, "filter=size:%3C=1K").await,
        vec!["small.jpg", "still.webp"]
    );
    assert_eq!(
        names(&app, "filter=mpixels:%3E1.5").await,
        vec!["big.png", "clip.mp4"]
    );
    assert_eq!(
        names(&app, "filter=width:100..1000").await,
        vec!["small.jpg", "still.webp"]
    );
    assert_eq!(
        names(&app, "filter=size:..1K").await,
        vec!["small.jpg", "still.webp"]
    );
    assert_eq!(
        names(&app, "filter=date:2026-01-01..2026-01-02").await,
        vec!["clip.mp4", "small.jpg"]
    );
    assert_eq!(
        names(&app, "filter=ratio:%3E=16:9").await,
        vec!["big.png", "clip.mp4"]
    );
    assert_eq!(
        names(&app, "filter=ratio:%3D%3E16:9").await,
        vec!["big.png", "clip.mp4"]
    );
    assert_eq!(
        names(&app, "filter=ratio:%3D%3C1:1").await,
        vec!["still.webp"]
    );
    assert_eq!(names(&app, "filter=duration:30~5%").await, vec!["clip.mp4"]);
    assert_eq!(names(&app, "filter=frames:%3E100").await, vec!["clip.mp4"]);
    assert_eq!(names(&app, "filter=rating:%3E=3").await, vec!["clip.mp4"]);
    assert_eq!(names(&app, "filter=type:vid").await, vec!["clip.mp4"]);
    assert_eq!(
        names(&app, "filter=ext:jpg/png").await,
        vec!["big.png", "small.jpg"]
    );
    assert_eq!(names(&app, "filter=hash:clip").await, vec!["clip.mp4"]);
    assert_eq!(
        names(&app, "filter=date:2026-01-01").await,
        vec!["small.jpg"]
    );

    // `-date` keeps undated files: big and still have no date.
    assert_eq!(
        names(&app, "filter=-date:2026-01-01..2026-01-31").await,
        vec!["big.png", "still.webp"]
    );

    // Conditions are ANDed.
    assert_eq!(
        names(&app, "filter=width:%3E=1920,type:vid").await,
        vec!["clip.mp4"]
    );

    // `total` counts the filtered set, not the whole album.
    let (status, _, body) = send(&app, "/api/v1/album/root/media?limit=1&filter=type:img").await;
    assert_eq!(status, StatusCode::OK);
    let page = parse_v1(&body);
    assert_eq!(page["total"], 3);
    assert_eq!(page["items"].as_array().unwrap().len(), 1);

    let (status, _, _) = send(&app, "/api/v1/album/root/media?filter=bogus:1").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _, _) = send(&app, "/api/v1/album/root/media?filter=ratio:1:0").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn exclude_drops_nested_album_subtrees() {
    let (_dir, state) = setup().await;
    let root_id = root_album_id(&state).await;
    let child = insert_child(&state.db, root_id, "child", Utc::now()).await;
    let grandchild = insert_child(&state.db, child.id, "grand", Utc::now()).await;

    insert_media(
        &state.db,
        root_id,
        NewMedia {
            name: "root.jpg",
            hash: "root-media",
            date: Some(at(1)),
            size: 100,
        },
    )
    .await;
    insert_media(
        &state.db,
        child.id,
        NewMedia {
            name: "child.jpg",
            hash: "child-media",
            date: Some(at(2)),
            size: 100,
        },
    )
    .await;
    insert_media(
        &state.db,
        grandchild.id,
        NewMedia {
            name: "grand.jpg",
            hash: "grand-media",
            date: Some(at(3)),
            size: 100,
        },
    )
    .await;

    let app = app(state);

    let (status, _, body) = send(&app, "/api/v1/album/root/media?nest&limit=*").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v1_names(&parse_v1(&body), "items").len(), 3);

    let (status, _, body) = send(
        &app,
        &format!(
            "/api/v1/album/root/media?nest&limit=*&exclude={}",
            child.hash
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let page = parse_v1(&body);
    assert_eq!(page["total"], 1);
    assert_eq!(v1_names(&page, "items"), vec!["root.jpg"]);

    let (status, _, _) = send(
        &app,
        &format!("/api/v1/album/root/media?exclude={}", child.hash),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _, _) = send(&app, "/api/v1/album/root/media?nest&exclude=missing").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn exclude_accepts_hashes_and_aliases_but_lookup_accepts_names_and_titles() {
    let (_dir, state) = setup().await;
    let root_id = root_album_id(&state).await;
    let child = insert_child(&state.db, root_id, "kid", Utc::now()).await;
    sqlx::query("UPDATE albums SET alias = 'kid-alias', title = 'Kid Title' WHERE id = ?1")
        .bind(child.id)
        .execute(&state.db)
        .await
        .unwrap();
    insert_media(
        &state.db,
        root_id,
        NewMedia {
            name: "root.jpg",
            hash: "root-media",
            date: Some(at(1)),
            size: 100,
        },
    )
    .await;
    insert_media(
        &state.db,
        child.id,
        NewMedia {
            name: "kid.jpg",
            hash: "kid-media",
            date: Some(at(2)),
            size: 100,
        },
    )
    .await;

    let app = app(state);
    for reference in [child.hash.as_str(), "kid-alias"] {
        let (status, _, body) = send(
            &app,
            &format!("/api/v1/album/root/media?nest&limit=*&exclude={reference}"),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{reference}");
        assert_eq!(v1_names(&parse_v1(&body), "items"), vec!["root.jpg"], "{reference}");
    }
    for reference in ["kid", "Kid%20Title"] {
        let (status, _, _) = send(
            &app,
            &format!("/api/v1/album/root/media?nest&limit=*&exclude={reference}"),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{reference}");
    }

    for query in ["kid-alias", "kid", "Kid%20Title"] {
        let (status, _, body) =
            send(&app, &format!("/api/v1/albums/resolve?query={query}")).await;
        assert_eq!(status, StatusCode::OK, "{query}");
        let item = parse_v1(&body);
        assert_eq!(item["hash"], child.hash.as_str());
        assert_eq!(item["name"], "kid");
        assert_eq!(item["title"], "Kid Title");
    }
    let (status, _, _) = send(&app, "/api/v1/albums/resolve?query=missing").await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _, _) = send(
        &app,
        "/api/v1/album/root/media?nest&limit=*&exclude=unknown-album",
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}
#[tokio::test]
async fn album_filters_and_excludes_previews() {
    let (_dir, state) = setup().await;
    let root_id = root_album_id(&state).await;
    let child = insert_child(&state.db, root_id, "child", Utc::now()).await;

    insert_media(
        &state.db,
        root_id,
        NewMedia {
            name: "root.jpg",
            hash: "root-media",
            date: Some(at(1)),
            size: 100,
        },
    )
    .await;
    insert_typed_media(
        &state.db,
        child.id,
        "child.jpg",
        "child-media",
        MediaType::Image,
        2000,
        1000,
        Some(at(2)),
        100,
    )
    .await;

    let app = app(state);

    let (status, _, body) = send(&app, "/api/v1/album/root?mlimit=*&mnest=+").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        v1_names(&parse_v1(&body), "media"),
        vec!["child.jpg", "root.jpg"]
    );

    // `mfilter` also works for direct previews without nesting.
    let (status, _, body) = send(&app, "/api/v1/album/root?mlimit=*&mfilter=width:%3C1000").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v1_names(&parse_v1(&body), "media"), vec!["root.jpg"]);

    let (status, _, body) = send(
        &app,
        "/api/v1/album/root?mlimit=*&mnest=+&mfilter=width:%3E1000",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v1_names(&parse_v1(&body), "media"), vec!["child.jpg"]);

    let (status, _, body) = send(
        &app,
        &format!(
            "/api/v1/album/root?mlimit=*&mnest=+&mexclude={}",
            child.hash
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v1_names(&parse_v1(&body), "media"), vec!["root.jpg"]);

    // `mexclude` only makes sense with nesting.
    let (status, _, _) = send(
        &app,
        &format!("/api/v1/album/root?mlimit=*&mexclude={}", child.hash),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _, _) = send(&app, "/api/v1/album/root?mlimit=*&mfilter=bogus:1").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn rating_lists_and_album_inheritance() {
    let (_dir, state) = setup().await;
    let root_id = root_album_id(&state).await;
    let child = insert_child(&state.db, root_id, "plain", Utc::now()).await;

    sqlx::query("UPDATE albums SET rating_level = 40 WHERE id = ?1")
        .bind(root_id)
        .execute(&state.db)
        .await
        .unwrap();

    insert_media(
        &state.db,
        root_id,
        NewMedia {
            name: "inherited.jpg",
            hash: "inherited",
            date: Some(at(1)),
            size: 100,
        },
    )
    .await;
    insert_media(
        &state.db,
        root_id,
        NewMedia {
            name: "r30.jpg",
            hash: "r30",
            date: Some(at(2)),
            size: 100,
        },
    )
    .await;
    insert_media(
        &state.db,
        root_id,
        NewMedia {
            name: "r50.jpg",
            hash: "r50",
            date: Some(at(3)),
            size: 100,
        },
    )
    .await;
    insert_media(
        &state.db,
        child.id,
        NewMedia {
            name: "unrated.jpg",
            hash: "unrated",
            date: Some(at(4)),
            size: 100,
        },
    )
    .await;

    for (hash, level) in [("r30", 30_i64), ("r50", 50_i64)] {
        sqlx::query("UPDATE media SET rating_level = ?1 WHERE hash = ?2")
            .bind(level)
            .bind(hash)
            .execute(&state.db)
            .await
            .unwrap();
    }

    let app = app(state);

    assert_eq!(names(&app, "filter=rating:40").await, vec!["inherited.jpg"]);
    assert_eq!(
        names(&app, "filter=rating:30/50").await,
        vec!["r30.jpg", "r50.jpg"]
    );
    assert_eq!(
        names(&app, "filter=-rating:40/none").await,
        vec!["r30.jpg", "r50.jpg"]
    );
    assert_eq!(names(&app, "filter=-rating:50").await, vec!["inherited.jpg", "r30.jpg"]);

    let (status, _, body) = send(
        &app,
        &format!("/api/v1/album/{}/media?limit=*&filter=rating:none", child.hash),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v1_names(&parse_v1(&body), "items"), vec!["unrated.jpg"]);
    let (status, _, body) = send(
        &app,
        &format!("/api/v1/album/{}/media?limit=*&filter=-rating:50", child.hash),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v1_names(&parse_v1(&body), "items"), vec!["unrated.jpg"]);
    let (status, _, body) = send(
        &app,
        &format!("/api/v1/album/{}/media?limit=*&filter=-rating:50/none", child.hash),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(v1_names(&parse_v1(&body), "items").is_empty());

    for bad in ["filter=rating:bad", "filter=rating:10/"] {
        let (status, _, _) = send(&app, &format!("/api/v1/album/root/media?{bad}")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    }
}
async fn names(app: &axum::Router, query: &str) -> Vec<String> {
    let (status, _, body) = send(app, &format!("/api/v1/album/root/media?limit=*&{query}")).await;
    assert_eq!(status, StatusCode::OK, "{query}");
    v1_names(&parse_v1(&body), "items")
}

async fn set_meta(
    pool: &SqlitePool,
    hash: &str,
    duration: Option<f64>,
    framerate: Option<f64>,
    frames: Option<i64>,
    rating: Option<i64>,
) {
    sqlx::query(
        "UPDATE media SET duration_sec = ?1, framerate = ?2, frame_count = ?3, rating_level = ?4 \
         WHERE hash = ?5",
    )
    .bind(duration)
    .bind(framerate)
    .bind(frames)
    .bind(rating)
    .bind(hash)
    .execute(pool)
    .await
    .unwrap();
}
