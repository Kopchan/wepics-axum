//! Virtual media library: config sources, virtual tree, indexing and serving.

mod common;

use std::sync::Arc;

use axum::http::StatusCode;
use chrono::Utc;
use wepics_server::config::{AppConfig, LibraryMode, MediaSourceConfig};
use wepics_server::indexer::{self, IndexOptions};
use wepics_server::library;
use wepics_server::models::Album;
use wepics_server::state::AppState;

use crate::common::{
    app, link, parse_v1, send, set_indexed_at, wait_for_indexed, wait_for_media_count,
};

/// Path to a shared color icon used by media test fixtures.
fn shared_icon_path(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("assets")
        .join("icons")
        .join("color")
        .join(name)
}

fn sample_png() -> Vec<u8> {
    std::fs::read(shared_icon_path("app24.png")).expect("sample png")
}

async fn library_state(
    sources: Vec<MediaSourceConfig>,
    root_name: &str,
) -> (tempfile::TempDir, AppState) {
    let dir = common::workspace_tempdir();
    let pool = common::test_pool().await;
    let mut config = AppConfig::defaults();
    config.path.media = dir.path().join("media");
    config.path.cache = dir.path().join("cache");
    config.media.mode = LibraryMode::Library;
    config.media.root_name = root_name.to_string();
    config.media.sources = sources;
    let state = AppState::new(pool, Arc::new(config));
    state.initialize().await.unwrap();
    (dir, state)
}

#[tokio::test]
async fn config_sources_seed_the_library_and_index_through_real_paths() {
    let dir = common::workspace_tempdir();
    let pictures = dir.path().join("Pictures");
    let sub = pictures.join("Sub");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(pictures.join("root.png"), sample_png()).unwrap();
    std::fs::write(sub.join("nested.png"), sample_png()).unwrap();

    let pool = common::test_pool().await;
    let mut config = AppConfig::defaults();
    config.path.media = dir.path().join("media");
    config.path.cache = dir.path().join("cache");
    config.media.mode = LibraryMode::Library;
    config.media.root_name = "My Library".to_string();
    config.media.sources = vec![MediaSourceConfig {
        id: "pictures".to_string(),
        path: pictures.clone(),
        kind: "folder".to_string(),
        enabled: true,
        virtual_parent: "Collections".to_string(),
    }];
    let state = AppState::new(pool, Arc::new(config));
    state.initialize().await.unwrap();

    // Root name and virtual parent chain were created from config.
    let root_name: String = sqlx::query_scalar("SELECT path_name FROM albums WHERE hash = 'root'")
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert_eq!(root_name, "My Library");
    let parent_path: String =
        sqlx::query_scalar("SELECT path FROM albums WHERE path_name = 'Collections'")
            .fetch_one(&state.db)
            .await
            .unwrap();
    let picture_album: Album = sqlx::query_as(
        "SELECT id, path_name, hash, parent_id, path, alias, old_aliases, rating_level, \
                order_level, access, hidden, title, description, indexed_at, sort_name, \
                created_at, updated_at FROM albums WHERE path_name = 'Pictures'",
    )
    .fetch_one(&state.db)
    .await
    .unwrap();
    assert_eq!(picture_album.path, "Collections/Pictures");
    assert!(parent_path == "Collections");

    let since = Utc::now() - chrono::Duration::seconds(1);
    assert_eq!(
        indexer::start(
            &state,
            &picture_album,
            IndexOptions {
                force: true,
                nested: true,
            },
        ),
        indexer::SyncStart::Started
    );
    wait_for_indexed(&state, picture_album.id, since).await;
    wait_for_media_count(&state, "Collections/Pictures", 2).await;

    let nested_album: Album = sqlx::query_as(
        "SELECT id, path_name, hash, parent_id, path, alias, old_aliases, rating_level, \
                order_level, access, hidden, title, description, indexed_at, sort_name, \
                created_at, updated_at FROM albums WHERE path = 'Collections/Pictures/Sub'",
    )
    .fetch_one(&state.db)
    .await
    .unwrap();
    let source_path: String =
        sqlx::query_scalar("SELECT real_path FROM media_sources WHERE id = 'pictures'")
            .fetch_one(&state.db)
            .await
            .unwrap();
    assert_eq!(source_path, pictures.to_string_lossy());
    let rel_path: String =
        sqlx::query_scalar("SELECT rel_path FROM album_sources WHERE album_id = ?1")
            .bind(nested_album.id)
            .fetch_one(&state.db)
            .await
            .unwrap();
    assert_eq!(rel_path, "Sub");

    // Serving resolves the real source folder, not a symlink under data/media.
    let (media_hash, media_name): (String, String) =
        sqlx::query_as("SELECT hash, name FROM media WHERE album_id = ?1 LIMIT 1")
            .bind(nested_album.id)
            .fetch_one(&state.db)
            .await
            .unwrap();
    let media: wepics_server::models::Media = sqlx::query_as(
        "SELECT id, name, hash, \"type\", album_id, width, height, duration_sec, framerate, \
                frame_count, date, size, rating_level, hidden, codec, sort_name, created_at, updated_at \
         FROM media WHERE album_id = ?1 AND hash = ?2",
    )
    .bind(nested_album.id)
    .bind(&media_hash)
    .fetch_one(&state.db)
    .await
    .unwrap();
    let real_path = state.media_path(&nested_album, &media).await.unwrap();
    assert!(real_path.starts_with(&sub));
    assert_eq!(real_path.file_name().unwrap().to_string_lossy(), media_name);

    let app = app(state.clone());
    let query = link(&state, &nested_album.hash, &media_hash);
    let (status, _, body) = send(
        &app,
        &format!("/file/v1/{}/{media_hash}?{query}", nested_album.hash),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, sample_png());

    let (status, _, body) = send(&app, "/api/v1/album/root").await;
    assert_eq!(status, StatusCode::OK);
    let _ = parse_v1(&body);

    drop(dir);
}

#[tokio::test]
async fn disabling_a_folder_hides_it_and_removes_its_media() {
    let dir = common::workspace_tempdir();
    let pictures = dir.path().join("Pictures");
    let sub = pictures.join("Off");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(pictures.join("on.png"), sample_png()).unwrap();
    std::fs::write(sub.join("off.png"), sample_png()).unwrap();
    let (dir2, state) = library_state(
        vec![MediaSourceConfig {
            id: "pictures".to_string(),
            path: pictures,
            kind: "folder".to_string(),
            enabled: true,
            virtual_parent: String::new(),
        }],
        "Library",
    )
    .await;
    let album: Album = sqlx::query_as(
        "SELECT id, path_name, hash, parent_id, path, alias, old_aliases, rating_level, \
                order_level, access, hidden, title, description, indexed_at, sort_name, \
                created_at, updated_at FROM albums WHERE path = 'Pictures'",
    )
    .fetch_one(&state.db)
    .await
    .unwrap();
    let since = Utc::now() - chrono::Duration::seconds(1);
    indexer::start(
        &state,
        &album,
        IndexOptions {
            force: true,
            nested: true,
        },
    );
    wait_for_indexed(&state, album.id, since).await;
    wait_for_media_count(&state, "Pictures", 2).await;

    // Explicit off on the nested folder: the parent stays on, the child media
    // is removed and the album becomes hidden.
    let off_id: i64 = sqlx::query_scalar("SELECT id FROM albums WHERE path = 'Pictures/Off'")
        .fetch_one(&state.db)
        .await
        .unwrap();
    sqlx::query("UPDATE album_sources SET mode = 'off' WHERE album_id = ?1")
        .bind(off_id)
        .execute(&state.db)
        .await
        .unwrap();
    sqlx::query("UPDATE albums SET indexed_at = NULL WHERE id = ?1")
        .bind(off_id)
        .execute(&state.db)
        .await
        .unwrap();
    library::reconcile_pool(&state.db).await.unwrap();
    wait_for_media_count(&state, "Pictures", 1).await;
    let hidden: bool = sqlx::query_scalar("SELECT hidden FROM albums WHERE id = ?1")
        .bind(off_id)
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert!(hidden);
    let active = library::active_album_ids(&state.db).await.unwrap();
    assert!(!active.contains(&off_id));

    // Turning it back on restores visibility and a fresh nested index brings
    // the media back.
    sqlx::query("UPDATE album_sources SET mode = 'on' WHERE album_id = ?1")
        .bind(off_id)
        .execute(&state.db)
        .await
        .unwrap();
    set_indexed_at(&state, album.id, None).await;
    library::reconcile_pool(&state.db).await.unwrap();
    let album: Album = sqlx::query_as(
        "SELECT id, path_name, hash, parent_id, path, alias, old_aliases, rating_level, \
                order_level, access, hidden, title, description, indexed_at, sort_name, \
                created_at, updated_at FROM albums WHERE id = ?1",
    )
    .bind(album.id)
    .fetch_one(&state.db)
    .await
    .unwrap();
    let since = Utc::now() - chrono::Duration::seconds(1);
    indexer::start(
        &state,
        &album,
        IndexOptions {
            force: true,
            nested: true,
        },
    );
    wait_for_indexed(&state, album.id, since).await;
    wait_for_media_count(&state, "Pictures", 2).await;
    let hidden: bool = sqlx::query_scalar("SELECT hidden FROM albums WHERE id = ?1")
        .bind(off_id)
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert!(!hidden);
    drop((dir, dir2));
}

#[tokio::test]
async fn library_mode_without_sources_uses_path_media_as_internal_source() {
    let (dir, state) = library_state(Vec::new(), "Library").await;
    let sources = library::enabled_sources(&state.db).await.unwrap();
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].id, "internal");
    assert_eq!(
        std::path::PathBuf::from(&sources[0].real_path),
        state.config.path.media
    );
    let binding_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM album_sources")
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert_eq!(binding_count, 1);
    drop(dir);
}

#[tokio::test]
async fn album_with_additional_source_indexes_and_serves_both_folders() {
    let dir = common::workspace_tempdir();
    let first = dir.path().join("First");
    let second = dir.path().join("Second");
    std::fs::create_dir_all(&first).unwrap();
    std::fs::create_dir_all(&second).unwrap();
    let icon = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("assets")
        .join("icons")
        .join("color");
    std::fs::write(
        first.join("a.png"),
        std::fs::read(icon.join("app24.png")).unwrap(),
    )
    .unwrap();
    std::fs::write(
        second.join("b.png"),
        std::fs::read(icon.join("app48.png")).unwrap(),
    )
    .unwrap();
    let (dir, state) = library_state(
        vec![
            MediaSourceConfig {
                id: "first".to_string(),
                path: first.clone(),
                kind: "folder".to_string(),
                enabled: true,
                virtual_parent: String::new(),
            },
            MediaSourceConfig {
                id: "second".to_string(),
                path: second.clone(),
                kind: "folder".to_string(),
                enabled: true,
                virtual_parent: String::new(),
            },
        ],
        "Library",
    )
    .await;
    let _ = dir;
    let first_album: i64 = sqlx::query_scalar("SELECT id FROM albums WHERE path_name = 'First'")
        .fetch_one(&state.db)
        .await
        .unwrap();
    let second_album: i64 = sqlx::query_scalar("SELECT id FROM albums WHERE path_name = 'Second'")
        .fetch_one(&state.db)
        .await
        .unwrap();
    sqlx::query("UPDATE album_sources SET album_id = ?1, position = 1 WHERE album_id = ?2")
        .bind(first_album)
        .bind(second_album)
        .execute(&state.db)
        .await
        .unwrap();
    sqlx::query("DELETE FROM albums WHERE id = ?1")
        .bind(second_album)
        .execute(&state.db)
        .await
        .unwrap();
    let album: Album = sqlx::query_as(
        "SELECT id, path_name, hash, parent_id, path, alias, old_aliases, rating_level, \
                order_level, access, hidden, title, description, indexed_at, sort_name, \
                created_at, updated_at FROM albums WHERE id = ?1",
    )
    .bind(first_album)
    .fetch_one(&state.db)
    .await
    .unwrap();
    let since = Utc::now() - chrono::Duration::seconds(1);
    indexer::start(
        &state,
        &album,
        IndexOptions {
            force: true,
            nested: false,
        },
    );
    wait_for_indexed(&state, album.id, since).await;
    wait_for_media_count(&state, "First", 2).await;
    let media_rows: Vec<wepics_server::models::Media> = sqlx::query_as(
        "SELECT id, name, hash, \"type\", album_id, width, height, duration_sec, framerate, \
                frame_count, date, size, rating_level, hidden, codec, sort_name, created_at, updated_at \
         FROM media WHERE album_id = ?1 ORDER BY name",
    )
    .bind(album.id)
    .fetch_all(&state.db)
    .await
    .unwrap();
    assert_eq!(media_rows.len(), 2);
    let a_path = state.media_path(&album, &media_rows[0]).await.unwrap();
    let b_path = state.media_path(&album, &media_rows[1]).await.unwrap();
    assert!(a_path.is_file(), "{}", a_path.display());
    assert!(b_path.is_file(), "{}", b_path.display());
    assert!(a_path.starts_with(&first));
    assert!(b_path.starts_with(&second));
}

#[tokio::test]
async fn flat_folder_indexes_nested_files_into_names_without_child_albums() {
    let dir = common::workspace_tempdir();
    let pictures = dir.path().join("Pictures");
    let sub = pictures.join("Sub");
    std::fs::create_dir_all(&sub).unwrap();
    let icon = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("assets")
        .join("icons")
        .join("color");
    std::fs::write(
        pictures.join("root.png"),
        std::fs::read(icon.join("app24.png")).unwrap(),
    )
    .unwrap();
    std::fs::write(
        sub.join("nested.png"),
        std::fs::read(icon.join("app48.png")).unwrap(),
    )
    .unwrap();
    let (dir, state) = library_state(
        vec![MediaSourceConfig {
            id: "pictures".to_string(),
            path: pictures.clone(),
            kind: "folder".to_string(),
            enabled: true,
            virtual_parent: String::new(),
        }],
        "Library",
    )
    .await;
    let _ = dir;
    let album_id: i64 = sqlx::query_scalar("SELECT id FROM albums WHERE path_name = 'Pictures'")
        .fetch_one(&state.db)
        .await
        .unwrap();
    sqlx::query("UPDATE album_sources SET flat = 1 WHERE album_id = ?1")
        .bind(album_id)
        .execute(&state.db)
        .await
        .unwrap();
    let album: Album = sqlx::query_as(
        "SELECT id, path_name, hash, parent_id, path, alias, old_aliases, rating_level, \
                order_level, access, hidden, title, description, indexed_at, sort_name, \
                created_at, updated_at FROM albums WHERE id = ?1",
    )
    .bind(album_id)
    .fetch_one(&state.db)
    .await
    .unwrap();
    let since = Utc::now() - chrono::Duration::seconds(1);
    indexer::start(
        &state,
        &album,
        IndexOptions {
            force: true,
            nested: true,
        },
    );
    wait_for_indexed(&state, album_id, since).await;
    wait_for_media_count(&state, "Pictures", 2).await;
    let names: Vec<String> =
        sqlx::query_scalar("SELECT name FROM media WHERE album_id = ?1 ORDER BY name")
            .bind(album_id)
            .fetch_all(&state.db)
            .await
            .unwrap();
    assert!(names.contains(&"root.png".to_string()), "{names:?}");
    assert!(names.contains(&"Sub/nested.png".to_string()), "{names:?}");
    let child_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM albums WHERE parent_id = ?1")
        .bind(album_id)
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert_eq!(child_count, 0);
    let nested: wepics_server::models::Media = sqlx::query_as(
        "SELECT id, name, hash, \"type\", album_id, width, height, duration_sec, framerate, \
                frame_count, date, size, rating_level, hidden, codec, sort_name, created_at, updated_at \
         FROM media WHERE album_id = ?1 AND name = 'Sub/nested.png'",
    )
    .bind(album_id)
    .fetch_one(&state.db)
    .await
    .unwrap();
    let path = state.media_path(&album, &nested).await.unwrap();
    assert!(path.is_file(), "{}", path.display());
    assert!(path.starts_with(&sub));
}

#[tokio::test]
async fn missing_media_is_soft_deleted_and_restored_with_relations() {
    let dir = common::workspace_tempdir();
    let pictures = dir.path().join("Pictures");
    std::fs::create_dir_all(&pictures).unwrap();
    let icon = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("assets")
        .join("icons")
        .join("color");
    let file = pictures.join("a.png");
    std::fs::write(&file, std::fs::read(icon.join("app24.png")).unwrap()).unwrap();
    let (dir, state) = library_state(
        vec![MediaSourceConfig {
            id: "pictures".to_string(),
            path: pictures.clone(),
            kind: "folder".to_string(),
            enabled: true,
            virtual_parent: String::new(),
        }],
        "Library",
    )
    .await;
    let _ = dir;
    let album_id: i64 = sqlx::query_scalar("SELECT id FROM albums WHERE path_name = 'Pictures'")
        .fetch_one(&state.db)
        .await
        .unwrap();
    let album: Album = sqlx::query_as(
        "SELECT id, path_name, hash, parent_id, path, alias, old_aliases, rating_level, \
                order_level, access, hidden, title, description, indexed_at, sort_name, \
                created_at, updated_at FROM albums WHERE id = ?1",
    )
    .bind(album_id)
    .fetch_one(&state.db)
    .await
    .unwrap();
    let since = Utc::now() - chrono::Duration::seconds(1);
    indexer::start(
        &state,
        &album,
        IndexOptions {
            force: true,
            nested: true,
        },
    );
    wait_for_indexed(&state, album_id, since).await;
    wait_for_media_count(&state, "Pictures", 1).await;
    let (media_id, media_hash): (i64, String) =
        sqlx::query_as("SELECT id, hash FROM media WHERE album_id = ?1")
            .bind(album_id)
            .fetch_one(&state.db)
            .await
            .unwrap();
    let app = app(state.clone());
    let tag_id: i64 = sqlx::query_scalar(
        "INSERT INTO tags (name, category, state) VALUES ('keep', 'general', 'approved') \
         RETURNING id",
    )
    .fetch_one(&state.db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO tag_targets (tag_id, media_id, scope) VALUES (?1, ?2, 'media')")
        .bind(tag_id)
        .bind(media_id)
        .execute(&state.db)
        .await
        .unwrap();

    std::fs::remove_file(&file).unwrap();
    let since = Utc::now() - chrono::Duration::seconds(1);
    set_indexed_at(&state, album_id, None).await;
    indexer::start(
        &state,
        &album,
        IndexOptions {
            force: true,
            nested: false,
        },
    );
    wait_for_indexed(&state, album_id, since).await;
    wait_for_media_count(&state, "Pictures", 0).await;
    let deleted_at: Option<String> =
        sqlx::query_scalar("SELECT deleted_at FROM media WHERE id = ?1")
            .bind(media_id)
            .fetch_one(&state.db)
            .await
            .unwrap();
    assert!(deleted_at.is_some());
    let tag_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tag_targets WHERE media_id = ?1")
        .bind(media_id)
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert_eq!(tag_count, 1);
    let (_, _, body) = send(&app, "/api/v1/album/root?mlimit=100&mnest=+").await;
    let text = String::from_utf8_lossy(&body);
    assert!(
        !text.contains("a.png"),
        "deleted media leaked into nested list: {text}"
    );
    let query = link(&state, "root", &media_hash);
    let (status, _, _) = send(&app, &format!("/file/v1/root/{media_hash}?{query}")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    std::fs::write(&file, std::fs::read(icon.join("app24.png")).unwrap()).unwrap();
    let since = Utc::now() - chrono::Duration::seconds(1);
    set_indexed_at(&state, album_id, None).await;
    indexer::start(
        &state,
        &album,
        IndexOptions {
            force: true,
            nested: false,
        },
    );
    wait_for_indexed(&state, album_id, since).await;
    wait_for_media_count(&state, "Pictures", 1).await;
    let restored: (i64, Option<String>) =
        sqlx::query_as("SELECT id, deleted_at FROM media WHERE album_id = ?1")
            .bind(album_id)
            .fetch_one(&state.db)
            .await
            .unwrap();
    assert_eq!(restored.0, media_id);
    assert!(restored.1.is_none());
}

#[tokio::test]
async fn missing_album_folder_soft_deletes_subtree_and_revives_it() {
    let dir = common::workspace_tempdir();
    let pictures = dir.path().join("Pictures");
    let sub = pictures.join("Sub");
    std::fs::create_dir_all(&sub).unwrap();
    let icon = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("assets")
        .join("icons")
        .join("color");
    let bytes = std::fs::read(icon.join("app24.png")).unwrap();
    std::fs::write(sub.join("a.png"), &bytes).unwrap();
    let (dir, state) = library_state(
        vec![MediaSourceConfig {
            id: "pictures".to_string(),
            path: pictures.clone(),
            kind: "folder".to_string(),
            enabled: true,
            virtual_parent: String::new(),
        }],
        "Library",
    )
    .await;
    let _ = dir;
    let album_id: i64 = sqlx::query_scalar("SELECT id FROM albums WHERE path_name = 'Pictures'")
        .fetch_one(&state.db)
        .await
        .unwrap();
    let album: Album = sqlx::query_as(
        "SELECT id, path_name, hash, parent_id, path, alias, old_aliases, rating_level, \
                order_level, access, hidden, title, description, indexed_at, sort_name, \
                created_at, updated_at FROM albums WHERE id = ?1",
    )
    .bind(album_id)
    .fetch_one(&state.db)
    .await
    .unwrap();
    let since = Utc::now() - chrono::Duration::seconds(1);
    indexer::start(
        &state,
        &album,
        IndexOptions {
            force: true,
            nested: true,
        },
    );
    wait_for_indexed(&state, album_id, since).await;
    wait_for_media_count(&state, "Pictures/Sub", 1).await;
    let sub_id: i64 = sqlx::query_scalar("SELECT id FROM albums WHERE path = 'Pictures/Sub'")
        .fetch_one(&state.db)
        .await
        .unwrap();

    std::fs::remove_dir_all(&sub).unwrap();
    set_indexed_at(&state, album_id, None).await;
    let since = Utc::now() - chrono::Duration::seconds(1);
    indexer::start(
        &state,
        &album,
        IndexOptions {
            force: true,
            nested: true,
        },
    );
    wait_for_indexed(&state, album_id, since).await;
    wait_for_media_count(&state, "Pictures/Sub", 0).await;
    let album_deleted: Option<String> =
        sqlx::query_scalar("SELECT deleted_at FROM albums WHERE id = ?1")
            .bind(sub_id)
            .fetch_one(&state.db)
            .await
            .unwrap();
    assert!(album_deleted.is_some());
    let active_media: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM media WHERE album_id = ?1 AND deleted_at IS NULL")
            .bind(sub_id)
            .fetch_one(&state.db)
            .await
            .unwrap();
    assert_eq!(active_media, 0);
    let kept_media: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM media WHERE album_id = ?1")
        .bind(sub_id)
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert_eq!(kept_media, 1);
    let app = app(state.clone());
    let (_, _, body) = send(&app, "/api/v1/album/root?alimit=*&mlimit=*&mnest=+").await;
    let text = String::from_utf8_lossy(&body);
    assert!(
        !text.contains("Pictures/Sub"),
        "deleted album leaked: {text}"
    );
    assert!(
        !text.contains("a.png"),
        "deleted album media leaked: {text}"
    );

    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(sub.join("a.png"), &bytes).unwrap();
    set_indexed_at(&state, album_id, None).await;
    let since = Utc::now() - chrono::Duration::seconds(1);
    indexer::start(
        &state,
        &album,
        IndexOptions {
            force: true,
            nested: true,
        },
    );
    wait_for_indexed(&state, album_id, since).await;
    wait_for_media_count(&state, "Pictures/Sub", 1).await;
    let revived: (i64, Option<String>) =
        sqlx::query_as("SELECT id, deleted_at FROM albums WHERE path = 'Pictures/Sub'")
            .fetch_one(&state.db)
            .await
            .unwrap();
    assert_eq!(revived.0, sub_id);
    assert!(revived.1.is_none());
}

#[tokio::test]
async fn replaced_file_gets_new_identity_and_original_restores_by_hash() {
    let dir = common::workspace_tempdir();
    let pictures = dir.path().join("Pictures");
    std::fs::create_dir_all(&pictures).unwrap();
    let file = pictures.join("0.jpg");
    let old_path = pictures.join("old.png");
    let new_path = pictures.join("new.png");
    image::RgbImage::from_pixel(16, 16, image::Rgb([10, 20, 30]))
        .save(&old_path)
        .unwrap();
    image::RgbImage::from_pixel(16, 16, image::Rgb([200, 100, 50]))
        .save(&new_path)
        .unwrap();
    let mut old_bytes = std::fs::read(&old_path).unwrap();
    let mut new_bytes = std::fs::read(&new_path).unwrap();
    let max_len = old_bytes.len().max(new_bytes.len());
    old_bytes.resize(max_len, 0);
    new_bytes.resize(max_len, 0);
    assert_eq!(old_bytes.len(), new_bytes.len());
    std::fs::remove_file(&old_path).unwrap();
    std::fs::remove_file(&new_path).unwrap();
    std::fs::write(&file, &old_bytes).unwrap();
    let old_mtime = std::fs::metadata(&file).unwrap().modified().unwrap();

    let (dir, state) = library_state(
        vec![MediaSourceConfig {
            id: "pictures".to_string(),
            path: pictures.clone(),
            kind: "folder".to_string(),
            enabled: true,
            virtual_parent: String::new(),
        }],
        "Library",
    )
    .await;
    let _ = dir;
    let album_id: i64 = sqlx::query_scalar("SELECT id FROM albums WHERE path_name = 'Pictures'")
        .fetch_one(&state.db)
        .await
        .unwrap();
    let album: Album = sqlx::query_as(
        "SELECT id, path_name, hash, parent_id, path, alias, old_aliases, rating_level, \
                order_level, access, hidden, title, description, indexed_at, sort_name, \
                created_at, updated_at FROM albums WHERE id = ?1",
    )
    .bind(album_id)
    .fetch_one(&state.db)
    .await
    .unwrap();
    let since = Utc::now() - chrono::Duration::seconds(1);
    indexer::start(
        &state,
        &album,
        IndexOptions {
            force: true,
            nested: false,
        },
    );
    wait_for_indexed(&state, album_id, since).await;
    wait_for_media_count(&state, "Pictures", 1).await;
    let (old_id, old_hash): (i64, String) =
        sqlx::query_as("SELECT id, hash FROM media WHERE album_id = ?1 AND deleted_at IS NULL")
            .bind(album_id)
            .fetch_one(&state.db)
            .await
            .unwrap();
    let tag_id: i64 = sqlx::query_scalar(
        "INSERT INTO tags (name, category, state) VALUES ('old-tag', 'general', 'approved') \
         RETURNING id",
    )
    .fetch_one(&state.db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO tag_targets (tag_id, media_id, scope) VALUES (?1, ?2, 'media')")
        .bind(tag_id)
        .bind(old_id)
        .execute(&state.db)
        .await
        .unwrap();

    std::fs::remove_file(&file).unwrap();
    set_indexed_at(&state, album_id, None).await;
    let since = Utc::now() - chrono::Duration::seconds(1);
    indexer::start(
        &state,
        &album,
        IndexOptions {
            force: true,
            nested: false,
        },
    );
    wait_for_indexed(&state, album_id, since).await;
    wait_for_media_count(&state, "Pictures", 0).await;

    std::fs::write(&file, &new_bytes).unwrap();
    std::fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(old_mtime)
        .unwrap();
    set_indexed_at(&state, album_id, None).await;
    let since = Utc::now() - chrono::Duration::seconds(1);
    indexer::start(
        &state,
        &album,
        IndexOptions {
            force: true,
            nested: false,
        },
    );
    wait_for_indexed(&state, album_id, since).await;
    wait_for_media_count(&state, "Pictures", 1).await;
    let (new_id, new_hash): (i64, String) = sqlx::query_as(
        "SELECT id, hash FROM media \
         WHERE album_id = ?1 AND name = '0.jpg' AND deleted_at IS NULL",
    )
    .bind(album_id)
    .fetch_one(&state.db)
    .await
    .unwrap();
    assert_ne!(new_id, old_id);
    assert_ne!(new_hash, old_hash);
    let old_deleted: Option<String> =
        sqlx::query_scalar("SELECT deleted_at FROM media WHERE id = ?1")
            .bind(old_id)
            .fetch_one(&state.db)
            .await
            .unwrap();
    assert!(old_deleted.is_some());
    let old_tag_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM tag_targets WHERE media_id = ?1")
            .bind(old_id)
            .fetch_one(&state.db)
            .await
            .unwrap();
    let new_tag_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM tag_targets WHERE media_id = ?1")
            .bind(new_id)
            .fetch_one(&state.db)
            .await
            .unwrap();
    assert_eq!(old_tag_count, 1);
    assert_eq!(new_tag_count, 0);

    std::fs::write(&file, &old_bytes).unwrap();
    std::fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(old_mtime)
        .unwrap();
    set_indexed_at(&state, album_id, None).await;
    let since = Utc::now() - chrono::Duration::seconds(1);
    indexer::start(
        &state,
        &album,
        IndexOptions {
            force: true,
            nested: false,
        },
    );
    wait_for_indexed(&state, album_id, since).await;
    wait_for_media_count(&state, "Pictures", 1).await;
    let (restored_id, restored_hash): (i64, String) = sqlx::query_as(
        "SELECT id, hash FROM media \
         WHERE album_id = ?1 AND name = '0.jpg' AND deleted_at IS NULL",
    )
    .bind(album_id)
    .fetch_one(&state.db)
    .await
    .unwrap();
    assert_eq!(restored_id, old_id);
    assert_eq!(restored_hash, old_hash);
    let new_deleted: Option<String> =
        sqlx::query_scalar("SELECT deleted_at FROM media WHERE id = ?1")
            .bind(new_id)
            .fetch_one(&state.db)
            .await
            .unwrap();
    assert!(new_deleted.is_some());
}
