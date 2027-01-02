# Bundled media tools

The server ships everything it needs beside the executable:

```
wepics-server[.exe]
site/                  (legacy fallback: public/)
tools/
  ffmpeg/
    ffmpeg[.exe]
    ffprobe[.exe]
    *.dll / *.so*        (shared build dependencies)
  vips/
    *.dll, vips.exe      (Windows)
    lib/libvips-cpp.*    (Linux / macOS — single self-contained library)
  LICENSES/
```

In a development checkout the downloaded sources live under
`crates/server/tools/sources/`, while the assembled runtime entries are staged
directly into `crates/server/tools/`:

```text
crates/server/tools/
  ffmpeg/                  staged runtime FFmpeg
  vips/                    staged runtime libvips
  LICENSES/                notices and SOURCES.txt
  sources/                 downloaded archives, build trees and metadata
    ffmpeg/
    vips/
    .cache/
```

`cargo packager` maps only the staged `tools/ffmpeg`, `tools/vips` and
`tools/LICENSES` entries to `tools/` beside the executable, so the layout above
is what a packaged install gets. `tools/sources/` is never packaged. No staging
notes or build instructions are copied into the package.

When `tools/vips` is used, Windows delay-loads the vips/glib/gobject DLLs and
installs a loader hook that searches `tools/vips`, so the server still starts
when the DLLs are in that subfolder.

On Linux and macOS `just tools-fetch` downloads the prebuilt, self-contained
`libvips` library from `@img/sharp-libvips-*` (`lovell/sharp-libvips`) — a
single ~19 MB shared object (`libvips-cpp.so.*` / `libvips-cpp.*.dylib`) with
JPEG, PNG, WebP, GIF, TIFF, SVG, and AVIF compiled in. No sudo, no compiler,
no system libvips, and no GPL/AGPL components are involved. The binary links
`tools/vips/lib` through `$ORIGIN` / `@loader_path` rpaths, so an unpacked
directory, AppImage, Flatpak, or MSIX payload works without `LD_LIBRARY_PATH`.

Note on HEIC/HEVC: `sharp-libvips` compiles `libheif` with AV1 (`aom`) and
without `libde265`/`x265` to avoid HEVC patent claims. AVIF works out of the
box; HEIC still images fall back to the server's graceful error path unless
the host builds against a libvips with `libde265`.

## Commands

| Command | What it does |
| --- | --- |
| `just tools-fetch` | Downloads `ffmpeg-*-lgpl-shared` from BtbN (Windows/Linux) and prebuilt `libvips` (`build-win64-mxe` on Windows, `@img/sharp-libvips-*` on Linux/macOS) into `crates/server/tools/sources/`. |
| `just tools-check` | Verifies the downloaded binaries/library and rejects FFmpeg builds with `--enable-gpl` or `--enable-nonfree`. |
| `just tools-stage` | Builds staged `crates/server/tools/ffmpeg`, `crates/server/tools/vips` and `crates/server/tools/LICENSES`, then copies the vendored LGPL texts and writes `SOURCES.txt`. Works offline. |
| `just tools` | Runs all three. |
| `just build` | Builds the web client and the full release workspace, using `crates/server/tools/sources/vips` when present and the system libvips otherwise (optional `--data-dir=<path>`). |
| `just server-dev` / `just server-prod` | Runs only the server in development/release with the same sources-vips-if-present rule. |
| `just dev` / `just prod` | Builds and runs the server and desktop app together; the server build uses the same sources-vips-if-present rule. |
| `just run` | Runs the built release server and desktop app together without rebuilding. |
| `just run-dev` | Runs the built debug server and desktop app together without rebuilding. |
| `just server-package` | Packages the already-built server and launcher; the staged `crates/server/tools/{ffmpeg,vips,LICENSES}` entries become `tools/` beside the server. |
| `just app-package` | Packages the already-built desktop app as a portable archive in `dist/`. |
| `just package` | Runs `server-package` and `app-package`. |
| `just server-dist` | Builds the server, launcher and web bundle, then runs `server-package` without the app. |
| `just dist` | Runs `build` followed by `package` (optional `--data-dir=<path>`). |

There are no separate `-bundled` recipes: server and workspace `cargo` calls go
through `crates/server/scripts/cargo-tools.sh` / `crates/server/scripts/cargo-tools.ps1`, which sets
`LIBVIPS_LIB_DIR` (plus include and pkg-config paths) to
`crates/server/tools/sources/vips/lib` when that directory contains a libvips
library, and otherwise leaves the system installation untouched. App and
installer build recipes use plain `cargo`. At runtime the
server also prefers `crates/server/tools/` in a checkout (or `tools/` beside an
installed binary) and falls back to the system tools, resolving
`ffmpeg`/`ffprobe` in this order:

1. `TOOLS_FFMPEG` / `TOOLS_FFPROBE` (`[tools]` in `server.toml`, or
   `--tools-ffmpeg` / `--tools-ffprobe`), when set.
2. Next to the executable (`tools/ffmpeg/ffmpeg[.exe]`, `ffmpeg[.exe]`,
   `ffmpeg/ffmpeg[.exe]`, `bin/ffmpeg[.exe]`).
3. The same directories under the working directory, including
   `crates/server/tools/ffmpeg` in a development checkout.
4. The bare name on `PATH`.

## Encoders

Streaming previews are H.264. At startup the server probes encoders with a
one-frame encode and picks the first that works:

| Platform | Order |
| --- | --- |
| Windows | `h264_nvenc`, `h264_qsv`, `h264_amf`, `h264_mf`, `libx264`, `libopenh264` |
| macOS | `h264_videotoolbox`, `libx264`, `libopenh264` |
| Linux | `h264_nvenc`, `h264_qsv`, `libx264`, `libopenh264` |

`preview.transcode.encoder` (`PREVIEW_TRANSCODE_ENCODER`, or
`--preview-transcode-encoder`) forces one (`h264_nvenc`, `h264_qsv`,
`h264_amf`, `h264_mf`, `h264_videotoolbox`, `libx264`, `libopenh264`) or
disables transcoding with `none`. An unknown or unusable value falls back to
auto-detection.

The bundled FFmpeg is LGPL, so it has no `libx264`, but it does include
OpenH264. A machine without a usable hardware encoder therefore falls back to
`libopenh264` instead of failing previews. Hardware encoders are faster but
compress worse at the same bitrate. The server therefore targets **2x the
software baseline** for hardware encoders, with `-maxrate` and `-bufsize`
bounding the peaks. `libx264` keeps CRF 23; OpenH264 targets the software
bitrate directly.

## Licensing

* FFmpeg from BtbN's `*-lgpl-shared` assets is LGPL 2.1+ and contains no
  `libx264`/`libx265`.
* `libvips` is LGPL 2.1+ / LGPL 3.0+. On Linux/macOS `@img/sharp-libvips-*`
  ships only Apache-2.0-compatible dependencies (BSD, MIT, MPL, LGPL; no GPL
  or AGPL). See `THIRD-PARTY-NOTICES.md` in `lovell/sharp-libvips`.
* `tools-check` fails on `--enable-gpl` (for example `libx264`) and on
  `--enable-nonfree` (not redistributable at all).
* `LICENSES/` is staged from `crates/server/scripts/licenses/` (and becomes `tools/LICENSES/`
  in a package); `SOURCES.txt` names the exact release assets and packages.
  Keep the directory with the distribution.
* H.264/HEVC patent licensing is separate from copyright licensing. This is
  not legal advice; review it before a commercial distribution.
