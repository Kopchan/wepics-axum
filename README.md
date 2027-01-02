<p align="center">
  <img src="assets/icons/color/app.svg" width="112" alt="Wepics Server">
</p>

<h1 align="center">Wepics Server</h1>

<p align="center">
  A self-hosted media gallery for images, GIFs, videos and audio.
</p>

<p align="center">
  <a href="https://github.com/Kopchan/wepics/releases/latest"><img src="https://img.shields.io/github/v/release/Kopchan/wepics?style=flat&amp;logo=github" alt="Latest release"></a>
  <a href="https://github.com/Kopchan/wepics/actions/workflows/release.yml"><img src="https://github.com/Kopchan/wepics/actions/workflows/release.yml/badge.svg" alt="Release workflow"></a>
</p>

Wepics Server turns a directory tree into a fast, self-hosted media library.
It indexes images, animations, SVG, video and audio, keeps the catalogue in
SQLite, generates WebP thumbnails and video previews, and serves a bundled
SPA/PWA over HTTP or HTTPS.

The server itself is a single Rust binary plus a built `site/` frontend. The
frontend sources live in `web/` and are compiled into `crates/server/site/` by
`just web-build`. There is no external database, message broker or media
service to run. Portable builds ship an LGPL FFmpeg and a prebuilt libvips
beside the executable, so the same layout works from a folder, an AppImage, a
DMG, an MSI/NSIS installer or the Docker image. Portable archives also include
the `wepics-launcher` binary, the `shims/` command wrappers and a lowercase
`site/` directory.

## Features

- **Albums from folders** — nested albums, natural name sorting, album covers,
  media counts and duplicate detection by content hash.
- **Broad media support** — JPEG, PNG, WebP, TIFF and AVIF stills, plus
  HEIC/HEIF when the libvips build has the decoder; GIF, APNG, animated WebP
  and AVIF; SVG; MP4, M4V, MKV, MOV, WebM, AVI, MPG and MPEG video; MP3, FLAC,
  OGG, M4A, AAC and Opus audio.
- **Previews** — libvips thumbnails in several sizes, audio cover art, extracted
  video frames, and short H.264 video previews with hardware-encoder
  auto-detection when FFmpeg supports it.
- **A real gallery UI** — responsive SPA/PWA with album lines, a big viewer,
  sorting, themes and other display customisation.
- **Safe delivery** — signed media links, expiring preview URLs, CORS, Brotli /
  Gzip compression, static caching and server-side Open Graph tags for shared
  album links.
- **Self-contained storage** — SQLite database, generated TLS certificate and
  key, cache and logs all live under one data directory. Media stays where it
  is; the server only reads it.
- **Portable and container-friendly** — native builds for Linux x64/arm64,
  Windows x64/arm64 and Apple Silicon macOS, plus a multi-arch `linux/amd64` /
  `linux/arm64` container image.
- **Configurable logging** — text, JSON, CSV and an nginx-like `tabbed` access
  format; named sinks, per-module levels, local-time rotation and optional
  stdout/stderr delivery.

## Screenshots

<p align="center">
  <img src="docs/example/images_and_albums.png" alt="Albums and images">
</p>

<details>
<summary>More screenshots</summary>

<p align="center">
  <img src="docs/example/album_lines.png" alt="Album lines">
</p>

<p align="center">
  <img src="docs/example/big_view.png" alt="Big view">
</p>

<p align="center">
  <img src="docs/example/customization.png" alt="Customization">
</p>

<p align="center">
  <img src="docs/example/sorting.png" alt="Sorting">
</p>

<p align="center">
  <img src="docs/example/launch_report.png" alt="Launch report">
</p>

</details>

## Download

The commands below use the bootstrap script: it downloads `wepics-get` and
asks for the install directory and options before writing anything to the
system. Windows also has an interactive NSIS installer; portable archives and
the older packages are under the spoiler. All links point to the
[latest GitHub release](https://github.com/Kopchan/wepics/releases/latest).

[`docker/compose.wepics-server.yaml`](docker/compose.wepics-server.yaml) always
pulls `ghcr.io/kopchan/wepics-server:latest`; use **Download raw file** to save
it. The release body also contains a version-pinned
`compose.wepics-server_<version>.yaml` and build provenance attestations.

<!-- downloads:start -->
**Windows**
```powershell
irm https://github.com/Kopchan/wepics-axum/releases/latest/download/wepics-get.ps1 | iex
```

**Linux / macOS**
```bash
curl -fsSL https://github.com/Kopchan/wepics-axum/releases/latest/download/wepics-get.sh | bash
```

<details>
<summary>Interactive installer (Windows)</summary>

<table>
  <thead><tr><th>Windows x64</th><th>Windows arm64</th></tr></thead>
  <tbody><tr>
    <td><a href="https://github.com/Kopchan/wepics-axum/releases/download/v0.5.0/wepics-setup.exe"><img src="https://img.shields.io/badge/-setup.exe-0078D4?style=flat&amp;logo=data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCI+PHBhdGggZmlsbD0iI2ZmZiIgZD0iTTAgMy42IDkuNiAyLjN2OUgwek0xMC44IDIuMSAyNCAwdjExLjNIMTAuOHpNMCAxMi43aDkuNnY5TDAgMjAuNHpNMTAuOCAxMi43SDI0VjI0bC0xMy4yLTEuN3oiLz48L3N2Zz4=&amp;logoColor=white" alt="setup.exe"></a></td>
    <td><a href="https://github.com/Kopchan/wepics-axum/releases/download/v0.5.0/wepics-setup-arm64.exe"><img src="https://img.shields.io/badge/-setup.exe-0078D4?style=flat&amp;logo=data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCI+PHBhdGggZmlsbD0iI2ZmZiIgZD0iTTAgMy42IDkuNiAyLjN2OUgwek0xMC44IDIuMSAyNCAwdjExLjNIMTAuOHpNMCAxMi43aDkuNnY5TDAgMjAuNHpNMTAuOCAxMi43SDI0VjI0bC0xMy4yLTEuN3oiLz48L3N2Zz4=&amp;logoColor=white" alt="setup.exe"></a></td>
  </tr></tbody>
</table>

</details>

<details>
<summary>Easy install scripts</summary>

<table>
  <thead><tr><th>Windows</th><th>Linux / macOS</th></tr></thead>
  <tbody><tr>
    <td><a href="https://github.com/Kopchan/wepics-axum/releases/latest/download/wepics-get.ps1"><img src="https://img.shields.io/badge/-wepics--get.ps1-5391FE?style=flat&amp;logo=powershell&amp;logoColor=white" alt="ps1"></a></td>
    <td><a href="https://github.com/Kopchan/wepics-axum/releases/latest/download/wepics-get.sh"><img src="https://img.shields.io/badge/-wepics--get.sh-4EAA25?style=flat&amp;logo=gnu-bash&amp;logoColor=white" alt="sh"></a></td>
  </tr></tbody>
</table>

</details>

<details>
<summary>Portable archives</summary>

<table>
  <thead>
    <tr>
      <th></th>
      <th><img src="https://cdn.jsdelivr.net/gh/devicons/devicon@2.16.0/icons/linux/linux-original.svg" height="22" alt="Linux"><br>Linux</th>
      <th><img src="https://cdn.jsdelivr.net/gh/devicons/devicon@2.16.0/icons/windows8/windows8-original.svg" height="22" alt="Windows"><br>Windows</th>
      <th><img src="https://cdn.simpleicons.org/apple/ffffff" height="22" alt="macOS"><br>macOS</th>
    </tr>
  </thead>
  <tbody>
    <tr><th>x64</th><td><a href="https://github.com/Kopchan/wepics-axum/releases/download/v0.5.0/wepics-server_0.5.0_portable_linux_x64.tar.gz"><img src="https://img.shields.io/badge/-portable%20tar.gz-6E6E6E?style=flat&amp;logo=gnu&amp;logoColor=white" alt="portable tar.gz"></a></td><td><a href="https://github.com/Kopchan/wepics-axum/releases/download/v0.5.0/wepics-server_0.5.0_portable_windows_x64.zip"><img src="https://img.shields.io/badge/-portable%20zip-6E6E6E?style=flat&amp;logo=7zip&amp;logoColor=white" alt="portable zip"></a></td><td>&mdash;</td></tr>
    <tr><th>arm64</th><td><a href="https://github.com/Kopchan/wepics-axum/releases/download/v0.5.0/wepics-server_0.5.0_portable_linux_arm64.tar.gz"><img src="https://img.shields.io/badge/-portable%20tar.gz-6E6E6E?style=flat&amp;logo=gnu&amp;logoColor=white" alt="portable tar.gz"></a></td><td><a href="https://github.com/Kopchan/wepics-axum/releases/download/v0.5.0/wepics-server_0.5.0_portable_windows_arm64.zip"><img src="https://img.shields.io/badge/-portable%20zip-6E6E6E?style=flat&amp;logo=7zip&amp;logoColor=white" alt="portable zip"></a></td><td><a href="https://github.com/Kopchan/wepics-axum/releases/download/v0.5.0/wepics-server_0.5.0_portable_macos_arm64.tar.gz"><img src="https://img.shields.io/badge/-portable%20tar.gz-6E6E6E?style=flat&amp;logo=gnu&amp;logoColor=white" alt="portable tar.gz"></a></td></tr>
  </tbody>
</table>

</details>

<details>
<summary>Wepics App</summary>

<table>
  <thead>
    <tr>
      <th></th>
      <th><img src="https://cdn.jsdelivr.net/gh/devicons/devicon@2.16.0/icons/linux/linux-original.svg" height="22" alt="Linux"><br>Linux</th>
      <th><img src="https://cdn.jsdelivr.net/gh/devicons/devicon@2.16.0/icons/windows8/windows8-original.svg" height="22" alt="Windows"><br>Windows</th>
      <th><img src="https://cdn.simpleicons.org/apple/ffffff" height="22" alt="macOS"><br>macOS</th>
    </tr>
  </thead>
  <tbody>
    <tr><th>x64</th><td><a href="https://github.com/Kopchan/wepics-axum/releases/download/v0.5.0/wepics-app_0.5.0_portable_linux_x64.tar.gz"><img src="https://img.shields.io/badge/-portable%20tar.gz-6E6E6E?style=flat&amp;logo=gnu&amp;logoColor=white" alt="portable tar.gz"></a></td><td><a href="https://github.com/Kopchan/wepics-axum/releases/download/v0.5.0/wepics-app_0.5.0_portable_windows_x64.zip"><img src="https://img.shields.io/badge/-portable%20zip-6E6E6E?style=flat&amp;logo=7zip&amp;logoColor=white" alt="portable zip"></a></td><td>&mdash;</td></tr>
    <tr><th>arm64</th><td><a href="https://github.com/Kopchan/wepics-axum/releases/download/v0.5.0/wepics-app_0.5.0_portable_linux_arm64.tar.gz"><img src="https://img.shields.io/badge/-portable%20tar.gz-6E6E6E?style=flat&amp;logo=gnu&amp;logoColor=white" alt="portable tar.gz"></a></td><td><a href="https://github.com/Kopchan/wepics-axum/releases/download/v0.5.0/wepics-app_0.5.0_portable_windows_arm64.zip"><img src="https://img.shields.io/badge/-portable%20zip-6E6E6E?style=flat&amp;logo=7zip&amp;logoColor=white" alt="portable zip"></a></td><td><a href="https://github.com/Kopchan/wepics-axum/releases/download/v0.5.0/wepics-app_0.5.0_portable_macos_arm64.tar.gz"><img src="https://img.shields.io/badge/-portable%20tar.gz-6E6E6E?style=flat&amp;logo=gnu&amp;logoColor=white" alt="portable tar.gz"></a></td></tr>
  </tbody>
</table>

</details>

<details>
<summary>Other downloads</summary>

- [compose.wepics-server_0.5.0.yaml](docker/compose.wepics-server.yaml
- [wepics-get_linux_arm64](https://github.com/Kopchan/wepics-axum/releases/download/v0.5.0/wepics-get_linux_arm64)
- [wepics-get_linux_x64](https://github.com/Kopchan/wepics-axum/releases/download/v0.5.0/wepics-get_linux_x64)
- [wepics-get_macos_arm64](https://github.com/Kopchan/wepics-axum/releases/download/v0.5.0/wepics-get_macos_arm64)
- [wepics-get_windows_arm64.exe](https://github.com/Kopchan/wepics-axum/releases/download/v0.5.0/wepics-get_windows_arm64.exe)
- [wepics-get_windows_x64.exe](https://github.com/Kopchan/wepics-axum/releases/download/v0.5.0/wepics-get_windows_x64.exe)
- [wepics-launcher_0.5.0_aarch64.AppImage](https://github.com/Kopchan/wepics-axum/releases/download/v0.5.0/wepics-launcher_0.5.0_aarch64.AppImage)
- [wepics-launcher_0.5.0_amd64.deb](https://github.com/Kopchan/wepics-axum/releases/download/v0.5.0/wepics-launcher_0.5.0_amd64.deb)
- [wepics-launcher_0.5.0_arm64.deb](https://github.com/Kopchan/wepics-axum/releases/download/v0.5.0/wepics-launcher_0.5.0_arm64.deb)
- [wepics-launcher_0.5.0_x86_64.AppImage](https://github.com/Kopchan/wepics-axum/releases/download/v0.5.0/wepics-launcher_0.5.0_x86_64.AppImage)
- [wepics-server_0.5.0_macos_aarch64.dmg](https://github.com/Kopchan/wepics-axum/releases/download/v0.5.0/wepics-server_0.5.0_macos_aarch64.dmg)
- [wepics-server_0.5.0_windows_x64_en-US.msi](https://github.com/Kopchan/wepics-axum/releases/download/v0.5.0/wepics-server_0.5.0_windows_x64_en-US.msi)

</details>

<details>
<summary>Verify downloads</summary>

Every download and the container image carry a GitHub build provenance
attestation. Verify them with the [GitHub CLI](https://cli.github.com):

```bash
gh attestation verify <file> --repo Kopchan/wepics-axum
gh attestation verify oci://ghcr.io/kopchan/wepics-server:0.5.0 --repo Kopchan/wepics-axum
```

</details>
<!-- downloads:end -->

macOS builds are Apple Silicon only; there is no Intel macOS asset. The compose
button uses the latest image; see [docker/README.md](docker/README.md) for
ports, volumes, configuration and verification commands.

## Launcher

Portable archives and installers ship the `wepics-launcher` binary next to
`wepics-server` (the `wepics` command is the shim/symlink to it). It starts
and stops the server in the background, runs the server CLI, manages login
startup and provides a tray icon. The same launcher works with either a native
binary or the Docker image; the active engine is stored in `launcher.toml`.

```text
wepics-get             interactive installer (native or Docker)
wepics                 interactive menu, or the tray when started without a console
wepics setup           add to PATH, configure login startup, storage and config files
wepics library         edit the virtual Library tree (sources, folders, order)
wepics storage         show or change where media and the database live
wepics backup          create a consistent SQLite database backup
wepics install         download and install or update the server
wepics start --tray    start the server and show the tray icon
wepics stop|restart
wepics status|open|logs [-f]
wepics config          show paths, values and server defaults
wepics trust-cert      trust the local HTTPS certificate in the OS store
wepics uninstall       remove program files and OS integration (--purge removes data)
wepics cli ...         pass arguments to wepics-server
wepics tray            start the tray in the background
wepics tray --foreground  keep the tray in this terminal (debugging)
wepics menu            force the interactive menu
```

`wepics-get` asks whether to install for the current user or for all users,
then for the engine and directory. The local-user layout is the default: code
lives under `%LOCALAPPDATA%\Programs\Wepics\Server` on Windows,
`~/.local/opt/wepics/server` on Linux and `~/Applications/Wepics Server.app`
on macOS; configuration, data, cache, logs and runtime files follow the OS
conventions (see `docs/INSTALL_LAYOUT.md`). A system install can add a boot
task/service that starts before login and stores shared data under
`ProgramData`, `/var/lib` or `/Library/Application Support`.
For the media library it offers the internal folder (`Media/` / `media`), an
external folder (`~/Pictures/Wepics` by default), or the virtual `Library`
(with existing `~/Pictures`, `~/Videos` and `~/Music` folders offered as
sources; edit later with `wepics library`). The database can stay internal
(`<data>/Database/wepics.db` or `database/wepics.db`), be placed inside the
media folder (`<media>/.wepics/wepics.db`), or beside it
(`<parent>/<media-name>.wepics/wepics.db`).
If an installation already exists, it offers to update and restart it or to
stop and remove the installed version while keeping `data/` and `media/`.

The selected paths are written to the server's `server.toml` (`path.media` and
`path.database`, plus the other `[path]` keys), which is the source of truth;
the launcher no longer overrides explicitly configured keys on start.
`wepics storage` (or `wepics setup`) changes the locations later:

```text
wepics storage --media external --media-dir ~/Pictures/Wepics --database inside
wepics storage --media internal --database internal
```

With Docker the chosen media folder is mounted into `/media`; an inside
database uses `/media/.wepics/wepics.db`, a beside database is mounted at `/db`,
and an internal database uses the host database folder mounted at
`/data/database`.

### Virtual Library

`wepics library` (also available from the launcher menu) manages the virtual
library stored in SQLite. It enables `[media] mode = "library"` in
`server.toml` and edits `media_sources` / `album_sources`:

- **Folder sources** - each source is a real folder on disk (`media_sources`);
  its contents become virtual albums without symlinks or copying. On first use
  the wizard offers existing `~/Pictures`, `~/Videos` and `~/Music` folders
  (`~/Movies` on macOS, XDG folders on Linux), and any other folder can be
  added.
- **Virtual albums** - create container albums and move source folders into
  them; only `parent_id`, `albums.path` and ordering change in the database.
- **Tree keys** - `Up`/`Down` select, `Left`/`Right` collapse/expand, `Space`
  toggles the selected folder (`on`/`off`, with nested folders inheriting the
  parent), `c` enables every nested folder explicitly, `Ctrl+Up`/`Ctrl+Down`
  (or `j`/`k`) change order, `m` moves the album to another virtual parent or adds its folder as an
  additional source of the hovered album, `f` toggles a flat folder (nested
  files become `sub/file.jpg` names without child albums), `c` toggles
  include-children inheritance, `r` renames an album, `u` unlinks a virtual
  folder or source binding with soft deletion (`deleted_at`), preserving
  media/tags/relations; re-adding the same folder revives it, `s` resets to
  the saved state, `Space` on a `source N` row toggles
  that source individually, `a` adds a folder source, `n` creates a virtual
  album, `q` quits (asking whether to save or discard changes).
- **Off folders** stay visible only to admins and their media is removed from
  the index until they are switched back on.
- **Docker** - compose mounts every enabled source at `/sources/<id>` and sets
  `MEDIA_MODE=library`, `MEDIA_ROOT_NAME` and `MEDIA_SOURCES_ROOT=/sources`, so
  the container uses the same virtual tree with container-side paths.

The server `[media]` settings:

```toml
[media]
mode = "library"          # legacy (path.media only) | library
root_name = "Library"     # virtual root album name

[[media.sources]]
id = "pictures"
path = "~/Pictures"
type = "folder"
enabled = true
virtual_parent = ""       # optional virtual album path under the root
```

Legacy mode stays the default when `[media]` and `[[media.sources]]` are not
configured, so existing `path.media` setups continue to work unchanged.

`wepics install` downloads the portable archive for the current platform from
GitHub Releases, keeps an existing `data/` directory, backs up the existing
SQLite database into a timestamped file under a `Backups` folder beside it
before replacing files, and runs `wepics-server --version` afterwards.
`wepics-get` updates and the Windows setup.exe installer take the same database
backup before updating an existing installation; the Windows installer aborts
the update if the backup cannot be created. A manual backup is available with
`wepics backup`, and `wepics backup --output <folder> --label <name>` chooses
the destination and filename label. Use `--engine docker` to generate a
compose file and run the published image instead; both engines use the same
ports and cannot run at the same time. `wepics start` prints the server's
colored startup report, and `wepics status` shows the actual bound port even
when the configured one was busy.

Launcher settings live in `launcher.toml` in the OS configuration directory
(`%APPDATA%\Wepics\Server\Configs`, `~/.config/wepics/server` or
`~/Library/Application Support/Wepics/Server/Configs`). Portable/all-in-one
folders keep `data/config/launcher.toml`; the old `<root>/launcher.toml` is
still read as a fallback. The important keys are `engine.mode`,
`server.http_port`, `server.https_port`, `native.install_dir` and
`startup.with_tray`. The tray menu can start and stop the active engine and
switch between native and Docker once both are installed.

## Configuration

The server creates `server.toml` with documented defaults on first start in the
OS configuration directory (or `data/config/server.toml` in the all-in-one
layout); legacy `config.toml` is read as a fallback. The installer writes the
resolved paths into it. Values are layered, from lowest to highest priority:

1. `server.toml` (legacy fallback `config.toml`)
2. environment variables (`SERVE_HTTP_PORT`, `PATH_DATA`, ...)
3. command-line flags (`--serve-http-port`, `--path-data`, ...)

A key has the same name in every layer:

```text
serve.http_port  ->  SERVE_HTTP_PORT  ->  --serve-http-port
```

A minimal configuration:

```toml
[serve]
host = "0.0.0.0"
http_port = 33680
https_port = 33643

[path]
data = "data"
media = "data/media"
```

Defaults worth knowing:

- HTTP `33680`, HTTPS `33643`; a self-signed certificate and key are generated
  under the certificate directory when missing. The launcher opens `https://` by default; the
  installer can add the certificate to the trust store, or run `wepics
  trust-cert` later.
- Server defaults: media root `data/media`, SQLite database
  `data/database/wepics.db`. Installer-managed layouts may point these elsewhere
  (see the launcher section above).
- Logs `wepics.<date>.log` and `access.<date>.log` in the log directory
  (`data/logs` in the all-in-one layout); the access log uses the nginx-like
  `tabbed` format by default.
- `--help` lists every command-line flag.

After starting the server, open `https://localhost:33643` (accept the generated
self-signed certificate once or trust it via `wepics trust-cert` / the installer
option).

The full reference — every key, list tokens, TLS, media tools, logging sinks
and modules, environment/CLI mapping and examples — is in
[docs/CONFIGURATION.md](docs/CONFIGURATION.md). Media tool details and
licensing are in [docs/MEDIA_TOOLS.md](docs/MEDIA_TOOLS.md).

## API

Interactive Swagger UI is served by the binary at
`https://localhost:33643/api/docs/` (the bare `/api/docs` redirects there). The
machine-readable OpenAPI 3.1 document is at `/api/openapi.json`; it is generated
from the handlers and schemas at build time, so it cannot drift from the code.
Use it for client generation or any other OpenAPI tool. The meta-filter syntax
and accepted values are documented on the `filter`/`mfilter` parameters in
Swagger UI.

Authentication uses `Authorization: Bearer` tokens issued by
`/api/v1/auth/signup`, `/api/v1/auth/login` and revoked by
`/api/v1/auth/logout`; administrators list accounts at `/api/v1/users`.

The first administrator is explicit: set
`auth.bootstrap_admin_login`/`auth.bootstrap_admin_password`, run
`wepics-server admin create`, or let an administrator assign the role with
`PATCH /api/v1/users/{id}`. A user edits their own profile at
`PATCH /api/v1/users/me` and cannot change their own role. See
[auth configuration](docs/CONFIGURATION.md#auth) for the full rules.

Album visibility is `access = inherit | private | members | public` plus
per-user rules at `/api/v1/album/{hash}/access`; `hidden` albums stay out of
lists but still open by hash or alias. Tags are managed under `/api/v1/tags`
(approved, pending requests and personal), can be nested through parent tags,
and attach to media, an album or a whole subtree at
`/api/v1/album/.../tag`.

## Media filters

`GET /api/v1/album/{hash}/media` accepts a Danbooru-style meta filter:

```text
?filter=pixels:>5M,size:<=1M,-date:2024-01-01..2024-12-31,ratio:>=16:9
```

Conditions are comma-separated and ANDed; a leading `-` negates one. Album
endpoints (`/album/{hash}` and `/childs`) accept the same syntax as `mfilter`
and apply it to media previews.

| Field | Meaning |
| --- | --- |
| `width`, `height` | Pixels. |
| `pixels`, `mpixels` | Total pixels / megapixels. |
| `size`, `filesize` | Bytes. |
| `ratio` | Width divided by height, rounded to two decimals. |
| `date` | File timestamp, UTC. |
| `duration` | Seconds. |
| `framerate`, `frames` | Frames per second and frame count. |
| `bitrate` | Bits per second. |
| `rating` | Rating level. |
| `type` | `img`, `vid`, `aud`, `ani`, `vec`; separate values with `/`. |
| `ext`, `filetype` | Extension without the dot; separate values with `/`. |
| `hash` | Media hash. |

Values accept `100`, `100..200`, `100...200`, `100..`, `..200`, `<`, `<=`,
`>`, `>=`. Counts use `K`/`M`/`B` (1000-based), sizes use `K`/`M`/`G`
(1024-based), durations accept `s`, `m`, `h` and `mm:ss`, and ratios accept
`16:9`, `16/9` or `1.78`. Add `~N%` for an approximate match:
`duration:30~5%`.

Negating a nullable field also matches rows where it is missing, so
`-date:2024-01-01..2024-12-31` keeps undated files. To drop whole album
subtrees from a nested selection, add `?nest&exclude=<album>,<album>` where each
album is a hash or alias; `/album` and `/childs` use `mexclude` together with
`mnest`. `GET /api/v1/albums/resolve?query=...` resolves a single album by hash,
alias, folder name or title.

## Development

Commit conventions, required checks and the pull request flow are described in
[docs/CONTRIBUTING.md](docs/CONTRIBUTING.md).

### Environment setup

The repository is driven by [`just`](https://github.com/casey/just). Install
`just` first (for example `cargo install just` or your package manager); the
recipes then install the rest of the toolchain.

```bash
just setup-dev   # Rust (if missing), libvips, FFmpeg/ffprobe, cargo-audit, cargo-outdated, cargo-packager
just doctor-dev  # verify Rust, cargo-packager, Node/pnpm and the media tools
```

The frontend in `web/` requires Node.js 22+, pnpm (`corepack enable`) and
`just web-install`. Run it locally with `just web-dev` and build it with
`just web-build`; the output goes to `crates/server/site/`.

For a runtime-only machine:

```bash
just setup       # libvips + FFmpeg/ffprobe
just tools       # download LGPL FFmpeg + prebuilt libvips sources into crates/server/tools/sources/, verify and stage into crates/server/tools/
```

`just setup-dev` uses `winget`/`scoop` on Windows, `brew` on macOS and `apt` on
Linux. Review the recipes if you prefer to install packages manually. Recipes
that build, run or test the server or the full workspace (`server-dev`,
`server-prod`, `server-build`, `server-dist`, `build`, `test`, `server-test`,
`deps-build`, and `launcher-build`) go through `crates/server/scripts/cargo-tools.*`, which
points the build at `crates/server/tools/sources/vips` when that directory
contains a libvips library and otherwise uses the system installation. The app
and installer build recipes use plain `cargo`.

### Main recipes

The root `justfile` loads the package justfiles as private native modules
(`backend`, `desktop`, `web`). Prefixed recipes in the root are compatibility
wrappers for `backend::*`, `desktop::*` and `web::*`, grouped by the standard
categories. The modules stay callable directly (for example
`just backend::dev` or `just --list backend`). Root aliases `just app` and
`just server` map to `app-run` and `server-run`.

| Recipe | What it does |
| --- | --- |
| `just` | List recipes. |
| `just dev [args]` | Build and run the server and desktop app together in development mode; Ctrl+C stops both. |
| `just prod [args]` | Build and run the server and desktop app together in release mode; Ctrl+C stops both. |
| `just run [args]` | Run the built release server and desktop app together without rebuilding; Ctrl+C stops both. |
| `just run-dev [args]` | Run the built debug server and desktop app together without rebuilding; Ctrl+C stops both. |
| `just build [--data-dir=<path>]` | Build the web client and all Rust workspace release binaries. |
| `just check` | Type-check the full workspace. |
| `just check-all` | Type-check all workspace targets (tests, examples, ...). |
| `just test` | Run the full workspace test suite. |
| `just lint` | Run Clippy on the full workspace with warnings denied. |
| `just package` | Package the built server and desktop app separately. |
| `just dist [--data-dir=<path>]` | Build the full release and package both server and app. |
| `just web-install` | Install web dependencies from the frozen pnpm lockfile. |
| `just web-dev` / `just web-dev-host` | Run the Vite development server locally or exposed on the LAN. |
| `just web-build` | Install web dependencies and build `crates/server/site/`. |
| `just web-preview` | Preview the built web client; `just web-run` is an alias. |
| `just web-typecheck` / `just web-lint` | Type-check or lint the web client. |
| `just server-dev` / `just server-prod` | Build and run only the server in development/release mode. |
| `just server-build [--data-dir=<path>]` | Build the server release binary. |
| `just server-run [args]` / `just server-run-dev [args]` | Run the already-built release/debug server binary (`server-run` is a root wrapper for `backend::run`). |
| `just server-cli [args]` / `just server-cli-dev [args]` | Run the release/debug server CLI; no arguments prints `--help`. |
| `just server-package` | Package the built server and launcher with `cargo-packager`. |
| `just server-dist [--data-dir=<path>]` | Build the server, launcher and web bundle, then package the server without the app. |
| `just app-dev` / `just app-prod` | Build and run only the desktop app in development/release mode. |
| `just app-build` | Build the desktop app release binary. |
| `just app-run [args]` / `just app-run-dev [args]` | Run the already-built release/debug app binary (`app-run` is a root wrapper for `desktop::run`). |
| `just app-package` | Package the built desktop app as a portable archive in `dist/`. |
| `just app-dist` | Build the desktop app and package it as a portable archive. |
| `just launcher-build` | Build the launcher release binary. |
| `just launcher-run [args]` | Run the built release launcher; arguments are passed through; `just launcher` is an alias. |
| `just installer-build` | Build the `wepics-get` installer release binary. |
| `just wepics-get [args]` | Run the built interactive installer. |
| `just tools` | Fetch, verify and stage the portable media toolchain. |
| `just doctor` | Check the production media environment. |
| `just doctor-dev` | Check Rust, packaging, Node/pnpm and media tools. |

### Full recipe reference

Below are the public recipes from `justfile`. Recipes whose names start with
`_` are private OS-specific implementation details; use the public recipe
instead.

**Combined**

| Recipe | Description |
| --- | --- |
| `dev [args]` | Build and run the server and desktop app together in development mode via `crates/app/scripts/dev.*`; Ctrl+C stops both. |
| `prod [args]` | Build and run the server and desktop app together in release mode via `crates/app/scripts/dev.*`; Ctrl+C stops both. |
| `run [args]` | Run the built release server and desktop app together without rebuilding via `crates/app/scripts/dev.*`; Ctrl+C stops both. |
| `run-dev [args]` | Run the built debug server and desktop app together without rebuilding via `crates/app/scripts/dev.*`; Ctrl+C stops both. |
| `build [--data-dir=<path>]` | Build the web client and all Rust workspace release binaries. The optional `WEPICS_DATA_DIR` sets the compiled-in default data directory for the server. |
| `package` | Package the built server (`server-package`) and app (`app-package`) separately. |
| `dist [--data-dir=<path>]` | `build` followed by `package`. |

**Server**

| Recipe | Description |
| --- | --- |
| `server-dev` | Build and run only the server in development mode. |
| `server-prod` | Build and run only the server in release mode. |
| `server-run [args]` | Run `target/release/wepics-server` without rebuilding (root wrapper for `backend::run`). |
| `server-run-dev [args]` | Run `target/debug/wepics-server` without rebuilding. |
| `server-cli [args]` | Run the release server binary as a CLI; no arguments prints help. |
| `server-cli-dev [args]` | Run the debug server binary as a CLI; no arguments prints help. |
| `server-build [--data-dir=<path>]` | Build the server release binary. |
| `server-package` | Package the built server and launcher with `cargo-packager`; the staged `crates/server/tools/{ffmpeg,vips,LICENSES}` entries become `tools/` beside the executable. |
| `server-dist [--data-dir=<path>]` | `server-build`, `launcher-build`, `web-build` and `server-package` without the app. |

**App**

| Recipe | Description |
| --- | --- |
| `app-dev` | Build and run only the desktop app in development mode. |
| `app-prod` | Build and run only the desktop app in release mode. |
| `app-build` | Build the desktop app release binary `target/release/wepics`. |
| `app-run [args]` | Run the built release app without rebuilding (root wrapper for `desktop::run`). |
| `app-run-dev [args]` | Run the built debug app without rebuilding. |
| `app-package` | Package the built app as `dist/wepics-app_<version>_portable_<platform>_<arch>.zip` or `.tar.gz` with `wepics` and `LICENSE`. |
| `app-dist` | `app-build` followed by `app-package`. |

**Web**

| Recipe | Description |
| --- | --- |
| `web-install` | Install web dependencies from the frozen pnpm lockfile (root `Dependencies` group). |
| `web-dev` | Run the Vite development server. |
| `web-dev-host` | Run the Vite development server exposed on the LAN. |
| `web-build` | Install pnpm dependencies and build the Vue client into `crates/server/site/`. |
| `web-preview` | Preview the built web client (`web-run` alias). |
| `web-typecheck` | Type-check the web client. |
| `web-lint` | Lint the web client. |

**Launcher and installer**

| Recipe | Description |
| --- | --- |
| `launcher-build` | Build the launcher release binary. |
| `launcher-run [args]` | Run the built release launcher without rebuilding; arguments are passed through (`launcher` alias). |
| `installer-build` | Build the `wepics-get` installer release binary. |
| `wepics-get [args]` | Run the built interactive installer without rebuilding. |

**Media tools**

| Recipe | Description |
| --- | --- |
| `tools-fetch` | Download LGPL FFmpeg and prebuilt libvips into `crates/server/tools/sources/`. |
| `tools-check` | Verify the tools and reject GPL/nonfree FFmpeg builds. |
| `tools-stage` | Stage FFmpeg, libvips and the LGPL texts directly into `crates/server/tools/`. |
| `tools` | Run `tools-fetch`, `tools-check` and `tools-stage`. |

**Code quality and testing**

| Recipe | Description |
| --- | --- |
| `check` | `cargo check --workspace`. |
| `check-all` | `cargo check --workspace --all-targets`. |
| `test` | Run the full workspace test suite through the tool-aware Cargo wrapper. |
| `lint` | Clippy across the workspace with `-D warnings` on all targets and features. |
| `server-check` / `server-check-all` | Type-check the server crate / all server targets. |
| `server-test` / `server-lint` | Run server tests / Clippy on the server crate. |
| `app-check` / `app-check-all` | Type-check the app crate / all app targets. |
| `app-test` / `app-lint` | Run app tests / Clippy on the app crate. |

**Dependencies**

| Recipe | Description |
| --- | --- |
| `fetch` | Download dependencies without compiling. |
| `deps-build` | Pre-compile workspace dependencies with `cargo test --workspace --no-run`. |
| `deps-check` | Check for newer compatible versions in `Cargo.lock`. |
| `outdated` | Check for major updates in `Cargo.toml`. |
| `audit` | Check `Cargo.lock` for known RustSec vulnerabilities. |
| `update` | Update compatible dependency versions in `Cargo.lock`. |
| `tree` | Print the workspace dependency graph. |

**Environment diagnostics and setup**

| Recipe | Description |
| --- | --- |
| `doctor` | Check `vips`, `ffmpeg` and `ffprobe`. |
| `doctor-dev` | Check Rust, `cargo-packager`, Node/pnpm and the media tools. |
| `setup` | Install the production media handlers. |
| `setup-dev` | Install Rust, media handlers, audit tools, the packager and git hooks. |
| `setup-git-hooks` | Configure `.githooks` as the repository hooks path. |
| `setup-media-handlers` | Run both media-handler installers. |
| `setup-image-handler` | Install libvips for thumbnails. |
| `setup-video-handler` | Install FFmpeg/ffprobe for metadata, frames and previews. |
| `setup-rust` | Install the Rust toolchain if Cargo is missing. |
| `setup-audit-tools` | Install `cargo-audit` and `cargo-outdated`. |
| `setup-packager` | Install `cargo-packager`. |

### Package-local justfiles and modules

`crates/server/justfile`, `crates/app/justfile` and `web/justfile` are the
canonical sources for their package recipes, written without the package
prefix (`dev`, `build`, `test`, ...). The root justfile loads them as private
modules `backend`, `desktop` and `web`, so the root `just` listing shows flat
prefixed compatibility wrappers grouped by the standard categories
(`Development & Run`, `Build & Distribution`, ...). Modules remain callable
directly:

```bash
just backend::dev
just desktop::build
just web::build
just --list backend
just --list desktop
just --list web
```

Root recipes such as `build`, `package` and `dist` reference module recipes
(for example `web::build`, `backend::package`, `desktop::package`), while the
prefixed root recipes (`server-*`, `app-*`, `web-*`) forward to the module
recipes.

Root examples:

```bash
just                         # grouped root list with prefixed compatibility recipes
just --list backend          # server module recipes without the prefix
just run-dev                 # run the built debug server and desktop app together
just server                  # alias for server-run
just app                     # alias for app-run
just launcher                # alias for launcher-run
just web-run                 # alias for web-preview
just backend::dev            # call a module recipe directly
```

Inside `crates/server`, `crates/app` and `web`, the local justfiles work
directly with unprefixed recipes and the same standard categories; root
combined recipes are not available there:

```bash
# from crates/server
just dev
just run-dev
just build
just package
just dist
just test
just lint

# from crates/app
just dev
just prod
just build
just run
just package
just dist

# from web/
just install
just dev
just dev-host
just build
just preview
just run
just typecheck
just lint
```

Cross-package recipes stay available as hidden forwarding recipes with
explicit prefixes: from `crates/server` or `crates/app` you can run `just web-*`
and the other Rust package recipes, and from `web` you can run `just server-*`
and `just app-*`. They are intentionally omitted from `just --list`:

```bash
# from crates/server
just web-typecheck
just app-build

# from crates/app
just web-typecheck
just server-build

# from web/
just server-test
just app-check
```

### Project structure

```text
Cargo.toml           virtual Cargo workspace (`version`/`edition` in [workspace.package])
assets/
  icons/             shared icon set: color for app/web/installer, mono for server/launcher
crates/
  server/            `wepics-server` crate
    src/             process startup, config, API, indexer, hubs, logging and helpers
    tests/           integration tests
    migrations/      SQLite schema migrations, applied on startup
    scripts/         Cargo wrapper, media tool fetch/stage helpers and LGPL licenses
    data/            local dev config, database, media, cache, logs (ignored)
    site/            generated SPA/PWA bundle from `web/` (ignored)
    tools/           staged FFmpeg/vips/LICENSES plus `sources/` downloads (ignored)
  app/               `wepics-app` crate, binary `wepics` (desktop app)
    scripts/         combined server+app dev runner and portable app packaging helpers
  manager/           `wepics-manager` shared library for install, setup, storage, engine, tray helpers and UI
  launcher/          `wepics-launcher` binary, CLI/menu/tray
  installer/         `wepics-get` binary, NSIS installer template and release bootstrap scripts
  protocol/          IPC protocol types and blocking client
  paths/             shared OS/user/portable path resolution
web/                 frontend sources (Vue + Vite, pnpm)
.github/scripts/     release tables, release notes and README update helpers
docker/              Dockerfile, build/pinned/latest compose files and Docker docs
docs/                configuration, installation layout, media tools and screenshots
```

The request flow is `routes/` → `controllers/` → `resolvers/` / `models/`.
Original files, thumbnails and transcodes are served only after validating the
signed link. Background work is coordinated by `hubs/`: only one index sync per
album, and concurrent requests for the same thumbnail or transcode share one
job. CPU-heavy preview work is scheduled in strict priority order: API
requests first, then still-image thumbnails, video frame extraction, and
finally video transcodes.

Startup loads and merges the three configuration layers, initializes logging,
opens SQLite and applies migrations, probes the media tools, binds the HTTP and
HTTPS listeners, prints the startup report, and then serves requests. Ctrl+C,
Ctrl+Break, SIGINT and SIGTERM trigger a graceful shutdown with a 10-second
drain.

### Releases and tests

`just test` runs the workspace unit tests and the integration tests in
`crates/server/tests/` (each integration section uses temporary directories and
its own database). `just lint` is the same strict Clippy run used in CI.

The release workflow in `.github/workflows/release.yml` publishes when the
version in `Cargo.toml` has no `v<version>` tag; on other pushes it only runs
the tests. It builds natively on Linux x64/arm64, Windows x64/arm64 and Apple
Silicon macOS, creates the installers and portable archives, builds the
multi-arch Docker image, publishes attestations, generates the release
download matrix with `.github/scripts/release-table.sh`, and refreshes the README
download links to the new native assets.

## License

[MIT](LICENSE)
