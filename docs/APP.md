# Desktop app configuration

The desktop app uses the same path conventions and configuration layout as the
server. Values are layered, from lowest to highest priority:

1. `app.toml` (created with documented defaults when missing),
2. environment variables (`APP_MODE`, `SERVER_URL`, `PATH_LOGS`, `LOG_*`, ...),
3. command-line flags (`--app-mode`, `--server-url`, `--path-logs`, ...).

In the file, a key such as `server.http_port` maps to `SERVER_HTTP_PORT` and to
`--server-http-port`, exactly like the server's key naming.

## Paths

| Layout | Config | Logs | Session |
| --- | --- | --- | --- |
| Windows user | `%APPDATA%\Wepics\App\Configs\app.toml` | `%LOCALAPPDATA%\Wepics\App\Logs` | `%LOCALAPPDATA%\Wepics\App\State\session.json` |
| Windows system | `%PROGRAMDATA%\Wepics\App\Configs\app.toml` | `%PROGRAMDATA%\Wepics\App\Logs` | `%PROGRAMDATA%\Wepics\App\State\session.json` |
| Linux user | `~/.config/wepics/app/app.toml` | `~/.local/state/wepics/app/logs` | `~/.local/state/wepics/app/session.json` |
| macOS user | `~/Library/Application Support/Wepics/App/Configs/app.toml` | `~/Library/Logs/Wepics/App` | `~/Library/Application Support/Wepics/App/State/session.json` |
| Portable | `<root>/data/config/app.toml` | `<root>/data/logs` | `<root>/data/app/session.json` |

`PATH_CONFIG`, `PATH_LOGS`, `PATH_RUNTIME` and `PATH_SESSION` override the defaults.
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

## Window, tabs and session

The desktop app keeps its window and tab state in a versioned JSON session
file (written atomically and flushed on close/quit):

- every window restores its placement, backdrop, tabs and active tab;
- each tab restores its album, display name, view mode/orientation/size mode,
  card size, sort order, nested-media visibility, breadcrumbs and scroll
  position;
- middle-clicking a breadcrumb album or subalbum link opens it in a new tab
  with the active tab's view, sort, nested-media and other settings copied;
- the titlebar has no `+` button; tabs are created from breadcrumb/subalbum
  actions (middle click or breadcrumb menu);
- tabs are draggable between windows, close with `×` or a middle click, and a
  single tab's title can be dragged into another window when multiple windows
  are open;
- dropping a tab onto the source window's content creates a new window.

## Titlebar, breadcrumbs and controls

- The titlebar stays pinned while the media view scrolls. Scrolling forward
  slides it above the window edge without moving or reflowing the content;
  scrolling back slides it in again, and the scroll-to-start button appears and
  disappears with the same motion. Its background fades between transparent
  and blurred/tinted over 0.2 s, and the right-side controls keep their reserved
  space when the system caption buttons hide.
- Resizing the window keeps the currently central media item centered after
  the layout reflows (in both vertical and horizontal layouts, justified and
  masonry). When the view was at the start or at the end of the list, it stays
  anchored to that start or end instead.
- The album title is centered in the titlebar. Breadcrumbs appear at the left
  in a compact font when the window is wide enough; otherwise they fall back
  to the in-content or floating breadcrumb bar. When multiple tabs no longer
  fit centered without touching the right-side controls (`Sort`/`View`), the
  tab strip is left-aligned instead and its width is capped at the right
  controls, shrinking/clipping tabs if needed.
- Breadcrumb albums and chevron-menu entries navigate normally, open in a new
  tab on middle click, and open in a new window with `Shift` + left click.
- The `Nested` switch sits to the left of `Sort` and is off by default. Sort,
  nested visibility and view settings are per-tab and are copied from the
  active tab when opening a tab or window from a breadcrumb.
- The `Debug` switch (also toggled with `d`) controls card debug overlays and
  the bottom-center blur HUD. Tabs are centered and labels are centered inside
  tabs.
- When an album has no direct media, the center view offers the `Nested`
  switch when nested media exists, lists subalbums as links (click to open,
  middle-click for a new tab, `Shift` + click for a new window), or states that
  the album was indexed and contains no media. An indexing album shows its
  indexing status instead of a permanent loading message.
- Local media opens through the system default application without the Windows
  "untrusted location" prompt for files marked as downloaded; `Open with…`
  opens the Windows app chooser (`SHOpenWithDialog`) instead of failing with a
  missing-association error when no default app is registered.
- Cards show a hard-negative metadata overlay on hover: filename stem at the
  top-left (extension in metadata), right-aligned metadata at the top-right,
  and no media-type label. Metadata includes the file size in binary units
  (`KiB`/`MiB`/`GiB`), resolution, and for videos `CONTAINER/CODEC`
  (for example `MP4/H.264`, `MKV/AV1`), `WxH/fps`, bitrate and duration
  (`5s`, `.7s`, `1m05s`, `1h03m`). If a long title would wrap metadata it is
  truncated to half width with `…`; metadata that still needs more than two
  lines moves under the title. Date shows the exact local date-time on hover.
  Tags sit at the bottom-left on a single line with overflowing tags hidden and
  `…` appended. Glyphs and controls are pure white or pure black, with soft
  shadows instead of hard outlines, and contrast is computed independently for
  each corner/region (title, metadata, tags, three-dot button). The three-dot
  button sits at the bottom-right.
- Right-clicking a card or pressing its three-dot button opens the media
  context menu without a filename header or `Tags`/`Recent tags` headings:
  attached tag capsules (enabled), up to five recently enabled/added tags
  (fewer when some recent tags are already attached; recent tags are tracked
  and persisted inside the app), a tag search input whose five-entry
  dropdown appears only while the input has text and focus and floats above
  the menu; while it is open, `Down` from the input enters the dropdown items
  and `Up`/`Down` move through them with `Enter` activating the highlighted
  entry; Open with, Hide/Unhide, age-rating sub-options, Copy file (files up
  to 50 MiB) and Copy path. When the query is empty, keyboard focus stays in
  the tag input: `Down` moves from the input to the tag capsules, then through
  tag rows and into the menu options, `Up` from the input jumps to the last
  option, `Left`/`Right` cycle through tag capsules, `Enter` activates the
  highlighted item, and `Right` on `Age rating` expands its sub-options
  (`Left` collapses them).
- `View` has a `Show hidden` switch. Hidden media is invisible to everyone
  (including administrators) until an administrator enables this switch; the
  server enforces the rule and accepts `show_hidden=1` only from administrators.

## Video cards

- Every visible video card requests previews at the same per-card `thumb_spec_for(w, h)` size as images
  (`w`/`h` plus `SERVER_SIZES = 144, 240, 360, 480, 720, 1080`) instead of a fixed `w480`.
- The app plays the original file directly only when all conditions hold:
  - container/codec pair is in the direct-play allowlist: `mp4`/`m4v`/`mov` with `h264`, `h265`, `av1`
    or `vp9`; `webm` with `vp8`, `vp9` or `av1`; `mkv` with `h264`, `h265`, `vp8`, `vp9` or `av1`;
  - the original dimension on the requested axis is strictly below the next size tier
    (`h240`: `358 < 360` uses the original, `360` uses preview; for `1080` the virtual next tier is
    `1620`);
  - `original_bitrate <= 1.5 * server-estimated preview bitrate`, where the estimate comes from
    `transcode_info` / `GET /api/v1/album/{hash}/media/{media}/transcode?spec=...` for the server's
    actual selected encoder.
- Missing metadata, an unavailable estimate, an incompatible format, or a larger bitrate falls back to
  the video preview. If original playback still fails at runtime, the app remembers the failure for
  that card/spec and switches to preview once. Preview failures keep the existing poster failure state.
- Both original and preview playback use `Player::video_only(...)` (no audio track opened or routed);
  server transcodes also stay `-an`.

## Indexing progress and new media

- A floating refresh button sits at the bottom-right, below the scroll-to-start
  button. Its border ring is hidden at rest; while an index job runs, a white
  arc shows the directory walk and an accent arc shows indexing progress.
- Hovering the refresh button opens a details panel. During a job it shows the
  current stage (Walk/Indexing), albums passed for nested jobs, media passed,
  the current file, and existing media/album counts alongside green `+N` new
  and red `-N` deleted counters. After a job finishes, hovering shows the last
  job's summary and total running time (for example `3m05s` or `1h03m05s`).
- While the wall is scrolled to the start, changes found by the server's
  `offset` watermark (new or deleted media) silently refresh all loaded pages,
  throttled, so new items appear and removed items disappear automatically.
- Once the list is scrolled, the same changes are not applied in place; a
  pill at the top of the wall shows `N new media` and/or `-M removed`.
  Clicking it discards the loaded pages, requests a fresh first page and
  scrolls to the top.
- Media list pages carry creation-order cursors (`latestCursor` /
  `createdCursor`) and the server accepts `created_after` / `created_before`
  for stable new-media queries, plus `offset` and returns `newCount`,
  `deletedCount` and `checkedAt` for change detection.
- Expired signed preview links return HTTP 403 with `code: "link_expired"`.
  The remote app proactively refreshes loaded pages shortly before `exp`
  expires, and also refreshes them when a thumbnail request reports an
  expired link; local mode uses unsigned IPC and is unaffected.
