//! Local IPC protocol between the Wepics server and the desktop app.
//!
//! Transport is one JSON object per line over a Windows named pipe or a Unix
//! domain socket. The server listens only on the local machine; requests are
//! short-lived and either one-shot or pipelined over a persistent connection.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

/// Default HTTP port used to derive the default IPC endpoint name.
pub const DEFAULT_HTTP_PORT: u16 = 33680;

/// Environment variable that overrides the IPC endpoint path/name.
pub const ENDPOINT_ENV: &str = "WEPICS_IPC";

/// Resolves the default IPC endpoint for a server HTTP port.
///
/// Windows uses a named pipe whose name includes the HTTP port so independent
/// portable instances do not collide. Unix uses a socket file under the
/// server runtime directory (or the current directory when unavailable).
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
#[serde(tag = "method", rename_all = "snake_case")]
pub enum Request {
    /// Health/status information for local discovery and diagnostics.
    Ping,
    /// Resolve a cached thumbnail file on disk. The server verifies the signed
    /// media capability (album/media/sign/exp), resolves the media and returns
    /// the cached WebP path when it exists. The client falls back to HTTP when
    /// the preview has not been generated yet.
    ThumbPath {
        album: String,
        media: String,
        spec: String,
        sign: String,
        exp: i64,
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
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ThumbPathInfo {
    pub cached: bool,
    pub path: Option<String>,
    pub direction: Option<String>,
    pub size: Option<u32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Response {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl Response {
    pub fn ok<T: Serialize>(value: T) -> Self {
        match serde_json::to_value(value) {
            Ok(result) => Self {
                ok: true,
                result: Some(result),
                error: None,
            },
            Err(err) => Self::err(format!("serialize response: {err}")),
        }
    }

    pub fn err(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            result: None,
            error: Some(message.into()),
        }
    }

    pub fn into_result<T: for<'de> Deserialize<'de>>(self) -> Result<T, String> {
        if !self.ok {
            return Err(self.error.unwrap_or_else(|| "IPC request failed".into()));
        }
        let value = self
            .result
            .ok_or_else(|| "IPC response has no result".to_string())?;
        serde_json::from_value(value).map_err(|err| format!("decode IPC response: {err}"))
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
        let request = Request::ThumbPath {
            album: "good".into(),
            media: "abc".into(),
            spec: "w360".into(),
            sign: "token".into(),
            exp: 123,
        };
        let line = serde_json::to_string(&request).unwrap();
        assert!(line.contains("\"method\":\"thumb_path\""));
        let decoded: Request = serde_json::from_str(&line).unwrap();
        assert!(matches!(decoded, Request::ThumbPath { .. }));

        let response = Response::ok(ThumbPathInfo {
            cached: true,
            path: Some("C:/cache/thumb.webp".into()),
            direction: Some("w".into()),
            size: Some(360),
        });
        let line = serde_json::to_string(&response).unwrap();
        let decoded: Response = serde_json::from_str(&line).unwrap();
        let info: ThumbPathInfo = decoded.into_result().unwrap();
        assert!(info.cached);
        assert_eq!(info.size, Some(360));
    }
}
