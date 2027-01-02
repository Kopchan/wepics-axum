//! `GET /api/v1/album/{hash}/media` — pagination, sorting and type filters.

use axum::http::StatusCode;

use crate::common::{
    NewMedia, app, at, insert_child, insert_media, insert_typed_media, parse_v1, root_album_id,
    send, setup, v1_names,
};
use wepics_server::models::MediaType;

#[tokio::test]
async fn media_paginates_sorts_and_filters() {
    let (dir, state) = setup().await;
    let root_id = root_album_id(&state).await;

    for index in 1..=5 {
        insert_media(
            &state.db,
            root_id,
            NewMedia {
                name: &format!("photo{index}.jpg"),
                hash: &format!("m{index}"),
                date: Some(at(index)),
                size: i64::from(index) * 10,
            },
        )
        .await;
    }
    insert_typed_media(
        &state.db,
        root_id,
        "clip.mp4",
        "v1",
        MediaType::Video,
        0,
        0,
        None,
        100,
    )
    .await;

    let app = app(state.clone());

    let (status, _, body) = send(
        &app,
        "/api/v1/album/root/media?limit=2&page=2&sort=date&type=img",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let page = parse_v1(&body);
    assert_eq!(page["total"], 5);
    assert!(
        page.get("page").is_none(),
        "lists return `{{total, items}}`"
    );
    assert_eq!(v1_names(&page, "items"), vec!["photo3.jpg", "photo4.jpg"]);

    let (status, _, body) = send(&app, "/api/v1/album/root/media?sort=-size").await;
    assert_eq!(status, StatusCode::OK);
    let page = parse_v1(&body);
    assert_eq!(
        v1_names(&page, "items"),
        vec![
            "clip.mp4",
            "photo5.jpg",
            "photo4.jpg",
            "photo3.jpg",
            "photo2.jpg",
            "photo1.jpg"
        ]
    );

    let picture = &page["items"][0];
    let media_hash = picture["hash"].as_str().unwrap();
    let token = picture["sign"].as_str().unwrap();
    let exp = picture["exp"].as_i64().unwrap();
    assert!(state.verify_media("root", media_hash, token, exp));

    let (status, _, body) = send(&app, "/api/v1/album/root/media?limit=*&sort=name").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v1_names(&parse_v1(&body), "items").len(), 6);

    let (status, _, _) = send(&app, "/api/v1/album/root/media?type=bogus").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _, _) = send(&app, "/api/v1/album/missing/media").await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    drop(dir);
}

#[tokio::test]
async fn name_sort_is_natural_and_reversible() {
    let (dir, state) = setup().await;
    let album = insert_media_album(&state).await;

    for (index, name) in ["img10.jpg", "img2.jpg", "img1.jpg"].iter().enumerate() {
        insert_media(
            &state.db,
            album,
            NewMedia {
                name,
                hash: name,
                date: Some(at(index as u32 + 1)),
                size: 10,
            },
        )
        .await;
    }

    let app = app(state);

    let (_, _, body) = send(&app, "/api/v1/album/abc123/media?sort=name").await;
    let names = v1_names(&parse_v1(&body), "items");
    assert_eq!(names, vec!["img1.jpg", "img2.jpg", "img10.jpg"]);

    let (_, _, body) = send(&app, "/api/v1/album/abc123/media?sort=-name").await;
    let names = v1_names(&parse_v1(&body), "items");
    assert_eq!(names, vec!["img10.jpg", "img2.jpg", "img1.jpg"]);

    drop(dir);
}

#[tokio::test]
async fn size_sort_is_supported() {
    let (dir, state) = setup().await;
    let album = insert_media_album(&state).await;

    for (name, size) in [("b.jpg", 200), ("a.jpg", 100), ("c.jpg", 300)] {
        insert_media(
            &state.db,
            album,
            NewMedia {
                name,
                hash: name,
                date: Some(at(1)),
                size,
            },
        )
        .await;
    }

    let app = app(state);
    let (_, _, body) = send(&app, "/api/v1/album/abc123/media?sort=-size").await;
    assert_eq!(
        v1_names(&parse_v1(&body), "items"),
        vec!["c.jpg", "b.jpg", "a.jpg"]
    );

    drop(dir);
}

#[tokio::test]
async fn type_filter_accepts_vectors() {
    let (dir, state) = setup().await;
    let root_id = root_album_id(&state).await;

    insert_typed_media(
        &state.db,
        root_id,
        "logo.svg",
        "vec",
        MediaType::Vector,
        10,
        10,
        Some(at(1)),
        5,
    )
    .await;
    insert_media(
        &state.db,
        root_id,
        NewMedia {
            name: "photo.jpg",
            hash: "img",
            date: Some(at(2)),
            size: 10,
        },
    )
    .await;

    let app = app(state);

    let (status, _, body) = send(&app, "/api/v1/album/root/media?type=vec").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v1_names(&parse_v1(&body), "items"), vec!["logo.svg"]);

    let (_, _, body) = send(&app, "/api/v1/album/root/media?type=img,vec").await;
    assert_eq!(v1_names(&parse_v1(&body), "items").len(), 2);

    drop(dir);
}

#[tokio::test]
async fn invalid_pagination_and_sort_are_bad_requests() {
    let (dir, state) = setup().await;
    insert_media_album(&state).await;
    let app = app(state);

    for uri in [
        "/api/v1/album/abc123/media?page=0",
        "/api/v1/album/abc123/media?limit=0",
        "/api/v1/album/abc123/media?limit=101",
        "/api/v1/album/abc123/media?sort=bogus",
        "/api/v1/album/abc123/media?sort=--name",
    ] {
        let (status, _, body) = send(&app, uri).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "uri: {uri}");
        assert!(
            String::from_utf8_lossy(&body).contains("error"),
            "uri: {uri}, body: {}",
            String::from_utf8_lossy(&body)
        );
    }

    drop(dir);
}

#[tokio::test]
async fn nest_includes_descendant_media() {
    let (dir, state) = setup().await;
    let root_id = root_album_id(&state).await;
    let child = insert_child(&state.db, root_id, "Child", at(1)).await;
    let grand = insert_child(&state.db, child.id, "Grand", at(1)).await;

    insert_media(
        &state.db,
        root_id,
        NewMedia {
            name: "root.jpg",
            hash: "root-m",
            date: Some(at(1)),
            size: 10,
        },
    )
    .await;
    insert_media(
        &state.db,
        child.id,
        NewMedia {
            name: "child.jpg",
            hash: "child-m",
            date: Some(at(2)),
            size: 10,
        },
    )
    .await;
    insert_media(
        &state.db,
        grand.id,
        NewMedia {
            name: "grand.jpg",
            hash: "grand-m",
            date: Some(at(3)),
            size: 10,
        },
    )
    .await;

    let app = app(state);

    let (_, _, body) = send(&app, "/api/v1/album/root/media?sort=name").await;
    assert_eq!(v1_names(&parse_v1(&body), "items"), vec!["root.jpg"]);

    let (status, _, body) = send(&app, "/api/v1/album/root/media?sort=name&nest").await;
    assert_eq!(status, StatusCode::OK);
    let page = parse_v1(&body);
    assert_eq!(page["total"], 3, "nest walks the whole subtree");
    assert_eq!(
        v1_names(&page, "items"),
        vec!["child.jpg", "grand.jpg", "root.jpg"]
    );
    assert_eq!(
        page["items"][0]["album"]["hash"], child.hash,
        "nested media name their own album"
    );
    assert_eq!(page["items"][1]["album"]["hash"], grand.hash);
    assert!(
        page["items"][2].get("album").is_none(),
        "media of the requested album omit `album`"
    );

    drop(dir);
}

#[tokio::test]
async fn single_media_info_carries_signature_without_album() {
    let (dir, state) = setup().await;
    let root_id = root_album_id(&state).await;

    insert_media(
        &state.db,
        root_id,
        NewMedia {
            name: "photo1.jpg",
            hash: "m1",
            date: Some(at(1)),
            size: 10,
        },
    )
    .await;

    let app = app(state.clone());
    let (status, _, body) = send(&app, "/api/v1/album/root/media/m1").await;
    assert_eq!(status, StatusCode::OK);
    let media = parse_v1(&body);
    assert_eq!(media["hash"], "m1");
    assert_eq!(media["name"], "photo1");
    assert_eq!(media["ext"], "jpg");
    assert_eq!(media["type"], "image");
    assert!(
        media.get("album").is_none(),
        "the request path already names the album"
    );

    let exp = media["exp"].as_i64().unwrap();
    assert!(state.verify_media("root", "m1", media["sign"].as_str().unwrap(), exp));

    let (status, _, _) = send(&app, "/api/v1/album/root/media/missing").await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    drop(dir);
}

#[tokio::test]
async fn media_links_are_signed_for_the_requested_album_identifier() {
    let (dir, state) = setup().await;
    let root_id = root_album_id(&state).await;
    let album = insert_child(&state.db, root_id, "Aliased", at(1)).await;
    let media = insert_media(
        &state.db,
        album.id,
        NewMedia {
            name: "cover.jpg",
            hash: "cover-m",
            date: Some(at(1)),
            size: 8,
        },
    )
    .await;
    insert_typed_media(
        &state.db,
        album.id,
        "clip.mp4",
        "clip-m",
        MediaType::Video,
        320,
        240,
        None,
        4096,
    )
    .await;
    sqlx::query(
        "UPDATE albums SET alias = 'canonical', old_aliases = '[\"old-one\"]' WHERE id = ?1",
    )
    .bind(album.id)
    .execute(&state.db)
    .await
    .unwrap();

    let source = state.media_path(&album, &media).await.unwrap();
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(&source, b"jpegdata").unwrap();
    // Seed the preview cache so the thumbnail request verifies the link and
    // returns without needing libvips in tiny test environments.
    let cached_thumb = state.thumb_dir().join("w144").join("cover-m.webp");
    std::fs::create_dir_all(cached_thumb.parent().unwrap()).unwrap();
    std::fs::write(&cached_thumb, b"RIFFxxxxWEBP").unwrap();

    let app = app(state.clone());

    // Media of the requested album is signed with the path alias, not with the
    // canonical hash stored in the database.
    let (status, _, body) = send(&app, "/api/v1/album/old-one/media?sort=name").await;
    assert_eq!(status, StatusCode::OK);
    let list = parse_v1(&body);
    let items = list["items"].as_array().unwrap();
    let cover = items.iter().find(|item| item["hash"] == "cover-m").unwrap();
    assert!(cover.get("album").is_none());
    let cover_sign = cover["sign"].as_str().unwrap();
    let cover_exp = cover["exp"].as_i64().unwrap();
    assert!(state.verify_media("old-one", "cover-m", cover_sign, cover_exp));
    assert!(!state.verify_media(&album.hash, "cover-m", cover_sign, cover_exp));

    let query = format!("sign={cover_sign}&exp={cover_exp}");
    let (status, _, body) = send(&app, &format!("/file/v1/old-one/cover-m?{query}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, b"jpegdata");
    let (status, _, body) = send(&app, &format!("/thumb/v1/old-one/cover-m/w144?{query}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, b"RIFFxxxxWEBP");

    // A valid alias signature passes link validation for transcodes too; the
    // missing source file then produces 404 instead of 403.
    let clip = items.iter().find(|item| item["hash"] == "clip-m").unwrap();
    let clip_sign = clip["sign"].as_str().unwrap();
    let clip_exp = clip["exp"].as_i64().unwrap();
    let clip_query = format!("sign={clip_sign}&exp={clip_exp}");
    let (status, _, _) = send(
        &app,
        &format!("/transc/v1/old-one/clip-m/h144?{clip_query}"),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let canonical_sign = state.sign_media(&album.hash, "clip-m", clip_exp);
    let (status, _, _) = send(
        &app,
        &format!("/transc/v1/old-one/clip-m/h144?sign={canonical_sign}&exp={clip_exp}"),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Requesting through the canonical alias signs links for that alias.
    let (status, _, body) = send(&app, "/api/v1/album/canonical/media?sort=name").await;
    assert_eq!(status, StatusCode::OK);
    let alias_page = parse_v1(&body);
    let alias_cover = alias_page["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["hash"] == "cover-m")
        .unwrap();
    assert!(state.verify_media(
        "canonical",
        "cover-m",
        alias_cover["sign"].as_str().unwrap(),
        alias_cover["exp"].as_i64().unwrap()
    ));

    // Album previews of the requested album use the requested alias too.
    let (status, _, body) = send(&app, "/api/v1/album/old-one?mlimit=10").await;
    assert_eq!(status, StatusCode::OK);
    let preview = &parse_v1(&body)["media"][0];
    assert!(preview.get("album").is_none());
    assert!(state.verify_media(
        "old-one",
        preview["hash"].as_str().unwrap(),
        preview["sign"].as_str().unwrap(),
        preview["exp"].as_i64().unwrap()
    ));

    // Nested previews carry their owning album and are signed with its alias
    // when it has one; the client builds the media URL from the same alias.
    let (status, _, body) = send(&app, "/api/v1/album/root?alimit=10&mlimit=0/10").await;
    assert_eq!(status, StatusCode::OK);
    let root_body = parse_v1(&body);
    let nested = root_body["children"][0]["media"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["hash"] == "cover-m")
        .unwrap();
    assert_eq!(nested["album"]["hash"], album.hash);
    assert_eq!(nested["album"]["alias"], "canonical");
    assert!(state.verify_media(
        "canonical",
        "cover-m",
        nested["sign"].as_str().unwrap(),
        nested["exp"].as_i64().unwrap()
    ));
    assert!(!state.verify_media(
        &album.hash,
        "cover-m",
        nested["sign"].as_str().unwrap(),
        nested["exp"].as_i64().unwrap()
    ));

    // The single-media endpoint signs with the path alias as well.
    let (status, _, body) = send(&app, "/api/v1/album/old-one/media/cover-m").await;
    assert_eq!(status, StatusCode::OK);
    let single = parse_v1(&body);
    assert!(state.verify_media(
        "old-one",
        "cover-m",
        single["sign"].as_str().unwrap(),
        single["exp"].as_i64().unwrap()
    ));

    drop(dir);
}

#[tokio::test]
async fn random_sort_seed_is_deterministic_and_changes_order() {
    let (dir, state) = setup().await;
    let root_id = root_album_id(&state).await;

    for index in 1..=12 {
        insert_media(
            &state.db,
            root_id,
            NewMedia {
                name: &format!("random{index}.jpg"),
                hash: &format!("random{index}"),
                date: Some(at(index)),
                size: i64::from(index),
            },
        )
        .await;
    }

    let app = app(state.clone());

    let (status, _, body) = send(&app, "/api/v1/album/root/media?limit=*&sort=random:111").await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let first = v1_names(&parse_v1(&body), "items");

    let (status, _, body) = send(&app, "/api/v1/album/root/media?limit=*&sort=random:111").await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    assert_eq!(v1_names(&parse_v1(&body), "items"), first);

    let (status, _, body) = send(&app, "/api/v1/album/root/media?limit=*&sort=random:222").await;
    assert_eq!(status, StatusCode::OK);
    assert_ne!(v1_names(&parse_v1(&body), "items"), first);

    drop(dir);
}

#[tokio::test]
async fn creation_cursor_paginates_by_index_creation_date() {
    let (dir, state) = setup().await;
    let root_id = root_album_id(&state).await;
    let mut ids = Vec::new();
    for index in 1..=3 {
        let media = insert_media(
            &state.db,
            root_id,
            NewMedia {
                name: &format!("photo{index}.jpg"),
                hash: &format!("m{index}"),
                date: Some(at(index)),
                size: 10,
            },
        )
        .await;
        ids.push(media.id);
    }
    // First two rows share a millisecond; the id breaks the tie.
    sqlx::query("UPDATE media SET created_at = '2026-01-01T00:00:00.100Z' WHERE id = ?1")
        .bind(ids[0])
        .execute(&state.db)
        .await
        .unwrap();
    sqlx::query("UPDATE media SET created_at = '2026-01-01T00:00:00.100Z' WHERE id = ?1")
        .bind(ids[1])
        .execute(&state.db)
        .await
        .unwrap();
    sqlx::query("UPDATE media SET created_at = '2026-01-01T00:00:00.200Z' WHERE id = ?1")
        .bind(ids[2])
        .execute(&state.db)
        .await
        .unwrap();

    let app = app(state.clone());
    let (status, _, body) = send(&app, "/api/v1/album/root/media?limit=*&sort=name").await;
    assert_eq!(status, StatusCode::OK);
    let page = parse_v1(&body);
    assert_eq!(v1_names(&page, "items"), vec!["photo1.jpg", "photo2.jpg", "photo3.jpg"]);
    let first_cursor = page["items"][0]["createdCursor"].as_str().unwrap().to_string();
    let second_cursor = page["items"][1]["createdCursor"].as_str().unwrap().to_string();
    let last_cursor = page["items"][2]["createdCursor"].as_str().unwrap().to_string();
    assert_eq!(page["items"][0]["createdAt"], "2026-01-01T00:00:00.100Z");
    assert_eq!(page["latestCursor"], last_cursor.as_str());

    let encode = |cursor: &str| cursor.replace('|', "%7C").replace(':', "%3A");
    let (status, _, body) = send(
        &app,
        &format!(
            "/api/v1/album/root/media?limit=*&sort=name&created_after={}",
            encode(&first_cursor)
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    assert_eq!(v1_names(&parse_v1(&body), "items"), vec!["photo2.jpg", "photo3.jpg"]);

    let (status, _, body) = send(
        &app,
        &format!(
            "/api/v1/album/root/media?limit=*&sort=name&created_before={}",
            encode(&second_cursor)
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let page = parse_v1(&body);
    assert_eq!(page["total"], 1);
    assert_eq!(v1_names(&page, "items"), vec!["photo1.jpg"]);

    let (status, _, _) = send(
        &app,
        "/api/v1/album/root/media?created_after=not-a-cursor",
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Sync watermark reporting: deleted row 2 after .150, created row 3 after
    // .150; the count is relative to `offset` and does not filter `items`.
    let updated = sqlx::query(
        "UPDATE media SET deleted_at = '2026-01-01T00:00:00.300Z' WHERE id = ?1",
    )
    .bind(ids[1])
    .execute(&state.db)
    .await
    .unwrap();
    assert_eq!(updated.rows_affected(), 1);
    let deleted_at: Option<String> =
        sqlx::query_scalar("SELECT deleted_at FROM media WHERE id = ?1")
            .bind(ids[1])
            .fetch_one(&state.db)
            .await
            .unwrap();
    assert_eq!(deleted_at.as_deref(), Some("2026-01-01T00:00:00.300Z"));
    sqlx::query("UPDATE media SET created_at = '2026-01-01T00:00:00.400Z' WHERE id = ?1")
        .bind(ids[2])
        .execute(&state.db)
        .await
        .unwrap();
    let offset = encode("2026-01-01T00:00:00.150Z");
    let (status, _, body) = send(
        &app,
        &format!("/api/v1/album/root/media?limit=*&sort=name&offset={offset}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let page = parse_v1(&body);
    assert_eq!(page["newCount"], 1);
    assert_eq!(page["deletedCount"], 1);
    assert!(page["checkedAt"].as_str().is_some());
    assert_eq!(page["total"], 2);
    assert_eq!(v1_names(&page, "items"), vec!["photo1.jpg", "photo3.jpg"]);

    let (status, _, _) = send(
        &app,
        "/api/v1/album/root/media?offset=not-a-timestamp",
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    drop(dir);
}

async fn insert_media_album(state: &wepics_server::state::AppState) -> i64 {
    crate::common::insert_album(&state.db, "Trip", "abc123")
        .await
        .id
}
