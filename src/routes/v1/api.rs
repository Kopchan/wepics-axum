use axum::Router;
use axum::routing::{delete, get, patch, post};

use crate::controllers;
use crate::state::AppState;

/// JSON API, mounted under `/api/v1`.
pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/album/{hash}",
            get(controllers::v1::get_album)
                .patch(controllers::v1::update_album)
                .post(controllers::v1::update_album),
        )
        .route(
            "/albums/resolve",
            get(controllers::v1::resolve_album_route),
        )
        .route("/album/{hash}/childs", get(controllers::v1::list_children))
        .route("/album/{hash}/media", get(controllers::v1::list_media))
        .route(
            "/album/{hash}/media/{media}",
            get(controllers::v1::get_media).patch(controllers::v1::update_media),
        )
        .route(
            "/album/{hash}/media/{media}/transcode",
            get(controllers::v1::get_transcode_info),
        )
        .route(
            "/album/{hash}/index",
            get(controllers::v1::start_index).post(controllers::v1::start_index),
        )
        .route(
            "/album/{hash}/index/events",
            get(controllers::v1::index_events),
        )
        .route("/index/events", get(controllers::v1::all_index_events))
        .route("/index/status", get(controllers::v1::index_status))
        .route("/setups", get(controllers::setups::get_setups))
        .route("/setups/ratings", get(controllers::setups::get_ratings))
        .route("/auth/signup", post(controllers::v1::signup))
        .route("/auth/login", post(controllers::v1::login))
        .route("/auth/logout", post(controllers::v1::logout))
        .route("/users", get(controllers::v1::list_users))
        .route("/users/audit", get(controllers::v1::list_audit))
        .route("/users/me", patch(controllers::v1::update_me))
        .route("/users/{id}", patch(controllers::v1::update_user))
        .route(
            "/album/{hash}/access",
            get(controllers::v1::list_album_access).post(controllers::v1::set_album_access),
        )
        .route(
            "/album/{hash}/access/{user_id}",
            delete(controllers::v1::delete_album_access),
        )
        .route(
            "/tags",
            get(controllers::v1::list_tags).post(controllers::v1::create_tag),
        )
        .route("/tags/pending", get(controllers::v1::list_pending_tags))
        .route("/tags/recent", get(controllers::v1::list_recent_tags))
        .route(
            "/tags/{id}",
            get(controllers::v1::get_tag)
                .patch(controllers::v1::update_tag)
                .delete(controllers::v1::delete_tag),
        )
        .route(
            "/tags/{id}/request",
            post(controllers::v1::request_tag_approval),
        )
        .route("/tags/{id}/approve", post(controllers::v1::approve_tag))
        .route("/tags/{id}/reject", post(controllers::v1::reject_tag))
        .route(
            "/tags/{id}/parents/{parent}",
            post(controllers::v1::add_tag_parent).delete(controllers::v1::remove_tag_parent),
        )
        .route(
            "/album/{hash}/tag",
            post(controllers::v1::attach_album_tag).delete(controllers::v1::detach_album_tag),
        )
        .route("/album/{hash}/tags", get(controllers::v1::list_album_tags))
        .route(
            "/album/{hash}/media/{media}/tag",
            post(controllers::v1::attach_media_tag).delete(controllers::v1::detach_media_tag),
        )
        .route(
            "/album/{hash}/media/{media}/tags",
            get(controllers::v1::list_media_tags),
        )
}
