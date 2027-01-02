//! HTTP access log.
//!
//! The event carries the client IP, the `Host` header, the usual browser
//! headers and `bytes_in`/`bytes_out`. Sizes include the request/response head
//! and the body; the response body is counted as it is actually streamed, so
//! compressed and streaming responses are not reported as zero.

use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll};
use std::time::Instant;

use axum::body::Body;
use axum::extract::{ConnectInfo, Request};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::middleware::Next;
use axum::response::Response;
use bytes::Buf;
use http_body::{Body as HttpBody, Frame, SizeHint};
use pin_project_lite::pin_project;
use tracing::info;

use super::redact_query;

/// Logs method, path, redacted query, status, sizes, duration, client IP,
/// host and the usual browser headers.
pub async fn access_log(req: Request, next: Next) -> Response {
    let peer = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|info| info.0.ip());
    let ip = client_ip(&req, peer);
    let host = request_host(&req);
    let method = req.method().clone();
    let path = req.uri().path().to_owned();
    let query = redact_query(req.uri().query().unwrap_or(""));
    let request_head = request_head_bytes(&req);
    let request_body = content_length(&req);
    let user_agent = header(&req, "user-agent");
    let referer = header(&req, "referer");
    let origin = header(&req, "origin");
    let started = Instant::now();

    let response = next.run(req).await;

    let status = response.status();
    let response_head = response_head_bytes(&response);
    let (parts, body) = response.into_parts();

    let body_bytes = Arc::new(AtomicU64::new(0));
    let record = AccessRecord {
        started,
        method,
        path,
        query,
        status,
        ip,
        host,
        user_agent,
        referer,
        origin,
        request_head,
        request_body,
        response_head,
    };
    let guard = LogGuard {
        bytes: body_bytes.clone(),
        record: Some(record),
    };
    let body = CountingBody {
        inner: body,
        bytes: body_bytes,
        guard,
    };

    Response::from_parts(parts, Body::new(body))
}

struct AccessRecord {
    started: Instant,
    method: Method,
    path: String,
    query: String,
    status: StatusCode,
    ip: String,
    host: String,
    user_agent: String,
    referer: String,
    origin: String,
    request_head: u64,
    request_body: u64,
    response_head: u64,
}

impl AccessRecord {
    fn finish(self, body_bytes: u64) {
        let bytes_in = self.request_head + self.request_body;
        let bytes_out = self.response_head + body_bytes;
        let duration_ms = self.started.elapsed().as_millis() as u64;

        info!(
            target: "wepics_server::access",
            method = %self.method,
            path = %self.path,
            query = %self.query,
            status = self.status.as_u16(),
            duration_ms,
            bytes_in,
            bytes_out,
            ip = %self.ip,
            host = %self.host,
            user_agent = %self.user_agent,
            referer = %self.referer,
            origin = %self.origin,
            "request"
        );
    }
}

struct LogGuard {
    bytes: Arc<AtomicU64>,
    record: Option<AccessRecord>,
}

impl LogGuard {
    fn finish(&mut self) {
        if let Some(record) = self.record.take() {
            record.finish(self.bytes.load(Ordering::Relaxed));
        }
    }
}

impl Drop for LogGuard {
    fn drop(&mut self) {
        self.finish();
    }
}

pin_project! {
    struct CountingBody {
        #[pin]
        inner: Body,
        bytes: Arc<AtomicU64>,
        guard: LogGuard,
    }
}

impl HttpBody for CountingBody {
    type Data = bytes::Bytes;
    type Error = axum::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        let this = self.project();

        match this.inner.poll_frame(cx) {
            Poll::Ready(Some(Ok(frame))) => {
                if let Some(data) = frame.data_ref() {
                    this.bytes
                        .fetch_add(data.remaining() as u64, Ordering::Relaxed);
                }
                Poll::Ready(Some(Ok(frame)))
            }
            Poll::Ready(Some(Err(err))) => {
                this.guard.finish();
                Poll::Ready(Some(Err(err)))
            }
            Poll::Ready(None) => {
                this.guard.finish();
                Poll::Ready(None)
            }
            Poll::Pending => Poll::Pending,
        }
    }

    fn is_end_stream(&self) -> bool {
        self.inner.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.inner.size_hint()
    }
}

fn request_head_bytes(req: &Request) -> u64 {
    let target_len = req
        .uri()
        .path_and_query()
        .map(|value| value.as_str().len())
        .unwrap_or(1);
    let total = req.method().as_str().len()
        + 1
        + target_len
        + 1
        + 8 // HTTP/1.1
        + 2
        + headers_bytes(req.headers());

    total as u64
}

fn response_head_bytes(response: &Response) -> u64 {
    let reason = response.status().canonical_reason().unwrap_or("");
    let total = 8 // HTTP/1.1
        + 1
        + 3
        + 1
        + reason.len()
        + 2
        + headers_bytes(response.headers());

    total as u64
}

fn headers_bytes(headers: &HeaderMap) -> usize {
    let mut total = 2;
    for (name, value) in headers {
        total += name.as_str().len() + 2 + value.as_bytes().len() + 2;
    }
    total
}

fn client_ip(req: &Request, peer: Option<IpAddr>) -> String {
    for name in ["x-forwarded-for", "x-real-ip", "cf-connecting-ip"] {
        if let Some(value) = req
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
        {
            let first = value.split(',').next().unwrap_or("").trim();
            if !first.is_empty() {
                return sanitize(first);
            }
        }
    }

    peer.map(|ip| ip.to_string())
        .unwrap_or_else(|| "-".to_string())
}

fn request_host(req: &Request) -> String {
    if let Some(value) = req
        .headers()
        .get("host")
        .and_then(|value| value.to_str().ok())
    {
        if let Ok(authority) = value.parse::<axum::http::uri::Authority>() {
            return authority.host().to_string();
        }
        return sanitize(value);
    }

    req.uri()
        .authority()
        .map(|authority| authority.host().to_string())
        .unwrap_or_else(|| "-".to_string())
}

fn header(req: &Request, name: &str) -> String {
    req.headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(sanitize)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "-".to_string())
}

fn content_length(req: &Request) -> u64 {
    req.headers()
        .get("content-length")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0)
}

fn sanitize(value: &str) -> String {
    value
        .chars()
        .map(|ch| match ch {
            '\t' | '\r' | '\n' => ' ',
            other => other,
        })
        .collect()
}
