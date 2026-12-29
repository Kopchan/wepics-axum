//! Local IPC bridge for the desktop app.
//!
//! Windows: a named pipe (`\\.\pipe\wepics-server-<http_port>`).
//! Unix: a domain socket under the server runtime directory.
//!
//! Requests are newline-delimited JSON (`wepics-ipc::Request`). The bridge is
//! local-only and never replaces the HTTP API; it exposes server status and
//! resolves cached preview paths so a local client can read them from disk.

#[cfg(unix)]
use std::path::PathBuf;
use std::sync::Arc;

use chrono::Utc;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::watch;
use wepics_ipc::{PingInfo, Request, Response, ThumbPathInfo};

use crate::config::LibraryMode;
use crate::helpers::thumb::parse_spec;
use crate::models::MediaType;
use crate::resolvers::{resolve_album, resolve_media};
use crate::state::AppState;

struct EndpointInfo {
    http_port: u16,
    https_port: u16,
    media: String,
    cache: String,
    runtime: String,
    library_mode: String,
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
    let endpoint = std::env::var(wepics_ipc::ENDPOINT_ENV)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| wepics_ipc::endpoint_for_port(http_port, Some(&runtime_dir)));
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

async fn handle_request(state: &AppState, info: &EndpointInfo, request: Request) -> Response {
    match request {
        Request::Ping => Response::ok(PingInfo {
            version: env!("CARGO_PKG_VERSION").to_string(),
            pid: std::process::id(),
            http_port: info.http_port,
            https_port: info.https_port,
            media: info.media.clone(),
            cache: info.cache.clone(),
            runtime: info.runtime.clone(),
            library_mode: info.library_mode.clone(),
        }),
        Request::ThumbPath {
            album,
            media,
            spec,
            sign,
            exp,
        } => thumb_path(state, &album, &media, &spec, &sign, exp)
            .await
            .map_or_else(Response::err, Response::ok),
    }
}

async fn thumb_path(
    state: &AppState,
    album_hash: &str,
    media_hash: &str,
    spec: &str,
    sign: &str,
    exp: i64,
) -> Result<ThumbPathInfo, String> {
    if exp < Utc::now().timestamp() || !state.verify_media(album_hash, media_hash, sign, exp) {
        return Err("invalid or expired media link".into());
    }

    let (direction, size) =
        parse_spec(spec, &state.config.preview.sizes).map_err(|err| err.to_string())?;
    let album = resolve_album(state, album_hash)
        .await
        .map_err(|err| err.to_string())?;
    let media = resolve_media(state, &album, media_hash)
        .await
        .map_err(|err| err.to_string())?;
    if !matches!(
        media.r#type,
        MediaType::Image
            | MediaType::Animated
            | MediaType::Vector
            | MediaType::Video
            | MediaType::Audio
    ) {
        return Err("previews are only available for images, videos and audio".into());
    }

    let cache_path = state
        .thumb_dir()
        .join(format!("{direction}{size}"))
        .join(format!("{}.webp", media.hash));
    let cached = tokio::fs::metadata(&cache_path)
        .await
        .map(|meta| meta.is_file())
        .unwrap_or(false);
    Ok(ThumbPathInfo {
        cached,
        path: cached.then(|| cache_path.to_string_lossy().into_owned()),
        direction: Some(direction.to_string()),
        size: Some(size),
    })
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
            Err(err) => Response::err(format!("invalid IPC request: {err}")),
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
        .create(&endpoint)?;
    tokio::spawn(async move {
        loop {
            tokio::select! {
                connected = server.connect() => {
                    if connected.is_err() {
                        break;
                    }
                    let connected = server;
                    match ServerOptions::new().create(&endpoint) {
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
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                let Ok((stream, _addr)) = accepted else { break; };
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
