//! `GET /file/v1/{album}/{media}` — the original media file.

use std::path::Path as FsPath;

use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_DISPOSITION};
use axum::http::{HeaderMap, HeaderValue, Method, Request};
use axum::response::Response;
use tower::{Layer, ServiceExt};
use tower_http::services::ServeFile;
use tower_http::set_header::SetResponseHeaderLayer;

use crate::access::can_view_album;
use crate::auth::Viewer;
use crate::error::AppError;
use crate::resolvers::{resolve_album, resolve_media};
use crate::state::AppState;

use super::secure::{media_cache_control, verify_link};
use super::types::LinkQuery;

/// `GET /file/v1/{album_hash}/{media_hash}?sign=&exp=`.
#[utoipa::path(
    get,
    path = "/file/v1/{album_hash}/{media_hash}",
    tag = "Files",
    params(
        ("album_hash" = String, Path, description = "Album hash"),
        ("media_hash" = String, Path, description = "Media hash"),
        ("sign" = Option<String>, Query, description = "Signed link token"),
        ("exp" = Option<i64>, Query, description = "Link expiry as a Unix timestamp"),
    ),
    responses(
        (status = 200, description = "Original file with range support", body = String, content_type = "application/octet-stream"),
        (status = 403, description = "Invalid or expired signature", body = String, content_type = "text/plain"),
        (status = 404, description = "Album, media or file not found", body = String, content_type = "text/plain"),
    )
)]
pub async fn get_file(
    State(state): State<AppState>,
    Path((album_hash, media_hash)): Path<(String, String)>,
    Query(query): Query<LinkQuery>,
    viewer: Viewer,
    method: Method,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    let exp = verify_link(&state, &album_hash, &media_hash, &query)?;

    let album = resolve_album(&state, &album_hash).await?;
    if !can_view_album(&state.db, &viewer, album.id).await? {
        return Err(AppError::Forbidden("no access to this album".into()));
    }
    let media = resolve_media(&state, &album, &media_hash).await?;
    if media.hidden && !viewer.is_admin() {
        return Err(AppError::NotFound);
    }

    let path = state
        .media_path(&album, &media)
        .await
        .ok_or(AppError::NotFound)?;
    if !tokio::fs::metadata(&path).await?.is_file() {
        return Err(AppError::NotFound);
    }

    // `ServeFile` only reads the method and headers; the URI is irrelevant.
    let mut request = Request::builder()
        .method(method)
        .uri("/")
        .body(Body::empty())
        .expect("static request parts are valid");
    *request.headers_mut() = headers;

    let extension = FsPath::new(&media.name)
        .extension()
        .and_then(|extension| extension.to_str())
        .filter(|extension| !extension.is_empty())
        .unwrap_or("bin");
    let disposition = HeaderValue::from_str(&format!(
        "inline; filename=\"wpx {}.{}\"",
        media.hash, extension
    ))
    .unwrap_or_else(|_| HeaderValue::from_static("inline"));

    let cache = SetResponseHeaderLayer::overriding(CACHE_CONTROL, media_cache_control(exp));
    let content_disposition = SetResponseHeaderLayer::overriding(CONTENT_DISPOSITION, disposition);
    let service = content_disposition
        .layer(cache.layer(ServeFile::new(&path).ignore_multi_range_requests(true)));

    let response = service
        .oneshot(request)
        .await
        .expect("ServeFile is infallible");
    let (parts, body) = response.into_parts();

    Ok(Response::from_parts(parts, Body::new(body)))
}
