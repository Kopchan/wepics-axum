#!/usr/bin/env bash
# Builds a minimal LGPL FFmpeg for macOS into crates/server/tools/sources/ffmpeg.
#
# BtbN only publishes Windows/Linux builds, and Homebrew's FFmpeg is GPL, so
# macOS gets its own `--disable-gpl` build. The server only needs the H.264
# VideoToolbox encoder plus the built-in demuxers/decoders, which avoids any
# external codec libraries (and keeps the bundle LGPL/BSD only).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
DEST="$ROOT/crates/server/tools/sources/ffmpeg"
CACHE="$ROOT/crates/server/tools/sources/.cache"
VERSION="${FFMPEG_VERSION:-7.1.1}"

if [[ -x "$DEST/bin/ffmpeg" && -x "$DEST/bin/ffprobe" ]]; then
    echo "FFmpeg already present in $DEST"
    exit 0
fi

command -v curl >/dev/null 2>&1 || { echo "curl is required" >&2; exit 1; }
command -v make >/dev/null 2>&1 || { echo "make is required" >&2; exit 1; }

mkdir -p "$CACHE" "$DEST"

archive="$CACHE/ffmpeg-${VERSION}.tar.xz"
if [[ ! -f "$archive" ]]; then
    echo "==> Downloading FFmpeg ${VERSION}"
    curl -fL "https://ffmpeg.org/releases/ffmpeg-${VERSION}.tar.xz" -o "$archive"
fi

src="$CACHE/ffmpeg-${VERSION}"
if [[ ! -d "$src" ]]; then
    tar -xJf "$archive" -C "$CACHE"
fi

build="$CACHE/ffmpeg-build-macos"
rm -rf "$build"
mkdir -p "$build"

echo "==> Configuring LGPL FFmpeg for macOS"
(
    cd "$build"
    "$src/configure" \
        --prefix="$DEST" \
        --disable-gpl \
        --disable-nonfree \
        --disable-doc \
        --disable-debug \
        --disable-ffplay \
        --disable-autodetect \
        --enable-videotoolbox \
        --enable-static \
        --disable-shared
)

echo "==> Building FFmpeg"
make -C "$build" -j"$(sysctl -n hw.ncpu 2>/dev/null || echo 4)"
make -C "$build" install

# Only the executables are needed; static archives, headers and docs are
# build-time artifacts.
rm -rf "$DEST/lib" "$DEST/include" "$DEST/share"

echo "==> FFmpeg ready in $DEST/bin"