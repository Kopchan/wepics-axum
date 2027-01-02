# Configuration

Wepics Server reads `server.toml` on startup and creates it with documented
defaults when it is missing; legacy `config.toml` is read as a fallback. The
installer writes it with the selected `[path]` values. Configuration is layered,
from lowest to highest priority:

1. `server.toml` (or legacy `config.toml`)
2. environment variables (`SERVE_HTTP_PORT`, `PATH_DATA`, ...)
3. command-line flags (`--serve-http-port`, `--path-data`, ...)

Every key has the same name in all layers. A key such as `serve.http_port`
becomes `SERVE_HTTP_PORT` in the environment and `--serve-http-port` on the
command line.

The config file location itself is set before the file is read. Discovery order:

1. `PATH_CONFIG` / `--path-config`
2. all-in-one `<app-root>/data/config/server.toml`, legacy `config.toml`
3. OS config: `%APPDATA%\Wepics\Server\Configs\server.toml`,
   `$XDG_CONFIG_HOME/wepics/server/server.toml` or
   `~/Library/Application Support/Wepics/Server/Configs/server.toml`
4. legacy OS `config.toml` in the same folder

Changing `path.config` inside the file does not move the already-loaded file.
See `docs/INSTALL_LAYOUT.md` for every user/system/portable directory.

`--help` lists every command-line flag.

## Launcher configuration

The `wepics-launcher` binary (exposed as the `wepics` shim/symlink) stores its
own settings in `launcher.toml`; this file is separate from the server's
`server.toml`. By default the installer creates it in the OS config directory:

```text
Windows  %APPDATA%\Wepics\Server\Configs\launcher.toml   (ProgramData for system installs)
Linux    $XDG_CONFIG_HOME/wepics/server/launcher.toml       (~/.config by default)
macOS    ~/Library/Application Support/Wepics/Server/Configs/launcher.toml
portable <app-root>/data/config/launcher.toml
```

Legacy `<app-root>/launcher.toml` is still read when the new file is absent.

Set `WEPICS_LAUNCHER_CONFIG` to use a different path. Nothing creates
`launcher.toml` during a normal launcher start; it is written by `wepics-get`,
`wepics install` or an explicit `wepics setup`. A fresh configuration looks
like this:

```toml
[engine]
mode = "native"                 # native | docker

[server]
http_port = 33680
https_port = 33643

[native]
install_dir = ""                # empty: detect a portable folder or use the default
binary = ""                     # empty: <install_dir>/wepics-server[.exe]
data = ""                       # empty: OS data directory (or <app-root>/data)
media = ""                      # empty: OS media directory (or <app-root>/data/media)
site = ""                       # empty: site/Site resources (legacy key: public)

[docker]
image = "ghcr.io/kopchan/wepics-server:latest"
container = "wepics-server"
project = "wepics-server"
compose_file = "compose.yaml"
data_volume = "wepics-data"
media = "media"

[startup]
enabled = false
with_tray = true
engine = "native"               # native | docker

[storage]
media = "internal"              # internal | external
database = "internal"           # internal | inside | beside
```

`wepics install` fills `native.install_dir` and switches `engine.mode`.
`wepics setup` writes `startup.*` and installs the login entry. Only one engine
runs at a time; both use `server.http_port` and `server.https_port`.
`wepics config` prints the resolved paths and server defaults, and `wepics
config --write` creates the server's `server.toml` when it is missing.
`wepics trust-cert [--system]` adds the generated localhost certificate to the
user or machine trust store. The launcher opens the UI over HTTPS; the
installer can optionally trust the certificate as well.

Storage choices are written to the server's `server.toml` (`path.media` and
`path.database`) and mirrored in `launcher.toml`:

```text
[storage]
media = "internal"      # internal: OS Media/ (or <data>/media); external: native.media path
database = "internal"   # <data>/Database/wepics.db (or <data>/database/wepics.db)
           "inside"     # <media>/.wepics/wepics.db
           "beside"     # <parent>/<media-name>.wepics/wepics.db
```

`wepics storage --media external --media-dir <path> --database <internal|inside|beside>`
switches the locations non-interactively; `wepics setup` asks interactively.
Before `wepics-get`, `wepics install` or the Windows installer updates an
existing installation, they create a consistent SQLite snapshot named
`wepics-<old-version>-<YYYYMMDD-HHMMSS>.db` in a `Backups` folder beside the
configured database; `wepics backup` creates one manually.
The launcher passes `--path-*` defaults only when `server.toml` does not
explicitly define those keys, so manual edits to `server.toml` take effect on
the next start. A Docker compose file is regenerated on the next
change and mounts the media folder at `/media`; an inside database lives at
`/media/.wepics/wepics.db`, a beside database is mounted at `/db`, and an
internal database folder is bind-mounted at `/data/database`.

## Virtual Library

`[media]` switches between the original single media root and the virtual
`Library` tree:

```toml
[media]
mode = "library"          # legacy | library (default: library if sources exist)
root_name = "Library"     # virtual root album name
sources_root = "/sources" # optional Docker remap: source id -> <sources_root>/<id>

[[media.sources]]
id = "pictures"
path = "~/Pictures"
type = "folder"           # folder | file
enabled = true
virtual_parent = ""       # optional virtual album path under the root
```

- `wepics-get`, the NSIS installer and `wepics setup` offer the virtual
  `Library` as a third media choice (`wepics storage --media library`); it
  switches `[media] mode` to `library` and offers the existing default media
  folders as sources.
- `mode = "legacy"` (or no `[media]` section and no sources) keeps using
  `path.media` with `albums.path` mapping directly to directories.
- `mode = "library"` creates the virtual root album `root_name` and stores real
  folders in `media_sources` (`id`, `real_path`, `type`, `enabled`) and their
  bindings in `album_sources` (`album_id`, `source_id`, `rel_path`, `mode =
  inherit|on|off`, `include_children`, `position`). `rel_path` is relative to
  the source root so Docker can remap paths with `MEDIA_SOURCES_ROOT`.
- With library mode and no configured sources, `path.media` is registered as
  the `internal` source so the library is never empty by default.
- `mode = "inherit"` follows the nearest ancestor bound to the same source (or
  the source's `enabled` flag); `on`/`off` are explicit. Disabled albums are
  hidden and their indexed media is removed until they are enabled again.
- `albums.path` is virtual: moving a folder or creating a virtual album changes
  `parent_id`, `path` and `order_level` only. Files on disk are never moved.
- `wepics library` is the interactive tree editor: `Up`/`Down` select,
  `Left`/`Right` collapse/expand, `Space` toggles, `c` enables all nested
  folders, `Ctrl+Up`/`Ctrl+Down` (or `j`/`k`) changes order, `m` moves an album to another virtual parent or adds a folder as an
  additional source of the hovered album, `f` toggles a flat folder (nested
  files are indexed as `sub/file.jpg` without child albums), `c` toggles
  include-children inheritance for the source, `r` renames an album, `u`
  unlinks a virtual folder or source binding using soft deletion (`deleted_at`),
  keeping media/tags/relations; re-adding the same folder restores it, `s`
  resets to the saved state, `Space` on a
  `source N` row toggles that source individually, `a` adds a source folder
  and `n` creates a virtual album. Exiting with changes asks whether to save
  or discard them.
- In Docker compose every enabled source is mounted at `/sources/<id>` and the
  container gets `MEDIA_MODE=library`, `MEDIA_ROOT_NAME` and
  `MEDIA_SOURCES_ROOT=/sources`.

## Paths and storage

Relative paths in all-in-one folders resolve against the application root;
development resolves them against the working directory. Installed layouts get
absolute defaults from the shared `wepics-paths` resolver (see
`docs/INSTALL_LAYOUT.md`). Absolute paths are used as-is.

All-in-one defaults (installed layouts substitute OS directories and
UpperCamelCase on Windows/macOS):

```text
data/media/               PATH_MEDIA         media library (legacy: <root>/media)
data/cache/               PATH_CACHE         previews and compressed frontend
data/cache/site/                             precompressed static files (.br/.gz)
data/cache/frames/v1/                        extracted video/animation frames
data/cache/thumbs/v1/                        WebP thumbnails
data/cache/transc/v1/                        cached video previews
data/database/wepics.db   PATH_DATABASE      SQLite database
data/certificate/         PATH_CERTIFICATE   generated cert.pem/key.pem
data/config/server.toml   PATH_CONFIG        this file
data/logs/                PATH_LOGS          file logs (app_file, access_file)
data/run/                 PATH_RUNTIME       PID files and runtime state
data/site-override/       PATH_SITE_OVERRIDE user overrides of default site files
```

### `[path]`

| Key | Default | Meaning |
| --- | --- | --- |
| `data` | OS data dir / `data` | Root for server state and default subdirectories. |
| `media` | OS media dir / `<data>/media` | Directory tree the indexer scans. |
| `cache` | OS cache dir / `<data>/cache` | Thumbnails, frames, transcodes and compressed site. |
| `site` | `site/` / `Site/` | Built frontend (`index.html`, assets, service worker). Legacy alias: `public`. |
| `site_override` | `<data>/SiteOverride` / `<data>/site-override` | User overrides checked before `site/`. |
| `certificate` | OS `Certificate` / `certificate` | Generated `cert.pem`/`key.pem`. |
| `logs` | OS `Logs` / `logs` | File log sinks (`file`/`filename`). |
| `runtime` | OS `Run` / `run` | PID/runtime files. |
| `database` | `<data>/Database/wepics.db` | SQLite file used when `database_url` is unset. |
| `database_url` | unset | Explicit SQLite connection string; overrides `database`. |

Moving `PATH_DATA` moves defaults that are relative to it; explicit
`PATH_MEDIA`, `PATH_CACHE`, `PATH_SITE`, `PATH_CERTIFICATE`, `PATH_LOGS`,
`PATH_RUNTIME` and `PATH_DATABASE` values win independently. When an installer
writes paths, absolute values are stored so the server and Docker share the
same resolved locations. Hidden folders such as `.wepics` and the reserved
`Users` folder are ignored by the indexer, so a database inside the media
folder is not indexed and they cannot be used as album names.

## `[serve]`

| Key | Default | Meaning |
| --- | --- | --- |
| `host` | `0.0.0.0` | Bind IP address. Must be a valid IP such as `0.0.0.0`, `127.0.0.1` or `::`. |
| `http_port` | `33680` | HTTP port, 1–65535. |
| `https_port` | `33643` | HTTPS port, 1–65535. |
| `bind_attempts` | `1` | How many ports to probe when the configured port is busy; the default is fixed ports, set higher to allow trying port + 1, + 2, ... |
| `rest_concurrency` | auto | Maximum concurrent REST API/preview/file handlers. Adaptive default: 1 on 1–2 cores, otherwise `cores / 2` clamped to 2–8. Local IPC is not subject to this limit and has reserved SQLite connections. |
| `public_url` | unset | Canonical origin used for Open Graph/canonical URLs. A trailing slash is removed. When unset, the request host is used. |
| `tls_cert` | unset | Certificate path. |
| `tls_key` | unset | Private key path. |

Custom TLS paths are used only when both files exist. Otherwise the server
creates a self-signed pair under the certificate directory (`data/certificate` in the all-in-one layout) and uses that.
Port `33680` and `33643` are fixed defaults (`bind_attempts = 1`). During
`wepics-get`, `wepics setup` and `wepics start`, a busy port is reported with
the owning process (PID/path when available): a Wepics Server owner can be
stopped after confirmation, or you can enter different HTTP/HTTPS ports. The
tray shows a native warning dialog for the same choice. Set
`serve.bind_attempts` above `1` only if you explicitly want automatic
port shifting.


Examples:

```toml
[serve]
host = "0.0.0.0"
http_port = 33680
https_port = 33643
public_url = "https://gallery.example.com"
```

The same values via environment:

```text
SERVE_HOST=0.0.0.0
SERVE_HTTP_PORT=33680
SERVE_HTTPS_PORT=33643
SERVE_BIND_ATTEMPTS=1
SERVE_PUBLIC_URL=https://gallery.example.com
SERVE_TLS_CERT=data/certificate/cert.pem
SERVE_TLS_KEY=data/certificate/key.pem
```

## `[indexer]`

| Key | Default | Meaning |
| --- | --- | --- |
| `image_extensions` | `["jpg","png","webp","tiff","heic","heif","avif"]` | Still images. |
| `animation_extensions` | `["gif","apng","webp","avif"]` | Animated images. |
| `vector_extensions` | `["svg"]` | Vector images. |
| `audio_extensions` | `["mp3","flac","ogg","m4a","aac","opus"]` | Audio files. |
| `video_containers` | `["mp4","m4v","mkv","mov","webm","avi","mpg","mpeg"]` | Video containers. |
| `video_codecs` | `["h264","h265","av1","vp9","vp8","*"]` | Accepted video codecs, probed with FFmpeg. |
| `audio_containers` | `[]` | Containers accepted when they contain only audio (for example `mkv`, `webm`). Empty means audio-only containers are skipped. |
| `skip_animated_extensions` | `[]` | Image extensions whose animated variants should be skipped while still images remain indexed. |

List rules:

- `...` expands to the built-in defaults for that list.
- `*` keeps the wildcard and means "accept any value"; for codecs it asks the
  server to attempt codecs that are not listed.
- Entries are case-insensitive; a leading dot is accepted; duplicates are
  dropped.
- An empty extension list restores the built-in default for that list, so a
  typo cannot disable every format.
- Unknown codec names are kept: the startup report probes FFmpeg and marks
  missing decoders.
- `webp` and `avif` are both still-image and animation extensions; the file
  header decides which one a particular file is.
- The lists are allow-lists: the parser or media tool still has to be able to
  read the bytes. HEIC/HEIF in particular depend on the libvips build.

## `[preview]`

| Key | Default | Meaning |
| --- | --- | --- |
| `sizes` | `[144,240,360,480,720,1080]` | Allowed thumbnail widths. Values are positive, sorted and deduplicated. A request between two sizes snaps up to the next one. |

### `[preview.transcode]`

| Key | Default | Meaning |
| --- | --- | --- |
| `enabled` | `true` | Allow `/transc/v1` to generate short video previews. When false the route answers `501 Not Implemented`. |
| `encoder` | auto | Optional encoder override. `none` disables transcoding; an unknown or unusable value falls back to auto-detection. |
| `time` | `10` | Length of a generated preview clip, in seconds. Must be greater than zero. |

Known encoders include `h264_nvenc`, `h264_qsv`, `h264_amf`, `h264_mf`,
`h264_videotoolbox`, `libx264` and `libopenh264`. At startup the server probes
candidates with a one-frame encode; hardware encoders are preferred when
available. The bundled LGPL FFmpeg has no `libx264`, but it includes OpenH264.
See [MEDIA_TOOLS.md](MEDIA_TOOLS.md) for encoder order and licensing.

### `[preview.scheduler]`

Preview work has strict priority: API handlers are never queued; local IPC
previews always outrank REST previews, and within each transport static image
previews run above video frame extraction, which runs above video transcodes.
Cache hits bypass the scheduler. The adaptive defaults depend on the number of
logical CPUs (one core uses one job per class with single-threaded FFmpeg).
Per-class limits are shared by local and REST previews.

| Key | Default | Meaning |
| --- | --- | --- |
| `max_jobs` | auto | Preview budget for same-or-higher-priority jobs. Omitted/auto leaves CPU headroom for API work; on one core it is still 1. |
| `image_jobs` | auto | Maximum concurrent libvips image previews. |
| `frame_jobs` | auto | Maximum concurrent FFmpeg video-frame extractions. |
| `transcode_jobs` | auto | Maximum concurrent FFmpeg video transcodes. |
| `ffmpeg_threads` | auto | FFmpeg decoder/filter/encoder thread cap. Auto uses 1 on 1–2 cores, otherwise 2. |

An explicit value must be greater than zero; omit the key for auto. A
higher-priority job may start while a lower-priority job is already running
(the running transcode is not killed or paused), while lower-priority jobs
never start ahead of queued higher-priority work. FFmpeg children run with a
lower OS priority than API threads, and queued jobs whose viewers have all
disconnected are cancelled before starting.

## `[tools]`

| Key | Default | Meaning |
| --- | --- | --- |
| `ffmpeg` | `ffmpeg` | FFmpeg executable. |
| `ffprobe` | `ffprobe` | FFprobe executable. |
| `vips_home` | auto | libvips prefix containing `lib/`. When unset, the bundled `tools/vips` (or `crates/server/tools/vips` in a checkout) and then the system installation are used. |
| `disabled` | `[]` | Force tools off even when installed: `vips`, `ffmpeg`, `ffprobe`. Unknown entries are ignored with a warning. |

FFmpeg and FFprobe are resolved in this order:

1. `tools.ffmpeg` / `tools.ffprobe` when set.
2. Next to the executable (`tools/ffmpeg/`, `ffmpeg/`, `ffmpeg/bin/`, `bin/`).
3. The same directories under the working directory (`crates/server/tools/ffmpeg/`
   in a development checkout).
4. The bare name on `PATH`.

Portable builds ship the LGPL FFmpeg and a prebuilt libvips under `tools/`.
In a checkout, `just tools` downloads the sources into
`crates/server/tools/sources/` and stages the runtime copies directly into
`crates/server/tools/`. See [MEDIA_TOOLS.md](MEDIA_TOOLS.md).

## `[cache]`

| Key | Default | Meaning |
| --- | --- | --- |
| `static_recheck_ms` | `5000` | How long a precompressed static file is trusted before its source `mtime` is checked again. `0` re-checks every request. |

## `[auth]`

| Key | Default | Meaning |
| --- | --- | --- |
| `allow_signup` | `true` | Open registration at `POST /api/v1/auth/signup`. |
| `token_days` | `30` | Bearer token lifetime in days. |
| `bootstrap_admin_login` | — | Login of an administrator created on first start when no administrator exists. |
| `bootstrap_admin_password` | — | Password for `bootstrap_admin_login`; both keys must be set together. |
| `bootstrap_admin_nickname` | login | Optional display name for the bootstrap administrator. |

The same keys are available as `AUTH_ALLOW_SIGNUP`, `AUTH_TOKEN_DAYS`,
`AUTH_BOOTSTRAP_ADMIN_LOGIN`, `AUTH_BOOTSTRAP_ADMIN_PASSWORD` and
`AUTH_BOOTSTRAP_ADMIN_NICKNAME`, and as `--auth-*` command-line flags.

A complete example:

```toml
[auth]
allow_signup = true
token_days = 30
bootstrap_admin_login = "admin"
bootstrap_admin_password = "change-me"
bootstrap_admin_nickname = "Admin"
```

The same values through the environment:

```text
AUTH_ALLOW_SIGNUP=true
AUTH_TOKEN_DAYS=30
AUTH_BOOTSTRAP_ADMIN_LOGIN=admin
AUTH_BOOTSTRAP_ADMIN_PASSWORD=change-me
AUTH_BOOTSTRAP_ADMIN_NICKNAME=Admin
```

Rules:

- `bootstrap_admin_login` and `bootstrap_admin_password` must be set together;
  setting only one fails configuration validation.
- The bootstrap account is created only when the database has no administrator
  yet. An existing account with that login is promoted to `admin`.
- Registration creates `role = "user"`; the first registered user does **not**
  become an administrator automatically.
- With `allow_signup = false`, `POST /api/v1/auth/signup` returns `403`.
- Logins are 3–64 characters (`a-z`, `A-Z`, `0-9`, `_`, `-`, `.`); passwords
  are at least 8 characters and nicknames 1–64.

A one-off administrator can also be created without starting the server:

```bash
wepics-server admin create --login admin --password change-me --nickname Admin
# with a non-default data directory:
wepics-server admin create --path-data /srv/wepics --login admin --password change-me
```

`admin create` refuses a login that is already taken.

Administrators can change an existing account with:

```text
PATCH /api/v1/users/{id}   {"role": "admin", "nickname": "Admin"}
```

A user can edit their own nickname and password, but never their role:

```text
PATCH /api/v1/users/me     {"nickname": "Alice", "password": "new-password"}
```

Validation failures use `422 Unprocessable Entity` with per-field messages,
which the frontend renders under the matching input:

```json
{
  "error": "validation failed",
  "message": "validation failed",
  "errors": {
    "login": ["is already taken"],
    "password": ["must be at least 8 characters"]
  }
}
```

## Logging

Logging is configured by `[log]`, named sinks and per-module overrides. The
built-in defaults are:

```toml
[log]
level = "info"
format = "text"
rotate = "daily"
ansi = "auto"
on_error = "warn"
default = ["stderr", "app_file"]

[log.sinks.stderr]
type = "stderr"
level = "warn"

[log.sinks.app_file]
type = "file"
filename = "wepics.log"

[log.sinks.access_file]
type = "file"
filename = "access.log"
format = "tabbed"

[log.modules.access]
sinks = ["access_file"]
```

`stdout` is also a built-in sink, but it is not referenced by default. The
default application file is `data/logs/wepics.<date>.log`; the default access
file is `data/logs/access.<date>.log`.

### `[log]`

| Key | Values | Default | Meaning |
| --- | --- | --- | --- |
| `level` | `off`, `error`, `warn`, `info`, `debug`, `trace` | `info` | Default level for sinks and modules. |
| `format` | `text`, `json`, `csv`, `tabbed` | `text` | Default format. `csv` is file-only; `tabbed` is file-only and access-only. |
| `rotate` | `never`, `hourly`, `daily` | `daily` | File rotation, using local time. |
| `ansi` | `auto`, `always`, `never` | `auto` | Colors on streams. Files and JSON never use ANSI. |
| `on_error` | `warn`, `fail` | `warn` | What to do when a sink cannot be opened at startup. |
| `default` | list of sink names | `["stderr","app_file"]` | Sinks used by modules that do not override `sinks`. Must be non-empty and reference existing sinks. |

`NO_COLOR` disables `ansi = "auto"` on a terminal. With `on_error = "warn"` a
sink that cannot be opened is disabled and the server keeps starting; with
`fail` the first failure aborts startup.

### `[log.sinks.<name>]`

| Key | Meaning |
| --- | --- |
| `type` | `stderr`, `stdout` or `file`. Required. |
| `level` | Optional; inherits `[log].level`. `off` disables the sink. |
| `format` | Optional; inherits `[log].format`. |
| `rotate` | Optional; inherits `[log].rotate`. Ignored for streams. |
| `ansi` | Optional; inherits `[log].ansi`. Forced off for files and JSON. |
| `file` | File path resolved like other paths. Only for `type = "file"`. |
| `filename` | Bare file name under `<data>/logs`, for example `wepics.log`. Only for `type = "file"`. |

A file sink needs exactly one of `file` and `filename`. Two sinks resolving to
the same file are rejected.

Rotation puts the timestamp between the name and the extension:

```text
wepics.log  + daily  -> wepics.2026-12-04.log
wepics.log  + hourly -> wepics.2026-12-04-13.log
wepics.log  + never  -> wepics.log
```

`access.log` and `wepics.log` therefore become `access.2026-12-04.log` and
`wepics.2026-12-04.log` by default.

Formats:

- **text** — human-readable line with local time, level, logical module and
  fields. Example:
  ```text
  2026-12-04 15:13:03.879 +0700  INFO indexer: indexed 42 files
  ```
- **json** — one JSON object per line with `timestamp`, `level`, `module`,
  `target` and a `fields` object. Target prefixes such as `wepics_server::` are
  removed.
- **csv** — a header row followed by CSV rows. File-only. Headers:
  ```text
  timestamp,level,module,target,message,fields
  ```
  An access-only CSV sink uses:
  ```text
  timestamp,ip,host,status,method,bytes_in,bytes_out,duration_ms,uri,user_agent,referer,origin
  ```
  The header is written when a file is created or rotated; an existing
  non-empty file is not given a second header.
- **tabbed** — nginx-like access format, file-only, allowed only for a sink
  used exclusively by the `access` module. It uses local time, client IP,
  status, method, human-readable sizes, duration, host + path + query, and the
  `User-Agent`, `Referer` and `Origin` headers.

Example (tabs are shown as `\t`):

```text
2026-11-22 01:17:56.534 +0700 \t5.77.14.53 \t200 GET \t↓1.02K \t↑12.4M \t32ms \twp.example.org/api/albums/root/images/H4eqbp0_SAw/thumb/w480 \t"Mozilla/5.0 ..." \thttps://wp.example.org/ \t-
```

`↓` is bytes received (request head and body); `↑` is bytes sent (response
head and actual streamed body). Sizes include HTTP headers, so a GET request is
not reported as zero. Decimal places are kept: `1.00K`, `1.30M`, `12.4M`.

### `[log.modules.<name>]`

Built-in modules:

```text
core, http, access, db, indexer, thumbnail, transcode, storage
```

`preview` is an alias for `thumbnail` + `transcode`. Explicit
`[log.modules.thumbnail]` and `[log.modules.transcode]` override the alias.

| Key | Meaning |
| --- | --- |
| `level` | Optional; inherits `[log].level`. `off` silences the module. |
| `sinks` | Optional; inherits `[log].default`, except `access`, which defaults to `access_file`. |

A module uses its configured sinks, or `log.default` when it has no `sinks`.
The event must satisfy both the module threshold and the sink threshold:

```text
event <= min(module.level, sink.level)
```

In severity terms: the event must be at least as severe as the more restrictive
of the two levels. For example, `module = debug` and `sink = info` lets
`error`, `warn` and `info` through, but drops `debug` and `trace`. `off` on
either side drops the event.

Examples:

```toml
# Keep the main log at info, but send three modules to a separate file.
[log.sinks.debug_file]
type = "file"
filename = "debug.log"
level = "debug"

[log.modules.indexer]
level = "debug"
sinks = ["debug_file"]

[log.modules.thumbnail]
level = "trace"
sinks = ["debug_file"]

[log.modules.transcode]
level = "trace"
sinks = ["debug_file"]
```

### Access log

`access` events are emitted separately from the general application log. They
carry:

- `method`, `path`, redacted `query`;
- `status`, `duration_ms`;
- `bytes_in`, `bytes_out`;
- `ip`, `host`;
- `user_agent`, `referer`, `origin`.

The client IP is taken from `X-Forwarded-For` → `X-Real-IP` →
`CF-Connecting-IP` → the peer address. The host comes from the `Host` header
without the port. Query parameter `sign` is always written as `sign=***`.

### Startup and shutdown markers

Every active sink receives a startup marker when the server starts. Text and
JSON use a normal log record; CSV and tabbed use a `# wepics-server started
<time>` comment line. File markers are flushed immediately, so the main file
log already contains the marker while the server is running. CSV headers are
written before the marker.

Graceful shutdown is triggered by Ctrl+C, Ctrl+Break, Ctrl+Close and
Ctrl+Shutdown on Windows, and SIGINT/SIGTERM on Unix. It logs:

```text
INFO core: shutdown requested signal=ctrl-break
INFO core: server stopped successfully
```

A server error or a 10-second drain timeout logs an `ERROR` and the process
exits non-zero. Forced termination (`kill -9`, `Stop-Process -Force`) cannot be
intercepted.

### Logging environment and CLI

Global keys:

```text
LOG_LEVEL, LOG_FORMAT, LOG_ROTATE, LOG_ANSI, LOG_ON_ERROR, LOG_DEFAULT
--log-level, --log-format, --log-rotate, --log-ansi, --log-on-error, --log-default
```

Named sinks and modules use `__` because names may contain single underscores:

```text
LOG_SINK__<NAME>__TYPE
LOG_SINK__<NAME>__LEVEL
LOG_SINK__<NAME>__FORMAT
LOG_SINK__<NAME>__ROTATE
LOG_SINK__<NAME>__ANSI
LOG_SINK__<NAME>__FILE
LOG_SINK__<NAME>__FILENAME

LOG_MODULE__<NAME>__LEVEL
LOG_MODULE__<NAME>__SINKS
```

Command line:

```bash
wepics-server \
  --log-level debug \
  --log-sink app_file.level=info \
  --log-sink app_file.rotate=never \
  --log-module indexer.level=trace \
  --log-module access.sinks=access_file,stderr
```

TOML names are lowercase and match `[a-z][a-z0-9_]*` without `__`; the
equivalent environment segment is uppercase (`APP_FILE` for `app_file`).
Unknown fields, unknown modules and empty lists are errors. `RUST_LOG` is not
used; the `[log]` configuration is the only routing and filtering source.

## Environment and command line

Every key follows the same mapping:

```text
<Section>.<key>  ->  <SECTION>_<KEY>  ->  --<section>-<key>
```

Examples:

| TOML | Environment | CLI |
| --- | --- | --- |
| `serve.http_port` | `SERVE_HTTP_PORT` | `--serve-http-port` |
| `serve.rest_concurrency` | `SERVE_REST_CONCURRENCY` | `--serve-rest-concurrency` |
| `path.data` | `PATH_DATA` | `--path-data` |
| `indexer.video_codecs` | `INDEXER_VIDEO_CODECS` | `--indexer-video-codecs` |
| `preview.transcode.time` | `PREVIEW_TRANSCODE_TIME` | `--preview-transcode-time` |
| `preview.scheduler.max_jobs` | `PREVIEW_SCHEDULER_MAX_JOBS` | `--preview-scheduler-max-jobs` |
| `preview.scheduler.frame_jobs` | `PREVIEW_SCHEDULER_FRAME_JOBS` | `--preview-scheduler-frame-jobs` |
| `preview.scheduler.transcode_jobs` | `PREVIEW_SCHEDULER_TRANSCODE_JOBS` | `--preview-scheduler-transcode-jobs` |
| `tools.ffmpeg` | `TOOLS_FFMPEG` | `--tools-ffmpeg` |
| `cache.static_recheck_ms` | `CACHE_STATIC_RECHECK_MS` | `--cache-static-recheck-ms` |

Values are validated after the layers are merged. Precedence is per field: an
environment variable can replace one sink field while the rest of that sink
still comes from `server.toml`.

## Examples

### LAN server

```toml
[serve]
host = "0.0.0.0"
http_port = 33680
https_port = 33643

[path]
data = "data"
media = "data/media"

[indexer]
video_codecs = ["h264", "h265", "av1", "vp9", "*"]

[preview]
sizes = [144, 240, 360, 480, 720, 1080]
```

### Public HTTPS behind a reverse proxy

```toml
[serve]
host = "127.0.0.1"
http_port = 33680
https_port = 33643
public_url = "https://gallery.example.com"
```

Terminate TLS at the proxy if you prefer; keep `public_url` set so canonical
and Open Graph links use the public origin.

### Debug one module without noisy logs elsewhere

```toml
[log]
level = "info"

[log.modules.indexer]
level = "debug"
sinks = ["app_file"]
```

### JSON logs to a file

```toml
[log.sinks.app_file]
type = "file"
filename = "wepics.log"
format = "json"
rotate = "daily"
```

### Docker-style logs to stderr

```toml
[log]
default = ["stderr"]

[log.sinks.stderr]
type = "stderr"
level = "info"

[log.modules.access]
sinks = ["stderr"]
```

The same via environment:

```text
LOG_DEFAULT=stderr
LOG_SINK__STDERR__LEVEL=info
LOG_MODULE__ACCESS__SINKS=stderr
```

## Validation and startup report

Common validation rules:

- `serve.host` must be an IP address; ports must be 1–65535; `bind_attempts`
  and `preview.transcode.time` must be greater than zero.
- `preview.sizes` must be non-empty and positive; entries are sorted and
  deduplicated.
- Explicit `preview.scheduler.*` or `serve.rest_concurrency` values must be
  greater than zero; omitted keys use the adaptive CPU-based defaults.
- `log.default` and `log.modules.<name>.sinks` must be non-empty and reference
  existing sinks.
- Log names must be lowercase `[a-z][a-z0-9_]*` without `__`.
- A file sink needs exactly one of `file` and `filename`; `filename` must be a
  plain name without separators.
- Two file sinks may not resolve to the same path.
- `format = "csv"` and `format = "tabbed"` are file-only; `tabbed` is also
  access-only.
- Unknown `LOG_*` variables, sink fields and module names are errors.

On startup the server prints a colorized report (unless `NO_COLOR` is set) with
the effective paths, listeners, TLS status, media extensions/codecs, and the
availability of FFmpeg, FFprobe and libvips. Unsupported names and missing
tools are marked so a bad environment is visible before the first request.