# Local IPC protocol

The server exposes a local-only transport for the desktop app. It is
independent from the HTTP API (`/api/v1`), which keeps its contracts, auth,
roles and ACL rules.

## Server transport modes

```toml
[serve]
modes = ["rest", "ipc"]   # rest | ipc | both
```

Environment/CLI: `SERVE_MODES=both`, `--serve-modes rest,ipc`.

- `both` (default): HTTP/HTTPS and IPC; an IPC bind failure is logged but does
  not stop the REST server.
- `rest`: HTTP/HTTPS only.
- `ipc`: local pipe/socket only, no HTTP/HTTPS listener.

## Endpoint and trust model

- **Windows:** named pipe `\\.\pipe\wepics-server-<http_port>` (default port
  `33680`), with a DACL granting only the current user and SYSTEM, multiple
  concurrent pipe instances, and remote pipe clients rejected.
- **Unix:** `<runtime>/wepics-server-<http_port>.sock`, mode `0600`, same-UID
  `SO_PEERCRED` check, stale socket cleanup, removed on clean shutdown.

Connections come from the same local OS user and act with **local owner**
privileges (full local access, no REST login and no signed thumbnail links).
REST auth/ACL is unchanged.

`WEPICS_IPC` overrides the endpoint path/name on both server and app.

## Framing (protocol v1)

One JSON envelope per line in each direction; multiple requests may be sent
over one persistent connection and are answered in order.

Request:

```json
{"v":1,"id":7,"method":"thumb_path","params":{"album":"good","media":"abc","spec":"w360"}}
```

Success:

```json
{"v":1,"id":7,"ok":true,"result":{...}}
```

Error:

```json
{"v":1,"id":7,"ok":false,"error":{"code":"not_found","status":404,"message":"not found"}}
```

An unsupported `v` returns `unsupported_version` (400).

## Methods

- `ping` — version, pid, ports, media/cache/runtime paths, library mode,
  enabled modes.
- `album_get {hash, params}` — album info with optional child/media previews
  (`params` mirrors the REST `AlbumQuery` fields; defaults to no layers).
- `album_children {hash, params}` — paginated direct children.
- `album_media {hash, params}` - paginated media (`page`, `limit`, `sort`,
  `type`, `nest`, `tag`, `filter`, `exclude`, `created_after`,
  `created_before`, `offset`, `show_hidden`), nested by default only when
  `nest` is set, matching REST. `exclude` is a comma-separated list of album
  hashes or aliases whose subtrees are omitted from nested results and requires
  `nest`. Media items carry `createdAt` and an opaque
  `createdCursor`; the page response carries `latestCursor`. The creation
  cursors are stable positions in the index creation order. Passing
  `offset=<RFC3339>` returns `newCount` (active media created after the
  watermark) and `deletedCount` (media soft-deleted after it) plus `checkedAt`,
  the server timestamp to use as the next `offset`. `show_hidden=1` includes
  hidden media for local-owner/admin callers; other callers never see hidden
  rows.
- `ratings` - age-rating choices in level order (`id`, `code`, `name`,
  `description`, `color`, `level`, `preset`), used by the desktop app's filter
  panel and blur/hide policy.
- `album_resolve {query}` - resolves an album by hash, canonical/old alias,
  folder name (`name`) or display title, returning `{hash, alias, name, title}`;
  REST equivalent: `GET /api/v1/albums/resolve?query=...`.
- `media_menu {album, media}` - context-menu data: attached tag names, visible
  tags, recently attached tags and the age-rating choices. The desktop app
  computes its own five recent tags locally from tags the user enabled/added.
- `media_tag_set {album, media, tag, attached}` - attach/detach a tag by name
  (unknown names are created) and return the refreshed `media_menu` payload.
- `media_update {album, media, hidden?, rating_level?, clear_rating?}` - update
  a media item's hidden flag and/or age rating and return the updated media
  item.
- `index_status` - running jobs and recently finished jobs, including nested
  album progress, walk/indexing progress, existing/new/deleted media and album
  counters, and how long the job has been running (`durationSecs`).
- `index_start {hash, nested, force}` - starts a background index job for an
  album (used by the refresh button).
- `media_get {album, media}` — one media item.
- `thumb_path {album, media, spec}` — resolves the cached WebP preview; on a
  miss renders it through the thumbnail pipeline and returns the absolute path.
- `file_path {album, media}` — returns the absolute path of the original file.
- `transcode_path {album, media, spec}` — returns the cached video preview path;
  on a miss generates the preview through `TranscodeHub` and returns the path.
- `transcode_info {album, media, spec}` — returns the target preview dimensions
  and bitrate (`direction`, `size`, `width`, `height`, `bitrateKbps`) for the
  server's currently selected encoder; used by the app to decide whether direct
  original playback is cheaper than transcoding. `GET
  /api/v1/album/{hash}/media/{media}/transcode?spec=...` exposes the same data
  over REST.

All methods run with local owner privileges (documents/ACL/roles of REST are
unchanged for REST clients).

Local IPC has priority over REST under load:

- REST `/api/v1`, `/file/v1`, `/thumb/v1` and `/transc/v1` handlers are capped
  by `serve.rest_concurrency` (`SERVE_REST_CONCURRENCY`); IPC handlers bypass
  that gate. The SQLite pool keeps extra connections outside the REST cap so
  local metadata calls do not wait for a REST reader.
- Preview jobs from IPC run in the local priority tier above every REST preview
  tier (local transcode still yields to local image/frame jobs, but outranks a
  REST image thumbnail).

The protocol types and blocking client live in `crates/protocol` (`wepics-protocol`).

## Desktop app Local mode

The app defaults to `app.mode = "local"` in `app.toml` (config and log paths
follow `docs/APP.md`). In Local mode everything uses IPC:

- album info and media pages: `album_get` / `album_media`;
- thumbnails: `thumb_path`, then reading the returned WebP file from disk;
- videos: `transcode_path` (generated on a cache miss), then
  `Player::file(path)` from the returned MP4 file.

Local mode has **no HTTP fallback**: if an IPC call fails, the request fails
and is logged. `WEPICS_LOCAL=1`, `WEPICS_IPC=<endpoint>` and
`WEPICS_HTTP_PORT=<port>` remain supported as environment overrides; the
equivalent config keys are `app.mode`, `server.endpoint` and
`server.http_port`. The card debug overlay shows `fs` as the preview source in
Local mode. Set `app.mode = "remote"` (`APP_MODE=remote`, or the legacy
`WEPICS_LOCAL=0`) to use the REST/HTTPS backend.

The app keeps only currently visible cards in its Local video queue: scrolling
removes queued jobs immediately and cancels in-flight `transcode_path` calls.
On the server, each IPC connection watches for peer closure while a request is
running; closing the connection drops the handler future, so queued
transcode/frame/thumbnail jobs lose their last subscriber and are cancelled
before starting. Already running transcodes still finish and fill the cache.
