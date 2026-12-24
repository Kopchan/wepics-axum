# Docker

The image builds the server from source, downloads the portable LGPL FFmpeg and
libvips toolchain, and copies only the runtime payload into a slim Debian image.

## Quick start

```bash
docker compose up -d --build
```

Open `http://127.0.0.1:33680` or `https://127.0.0.1:33643`. The HTTPS
certificate is self-signed and generated on first start under `/data/certificate`, so
the browser shows a warning until you provide a real certificate.

## Published image

On a version bump the release workflow builds the image and pushes it to GHCR:

```text
ghcr.io/kopchan/wepics-server:latest
ghcr.io/kopchan/wepics-server:<version>
ghcr.io/kopchan/wepics-server:sha-<commit>
```

The image is built natively on both `linux/amd64` and `linux/arm64` runners and
published as a single multi-arch manifest list.

Each release also publishes `compose.wepics-server_<version>.yaml` (from
`docker/compose.release.yaml`) with the image pinned to that exact version, so
users do not need the sources or a local toolchain:

```bash
docker compose -f compose.wepics-server_0.1.1.yaml up -d
```

For the latest image, open the repository's
[`docker/compose.wepics-server.yaml`](compose.wepics-server.yaml) on GitHub and
use **Download raw file** to save it. That file is linked from README.md and
always pulls `ghcr.io/kopchan/wepics-server:latest`:

```bash
docker compose -f docker/compose.wepics-server.yaml up -d
```

The release body contains a table linking every asset, including the pinned
compose file.

Every release asset and the container image carry a GitHub build provenance
attestation. Verify a download or the image with the
[GitHub CLI](https://cli.github.com):

```bash
gh attestation verify wepics-server_<version>_linux_x64.AppImage \
  --repo Kopchan/wepics-axum
gh attestation verify oci://ghcr.io/kopchan/wepics-server:<version> \
  --repo Kopchan/wepics-axum
```

The GHCR package is private by default. Make it public in the package settings
so users can pull it anonymously, or have them run `docker login ghcr.io`.

## Layout

| Path | Contents |
| --- | --- |
| `/app/wepics-server` | Server binary |
| `/app/site` | Frontend (read-only) |
| `/app/tools` | Bundled FFmpeg and libvips |
| `/data` | `server.toml`, SQLite database, preview/transcode cache, TLS certs |
| `/media` | Media library (read by the indexer) |

`/data` is a named volume in `compose.yaml`; `/media` is a bind mount to
`./media`. Put your files there or change the mount to point at an existing
folder:

```yaml
volumes:
  - /srv/photos:/media
```

The server only reads `/media`, so `:ro` is safe:

```yaml
  - /srv/photos:/media:ro
```

## Configuration

The image pins the container layout with environment variables:

| Variable | Value |
| --- | --- |
| `PATH_DATA` | `/data` |
| `PATH_MEDIA` | `/media` |
| `PATH_SITE` | `/app/site` |
| `SERVE_HOST` | `0.0.0.0` |
| `SERVE_HTTP_PORT` | `80` |
| `SERVE_HTTPS_PORT` | `443` |
| `SERVE_BIND_ATTEMPTS` | `1` |

Override them in `compose.yaml` when needed:

```yaml
environment:
  SERVE_PUBLIC_URL: https://gallery.example.com
  PREVIEW_TRANSCODE_ENCODER: libx264
```

Other settings (indexer extensions/codecs, preview sizes, transcode time,
cache) live in `/data/config/server.toml`. The file is created with documented
defaults on first start; edit it and restart the container.

Because `SERVE_HTTP_PORT` and `SERVE_HTTPS_PORT` are set by the image, changing
the ports in `server.toml` has no effect. Change the environment variables and
the `ports:` mapping in `compose.yaml` together instead.

### Logging

The image uses the same `[log]` defaults as the server: warnings and errors go
to stderr, application events to `/data/logs/wepics.<date>.log`, and HTTP access
entries to `/data/logs/access.<date>.log`; access uses the nginx-like `tabbed`
format by default. Files rotate daily; set `rotate = "never"` for a single file.
Every file log gets a startup marker (CSV and tabbed use a `#` comment line).
`format = "csv"` writes a header row first.

For container-native logs, route everything to stderr (including access):

```yaml
environment:
  LOG_DEFAULT: stderr
  LOG_MODULE__ACCESS__SINKS: stderr
  # The built-in stderr sink only shows warnings and errors; raise it for info.
  LOG_SINK__STDERR__LEVEL: info
```

To keep the files and emit JSON for a collector:

```yaml
environment:
  LOG_FORMAT: json
```

Per-sink and per-module overrides use the TOML names uppercased, with `__`
separating the name and field:

```yaml
environment:
  LOG_SINK__STDERR__LEVEL: info
  LOG_SINK__APP_FILE__ROTATE: never
  LOG_MODULE__INDEXER__LEVEL: debug
```

## Ports

The container always listens on 80 and 443; `compose.yaml` publishes them as
`33680` and `33643` on the host. To use other host ports, change only the left
side of the mapping:

```yaml
ports:
  - "8080:80"
  - "8443:443"
```

The unprivileged `wepics` user binds the low container ports because
`compose.yaml` sets the namespaced sysctl
`net.ipv4.ip_unprivileged_port_start=0`. When running without Compose, pass it
explicitly with `--sysctl`.

## Building without Compose

```bash
docker build -f docker/Dockerfile -t wepics-server .
docker run -d --name wepics-server --init \
  --sysctl net.ipv4.ip_unprivileged_port_start=0 \
  -p 33680:80 -p 33643:443 \
  -v wepics-data:/data \
  -v "$PWD/media:/media" \
  wepics-server:latest
```

If the unauthenticated GitHub API rate limit is hit while downloading FFmpeg,
pass a token as a BuildKit secret (never as a build argument):

```bash
printf '%s' "$GITHUB_TOKEN" > token.txt
docker build --secret id=github_token,src=token.txt -f docker/Dockerfile -t wepics-server .
rm token.txt
```

## Notes

- The container runs as the unprivileged user `wepics` (UID 10001) and binds
  80/443 via the `net.ipv4.ip_unprivileged_port_start=0` sysctl. File
  capabilities are intentionally not used: `setcap` puts the loader into
  secure-execution mode, which disables the `$ORIGIN` RPATH that locates the
  bundled libvips.
- A fresh named volume inherits the `/data` ownership from the image. A bind
  mount does not: make sure the host directory is readable by UID 10001.
- On Docker Desktop the `./media` bind mount needs file sharing for the
  repository path. If the container fails with *"path ... is not shared from
  the host"*, allow the folder in Settings → Resources → File Sharing, or
  replace the mount with a named volume:
  `- wepics-media:/media`.
- To use real TLS certificates, mount them into `/data/certificate` or set
  `SERVE_TLS_CERT` / `SERVE_TLS_KEY`.
