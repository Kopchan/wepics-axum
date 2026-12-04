//! HTTP access log.
//!
//! Every request produces one `INFO` event with the logical `access` target, so
//! it is routed to `log.modules.access.sinks` (by default `access_file`) and
//! never mixed into the general application log.

use std::time::Instant;

use axum::extract::Request;
use axum::http::header::CONTENT_LENGTH;
use axum::middleware::Next;
use axum::response::Response;
use tracing::info;

use super::redact_query;

/// Logs method, path, redacted query, status, duration and body size.
pub async fn access_log(req: Request, next: Next) -> Response {
    let method = req.method().clone();
    let path = req.uri().path().to_owned();
    let query = redact_query(req.uri().query().unwrap_or(""));
    let started = Instant::now();

    let response = next.run(req).await;

    let duration_ms = started.elapsed().as_millis() as u64;
    let status = response.status().as_u16();
    let bytes = response
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0);

    info!(
        target: "wepics_server::access",
        method = %method,
        path = %path,
        query = %query,
        status,
        duration_ms,
        bytes,
        "request"
    );

    response
}
