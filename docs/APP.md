# Desktop app configuration

The desktop app uses the same path conventions and configuration layout as the
server. Values are layered, from lowest to highest priority:

1. `app.toml` (created with documented defaults when missing),
2. environment variables (`APP_MODE`, `SERVER_URL`, `PATH_LOGS`, `LOG_*`, ...),
3. command-line flags (`--app-mode`, `--server-url`, `--path-logs`, ...).

In the file, a key such as `server.http_port` maps to `SERVER_HTTP_PORT` and to
`--server-http-port`, exactly like the server's key naming.

## Paths

| Layout | Config | Logs |
| --- | --- | --- |
| Windows user | `%APPDATA%\Wepics\App\Configs\app.toml` | `%LOCALAPPDATA%\Wepics\App\Logs` |
| Windows system | `%PROGRAMDATA%\Wepics\App\Configs\app.toml` | `%PROGRAMDATA%\Wepics\App\Logs` |
| Linux user | `~/.config/wepics/app/app.toml` | `~/.local/state/wepics/app/logs` |
| macOS user | `~/Library/Application Support/Wepics/App/Configs/app.toml` | `~/Library/Logs/Wepics/App` |
| Portable | `<root>/data/config/app.toml` | `<root>/data/logs` |

`PATH_CONFIG`, `PATH_LOGS` and `PATH_RUNTIME` override the defaults.
`WEPICS_IPC` / `SERVER_ENDPOINT` override the local IPC endpoint.

## Configuration structure

```toml
[app]
mode = "local"        # local = IPC only, remote = REST/HTTPS
album = "good"

[server]
http_port = 33680     # local server HTTP port used to derive the IPC endpoint
url = "https://localhost:33643"
# video_url = "https://localhost:33643"
insecure = false
# endpoint = "\\\\.\\pipe\\wepics-server-33680"

[path]
# config = "..."
# logs = "..."
# runtime = "..."    # server runtime directory for the Unix socket

[log]
level = "info"
format = "text"       # text | json | csv (file only)
rotate = "daily"      # never | hourly | daily
ansi = "auto"
on_error = "warn"
default = ["stderr", "app_file"]

[log.sinks.stderr]
type = "stderr"
level = "warn"

[log.sinks.app_file]
type = "file"
filename = "wepics-app.log"
```

The `[log]` table mirrors `server.toml`: named sinks, module routing, sink
inheritance, local-time rotation (`wepics-app.2026-12-29.log` by default) and
the same text/json/csv event formats. App modules are `core`, `http`, `ipc`,
`ui`, `thumbnail`, `transcode` and `storage`; `preview` aliases `thumbnail` +
`transcode`.

`LOG_LEVEL`, `LOG_FORMAT`, `LOG_ROTATE`, `LOG_ANSI`, `LOG_ON_ERROR`,
`LOG_DEFAULT`, `LOG_SINK__<NAME>__<FIELD>` and
`LOG_MODULE__<NAME>__<FIELD>` work like on the server.

## Local and remote modes

- `local`: albums, media pages, previews and video transcodes go through IPC.
  Previews and video files are read directly from disk; there is no HTTP
  fallback. If the local IPC endpoint is unavailable the request fails and is
  logged.
- `remote`: uses the REST/HTTPS API with signed `/thumb/v1` and `/transc/v1`
  URLs; `insecure = true` skips TLS verification for self-signed servers.

The legacy `WEPICS_LOCAL`, `WEPICS_URL`, `WEPICS_VIDEO_URL`,
`WEPICS_HTTP_PORT`, `WEPICS_ALBUM`, `WEPICS_INSECURE` and `WEPICS_IPC`
environment variables remain supported as fallbacks for the corresponding
settings.
