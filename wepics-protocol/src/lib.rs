//! Protocol and local transport between the Wepics server and the desktop app.
//!
//! The transport is newline-delimited JSON over a Windows named pipe or a Unix
//! domain socket. Every request/response has a protocol version and an optional
//! correlation id, so the same protocol can grow to cover the full application
//! API without changing framing.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

/// Protocol version carried by every envelope.
pub const PROTOCOL_VERSION: u8 = 1;

/// Default HTTP port used to derive the default IPC endpoint name.
pub const DEFAULT_HTTP_PORT: u16 = 33680;

/// Environment variable that overrides the IPC endpoint path/name.
pub const ENDPOINT_ENV: &str = "WEPICS_IPC";

/// Resolves the default IPC endpoint for a server HTTP port.
pub fn endpoint_for_port(port: u16, runtime_dir: Option<&Path>) -> String {
    #[cfg(windows)]
    {
        let _ = runtime_dir;
        format!(r"\\.\pipe\wepics-server-{port}")
    }
    #[cfg(not(windows))]
    {
        let dir = runtime_dir.unwrap_or_else(|| Path::new("."));
        dir.join(format!("wepics-server-{port}.sock"))
            .to_string_lossy()
            .into_owned()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Request {
    pub v: u8,
    #[serde(default)]
    pub id: Option<u64>,
    #[serde(flatten)]
    pub request: Method,
}

impl Request {
    pub fn new(id: u64, request: Method) -> Self {
        Self {
            v: PROTOCOL_VERSION,
            id: Some(id),
            request,
        }
    }

    pub fn one_shot(request: Method) -> Self {
        Self {
            v: PROTOCOL_VERSION,
            id: None,
            request,
        }
    }
}

/// Query parameters for `album.get` and `album.children` (mirrors REST).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AlbumParams {
    pub msort: Option<String>,
    pub asort: Option<String>,
    pub mlimit: Option<String>,
    pub alimit: Option<String>,
    pub mnest: Option<String>,
    pub mtype: Option<String>,
    pub mtag: Option<String>,
    pub mrating: Option<String>,
    pub mfilter: Option<String>,
    pub mexclude: Option<String>,
    pub ancests: Option<String>,
    pub page: Option<u32>,
    pub limit: Option<String>,
}

/// Query parameters for `album.media` (mirrors REST).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MediaParams {
    pub page: Option<u32>,
    pub limit: Option<String>,
    pub sort: Option<String>,
    #[serde(rename = "type")]
    pub media_type: Option<String>,
    pub nest: Option<String>,
    pub tag: Option<String>,
    pub rating: Option<String>,
    pub filter: Option<String>,
    pub exclude: Option<String>,
    pub created_after: Option<String>,
    pub created_before: Option<String>,
    pub offset: Option<String>,
    pub show_hidden: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Method {
    /// Health/status information for local discovery and diagnostics.
    Ping,
    /// Album info with optional child/media preview layers.
    AlbumGet {
        hash: String,
        #[serde(default)]
        params: AlbumParams,
    },
    /// Paginated direct children of an album.
    AlbumChildren {
        hash: String,
        #[serde(default)]
        params: AlbumParams,
    },
    /// Paginated media of an album, optionally nested.
    AlbumMedia {
        hash: String,
        #[serde(default)]
        params: MediaParams,
    },
    /// Resolve an album by hash, alias, folder name or title.
    AlbumResolve { query: String },
    /// Single media item of an album.
    MediaGet { album: String, media: String },
    /// Resolve (and generate on a miss) a thumbnail file on disk.
    ThumbPath {
        album: String,
        media: String,
        spec: String,
    },
    /// Resolve an original media file path on disk.
    FilePath { album: String, media: String },
    /// Resolve (and generate on a miss) a cached video preview file on disk.
    TranscodePath {
        album: String,
        media: String,
        spec: String,
    },
    /// Target output dimensions and bitrate for a video preview spec.
    TranscodeInfo {
        album: String,
        media: String,
        spec: String,
    },
    /// Running and recently finished index jobs with progress counters.
    IndexStatus,
    /// Start a background index job for an album.
    IndexStart {
        hash: String,
        #[serde(default)]
        nested: bool,
        #[serde(default)]
        force: bool,
    },
    /// Age-rating choices in level order (code, name, level, default preset).
    Ratings,
    /// Context-menu data for one media item: attached tags, tag picker,
    /// recent tags and the age-rating choices.
    MediaMenu { album: String, media: String },
    /// Attach (`attached = true`) or detach a tag by name. Unknown names are
    /// created as personal tags (or approved tags for administrators).
    MediaTagSet {
        album: String,
        media: String,
        tag: String,
        attached: bool,
    },
    /// Update hide flag and/or age rating of one media item.
    MediaUpdate {
        album: String,
        media: String,
        #[serde(default)]
        hidden: Option<bool>,
        #[serde(default)]
        rating_level: Option<i64>,
        #[serde(default)]
        clear_rating: bool,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PingInfo {
    pub version: String,
    pub pid: u32,
    pub http_port: u16,
    pub https_port: u16,
    pub media: String,
    pub cache: String,
    pub runtime: String,
    pub library_mode: String,
    pub modes: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ThumbPathInfo {
    pub path: String,
    pub direction: String,
    pub size: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FilePathInfo {
    pub path: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagInfo {
    pub id: i64,
    pub name: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub state: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RatingInfo {
    pub id: i64,
    pub code: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    pub level: i64,
    pub preset: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaMenuInfo {
    #[serde(default)]
    pub attached: Vec<String>,
    #[serde(default)]
    pub tags: Vec<TagInfo>,
    #[serde(default)]
    pub recent: Vec<TagInfo>,
    #[serde(default)]
    pub ratings: Vec<RatingInfo>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TranscodePathInfo {
    pub path: String,
    pub direction: String,
    pub size: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscodeEstimateInfo {
    pub direction: String,
    pub size: u32,
    pub width: u32,
    pub height: u32,
    pub bitrate_kbps: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ErrorBody {
    pub code: String,
    pub status: u16,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Response {
    pub v: u8,
    #[serde(default)]
    pub id: Option<u64>,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorBody>,
}

impl Response {
    pub fn ok(id: Option<u64>, value: impl Serialize) -> Self {
        match serde_json::to_value(value) {
            Ok(result) => Self {
                v: PROTOCOL_VERSION,
                id,
                ok: true,
                result: Some(result),
                error: None,
            },
            Err(err) => Self::err(id, "internal", 500, format!("serialize response: {err}")),
        }
    }

    pub fn err(
        id: Option<u64>,
        code: impl Into<String>,
        status: u16,
        message: impl Into<String>,
    ) -> Self {
        Self {
            v: PROTOCOL_VERSION,
            id,
            ok: false,
            result: None,
            error: Some(ErrorBody {
                code: code.into(),
                status,
                message: message.into(),
            }),
        }
    }

    pub fn into_result<T: for<'de> Deserialize<'de>>(self) -> Result<T, ErrorBody> {
        if !self.ok {
            return Err(self.error.unwrap_or(ErrorBody {
                code: "error".into(),
                status: 500,
                message: "IPC request failed".into(),
            }));
        }
        let value = self.result.ok_or(ErrorBody {
            code: "invalid_response".into(),
            status: 500,
            message: "IPC response has no result".into(),
        })?;
        serde_json::from_value(value).map_err(|err| ErrorBody {
            code: "invalid_response".into(),
            status: 500,
            message: format!("decode IPC response: {err}"),
        })
    }
}

/// Cancellation handle for a blocking [`call_cancellable`] request.
///
/// Create it on the thread that will run the call, then call [`cancel`] from
/// any thread to close/cancel the in-flight connection. A cancelled request
/// causes the server to drop its pending handler (and therefore queued preview
/// jobs without subscribers).
///
/// [`cancel`]: CancelHandle::cancel
#[derive(Clone)]
pub struct CancelHandle {
    inner: Arc<CancelInner>,
}

struct CancelInner {
    cancelled: AtomicBool,
    #[cfg(windows)]
    thread: windows_sys::Win32::Foundation::HANDLE,
    #[cfg(unix)]
    stream: std::sync::Mutex<Option<std::os::unix::net::UnixStream>>,
}

// The raw thread handle / socket clone are only used for cancellation and are
// protected by the cancellation protocol.
unsafe impl Send for CancelInner {}
unsafe impl Sync for CancelInner {}

impl Default for CancelHandle {
    fn default() -> Self {
        Self::new()
    }
}

impl CancelHandle {
    pub fn new() -> Self {
        #[cfg(windows)]
        let thread = {
            use windows_sys::Win32::System::Threading::{
                GetCurrentThreadId, OpenThread, THREAD_TERMINATE,
            };
            unsafe { OpenThread(THREAD_TERMINATE, 0, GetCurrentThreadId()) }
        };
        Self {
            inner: Arc::new(CancelInner {
                cancelled: AtomicBool::new(false),
                #[cfg(windows)]
                thread,
                #[cfg(unix)]
                stream: std::sync::Mutex::new(None),
            }),
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.inner.cancelled.load(Ordering::SeqCst)
    }

    /// Requests cancellation of the blocking call.
    pub fn cancel(&self) {
        if self.inner.cancelled.swap(true, Ordering::SeqCst) {
            return;
        }
        #[cfg(windows)]
        {
            if !self.inner.thread.is_null() {
                use windows_sys::Win32::System::IO::CancelSynchronousIo;
                unsafe {
                    CancelSynchronousIo(self.inner.thread);
                }
            }
        }
        #[cfg(unix)]
        {
            let stream = self
                .inner
                .stream
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(stream) = stream.as_ref() {
                let _ = stream.shutdown(std::net::Shutdown::Both);
            }
        }
    }

    #[cfg(unix)]
    fn attach_stream(&self, stream: &std::os::unix::net::UnixStream) {
        let clone = stream.try_clone().ok();
        let mut slot = self
            .inner
            .stream
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(clone) = clone {
            if self.is_cancelled() {
                let _ = clone.shutdown(std::net::Shutdown::Both);
            }
            *slot = Some(clone);
        }
    }
}

impl Drop for CancelInner {
    #[cfg(windows)]
    fn drop(&mut self) {
        if !self.thread.is_null() {
            unsafe {
                windows_sys::Win32::Foundation::CloseHandle(self.thread);
            }
        }
    }

    #[cfg(not(windows))]
    fn drop(&mut self) {}
}

const CANCELLED: &str = "IPC request cancelled";

/// Blocking client call used by the desktop app's worker threads.
pub fn call(endpoint: &str, request: &Request) -> Result<Response, String> {
    call_inner(endpoint, request, None)
}

/// Blocking client call that can be aborted with [`CancelHandle::cancel`].
pub fn call_cancellable(
    endpoint: &str,
    request: &Request,
    cancel: &CancelHandle,
) -> Result<Response, String> {
    call_inner(endpoint, request, Some(cancel))
}

fn call_inner(
    endpoint: &str,
    request: &Request,
    cancel: Option<&CancelHandle>,
) -> Result<Response, String> {
    if cancel.is_some_and(CancelHandle::is_cancelled) {
        return Err(CANCELLED.into());
    }

    #[cfg(windows)]
    {
        use std::fs::OpenOptions;
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(endpoint)
            .map_err(|err| format!("open IPC endpoint `{endpoint}`: {err}"))?;
        if cancel.is_some_and(CancelHandle::is_cancelled) {
            return Err(CANCELLED.into());
        }
        let mut line = serde_json::to_string(request).map_err(|err| err.to_string())?;
        line.push('\n');
        file.write_all(line.as_bytes())
            .map_err(|err| format!("write IPC request: {err}"))?;
        file.flush()
            .map_err(|err| format!("flush IPC request: {err}"))?;
        if cancel.is_some_and(CancelHandle::is_cancelled) {
            return Err(CANCELLED.into());
        }
        let mut reader = BufReader::new(file);
        let mut response = String::new();
        let read = reader.read_line(&mut response);
        if cancel.is_some_and(CancelHandle::is_cancelled) {
            return Err(CANCELLED.into());
        }
        read.map_err(|err| format!("read IPC response: {err}"))?;
        if response.trim().is_empty() {
            return Err("IPC connection closed without a response".into());
        }
        serde_json::from_str(&response).map_err(|err| format!("decode IPC response: {err}"))
    }

    #[cfg(not(windows))]
    {
        use std::os::unix::net::UnixStream;
        let mut stream = UnixStream::connect(endpoint)
            .map_err(|err| format!("connect IPC socket `{endpoint}`: {err}"))?;
        if let Some(cancel) = cancel {
            cancel.attach_stream(&stream);
            if cancel.is_cancelled() {
                return Err(CANCELLED.into());
            }
        }
        let mut line = serde_json::to_string(request).map_err(|err| err.to_string())?;
        line.push('\n');
        stream
            .write_all(line.as_bytes())
            .map_err(|err| format!("write IPC request: {err}"))?;
        stream
            .flush()
            .map_err(|err| format!("flush IPC request: {err}"))?;
        if cancel.is_some_and(CancelHandle::is_cancelled) {
            return Err(CANCELLED.into());
        }
        let mut reader = BufReader::new(stream);
        let mut response = String::new();
        let read = reader.read_line(&mut response);
        if cancel.is_some_and(CancelHandle::is_cancelled) {
            return Err(CANCELLED.into());
        }
        read.map_err(|err| format!("read IPC response: {err}"))?;
        if response.trim().is_empty() {
            return Err("IPC connection closed without a response".into());
        }
        serde_json::from_str(&response).map_err(|err| format!("decode IPC response: {err}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn album_and_media_params_round_trip() {
        let request = Request::new(
            9,
            Method::AlbumMedia {
                hash: "good".into(),
                params: MediaParams {
                    page: Some(2),
                    limit: Some("100".into()),
                    sort: Some("-date".into()),
                    nest: Some("1".into()),
                    show_hidden: Some("1".into()),
                    ..MediaParams::default()
                },
            },
        );
        let line = serde_json::to_string(&request).unwrap();
        assert!(line.contains("\"method\":\"album_media\""));
        assert!(line.contains("\"show_hidden\":\"1\""));
        let decoded: Request = serde_json::from_str(&line).unwrap();
        assert!(matches!(decoded.request, Method::AlbumMedia { .. }));

        let tag_request = Request::new(
            10,
            Method::MediaTagSet {
                album: "good".into(),
                media: "m1".into(),
                tag: "cat".into(),
                attached: true,
            },
        );
        let line = serde_json::to_string(&tag_request).unwrap();
        let decoded: Request = serde_json::from_str(&line).unwrap();
        assert!(matches!(
            decoded.request,
            Method::MediaTagSet { attached: true, .. }
        ));
    }

    #[test]
    fn cancelled_call_does_not_reach_the_endpoint() {
        let cancel = CancelHandle::new();
        cancel.cancel();
        let request = Request::one_shot(Method::Ping);
        let error = call_cancellable("missing-endpoint", &request, &cancel).unwrap_err();
        assert!(error.contains("cancelled"), "{error}");
    }

    #[test]
    fn request_and_response_round_trip() {
        let request = Request::new(
            7,
            Method::ThumbPath {
                album: "good".into(),
                media: "abc".into(),
                spec: "w360".into(),
            },
        );
        let line = serde_json::to_string(&request).unwrap();
        assert!(line.contains("\"v\":1"));
        assert!(line.contains("\"id\":7"));
        assert!(line.contains("\"method\":\"thumb_path\""));
        let decoded: Request = serde_json::from_str(&line).unwrap();
        assert!(matches!(decoded.request, Method::ThumbPath { .. }));

        let response = Response::ok(
            Some(7),
            ThumbPathInfo {
                path: "C:/cache/thumb.webp".into(),
                direction: "w".into(),
                size: 360,
            },
        );
        let line = serde_json::to_string(&response).unwrap();
        let decoded: Response = serde_json::from_str(&line).unwrap();
        let info: ThumbPathInfo = decoded.into_result().unwrap();
        assert_eq!(info.size, 360);
    }
}
