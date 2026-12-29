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

use std::path::PathBuf;
use std::sync::Arc;

use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::watch;
use wepics_protocol::{
    FilePathInfo, Method, PingInfo, Request, Response, ThumbPathInfo, TranscodePathInfo,
};

use crate::config::LibraryMode;
use crate::error::AppError;
use crate::helpers::thumb::{NO_COVER, parse_spec, render, render_cover};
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

async fn dispatch(
    state: &AppState,
    info: &EndpointInfo,
    method: Method,
) -> Result<Response, AppError> {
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
        Method::ThumbPath { album, media, spec } => {
            serde_json::to_value(thumb_path(state, &album, &media, &spec).await?)
        }
        Method::FilePath { album, media } => {
            serde_json::to_value(file_path(state, &album, &media).await?)
        }
        Method::TranscodePath { album, media, spec } => {
            serde_json::to_value(transcode_path(state, &album, &media, &spec).await?)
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
            .get_or_generate(key, move || async move {
                if is_file(&target).await {
                    return Ok(Vec::new());
                }
                let source = render_source;
                let bytes = tokio::task::spawn_blocking(move || match media_type {
                    MediaType::Audio => render_cover(&source, direction, size),
                    _ => render(&source, direction, size, width, height),
                })
                .await
                .map_err(|err| format!("thumbnail worker failed: {err}"))??;
                write_atomic(&target, &bytes).await?;
                Ok(bytes)
            })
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
        return Err(AppError::NotFound);
    }
    Ok(TranscodePathInfo {
        path: cached_path.to_string_lossy().into_owned(),
        direction: direction.to_string(),
        size,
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
    state
        .thumb_hub()
        .get_or_generate(key, move || async move {
            if is_file(&target).await {
                return Ok(Vec::new());
            }
            let bytes = tokio::task::spawn_blocking(move || {
                crate::helpers::video::extract_frame(&ffmpeg, &source, duration)
            })
            .await
            .map_err(|err| format!("frame worker failed: {err}"))??;
            write_atomic(&target, &bytes).await?;
            Ok(bytes)
        })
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
    while let Ok(Some(line)) = lines.next_line().await {
        if line.trim().is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<Request>(&line) {
            Ok(request) => handle_request(&state, &info, request).await,
            Err(err) => Response::err(
                None,
                "invalid_request",
                400,
                format!("invalid IPC request: {err}"),
            ),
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
async fn serve_named_pipe(
    endpoint: String,
    state: AppState,
    info: Arc<EndpointInfo>,
    mut shutdown: watch::Receiver<bool>,
) -> Result<(), Box<dyn std::error::Error>> {
    use tokio::net::windows::named_pipe::ServerOptions;

    let mut server = ServerOptions::new()
        .first_pipe_instance(true)
        .reject_remote_clients(true)
        .create(&endpoint)?;
    tokio::spawn(async move {
        loop {
            tokio::select! {
                connected = server.connect() => {
                    if connected.is_err() {
                        break;
                    }
                    let connected = server;
                    match ServerOptions::new().reject_remote_clients(true).create(&endpoint) {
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
