//! Protocol and local transport between the Wepics server and the desktop app.
//!
//! The transport is newline-delimited JSON over a Windows named pipe or a Unix
//! domain socket. Every request/response has a protocol version and an optional
//! correlation id, so the same protocol can grow to cover the full application
//! API without changing framing.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;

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

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Method {
    /// Health/status information for local discovery and diagnostics.
    Ping,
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
pub struct TranscodePathInfo {
    pub path: String,
    pub direction: String,
    pub size: u32,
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

/// Blocking client call used by the desktop app's worker threads.
pub fn call(endpoint: &str, request: &Request) -> Result<Response, String> {
    #[cfg(windows)]
    {
        use std::fs::OpenOptions;
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(endpoint)
            .map_err(|err| format!("open IPC endpoint `{endpoint}`: {err}"))?;
        let mut line = serde_json::to_string(request).map_err(|err| err.to_string())?;
        line.push('\n');
        file.write_all(line.as_bytes())
            .map_err(|err| format!("write IPC request: {err}"))?;
        file.flush()
            .map_err(|err| format!("flush IPC request: {err}"))?;
        let mut reader = BufReader::new(file);
        let mut response = String::new();
        reader
            .read_line(&mut response)
            .map_err(|err| format!("read IPC response: {err}"))?;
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
        let mut line = serde_json::to_string(request).map_err(|err| err.to_string())?;
        line.push('\n');
        stream
            .write_all(line.as_bytes())
            .map_err(|err| format!("write IPC request: {err}"))?;
        stream
            .flush()
            .map_err(|err| format!("flush IPC request: {err}"))?;
        let mut reader = BufReader::new(stream);
        let mut response = String::new();
        reader
            .read_line(&mut response)
            .map_err(|err| format!("read IPC response: {err}"))?;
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
