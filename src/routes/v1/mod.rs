//! Versioned API routers. Everything `v1` lives in this folder.

pub mod api;
pub mod files;
pub mod thumb;
pub mod transc;

use axum::Router;

use crate::state::AppState;

/// Version 1 router: the original JSON API plus the new auth, users, access
/// and tag endpoints (they do not conflict with the existing paths).
pub fn router() -> Router<AppState> {
    api::router().merge(super::v2::router())
}
