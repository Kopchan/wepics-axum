pub mod v1;

use std::path::{Component, Path, PathBuf};

use axum::Router;
use axum::body::Body;
use axum::extract::Request;
use axum::http::HeaderValue;
use axum::http::header::CACHE_CONTROL;
use axum::http::{StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::get;
use tower_http::compression::CompressionLayer;
use tower_http::services::ServeDir;

use crate::controllers;
use crate::cors;
use crate::layers::static_cache::{StaticCompressionCache, compress_and_cache_static};
use crate::state::AppState;

/// Hashed build assets never change under the same URL, so they can be cached
/// forever; everything else in the shell is revalidated so an update is picked
/// up on the next load. `no-cache` still allows cheap `304 Not Modified`
/// revalidation via the `ETag`/`Last-Modified` headers.
async fn revalidate_static(req: Request, next: Next) -> Response {
    let path = req.uri().path().to_owned();
    let mut response = next.run(req).await;

    // API/media responses have their own policy. Errors and redirects must not
    // be cached as immutable; 304 keeps whatever the previous response had and
    // still benefits from the same header below.
    if response.status().is_client_error()
        || response.status().is_server_error()
        || path.starts_with("/api")
        || path.starts_with("/file")
        || path.starts_with("/thumb")
        || path.starts_with("/transc")
    {
        return response;
    }

    let is_immutable = path.starts_with("/assets/")
        || path.starts_with("/public/assets/")
        || path == "/favicon.ico"
        || path == "/public/favicon.ico";

    let cache_control = if is_immutable {
        HeaderValue::from_static("public, max-age=31536000, immutable")
    } else {
        HeaderValue::from_static("no-cache")
    };

    response.headers_mut().insert(CACHE_CONTROL, cache_control);
    response
}

/// Serve files from `site-override/` before the default `site/` tree.
///
/// The override tree is optional and usually small (a custom logo, CSS or
/// index shell); missing files fall through to the regular static stack.
async fn serve_site_override(
    axum::extract::State(override_dir): axum::extract::State<PathBuf>,
    req: Request,
    next: Next,
) -> Response {
    if req.method() != axum::http::Method::GET && req.method() != axum::http::Method::HEAD {
        return next.run(req).await;
    }
    let path = req.uri().path();
    let relative = path
        .strip_prefix("/public/")
        .or_else(|| path.strip_prefix("/public"))
        .unwrap_or(path)
        .trim_start_matches('/');
    if relative.is_empty() {
        return next.run(req).await;
    }
    let rel_path = Path::new(relative);
    if rel_path.components().any(|component| {
        matches!(
            component,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    }) {
        return next.run(req).await;
    }
    let candidate = override_dir.join(rel_path);
    if !candidate.is_file() {
        return next.run(req).await;
    }
    let Ok(bytes) = tokio::fs::read(&candidate).await else {
        return next.run(req).await;
    };
    let content_type = mime_guess::from_path(&candidate)
        .first_or_octet_stream()
        .to_string();
    let is_head = req.method() == axum::http::Method::HEAD;
    let len = bytes.len();
    let body = if is_head { Vec::new() } else { bytes };
    let mut response = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CONTENT_LENGTH, len)
        .body(Body::from(body))
        .unwrap()
        .into_response();
    response
        .headers_mut()
        .insert(header::CONTENT_LENGTH, HeaderValue::from(len));
    response
}

/// Caps concurrent REST API/preview/file handlers.
///
/// Local IPC handlers never pass through this middleware, so even when many
/// REST clients queue up, the desktop app keeps reserved runtime/DB capacity
/// and higher-priority preview slots.
async fn limit_rest(
    axum::extract::State(state): axum::extract::State<AppState>,
    req: Request,
    next: Next,
) -> Response {
    let permit = state.rest_gate().acquire_owned().await;
    match permit {
        Ok(_permit) => next.run(req).await,
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// Full application: static frontend, SPA/SSR pages, API, files and CORS.
pub fn app(state: AppState) -> Router {
    let site_dir = state.config.path.site.clone();
    let site_override = state.config.path.site_override.clone();
    let static_cache = StaticCompressionCache::from_config(&state.config);
    let spa = get(controllers::spa).with_state(state.clone());

    // `fallback` keeps the status of the SPA response (200), unlike
    // `not_found_service`, which would force every page to 404. User files
    // in `site-override/` take precedence over the default `site/` tree.
    let site_service = ServeDir::new(&site_dir).append_index_html_on_directories(false);
    let root_service = site_service.clone();
    let static_files = root_service.clone().fallback(spa);

    Router::new()
        .route("/", get(controllers::root_page))
        .route("/health", get(controllers::health))
        // Assets are referenced from the root (`/app.js`), but `/public/...`
        // is also served so the frontend can be addressed explicitly.
        .nest_service("/public", root_service)
        .nest(
            "/api/v1",
            v1::api::router().layer(middleware::from_fn_with_state(state.clone(), limit_rest)),
        )
        .nest(
            "/file/v1",
            v1::files::router().layer(middleware::from_fn_with_state(state.clone(), limit_rest)),
        )
        .nest(
            "/thumb/v1",
            v1::thumb::router().layer(middleware::from_fn_with_state(state.clone(), limit_rest)),
        )
        .nest(
            "/transc/v1",
            v1::transc::router().layer(middleware::from_fn_with_state(state.clone(), limit_rest)),
        )
        // OpenAPI JSON and the interactive Swagger UI.
        .merge(crate::openapi::swagger_ui())
        .fallback_service(static_files)
        .layer(middleware::from_fn_with_state(
            static_cache,
            compress_and_cache_static,
        ))
        .layer(middleware::from_fn_with_state(
            site_override,
            serve_site_override,
        ))
        .layer(cors::layer())
        .layer(middleware::from_fn(revalidate_static))
        // Text responses (JS/CSS/JSON/HTML) are compressed; images, media
        // ranges and SSE are skipped by the default predicate.
        .layer(CompressionLayer::new())
        .layer(middleware::from_fn(crate::logging::access::access_log))
        .with_state(state)
}
