//! `GET /transc/v1/{album}/{media}/{direction}{size}` — streaming video previews.
//!
//! FFmpeg encodes the first seconds of a video to a fragmented MP4 and the
//! response streams the process output as it is produced. The scale, frame
//! rate and audio rules mirror `/thumb/v1`: a fixed cap on one axis, 30 fps and
//! no audio.
//!
//! Transcodes are shared: every request for the same clip and size attaches to
//! one background job, and the finished clip is cached for later requests.

use std::pin::Pin;
use std::task::{Context, Poll};

use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, ReadBuf};
use tokio_stream::Stream;
use utoipa::ToSchema;

use crate::access::can_view_album;
use crate::auth::Viewer;
use crate::error::AppError;
use crate::helpers::thumb::parse_spec;
use crate::helpers::video::{TranscodeRequest, spawn_transcode, transcode_estimate};
use crate::models::MediaType;
use crate::resolvers::{resolve_album, resolve_media};
use crate::state::AppState;

use super::secure::{media_cache_control, original_redirect, verify_link};
use super::types::LinkQuery;

#[derive(Debug, Deserialize)]
pub struct TranscodeInfoQuery {
    /// Preview spec such as `w480` or `h240`.
    pub spec: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TranscodeInfoResponse {
    pub direction: String,
    pub size: u32,
    pub width: u32,
    pub height: u32,
    pub bitrate_kbps: u32,
}

/// `GET /api/v1/album/{hash}/media/{media}/transcode?spec=w480`.
#[utoipa::path(
    get,
    path = "/api/v1/album/{hash}/media/{media}/transcode",
    tag = "Previews",
    params(
        ("hash" = String, Path, description = "Album hash"),
        ("media" = String, Path, description = "Media hash"),
        ("spec" = String, Query, description = "Transcode spec: direction w or h plus a size, e.g. w480"),
    ),
    responses(
        (status = 200, description = "Target preview dimensions and bitrate for the selected encoder", body = TranscodeInfoResponse),
        (status = 400, description = "Invalid transcode spec", body = String, content_type = "text/plain"),
        (status = 403, description = "No access to this album", body = String, content_type = "text/plain"),
        (status = 404, description = "Album or media not found", body = String, content_type = "text/plain"),
        (status = 501, description = "Transcoding or encoder unavailable", body = String, content_type = "text/plain"),
    )
)]
pub async fn get_transcode_info(
    State(state): State<AppState>,
    Path((album_hash, media_hash)): Path<(String, String)>,
    Query(query): Query<TranscodeInfoQuery>,
    viewer: Viewer,
) -> Result<Json<TranscodeInfoResponse>, AppError> {
    if !state.config.preview.transcode.enabled {
        return Err(AppError::NotImplemented(
            "video transcoding is disabled by preview.transcode.enabled".into(),
        ));
    }

    let (direction, size) = parse_spec(&query.spec, &state.config.preview.sizes)?;
    if !matches!(direction, 'w' | 'h') {
        return Err(AppError::BadRequest(
            "transcode direction must be w or h".into(),
        ));
    }

    let album = resolve_album(&state, &album_hash).await?;
    if !can_view_album(&state.db, &viewer, album.id).await? {
        return Err(AppError::Forbidden("no access to this album".into()));
    }
    let media = resolve_media(&state, &album, &media_hash).await?;
    if media.hidden && !viewer.is_admin() {
        return Err(AppError::NotFound);
    }
    if !matches!(media.r#type, MediaType::Video | MediaType::Animated) {
        return Err(AppError::BadRequest(
            "transcodes are only available for videos and animations".into(),
        ));
    }
    let Some(encoder) = state.capabilities.encoder else {
        return Err(AppError::NotImplemented(
            "no H.264 encoder is available for video previews".into(),
        ));
    };
    if !state.capabilities.ffmpeg {
        return Err(AppError::NotImplemented(
            "ffmpeg is unavailable for video previews".into(),
        ));
    }

    let (width, height, bitrate_kbps) =
        transcode_estimate(encoder, direction, size, media.width, media.height);
    Ok(Json(TranscodeInfoResponse {
        direction: direction.to_string(),
        size,
        width,
        height,
        bitrate_kbps,
    }))
}

/// `GET /transc/v1/{album_hash}/{media_hash}/{spec}?sign=&exp=`.
#[utoipa::path(
    get,
    path = "/transc/v1/{album_hash}/{media_hash}/{spec}",
    tag = "Previews",
    params(
        ("album_hash" = String, Path, description = "Album hash"),
        ("media_hash" = String, Path, description = "Media hash"),
        ("spec" = String, Path, description = "Transcode spec: direction w or h plus a size, e.g. w720"),
        ("sign" = Option<String>, Query, description = "Signed link token"),
        ("exp" = Option<i64>, Query, description = "Link expiry as a Unix timestamp"),
    ),
    responses(
        (status = 200, description = "Fragmented MP4 preview stream", body = String, content_type = "video/mp4"),
        (status = 302, description = "Transcoding unavailable: redirect to the original file"),
        (status = 400, description = "Invalid transcode spec", body = String, content_type = "text/plain"),
        (status = 403, description = "Invalid or expired signature", body = String, content_type = "text/plain"),
        (status = 404, description = "Album, media or file not found", body = String, content_type = "text/plain"),
        (status = 501, description = "Transcoding is disabled", body = String, content_type = "text/plain"),
    )
)]
pub async fn get_transcode(
    State(state): State<AppState>,
    Path((album_hash, media_hash, spec)): Path<(String, String, String)>,
    Query(query): Query<LinkQuery>,
    viewer: Viewer,
) -> Result<Response, AppError> {
    // The feature switch is checked before touching the file: an operator who
    // turned transcoding off gets a clear 501 instead of a redirect or a 404.
    if !state.config.preview.transcode.enabled {
        return Err(AppError::NotImplemented(
            "video transcoding is disabled by preview.transcode.enabled".into(),
        ));
    }

    let exp = verify_link(&state, &album_hash, &media_hash, &query)?;

    let (direction, size) = parse_spec(&spec, &state.config.preview.sizes)?;
    if !matches!(direction, 'w' | 'h') {
        return Err(AppError::BadRequest(
            "transcode direction must be w or h".into(),
        ));
    }

    let album = resolve_album(&state, &album_hash).await?;
    if !can_view_album(&state.db, &viewer, album.id).await? {
        return Err(AppError::Forbidden("no access to this album".into()));
    }
    let media = resolve_media(&state, &album, &media_hash).await?;
    if media.hidden && !viewer.is_admin() {
        return Err(AppError::NotFound);
    }
    if !matches!(media.r#type, MediaType::Video | MediaType::Animated) {
        return Err(AppError::BadRequest(
            "transcodes are only available for videos and animations".into(),
        ));
    }

    let source = state
        .media_path(&album, &media)
        .await
        .ok_or(AppError::NotFound)?;
    if !tokio::fs::metadata(&source).await?.is_file() {
        return Err(AppError::NotFound);
    }

    // Without FFmpeg, or without an H.264 encoder, the server cannot produce
    // an MP4. Redirect to the original file instead of failing the viewer.
    let Some(encoder) = state.capabilities.encoder else {
        return Ok(original_redirect(&album_hash, &media_hash, &query, exp));
    };
    if !state.capabilities.ffmpeg {
        return Ok(original_redirect(&album_hash, &media_hash, &query, exp));
    }

    let seconds = state.config.preview.transcode.seconds;
    let variant_dir = state
        .config
        .transcode_dir()
        .join(format!("{direction}{size}"))
        .join(format!("{seconds}s"));
    let cached_path = variant_dir.join(format!("{}.mp4", media.hash));
    let cache_key = format!("{direction}{size}/{seconds}s/{}", media.hash);

    // 1. Если уже закэшировано на диске — отдаём сразу
    if let Ok(file) = tokio::fs::File::open(&cached_path).await {
        let usable = file
            .metadata()
            .await
            .map(|metadata| metadata.len() > 0)
            .unwrap_or(false);
        if usable {
            return Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "video/mp4")
                .header(header::CACHE_CONTROL, media_cache_control(exp))
                .body(Body::from_stream(FileStream { file }))
                .map_err(|err| AppError::Internal(err.to_string()));
        }
    }

    // 2. Иначе запускаем/подключаемся к общему процессу в TranscodeHub
    let ffmpeg_bin = state.config.tools.ffmpeg.clone();
    let source_width = media.width;
    let source_height = media.height;
    let threads = state.config.preview.scheduler.effective_ffmpeg_threads();
    let stream = state
        .transcode_hub()
        .subscribe(cache_key, variant_dir, cached_path, move || {
            spawn_transcode(
                &ffmpeg_bin,
                &TranscodeRequest {
                    source: &source,
                    direction,
                    size,
                    source_width,
                    source_height,
                    seconds,
                    encoder,
                    threads,
                },
            )
        });

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "video/mp4")
        .header(header::CACHE_CONTROL, media_cache_control(exp))
        .body(Body::from_stream(stream))
        .map_err(|err| AppError::Internal(err.to_string()))
}

struct FileStream {
    file: tokio::fs::File,
}

impl Stream for FileStream {
    type Item = Result<Bytes, std::io::Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let mut buffer = [0_u8; 64 * 1024];
        let mut read = ReadBuf::new(&mut buffer);

        match Pin::new(&mut self.file).poll_read(cx, &mut read) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Err(err)) => Poll::Ready(Some(Err(err))),
            Poll::Ready(Ok(())) => {
                let filled = read.filled();
                if filled.is_empty() {
                    Poll::Ready(None)
                } else {
                    Poll::Ready(Some(Ok(Bytes::copy_from_slice(filled))))
                }
            }
        }
    }
}
