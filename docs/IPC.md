# Local IPC

The server exposes a local-only IPC endpoint for the desktop app. It is
independent from the HTTP API (`/api/v1`), which remains the public/network
interface.

## Endpoint

- **Windows:** named pipe `\\.\pipe\wepics-server-<http_port>`
  (default HTTP port: `33680`).
- **Unix:** socket file `<runtime>/wepics-server-<http_port>.sock` in the
  server `PATH_RUNTIME` directory. The file is created with mode `0600` and
  removed on clean shutdown.

`WEPICS_IPC` overrides the endpoint name/path on both sides. The server
starts IPC after the HTTP/HTTPS ports are bound; an IPC failure is logged as a
warning and does not prevent the HTTP server from starting.

## Framing

One JSON object per line in each direction. Multiple requests may be sent on
one persistent connection; the server answers in order.

Request (`wepics-ipc::Request`, tagged by `method`):

```json
{"method":"ping"}
{"method":"thumb_path","album":"good","media":"abc","spec":"w360","sign":"...","exp":1798534800}
```

Response (`wepics-ipc::Response`):

```json
{"ok":true,"result":{...}}
{"ok":false,"error":"invalid or expired media link"}
```

## Methods

### `ping`

Returns server metadata:

```json
{
  "version": "0.3.0",
  "pid": 1234,
  "http_port": 33680,
  "https_port": 33643,
  "media": "C:\\Users\\...\\Pictures\\Wepics",
  "cache": "C:\\Users\\...\\Cache",
  "runtime": "C:\\Users\\...\\Run",
  "library_mode": "library"
}
```

### `thumb_path`

Resolves the cached WebP thumbnail for `album`/`media`/`spec` when it already
exists on disk. The request carries the same short-lived signed media
capability as `/thumb/v1` (`sign`/`exp`); the server verifies the signature,
resolves the album/media rows, snaps `spec` using `preview.sizes`, and returns:

```json
{
  "cached": true,
  "path": "C:\\Users\\...\\Cache\\Thumbs\\v1\\w480\\abc.webp",
  "direction": "w",
  "size": 480
}
```

`cached: false` means the preview has not been generated yet; the desktop app
falls back to `/thumb/v1/...` over HTTP, after which the server has written the
file and later requests can read it directly from disk.

## Desktop app Local mode

Set `WEPICS_LOCAL=1` (or `WEPICS_IPC=<endpoint>`) in the app environment. In
Local mode thumbnail workers first call `thumb_path` over IPC and read the
returned file directly with the filesystem. On a miss or IPC error they fall
back to HTTP. `WEPICS_HTTP_PORT` selects the default named-pipe/socket port
(default `33680`). The debug overlay on each card shows `fs` or `http` as the
thumbnail source.
