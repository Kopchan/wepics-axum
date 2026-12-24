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

`runtime/tools` is the packaging staging area. `cargo packager` maps it to
`tools` beside the executable, so the layout above is what a packaged install
gets. No staging notes or build instructions are copied into the package.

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
| `just tools-fetch` | Downloads `ffmpeg-*-lgpl-shared` from BtbN (Windows/Linux) and prebuilt `libvips` (`build-win64-mxe` on Windows, `@img/sharp-libvips-*` on Linux/macOS) into `tools/`. |
| `just tools-check` | Verifies the binaries/library and rejects FFmpeg builds with `--enable-gpl` or `--enable-nonfree`. |
| `just tools-stage` | Builds `runtime/tools/ffmpeg` and `runtime/tools/vips`, then copies the vendored LGPL texts and writes `SOURCES.txt`. Works offline. |
| `just tools` | Runs all three. |
| `just build` | Builds release, using `tools/vips` when present and the system libvips otherwise (optional `--data-dir=<path>`). |
| `just dev` / `just prod` | Runs in development/release with the same `tools/vips`-if-present rule. |
| `just package` | Packages the already-built release; `runtime/tools` becomes `tools` beside the server. |
| `just dist` | Runs `build` and `package` (optional `--data-dir=<path>`). |

There are no separate `-bundled` recipes: every `cargo` call goes through
`scripts/cargo-tools.sh` / `scripts/cargo-tools.ps1`, which sets
`LIBVIPS_LIB_DIR` (plus include and pkg-config paths) to `tools/vips/lib` when
that directory contains a libvips library, and otherwise leaves the system
installation untouched. At runtime the server also prefers `tools/` and falls
back to the system tools, resolving `ffmpeg`/`ffprobe` in this order:

1. `TOOLS_FFMPEG` / `TOOLS_FFPROBE` (`[tools]` in `server.toml`, or
   `--tools-ffmpeg` / `--tools-ffprobe`), when set.
2. Next to the executable (`tools/ffmpeg/ffmpeg[.exe]`, `ffmpeg[.exe]`,
   `ffmpeg/ffmpeg[.exe]`, `bin/ffmpeg[.exe]`).
3. The same directories under the working directory, including
   `runtime/tools/ffmpeg`.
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
* `tools/LICENSES/` is staged from `scripts/licenses/`; `SOURCES.txt` names
  the exact release assets and packages. Keep the directory with the
  distribution.
* H.264/HEVC patent licensing is separate from copyright licensing. This is
  not legal advice; review it before a commercial distribution.
