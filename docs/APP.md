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
  card size, sort order, nested-media visibility, filters, navigation history,
  breadcrumbs and scroll position;
- middle-clicking a breadcrumb album or subalbum link opens it in a new tab
  with the active tab's view, sort, nested-media, filter, navigation history
  and other settings copied; the opened album is appended to the copied history
  (so Back returns to the previous album). Opening a new window copies the same
  per-tab state;
- the `+` button sits after the titlebar navigation buttons when one tab is
  open and after the last tab when several tabs are open. Left click opens the
  root `Library` album with defaults, right click opens a defaults tab like
  `Ctrl+T`, and middle click duplicates the current tab like `Ctrl+D`;
- tabs are draggable between windows, close with a button/middle click/Ctrl+W,
  duplicate with `Ctrl+D`, and a single tab's title can be dragged into another
  window when multiple windows are open;
- `Ctrl+Shift+T` restores the most recently closed tab or window; closing a
  window uses `Ctrl+Shift+W`;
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
- The left side of the titlebar has icon-only navigation buttons (transparent
  until hovered): Back (disabled at the start of history), Forward (shown only
  when there is forward history), Reload, and — when breadcrumbs are not shown
  in the titlebar — Home plus Up to the parent album (when one exists). The same
  navigation is available with mouse Back/Forward buttons, dedicated browser
  Back/Forward keys, and `Alt+Left`/`Alt+Right`. Reload (`Ctrl+R`) restarts at
  page 1 and refetches album metadata.
- Breadcrumb albums and chevron-menu entries navigate normally, open in a new
  tab on middle click, and open in a new window with `Shift` + left click.
- The `Nested` switch sits to the left of `Sort` and is off by default. Sort,
  nested visibility, filters and view settings are per-tab and are copied from
  the active tab when opening a tab or window from a breadcrumb.
- `Sort` opens a two-column menu with the media sort keys from the Vue client
  (`Name`, `Date`, `Random`, `Size`, `Height`, `Width`, `Ratio`, `Squareness`,
  `Reacts`, `Duration`, `Bitrate`, `Framerate`) and a `Reverse` row. Choosing a
  key applies its default direction; `Reverse` flips it for all keys except
  `Random`. `Random` keeps a persisted seed so pagination stays stable. Existing
  session sort strings (`-date`, `date`, `-size`, `size`, `name`, `-name`) load
  into the matching key and direction.
- `Filter` opens the per-tab filter panel; when filters are active, the button
  shows the applied-filter count inside an accent-colored circular badge. The
  panel has a `Filters` header with a `Reset` button, no section dividers, and
  only scrolls when the window is too short to fit its content. Its six
  sections are ordered:
  1. **Type**: Image, Video, Animation, Audio, Vector. Five equal full-width
     capsules with centered labels form a multi-select subset; selecting all
     five resets the type filter to none. Right-clicking an enabled type
     deselects all others (solo); right-clicking a disabled type selects every
     other type. `Show hidden` sits in this section.
  - **Exclude albums**: an input accepts an album hash, alias, folder name or
    title. Pressing Enter resolves it (via `album_resolve` / `GET
    /api/v1/albums/resolve`) to its canonical hash and adds a capsule under the
    input, like tags in the media context menu. Clicking a capsule toggles it between excluded
    (accent) and skipped (outline); skipped capsules stay visible for the tab
    lifetime (and are persisted/copied with the tab). Hovering a skipped
    capsule reveals a close cross on its right edge (like tabs) that removes it
    from the exclusion history. Enabled capsules are sent
    as the `exclude` parameter (hashes only) whenever `Nested` is on; the alert
    under the input notes when Nested is off. In the media context menu, nested media
    also offers `Exclude album`, which excludes that media's owning album.
  2. **Age ratings**: every server rating has a `Default | Show | Blur | Hide`
     segmented control, plus a separate `Unrated` row. `Default` follows the
     rating's server preset and shows the resulting effective segment in gray;
     the `Default` segment itself appears only when that rating has an explicit
     override. A manually chosen segment is highlighted with the accent color. `Show`
     leaves the card clear; `Blur` blurs the card's media
     and smoothly unblurs it while the left mouse button is held; `Hide`
     excludes that rating (and `Unrated` excludes unrated media) from the
     server request with a negated `rating` list filter, so hidden items are
     not returned. The filter also considers album-inherited ratings.
  3. **File size**: centered label and logarithmic dual-ended slider
     (0..2048 MiB, right end = infinity). Hovering a value under a slider end
     replaces it in place (without changing the layout) with a numeric input
     and monolithic `-`/`+` step-1 buttons. Values at the maximum omit the
     bound and show as infinity.
  4. **Megapixels**: the same logarithmic dual-ended slider (0..100 MP, right
     end = infinity) with hover-over value controls.
  5. **Resolution**: Vue presets (`Any resolution`, custom by axes, orientation-free
     custom, `HD`, `FHD`, `QHD`, `4K`, `8K`, `UWFHD`, `UWQHD`, `UW5K`,
     `DFHD`, `DQHD`, `DUHD`), a `Strict match` switch shown in the preset menu
     only when a fixed resolution preset is selected, and `Any`/`Wide`/`Tall`
     orientation buttons for fixed presets. Custom modes expose logarithmic
     dual-ended width/height or long/short-side sliders (0..10000 px, right
     end = infinity).
  6. **Ratio**: Vue ratio presets with ratio badges (portrait, tall, square,
     landscape, wide, ultrawide and their strict/or-wider variants), a custom
     logarithmic dual-ended range slider allowing 0 and infinity, and custom
     proportions with two-ended Numerator/Denominator range sliders (1..64,
     step 0.5) whose active range fills with the accent color. Only the
     last-dragged proportion slider keeps a range; the other collapses to a
     single value. All filter range slider values
     reveal a numeric input with monolithic `-`/`+` controls on hover without
     changing the layout; the View menu's card-size value uses the same
     hover-revealed control. Size labels use binary units (`MiB`/`GiB`).
  All menu panels and dropdowns share the same translucent blurred background
  and play a short fade/slide-in transition when opened; dropdowns also blur
  the content behind them. Filter panels consume
  clicks inside their bounds so presses do not fall through to media cards
  behind them. Filters are serialized as the REST/IPC `type` and `filter`
  query terms for every page, refresh, and change-check request, and are
  persisted with the tab.
- Cards only open media when the pointer stays near the press point; moving
  the cursor away while holding cancels the click, which makes holding to
  inspect blurred media convenient. For nested media, a small content-width
  album link appears under the media title: left click navigates, middle click
  opens a new tab, and `Shift` + left click opens a new window.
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
  (`5s`, `.7s`, `1m05s`, `1h03m`). Title width is budgeted against the
  metadata using measured text widths: when a title and single-line metadata fit
  side by side neither is truncated; otherwise metadata wraps to the narrowest
  width that keeps it in at most two lines and the title uses the remaining
  width (so it only truncates with `…` when actually needed); if metadata still
  needs more than two lines beside a half-width title it moves under the title.
  Date shows the exact local date-time on hover.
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
- `Filter` (in its Type section) has a `Show hidden` switch. Hidden media is invisible to everyone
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
