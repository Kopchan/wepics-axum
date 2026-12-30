//! Local IPC bridge for the desktop app.
//!
//! Windows: a named pipe (`\\.\pipe\wepics-server-<http_port>`).
//! Unix: a domain socket under the server runtime directory.
//!
//! The protocol lives in `wepics-protocol`: newline-delimited JSON envelopes
//! carrying a version and request id. Connections are local-only and same-user
//! (Unix socket `0600`, Windows named pipe restricted to the current user) and
//! act with local owner privileges. The HTTP API and its auth/ACL rules are
//! unchanged.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;

use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::watch;
use wepics_protocol::{
    AlbumParams, FilePathInfo, MediaMenuInfo, MediaParams, Method, PingInfo, RatingInfo, Request,
    Response, TagInfo, ThumbPathInfo, TranscodeEstimateInfo, TranscodePathInfo,
};

use crate::auth::Viewer;
use crate::config::LibraryMode;
use crate::controllers::v1::media::MediaPatch;
use crate::controllers::v1::types::{AlbumItem, AlbumQuery, MediaItem, MediaListQuery};
use crate::error::AppError;
use crate::helpers::process::spawn_preview_thread;
use crate::helpers::thumb::{NO_COVER, parse_spec, render, render_cover};
use crate::hubs::{PreviewClass, PreviewOrigin};
use crate::models::{Media, MediaType};
use crate::resolvers::{resolve_album, resolve_media};
use crate::state::AppState;

struct EndpointInfo {
    http_port: u16,
    https_port: u16,
    media: String,
    cache: String,
    runtime: String,
    library_mode: String,
    modes: Vec<String>,
}

impl EndpointInfo {
    fn from_state(state: &AppState, http_port: u16, https_port: u16) -> Self {
        let mode = match state.config.media.mode {
            LibraryMode::Library => "library",
            LibraryMode::Legacy => "legacy",
        };
        Self {
            http_port,
            https_port,
            media: state.config.path.media.to_string_lossy().into_owned(),
            cache: state.config.path.cache.to_string_lossy().into_owned(),
            runtime: state.config.path.runtime.to_string_lossy().into_owned(),
            library_mode: mode.to_string(),
            modes: state
                .config
                .serve
                .modes
                .names()
                .into_iter()
                .map(str::to_string)
                .collect(),
        }
    }
}

/// Binds the local IPC endpoint and starts its accept loop. Returns the
/// endpoint name/path for diagnostics. Failures are non-fatal for the HTTP
/// server; callers log them and continue.
pub async fn start(
    state: AppState,
    http_port: u16,
    https_port: u16,
    shutdown: watch::Receiver<bool>,
) -> Result<String, Box<dyn std::error::Error>> {
    let runtime_dir = state.config.path.runtime.clone();
    tokio::fs::create_dir_all(&runtime_dir).await?;
    let endpoint = std::env::var(wepics_protocol::ENDPOINT_ENV)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| wepics_protocol::endpoint_for_port(http_port, Some(&runtime_dir)));
    let info = Arc::new(EndpointInfo::from_state(&state, http_port, https_port));

    #[cfg(windows)]
    {
        serve_named_pipe(endpoint.clone(), state, info, shutdown).await?;
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let path = PathBuf::from(&endpoint);
        if tokio::fs::try_exists(&path).await.unwrap_or(false) {
            if tokio::net::UnixStream::connect(&path).await.is_ok() {
                return Err(format!("IPC socket `{}` is already in use", path.display()).into());
            }
            let _ = tokio::fs::remove_file(&path).await;
        }
        let listener = tokio::net::UnixListener::bind(&path)?;
        if let Ok(meta) = std::fs::metadata(&path) {
            let mut perms = meta.permissions();
            perms.set_mode(0o600);
            let _ = std::fs::set_permissions(&path, perms);
        }
        let cleanup_path = path.clone();
        tokio::spawn(async move {
            serve_unix(listener, state, info, shutdown).await;
            let _ = tokio::fs::remove_file(cleanup_path).await;
        });
    }

    Ok(endpoint)
}

fn error_response(id: Option<u64>, err: AppError) -> Response {
    let (code, status, message) = match err {
        AppError::NotFound => ("not_found", 404, "not found".to_string()),
        AppError::BadRequest(message) => ("bad_request", 400, message),
        AppError::Conflict(message) => ("conflict", 409, message),
        AppError::TooManyRequests(message) => ("too_many_requests", 429, message),
        AppError::Unauthorized(message) => ("unauthorized", 401, message),
        AppError::Forbidden(message) => ("forbidden", 403, message),
        AppError::LinkExpired => ("link_expired", 403, "media link expired".to_string()),
        AppError::Validation(errors) => ("validation", 422, format!("{errors:?}")),
        AppError::NotImplemented(message) => ("not_implemented", 501, message),
        AppError::Internal(message) => ("internal", 500, message),
        AppError::Database(err) => ("internal", 500, format!("database error: {err}")),
        AppError::Io(err) => ("internal", 500, format!("io error: {err}")),
    };
    Response::err(id, code, status, message)
}

async fn handle_request(state: &AppState, info: &EndpointInfo, request: Request) -> Response {
    let id = request.id;
    if request.v != wepics_protocol::PROTOCOL_VERSION {
        return Response::err(
            id,
            "unsupported_version",
            400,
            format!(
                "unsupported protocol version {} (expected {})",
                request.v,
                wepics_protocol::PROTOCOL_VERSION
            ),
        );
    }
    match dispatch(state, info, request.request).await {
        Ok(response) => Response { id, ..response },
        Err(err) => error_response(id, err),
    }
}

fn album_query(params: AlbumParams) -> AlbumQuery {
    AlbumQuery {
        msort: params.msort,
        asort: params.asort,
        mlimit: params.mlimit,
        alimit: params.alimit,
        mnest: params.mnest,
        mtype: params.mtype,
        mtag: params.mtag,
        mrating: params.mrating,
        mfilter: params.mfilter,
        mexclude: params.mexclude,
        ancests: params.ancests,
        page: params.page,
        limit: params.limit,
    }
}

fn media_query(params: MediaParams) -> MediaListQuery {
    MediaListQuery {
        page: params.page,
        limit: params.limit,
        sort: params.sort,
        media_type: params.media_type,
        nest: params.nest,
        tag: params.tag,
        rating: params.rating,
        filter: params.filter,
        exclude: params.exclude,
        created_after: params.created_after,
        created_before: params.created_before,
        offset: params.offset,
        show_hidden: params.show_hidden,
    }
}

async fn rating_items(state: &AppState) -> Result<Vec<RatingInfo>, AppError> {
    let ratings = sqlx::query_as::<_, crate::models::AgeRating>(
        "SELECT id, code, name, description, color, level, preset, created_at, updated_at \
         FROM age_ratings ORDER BY level, id",
    )
    .fetch_all(&state.db)
    .await?;
    Ok(ratings
        .into_iter()
        .map(|rating| RatingInfo {
            id: rating.id,
            code: rating.code,
            name: rating.name,
            description: rating.description,
            color: rating.color,
            level: rating.level,
            preset: match rating.preset {
                crate::models::RatingPreset::Show => "show",
                crate::models::RatingPreset::Blur => "blur",
                crate::models::RatingPreset::Hide => "hide",
            }
            .to_string(),
        })
        .collect())
}

async fn media_menu_info(
    state: &AppState,
    viewer: &Viewer,
    album: &str,
    media: &str,
) -> Result<MediaMenuInfo, AppError> {
    let attached =
        crate::controllers::v1::tags::media_tag_items(state, album, media, viewer).await?;
    let tags = crate::controllers::v1::tags::list_tag_items(state, viewer, None, 200).await?;
    let recent = crate::controllers::v1::tags::recent_tag_items(state, viewer, 5).await?;
    let ratings = rating_items(state).await?;
    Ok(MediaMenuInfo {
        attached: attached.into_iter().map(|tag| tag.name).collect(),
        tags: tags
            .into_iter()
            .map(|tag| TagInfo {
                id: tag.id,
                name: tag.name,
                category: tag.category,
                state: tag.state,
            })
            .collect(),
        recent: recent
            .into_iter()
            .map(|tag| TagInfo {
                id: tag.id,
                name: tag.name,
                category: tag.category,
                state: tag.state,
            })
            .collect(),
        ratings,
    })
}

async fn dispatch(
    state: &AppState,
    info: &EndpointInfo,
    method: Method,
) -> Result<Response, AppError> {
    let owner = Viewer::local_owner();
    let value = match method {
        Method::Ping => serde_json::to_value(PingInfo {
            version: env!("CARGO_PKG_VERSION").to_string(),
            pid: std::process::id(),
            http_port: info.http_port,
            https_port: info.https_port,
            media: info.media.clone(),
            cache: info.cache.clone(),
            runtime: info.runtime.clone(),
            library_mode: info.library_mode.clone(),
            modes: info.modes.clone(),
        }),
        Method::AlbumGet { hash, params } => {
            let mut item = crate::controllers::v1::album::get_album_item(
                state,
                &hash,
                album_query(params),
                &owner,
            )
            .await?;
            let mut cache = HashMap::new();
            apply_full_album_paths(state, &mut item, &mut cache).await;
            serde_json::to_value(item)
        }
        Method::AlbumChildren { hash, params } => {
            let mut page = crate::controllers::v1::album::list_children_page(
                state,
                &hash,
                album_query(params),
                &owner,
            )
            .await?;
            let mut cache = HashMap::new();
            for item in &mut page.items {
                Box::pin(apply_full_album_paths(state, item, &mut cache)).await;
            }
            serde_json::to_value(page)
        }
        Method::AlbumMedia { hash, params } => {
            let mut page = crate::controllers::v1::media::list_media_page(
                state,
                &hash,
                media_query(params),
                &owner,
            )
            .await?;
            let mut cache = HashMap::new();
            apply_full_media_paths(state, &mut page.items, &mut cache).await;
            serde_json::to_value(page)
        }
        Method::AlbumResolve { query } => {
            let item =
                crate::controllers::v1::album::resolve_album_lookup(state, &query, &owner).await?;
            serde_json::to_value(item)
        }
        Method::MediaGet { album, media } => {
            let mut item =
                crate::controllers::v1::media::get_media_item(state, &album, &media, &owner)
                    .await?;
            let mut cache = HashMap::new();
            apply_full_media_paths(state, std::slice::from_mut(&mut item), &mut cache).await;
            serde_json::to_value(item)
        }
        Method::ThumbPath { album, media, spec } => {
            serde_json::to_value(thumb_path(state, &album, &media, &spec).await?)
        }
        Method::FilePath { album, media } => {
            serde_json::to_value(file_path(state, &album, &media).await?)
        }
        Method::TranscodePath { album, media, spec } => {
            serde_json::to_value(transcode_path(state, &album, &media, &spec).await?)
        }
        Method::TranscodeInfo { album, media, spec } => {
            serde_json::to_value(transcode_info(state, &album, &media, &spec).await?)
        }
        Method::IndexStatus => serde_json::to_value(state.index_hub().status()),
        Method::IndexStart {
            hash,
            nested,
            force,
        } => {
            let album = resolve_album(state, &hash).await?;
            if !crate::access::can_view_album(&state.db, &owner, album.id).await? {
                return Err(AppError::Forbidden("no access to this album".into()));
            }
            let status = crate::indexer::start(
                state,
                &album,
                crate::indexer::IndexOptions { force, nested },
            );
            serde_json::to_value(serde_json::json!({ "sync": status.as_str() }))
        }
        Method::Ratings => serde_json::to_value(rating_items(state).await?),
        Method::MediaMenu { album, media } => {
            serde_json::to_value(media_menu_info(state, &owner, &album, &media).await?)
        }
        Method::MediaTagSet {
            album,
            media,
            tag,
            attached,
        } => {
            if attached {
                crate::controllers::v1::tags::attach_media_tag_name(
                    state, &album, &media, &tag, &owner,
                )
                .await?;
            } else {
                crate::controllers::v1::tags::detach_media_tag_name(
                    state, &album, &media, &tag, &owner,
                )
                .await?;
            }
            serde_json::to_value(media_menu_info(state, &owner, &album, &media).await?)
        }
        Method::MediaUpdate {
            album,
            media,
            hidden,
            rating_level,
            clear_rating,
        } => {
            let patch = MediaPatch {
                hidden,
                rating_level: if clear_rating {
                    Some(None)
                } else {
                    rating_level.map(Some)
                },
            };
            let item = crate::controllers::v1::media::update_media_item(
                state, &album, &media, &owner, patch,
            )
            .await?;
            serde_json::to_value(item)
        }
    };
    let result = value.map_err(|err| AppError::Internal(format!("serialize response: {err}")))?;
    Ok(Response {
        v: wepics_protocol::PROTOCOL_VERSION,
        id: None,
        ok: true,
        result: Some(result),
        error: None,
    })
}

async fn full_album_dir(
    state: &AppState,
    album_hash: &str,
    cache: &mut HashMap<String, Option<String>>,
) -> Option<String> {
    if let Some(found) = cache.get(album_hash) {
        return found.clone();
    }
    let path = match resolve_album(state, album_hash).await {
        Ok(album) => state
            .album_dir(&album)
            .await
            .map(|dir| dir.to_string_lossy().into_owned()),
        Err(_) => None,
    };
    cache.insert(album_hash.to_string(), path.clone());
    path
}

async fn apply_full_album_paths(
    state: &AppState,
    item: &mut AlbumItem,
    cache: &mut HashMap<String, Option<String>>,
) {
    item.path = full_album_dir(state, &item.hash, cache).await;
    if let Some(ancestors) = &mut item.ancestors {
        for ancestor in ancestors {
            Box::pin(apply_full_album_paths(state, ancestor, cache)).await;
        }
    }
    if let Some(children) = &mut item.children {
        for child in children {
            Box::pin(apply_full_album_paths(state, child, cache)).await;
        }
    }
    if let Some(media) = &mut item.media {
        apply_full_media_paths(state, media, cache).await;
    }
}

async fn apply_full_media_paths(
    state: &AppState,
    items: &mut [MediaItem],
    cache: &mut HashMap<String, Option<String>>,
) {
    for item in items {
        if let Some(album) = &mut item.album {
            album.path = full_album_dir(state, &album.hash, cache).await;
        }
    }
}

async fn resolve_local_media(
    state: &AppState,
    album_hash: &str,
    media_hash: &str,
) -> Result<(crate::models::Album, Media, PathBuf), AppError> {
    let album = resolve_album(state, album_hash).await?;
    let media = resolve_media(state, &album, media_hash).await?;
    let source = state
        .media_path(&album, &media)
        .await
        .ok_or(AppError::NotFound)?;
    if !is_file(&source).await {
        return Err(AppError::NotFound);
    }
    Ok((album, media, source))
}

async fn file_path(
    state: &AppState,
    album_hash: &str,
    media_hash: &str,
) -> Result<FilePathInfo, AppError> {
    let (_album, _media, source) = resolve_local_media(state, album_hash, media_hash).await?;
    Ok(FilePathInfo {
        path: source.to_string_lossy().into_owned(),
    })
}

async fn thumb_path(
    state: &AppState,
    album_hash: &str,
    media_hash: &str,
    spec: &str,
) -> Result<ThumbPathInfo, AppError> {
    let (direction, size) = parse_spec(spec, &state.config.preview.sizes)?;
    let (_album, media, source) = resolve_local_media(state, album_hash, media_hash).await?;
    if !matches!(
        media.r#type,
        MediaType::Image
            | MediaType::Animated
            | MediaType::Vector
            | MediaType::Video
            | MediaType::Audio
    ) {
        return Err(AppError::BadRequest(
            "previews are only available for images, videos and audio".into(),
        ));
    }

    let cache_path = state
        .thumb_dir()
        .join(format!("{direction}{size}"))
        .join(format!("{}.webp", media.hash));
    if !is_file(&cache_path).await {
        if !state.capabilities.vips {
            return Err(AppError::NotImplemented(
                "libvips is unavailable and no preview is cached".into(),
            ));
        }
        let render_source = match media.r#type {
            MediaType::Video | MediaType::Animated => {
                match ensure_frame(state, source.clone(), &media).await {
                    Ok(frame) => frame,
                    Err(err) if media.r#type == MediaType::Video => {
                        return Err(AppError::Internal(err));
                    }
                    Err(_) => source,
                }
            }
            _ => source,
        };
        let key = format!("{direction}{size}/{}", media.hash);
        let target = cache_path.clone();
        let width = media.width;
        let height = media.height;
        let media_type = media.r#type;
        state
            .thumb_hub()
            .get_or_generate_priority(
                PreviewClass::Image,
                PreviewOrigin::Local,
                key,
                move || async move {
                    if is_file(&target).await {
                        return Ok(Vec::new());
                    }
                    let source = render_source;
                    let bytes = spawn_preview_thread("thumb", move || match media_type {
                        MediaType::Audio => render_cover(&source, direction, size),
                        _ => render(&source, direction, size, width, height),
                    })
                    .await
                    .map_err(|err| format!("thumbnail worker failed: {err}"))??;
                    write_atomic(&target, &bytes).await?;
                    Ok(bytes)
                },
            )
            .await
            .map_err(|err| {
                if err == NO_COVER {
                    AppError::NotFound
                } else {
                    AppError::Internal(err)
                }
            })?;
    }
    Ok(ThumbPathInfo {
        path: cache_path.to_string_lossy().into_owned(),
        direction: direction.to_string(),
        size,
    })
}

async fn transcode_path(
    state: &AppState,
    album_hash: &str,
    media_hash: &str,
    spec: &str,
) -> Result<TranscodePathInfo, AppError> {
    if !state.config.preview.transcode.enabled {
        return Err(AppError::NotImplemented(
            "video transcoding is disabled by preview.transcode.enabled".into(),
        ));
    }
    let (direction, size) = parse_spec(spec, &state.config.preview.sizes)?;
    if !matches!(direction, 'w' | 'h') {
        return Err(AppError::BadRequest(
            "transcode direction must be w or h".into(),
        ));
    }
    let (_album, media, _source) = resolve_local_media(state, album_hash, media_hash).await?;
    if !matches!(media.r#type, MediaType::Video | MediaType::Animated) {
        return Err(AppError::BadRequest(
            "transcodes are only available for videos and animations".into(),
        ));
    }
    let seconds = state.config.preview.transcode.seconds;
    let cached_path = state
        .config
        .transcode_dir()
        .join(format!("{direction}{size}"))
        .join(format!("{seconds}s"))
        .join(format!("{}.mp4", media.hash));
    let usable = tokio::fs::metadata(&cached_path)
        .await
        .map(|meta| meta.is_file() && meta.len() > 0)
        .unwrap_or(false);
    if !usable {
        use tokio_stream::StreamExt;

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
        let (album, media, source) = resolve_local_media(state, album_hash, media_hash).await?;
        let _ = album;
        let ffmpeg_bin = state.config.tools.ffmpeg.clone();
        let variant_dir = cached_path
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| state.config.transcode_dir());
        let cache_key = format!("{direction}{size}/{seconds}s/{}", media.hash);
        let target = cached_path.clone();
        let source_width = media.width;
        let source_height = media.height;
        let threads = state.config.preview.scheduler.effective_ffmpeg_threads();
        let mut stream = state.transcode_hub().subscribe_with_origin(
            cache_key,
            variant_dir,
            cached_path.clone(),
            PreviewOrigin::Local,
            move || {
                crate::helpers::video::spawn_transcode(
                    &ffmpeg_bin,
                    &crate::helpers::video::TranscodeRequest {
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
            },
        );
        while let Some(chunk) = stream.next().await {
            chunk.map_err(|err| AppError::Internal(format!("transcode stream: {err}")))?;
        }
        let usable = tokio::fs::metadata(&target)
            .await
            .map(|meta| meta.is_file() && meta.len() > 0)
            .unwrap_or(false);
        if !usable {
            return Err(AppError::Internal(
                "video transcode finished without a cached file".into(),
            ));
        }
    }
    Ok(TranscodePathInfo {
        path: cached_path.to_string_lossy().into_owned(),
        direction: direction.to_string(),
        size,
    })
}

async fn transcode_info(
    state: &AppState,
    album_hash: &str,
    media_hash: &str,
    spec: &str,
) -> Result<TranscodeEstimateInfo, AppError> {
    if !state.config.preview.transcode.enabled {
        return Err(AppError::NotImplemented(
            "video transcoding is disabled by preview.transcode.enabled".into(),
        ));
    }
    let (direction, size) = parse_spec(spec, &state.config.preview.sizes)?;
    if !matches!(direction, 'w' | 'h') {
        return Err(AppError::BadRequest(
            "transcode direction must be w or h".into(),
        ));
    }
    let (_album, media, _source) = resolve_local_media(state, album_hash, media_hash).await?;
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
    let (width, height, bitrate_kbps) = crate::helpers::video::transcode_estimate(
        encoder,
        direction,
        size,
        media.width,
        media.height,
    );
    Ok(TranscodeEstimateInfo {
        direction: direction.to_string(),
        size,
        width,
        height,
        bitrate_kbps,
    })
}

async fn ensure_frame(state: &AppState, source: PathBuf, media: &Media) -> Result<PathBuf, String> {
    let frame = state.frame_path(&media.hash);
    if is_file(&frame).await {
        return Ok(frame);
    }
    if !state.capabilities.ffmpeg {
        return Err("ffmpeg is unavailable and no frame is cached".to_string());
    }
    let key = format!("frame/{}", media.hash);
    let target = frame.clone();
    let ffmpeg = state.config.tools.ffmpeg.clone();
    let duration = media.duration_sec;
    let threads = state.config.preview.scheduler.effective_ffmpeg_threads();
    state
        .thumb_hub()
        .get_or_generate_priority(
            PreviewClass::VideoFrame,
            PreviewOrigin::Local,
            key,
            move || async move {
                if is_file(&target).await {
                    return Ok(Vec::new());
                }
                let bytes = spawn_preview_thread("frame", move || {
                    crate::helpers::video::extract_frame(&ffmpeg, &source, duration, threads)
                })
                .await
                .map_err(|err| format!("frame worker failed: {err}"))??;
                write_atomic(&target, &bytes).await?;
                Ok(bytes)
            },
        )
        .await
        .map_err(|err| format!("cannot cache a frame: {err}"))?;
    Ok(frame)
}

async fn is_file(path: &std::path::Path) -> bool {
    tokio::fs::metadata(path)
        .await
        .map(|meta| meta.is_file())
        .unwrap_or(false)
}

async fn write_atomic(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|err| format!("cannot create `{}`: {err}", parent.display()))?;
    }
    let temporary = path.with_extension("tmp");
    tokio::fs::write(&temporary, bytes)
        .await
        .map_err(|err| format!("cannot write `{}`: {err}", temporary.display()))?;
    tokio::fs::rename(&temporary, path)
        .await
        .map_err(|err| format!("cannot move `{}` into place: {err}", temporary.display()))
}

async fn handle_stream<S>(stream: S, state: AppState, info: Arc<EndpointInfo>)
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let (reader, mut writer) = tokio::io::split(stream);
    let mut lines = BufReader::new(reader).lines();
    let mut pending: VecDeque<String> = VecDeque::new();
    let mut read_closed = false;

    loop {
        let line = if let Some(line) = pending.pop_front() {
            line
        } else if read_closed {
            break;
        } else {
            match lines.next_line().await {
                Ok(Some(line)) => line,
                Ok(None) | Err(_) => break,
            }
        };
        if line.trim().is_empty() {
            continue;
        }

        let response = match serde_json::from_str::<Request>(&line) {
            Err(err) => Response::err(
                None,
                "invalid_request",
                400,
                format!("invalid IPC request: {err}"),
            ),
            Ok(request) => {
                let request_future = handle_request(&state, &info, request);
                tokio::pin!(request_future);
                let mut completed = None;
                let mut disconnected = false;

                // Keep watching the connection while the handler runs. A
                // client that closes its end must drop the handler future so
                // queued preview jobs lose their last subscriber and are
                // cancelled before consuming CPU/FFmpeg.
                while completed.is_none() {
                    tokio::select! {
                        response = &mut request_future => completed = Some(response),
                        next = lines.next_line(), if !read_closed => {
                            match next {
                                Ok(Some(extra)) => pending.push_back(extra),
                                Ok(None) | Err(_) => {
                                    read_closed = true;
                                    disconnected = true;
                                    break;
                                }
                            }
                        }
                    }
                }

                if disconnected {
                    tracing::debug!(
                        target: "wepics_server::ipc",
                        "IPC client disconnected; request cancelled"
                    );
                    break;
                }

                completed.expect("request completed or the connection was closed")
            }
        };

        let Ok(mut encoded) = serde_json::to_string(&response) else {
            break;
        };
        encoded.push('\n');
        if writer.write_all(encoded.as_bytes()).await.is_err() || writer.flush().await.is_err() {
            break;
        }
    }
}

async fn wait_shutdown(shutdown: &mut watch::Receiver<bool>) {
    if *shutdown.borrow() {
        return;
    }
    while shutdown.changed().await.is_ok() {
        if *shutdown.borrow() {
            return;
        }
    }
}

#[cfg(windows)]
mod win_pipe {
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr;

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, LocalFree};
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
        SDDL_REVISION_1,
    };
    use windows_sys::Win32::Security::{
        GetTokenInformation, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    pub struct PipeSecurity {
        sa: SECURITY_ATTRIBUTES,
        descriptor: *mut c_void,
        sid_text: *mut u16,
        token: HANDLE,
    }

    unsafe impl Send for PipeSecurity {}

    impl PipeSecurity {
        pub fn current_user() -> Result<Self, String> {
            let mut token: HANDLE = ptr::null_mut();
            if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
                return Err("OpenProcessToken failed".into());
            }
            let mut needed = 0u32;
            unsafe {
                GetTokenInformation(token, TokenUser, ptr::null_mut(), 0, &mut needed);
            }
            if needed == 0 {
                unsafe { CloseHandle(token) };
                return Err("GetTokenInformation failed".into());
            }
            let mut buffer = vec![0u8; needed as usize];
            if unsafe {
                GetTokenInformation(
                    token,
                    TokenUser,
                    buffer.as_mut_ptr().cast(),
                    needed,
                    &mut needed,
                )
            } == 0
            {
                unsafe { CloseHandle(token) };
                return Err("GetTokenInformation failed".into());
            }
            let user = unsafe { &*(buffer.as_ptr() as *const TOKEN_USER) };
            let mut sid_text: *mut u16 = ptr::null_mut();
            if unsafe { ConvertSidToStringSidW(user.User.Sid, &mut sid_text) } == 0 {
                unsafe { CloseHandle(token) };
                return Err("ConvertSidToStringSidW failed".into());
            }
            let sid = unsafe {
                let mut len = 0usize;
                while *sid_text.add(len) != 0 {
                    len += 1;
                }
                String::from_utf16_lossy(std::slice::from_raw_parts(sid_text, len))
            };
            let sddl = format!("D:P(A;;GA;;;{sid})(A;;GA;;;SY)");
            let sddl_wide: Vec<u16> = sddl.encode_utf16().chain(std::iter::once(0)).collect();
            let mut descriptor: *mut c_void = ptr::null_mut();
            if unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    sddl_wide.as_ptr(),
                    SDDL_REVISION_1 as u32,
                    &mut descriptor,
                    ptr::null_mut(),
                )
            } == 0
            {
                unsafe {
                    LocalFree(sid_text as *mut c_void);
                    CloseHandle(token);
                }
                return Err("ConvertStringSecurityDescriptorToSecurityDescriptorW failed".into());
            }
            let sa = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor,
                bInheritHandle: 0,
            };
            Ok(Self {
                sa,
                descriptor,
                sid_text,
                token,
            })
        }

        pub fn ptr(&mut self) -> *mut c_void {
            (&mut self.sa as *mut SECURITY_ATTRIBUTES).cast()
        }
    }

    impl Drop for PipeSecurity {
        fn drop(&mut self) {
            unsafe {
                LocalFree(self.descriptor);
                LocalFree(self.sid_text as *mut c_void);
                CloseHandle(self.token);
            }
        }
    }
}

#[cfg(windows)]
async fn serve_named_pipe(
    endpoint: String,
    state: AppState,
    info: Arc<EndpointInfo>,
    shutdown: watch::Receiver<bool>,
) -> Result<(), Box<dyn std::error::Error>> {
    use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};

    fn create_pipe(endpoint: &str, first: bool) -> std::io::Result<NamedPipeServer> {
        let mut security =
            win_pipe::PipeSecurity::current_user().map_err(|err| std::io::Error::other(err))?;
        let mut options = ServerOptions::new();
        options
            .first_pipe_instance(first)
            .reject_remote_clients(true);
        unsafe { options.create_with_security_attributes_raw(endpoint, security.ptr()) }
    }

    const PIPE_INSTANCES: usize = 8;
    let mut initial = Vec::with_capacity(PIPE_INSTANCES);
    for index in 0..PIPE_INSTANCES {
        initial.push(create_pipe(&endpoint, index == 0)?);
    }
    for mut server in initial {
        let endpoint = endpoint.clone();
        let state = state.clone();
        let info = info.clone();
        let mut shutdown = shutdown.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    connected = server.connect() => {
                        if connected.is_err() {
                            break;
                        }
                        let connected = server;
                        match create_pipe(&endpoint, false) {
                            Ok(next) => server = next,
                            Err(_) => break,
                        }
                        let state = state.clone();
                        let info = info.clone();
                        tokio::spawn(async move {
                            handle_stream(connected, state, info).await;
                        });
                    }
                    _ = wait_shutdown(&mut shutdown) => break,
                }
            }
        });
    }
    let _ = shutdown;
    Ok(())
}

#[cfg(unix)]
async fn serve_unix(
    listener: tokio::net::UnixListener,
    state: AppState,
    info: Arc<EndpointInfo>,
    mut shutdown: watch::Receiver<bool>,
) {
    let expected_uid = unsafe { libc::getuid() };
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                let Ok((stream, _addr)) = accepted else { break; };
                if let Ok(cred) = stream.peer_cred() {
                    if cred.uid() != expected_uid {
                        continue;
                    }
                } else {
                    continue;
                }
                let state = state.clone();
                let info = info.clone();
                tokio::spawn(async move {
                    handle_stream(stream, state, info).await;
                });
            }
            _ = wait_shutdown(&mut shutdown) => break,
        }
    }
}
