//! Version 2 API routes, mounted under `/api/v2`.

use axum::Router;
use axum::routing::{delete, get, post};

use crate::controllers::v2;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/auth/signup", post(v2::signup))
        .route("/auth/login", post(v2::login))
        .route("/auth/logout", post(v2::logout))
        .route("/users", get(v2::list_users))
        .route(
            "/album/{hash}/access",
            get(v2::list_album_access).post(v2::set_album_access),
        )
        .route(
            "/album/{hash}/access/{user_id}",
            delete(v2::delete_album_access),
        )
        .route("/tags", get(v2::list_tags).post(v2::create_tag))
        .route("/tags/pending", get(v2::list_pending_tags))
        .route(
            "/tags/{id}",
            get(v2::get_tag)
                .patch(v2::update_tag)
                .delete(v2::delete_tag),
        )
        .route("/tags/{id}/request", post(v2::request_tag_approval))
        .route("/tags/{id}/approve", post(v2::approve_tag))
        .route("/tags/{id}/reject", post(v2::reject_tag))
        .route(
            "/tags/{id}/parents/{parent}",
            post(v2::add_tag_parent).delete(v2::remove_tag_parent),
        )
        .route("/album/{hash}/tags", get(v2::list_album_tags))
        .route("/album/{hash}/media/{media}/tags", get(v2::list_media_tags))
        .route(
            "/album/{hash}/tag",
            post(v2::attach_album_tag).delete(v2::detach_album_tag),
        )
        .route(
            "/album/{hash}/media/{media}/tag",
            post(v2::attach_media_tag).delete(v2::detach_media_tag),
        )
}
