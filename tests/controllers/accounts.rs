//! Authentication, album ACL and tag endpoint tests.

use axum::http::{Method, StatusCode};
use chrono::Utc;
use serde_json::json;

use crate::common::{
    NewMedia, app, insert_child, insert_media, parse_v1, root_album_id, send, send_json, setup,
    v1_names,
};
use wepics_server::auth::{UserRole, create_user, issue_token};

async fn admin_token(state: &wepics_server::state::AppState) -> String {
    let user = create_user(&state.db, "admin", "Admin", "password123", UserRole::Admin)
        .await
        .unwrap();
    issue_token(&state.db, user.id, 30).await.unwrap()
}

async fn user_token(state: &wepics_server::state::AppState, login: &str) -> String {
    let user = create_user(&state.db, login, login, "password123", UserRole::User)
        .await
        .unwrap();
    issue_token(&state.db, user.id, 30).await.unwrap()
}

#[tokio::test]
async fn signup_login_logout_and_admin_users() {
    let (_dir, state) = setup().await;
    let app = app(state.clone());

    let (status, _, body) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/signup",
        json!({"nickname": "Alice", "login": "alice", "password": "password123"}),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let auth = parse_v1(&body);
    let token = auth["token"].as_str().unwrap().to_string();
    assert_eq!(auth["isAdmin"], false);
    assert_eq!(auth["nickname"], "Alice");

    let (status, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        json!({"login": "alice", "password": "wrong"}),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        json!({"login": "alice", "password": "password123"}),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // A normal user cannot list accounts.
    let (status, _, _) = send_json(
        &app,
        Method::GET,
        "/api/v1/users",
        json!(null),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let admin = admin_token(&state).await;
    let (status, _, body) = send_json(
        &app,
        Method::GET,
        "/api/v1/users",
        json!(null),
        Some(&admin),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!parse_v1(&body).as_array().unwrap().is_empty());

    let (status, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/logout",
        json!(null),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, _, _) = send_json(
        &app,
        Method::GET,
        "/api/v1/users",
        json!(null),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn album_access_and_hidden_visibility() {
    let (_dir, state) = setup().await;
    let root_id = root_album_id(&state).await;
    let child = insert_child(&state.db, root_id, "Secret", Utc::now()).await;
    sqlx::query("UPDATE albums SET access = 'private', hidden = 1 WHERE id = ?1")
        .bind(child.id)
        .execute(&state.db)
        .await
        .unwrap();

    let app = app(state.clone());

    // Guests cannot open a private album.
    let (status, _, _) = send(&app, &format!("/api/v1/album/{}", child.hash)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // A normal user without an ACL cannot either.
    let user = user_token(&state, "bob").await;
    let (status, _, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/album/{}", child.hash),
        json!(null),
        Some(&user),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // The admin grants access to bob.
    let admin = admin_token(&state).await;
    let bob_id: i64 = sqlx::query_scalar("SELECT id FROM users WHERE login = 'bob'")
        .fetch_one(&state.db)
        .await
        .unwrap();
    let (status, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/album/{}/access", child.hash),
        json!({"userId": bob_id, "allow": true, "recursive": false}),
        Some(&admin),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/album/{}", child.hash),
        json!(null),
        Some(&user),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Hidden keeps it out of the child list but the direct link works.
    let (status, _, body) = send(&app, "/api/v1/album/root/childs").await;
    assert_eq!(status, StatusCode::OK);
    assert!(v1_names(&parse_v1(&body), "items").is_empty());

    let (status, _, _) = send(&app, &format!("/api/v1/album/{}", child.hash)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // The admin sees hidden rows in lists.
    let (status, _, body) = send_json(
        &app,
        Method::GET,
        "/api/v1/album/root/childs",
        json!(null),
        Some(&admin),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v1_names(&parse_v1(&body), "items"), vec!["Secret"]);
}

#[tokio::test]
async fn personal_tags_nesting_and_media_filter() {
    let (_dir, state) = setup().await;
    let root_id = root_album_id(&state).await;
    let token = user_token(&state, "carol").await;
    let app = app(state.clone());

    insert_media(
        &state.db,
        root_id,
        NewMedia {
            name: "cat.jpg",
            hash: "cat-media",
            date: None,
            size: 10,
        },
    )
    .await;

    let (status, _, body) = send_json(
        &app,
        Method::POST,
        "/api/v1/tags",
        json!({"name": "cat", "personal": true}),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let cat_id = parse_v1(&body)["id"].as_i64().unwrap();

    let (status, _, body) = send_json(
        &app,
        Method::POST,
        "/api/v1/tags",
        json!({"name": "animals", "personal": true}),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let animals_id = parse_v1(&body)["id"].as_i64().unwrap();

    // animals -> cat
    let (status, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/tags/{cat_id}/parents/{animals_id}"),
        json!(null),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/album/root/media/cat-media/tag?tag=cat",
        json!(null),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, _, body) = send_json(
        &app,
        Method::GET,
        "/api/v1/album/root/media?tag=cat",
        json!(null),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v1_names(&parse_v1(&body), "items"), vec!["cat.jpg"]);

    let (status, _, body) = send_json(
        &app,
        Method::GET,
        "/api/v1/tags/recent",
        json!(null),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let recent = parse_v1(&body);
    assert!(
        recent
            .as_array()
            .unwrap()
            .iter()
            .any(|tag| tag["name"] == "cat"),
        "recent tags: {recent}"
    );

    // The parent tag includes the child tag through the graph.
    let (status, _, body) = send_json(
        &app,
        Method::GET,
        "/api/v1/album/root/media?tag=animals",
        json!(null),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v1_names(&parse_v1(&body), "items"), vec!["cat.jpg"]);

    let (status, _, body) = send_json(
        &app,
        Method::GET,
        "/api/v1/album/root/media?tag=animals,cat",
        json!(null),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v1_names(&parse_v1(&body), "items"), vec!["cat.jpg"]);

    let (status, _, body) = send_json(
        &app,
        Method::GET,
        "/api/v1/album/root?mlimit=*&mtag=cat",
        json!(null),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v1_names(&parse_v1(&body), "media"), vec!["cat.jpg"]);

    // A subtree target covers media in descendant albums.
    let child = insert_child(&state.db, root_id, "Sub", Utc::now()).await;
    insert_media(
        &state.db,
        child.id,
        NewMedia {
            name: "dog.jpg",
            hash: "dog-media",
            date: None,
            size: 10,
        },
    )
    .await;
    let (status, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/album/root/tag?tag=cat&scope=subtree",
        json!(null),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, _, body) = send_json(
        &app,
        Method::GET,
        "/api/v1/album/root/media?nest&tag=cat",
        json!(null),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        v1_names(&parse_v1(&body), "items"),
        vec!["cat.jpg", "dog.jpg"]
    );
}

#[tokio::test]
async fn album_patch_updates_display_fields_and_rejects_alias_conflicts() {
    let (_dir, state) = setup().await;
    let root_id = root_album_id(&state).await;
    let child = insert_child(&state.db, root_id, "Old", Utc::now()).await;
    let other = insert_child(&state.db, root_id, "Other", Utc::now()).await;
    sqlx::query("UPDATE albums SET alias = 'taken' WHERE id = ?1")
        .bind(other.id)
        .execute(&state.db)
        .await
        .unwrap();
    let admin = admin_token(&state).await;
    let app = app(state.clone());

    let (status, _, body) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/album/{}", child.hash),
        json!({
            "pathName": "New",
            "title": "New title",
            "description": "## Hello",
            "alias": "new-alias",
            "access": "members",
            "hidden": true
        }),
        Some(&admin),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let album = parse_v1(&body);
    assert_eq!(album["pathName"], "New");
    assert_eq!(album["name"], "New");
    assert_eq!(album["title"], "New title");
    assert_eq!(album["description"], "## Hello");
    assert_eq!(album["alias"], "new-alias");
    assert_eq!(album["access"], "members");
    assert_eq!(album["hidden"], true);

    let path: String = sqlx::query_scalar("SELECT path FROM albums WHERE id = ?1")
        .bind(child.id)
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert!(path.contains("Old"), "the folder path must not change");

    let (status, _, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/album/{}", child.hash),
        json!({"alias": "taken"}),
        Some(&admin),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, _, body) = send_json(
        &app,
        Method::GET,
        "/api/v1/users/audit",
        json!(null),
        Some(&admin),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        parse_v1(&body)
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["action"] == "album.update")
    );
}

#[tokio::test]
async fn hidden_media_and_rating_patch_are_admin_only() {
    let (_dir, state) = setup().await;
    let root_id = root_album_id(&state).await;
    insert_media(
        &state.db,
        root_id,
        NewMedia {
            name: "secret.jpg",
            hash: "secret-media",
            date: None,
            size: 10,
        },
    )
    .await;
    let admin = admin_token(&state).await;
    let user = user_token(&state, "dave").await;
    let app = app(state.clone());

    let (status, _, _) = send_json(
        &app,
        Method::PATCH,
        "/api/v1/album/root/media/secret-media",
        json!({"hidden": true}),
        Some(&user),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _, body) = send_json(
        &app,
        Method::PATCH,
        "/api/v1/album/root/media/secret-media",
        json!({"hidden": true, "ratingLevel": 30}),
        Some(&admin),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let updated = parse_v1(&body);
    assert_eq!(updated["hidden"], true);
    assert_eq!(updated["ratingLevel"], 30);

    // Guests and regular users never see hidden media, even with show_hidden.
    for token in [None, Some(&user)] {
        let (status, _, body) = send_json(
            &app,
            Method::GET,
            "/api/v1/album/root/media?show_hidden=1",
            json!(null),
            token.map(String::as_str),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(v1_names(&parse_v1(&body), "items").is_empty());
    }

    // Admins see hidden rows only when they explicitly ask for them.
    let (status, _, body) = send_json(
        &app,
        Method::GET,
        "/api/v1/album/root/media",
        json!(null),
        Some(&admin),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(v1_names(&parse_v1(&body), "items").is_empty());

    let (status, _, body) = send_json(
        &app,
        Method::GET,
        "/api/v1/album/root/media?show_hidden=1",
        json!(null),
        Some(&admin),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v1_names(&parse_v1(&body), "items"), vec!["secret.jpg"]);

    // Direct media access is admin-only while hidden.
    let (status, _, _) = send(&app, "/api/v1/album/root/media/secret-media").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) = send_json(
        &app,
        Method::GET,
        "/api/v1/album/root/media/secret-media",
        json!(null),
        Some(&admin),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _, _) = send_json(
        &app,
        Method::PATCH,
        "/api/v1/album/root/media/secret-media",
        json!({"ratingLevel": 999}),
        Some(&admin),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn repeated_failed_logins_are_rate_limited() {
    let (_dir, state) = setup().await;
    let app = app(state);

    send_json(
        &app,
        Method::POST,
        "/api/v1/auth/signup",
        json!({"nickname": "Eve", "login": "eve", "password": "password123"}),
        None,
    )
    .await;

    for _ in 0..10 {
        let (status, _, _) = send_json(
            &app,
            Method::POST,
            "/api/v1/auth/login",
            json!({"login": "eve", "password": "wrong-password"}),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    let (status, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        json!({"login": "eve", "password": "password123"}),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn signup_returns_field_errors() {
    let (_dir, state) = setup().await;
    let app = app(state);

    let (status, _, body) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/signup",
        json!({"nickname": "", "login": "x", "password": "short"}),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let body = parse_v1(&body);
    assert_eq!(body["message"], "validation failed");
    for field in ["nickname", "login", "password"] {
        assert!(
            body["errors"][field]
                .as_array()
                .is_some_and(|errors| !errors.is_empty()),
            "missing error for {field}: {body}"
        );
    }
}

#[tokio::test]
async fn self_profile_and_admin_role_changes() {
    let (_dir, state) = setup().await;
    let app = app(state.clone());

    let (status, _, body) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/signup",
        json!({"nickname": "Alice", "login": "alice", "password": "password123"}),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let token = parse_v1(&body)["token"].as_str().unwrap().to_string();

    let (status, _, body) = send_json(
        &app,
        Method::PATCH,
        "/api/v1/users/me",
        json!({"nickname": "Alice2", "password": "newpassword", "role": "admin"}),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    assert_eq!(parse_v1(&body)["nickname"], "Alice2");
    assert_eq!(parse_v1(&body)["isAdmin"], false);

    let (status, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        json!({"login": "alice", "password": "password123"}),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        json!({"login": "alice", "password": "newpassword"}),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let admin = admin_token(&state).await;
    let alice_id: i64 = sqlx::query_scalar("SELECT id FROM users WHERE login = 'alice'")
        .fetch_one(&state.db)
        .await
        .unwrap();
    let (status, _, body) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/users/{alice_id}"),
        json!({"role": "admin"}),
        Some(&admin),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse_v1(&body)["isAdmin"], true);

    let admin_id: i64 = sqlx::query_scalar("SELECT id FROM users WHERE login = 'admin'")
        .fetch_one(&state.db)
        .await
        .unwrap();
    let (status, _, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/users/{admin_id}"),
        json!({"role": "user"}),
        Some(&admin),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, _, body) = send_json(
        &app,
        Method::GET,
        "/api/v1/users/audit",
        json!(null),
        Some(&admin),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        parse_v1(&body)
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["action"] == "user.update")
    );
}
