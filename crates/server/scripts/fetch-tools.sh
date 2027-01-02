#!/usr/bin/env bash
# Fetch and stage the portable media tools used by the bundled build.
#
# Both Linux and macOS get a prebuilt, self-contained libvips shared library
# from `@img/sharp-libvips-*` (lovell/sharp-libvips) — one ~19 MB file with all
# codecs compiled in, no system libvips, no sudo, and no GPL/AGPL components.
# FFmpeg comes from BtbN's LGPL shared builds on Linux. macOS has no BtbN
# asset and Homebrew's FFmpeg is GPL, so `crates/server/scripts/fetch-ffmpeg-macos.sh` builds
# a minimal `--disable-gpl` FFmpeg from source for the portable bundle.
#
# The server degrades gracefully when a tool is missing, so this script is
# optional during development.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
TOOLS="$ROOT/crates/server/tools"
SOURCES="$TOOLS/sources"
FFMPEG_DIR="$SOURCES/ffmpeg"
VIPS_DIR="$SOURCES/vips"
CACHE="$SOURCES/.cache"
MODE="${1:-all}"
FFMPEG="$FFMPEG_DIR/bin/ffmpeg"
FFPROBE="$FFMPEG_DIR/bin/ffprobe"

step() { printf '\033[36m==> %s\033[0m\n' "$1"; }
ok()   { printf '  \033[32m[OK]\033[0m %s\n' "$1"; }
warn() { printf '  \033[33m[WARN]\033[0m %s\n' "$1"; }
fail() { printf '  \033[31m[FAIL]\033[0m %s\n' "$1"; }

require() {
    command -v "$1" >/dev/null 2>&1 || {
        echo "Required command not found: $1" >&2
        exit 1
    }
}

# --- FFmpeg ---------------------------------------------------------------

check_binary() {
    local binary="$1"
    if [[ ! -x "$binary" ]]; then
        fail "missing $binary"
        return 1
    fi

    local version configuration
    version="$("$binary" -hide_banner -version 2>&1 || true)"
    configuration="$(printf '%s\n' "$version" | grep '^configuration:' || true)"

    if [[ "$configuration" == *"--enable-gpl"* ]]; then
        fail "$binary was built with --enable-gpl"
        return 1
    fi
    if [[ "$configuration" == *"--enable-nonfree"* ]]; then
        fail "$binary was built with --enable-nonfree"
        return 1
    fi

    ok "$(basename "$binary") $(printf '%s\n' "$version" | head -n 1)"
}

ffmpeg_platform() {
    local os arch
    os="$(uname -s)"
    arch="$(uname -m)"
    case "$os" in
        Linux) ;;
        Darwin) return 1 ;;
        *) echo "Unsupported OS for automatic FFmpeg download: $os" >&2; return 2 ;;
    esac
    case "$arch" in
        x86_64|amd64) echo "linux64" ;;
        aarch64|arm64) echo "linuxarm64" ;;
        *) echo "Unsupported architecture for automatic FFmpeg download: $arch" >&2; return 2 ;;
    esac
}

fetch_ffmpeg() {
    if [[ -x "$FFMPEG" && -x "$FFPROBE" ]]; then
        echo "FFmpeg already present; remove crates/server/tools/sources/ffmpeg to download again."
        return
    fi

    local platform url archive
    if ! platform="$(ffmpeg_platform)"; then
        case $? in
            1) echo "macOS: install FFmpeg with Homebrew (brew install ffmpeg), or run crates/server/scripts/fetch-ffmpeg-macos.sh for the portable LGPL bundle." >&2; return 0 ;;
            *) return 1 ;;
        esac
    fi

    require curl
    require tar
    mkdir -p "$CACHE" "$FFMPEG_DIR"
    step "Fetching LGPL shared FFmpeg for $platform"
    # Authenticate the API calls when a token is available: unauthenticated
    # requests are limited to 60/hour per IP, which shared CI runners can hit.
    api=(-H 'User-Agent: wepics-tools')
    if [[ -n "${GH_TOKEN:-${GITHUB_TOKEN:-}}" ]]; then
        api+=(-H "Authorization: Bearer ${GH_TOKEN:-${GITHUB_TOKEN:-}}")
    fi

    # `latest` is a rolling release: its assets are rewritten in place, so a
    # download can briefly answer 403 while GitHub swaps them. Prefer the
    # newest `autobuild-*` snapshot, whose assets are immutable.
    releases="$CACHE/ffmpeg-releases.json"
    selection=""
    if curl -fsSL "${api[@]}" \
        "https://api.github.com/repos/FFmpeg-Builds/FFmpeg-Builds/releases?per_page=10" \
        -o "$releases"; then
        selection="$(python3 - "$platform" "$releases" <<'PY' 2>/dev/null || true
import json, sys

platform, path = sys.argv[1], sys.argv[2]
for release in json.load(open(path)):
    if release.get("draft") or release.get("prerelease"):
        continue
    tag = release.get("tag_name", "")
    if tag == "latest":
        continue
    assets = [
        asset
        for asset in release.get("assets", [])
        if f"{platform}-lgpl-shared" in asset.get("name", "")
    ]
    if not assets:
        continue
    # Prefer a versioned FFmpeg branch over the nightly master asset.
    assets.sort(key=lambda asset: (not asset["name"].startswith("ffmpeg-n"), asset["name"]))
    print(tag, assets[0]["browser_download_url"], sep="\t")
    raise SystemExit(0)
raise SystemExit(1)
PY
)"
    fi

    tag=""
    url=""
    if [[ -n "$selection" ]]; then
        tag="${selection%%$'\t'*}"
        url="${selection#*$'\t'}"
    fi

    # Fallback to the rolling `latest` release when the list could not be
    # parsed (for example on a machine without python3).
    if [[ -z "$url" ]]; then
        tag="latest"
        assets="$(curl -fsSL "${api[@]}" \
            https://api.github.com/repos/FFmpeg-Builds/FFmpeg-Builds/releases/latest \
            | grep -o '"browser_download_url": *"[^"]*'"$platform"'-lgpl-shared[^"]*"' \
            | sed 's/.*"\(https[^"]*\)".*/\1/')"
        url="$(printf '%s\n' "$assets" | grep -v 'ffmpeg-master' | head -n 1 || true)"
        if [[ -z "$url" ]]; then
            url="$(printf '%s\n' "$assets" | head -n 1 || true)"
        fi
    fi

    if [[ -z "$url" ]]; then
        echo "No LGPL shared FFmpeg asset found for $platform." >&2
        return 1
    fi

    archive="$CACHE/ffmpeg-${platform}.tar.xz"
    asset="$(basename "$url")"
    # Prefer an authenticated `gh` download (stable tag), then retry curl
    # explicitly: curl does not reliably retry a 403 on its own.
    downloaded=0
    if [[ -n "${GH_TOKEN:-${GITHUB_TOKEN:-}}" ]] && command -v gh >/dev/null 2>&1; then
        if gh release download "$tag" --repo FFmpeg-Builds/FFmpeg-Builds \
            --pattern "$asset" --dir "$CACHE" --clobber; then
            mv -f "$CACHE/$asset" "$archive"
            downloaded=1
        fi
    fi
    if [[ "$downloaded" -eq 0 ]]; then
        for attempt in 1 2 3 4 5 6; do
            if curl -fL "$url" -o "$archive"; then
                downloaded=1
                break
            fi
            echo "download attempt $attempt failed; retrying in 10s" >&2
            sleep 10
        done
    fi
    if [[ "$downloaded" -eq 0 ]]; then
        echo "Failed to download $url" >&2
        return 1
    fi
    mkdir -p "$FFMPEG_DIR"
    tar -xJf "$archive" -C "$FFMPEG_DIR" --strip-components=1
    printf 'asset: %s\n' "$url" > "$CACHE/ffmpeg-source.txt"
}

# --- libvips (lovell/sharp-libvips) ---------------------------------------

# Maps OS + libc + architecture to the `@img/sharp-libvips-<platform>` package.
sharp_vips_platform() {
    local os arch libc
    os="$(uname -s)"
    arch="$(uname -m)"

    case "$arch" in
        x86_64|amd64) arch="x64" ;;
        aarch64|arm64) arch="arm64" ;;
        armv6*|armv7*) arch="arm" ;;
        ppc64le) arch="ppc64" ;;
        riscv64) arch="riscv64" ;;
        s390x) arch="s390x" ;;
        *) echo "Unsupported architecture for libvips: $arch" >&2; return 1 ;;
    esac

    case "$os" in
        Linux)
            libc="linux"
            if ldd --version 2>&1 | grep -qi musl; then
                libc="linuxmusl"
            fi
            echo "${libc}-${arch}"
            ;;
        Darwin)
            echo "darwin-${arch}"
            ;;
        *)
            echo "Unsupported OS for libvips: $os" >&2
            return 1
            ;;
    esac
}

bundled_vips_library() {
    local match
    for match in "$VIPS_DIR"/lib/libvips-cpp.so.* "$VIPS_DIR"/lib/libvips-cpp.*.dylib; do
        if [[ -f "$match" && ! -L "$match" ]]; then
            printf '%s' "$match"
            return 0
        fi
    done
    return 1
}

fetch_vips() {
    if bundled_vips_library >/dev/null 2>&1; then
        echo "libvips already present; remove crates/server/tools/sources/vips to download again."
        return
    fi

    require curl
    require tar
    local platform meta tarball version archive unpack lib link_name
    platform="$(sharp_vips_platform)"
    mkdir -p "$CACHE"

    step "Fetching prebuilt libvips (@img/sharp-libvips-${platform})"
    meta="$(curl -fsSL -H 'User-Agent: wepics-tools' \
        "https://registry.npmjs.org/@img%2fsharp-libvips-${platform}/latest")"
    tarball="$(printf '%s' "$meta" \
        | grep -o '"tarball": *"https://[^"]*"' \
        | head -n 1 | sed 's/.*"tarball": *"\([^"]*\)".*/\1/')"
    version="$(printf '%s' "$meta" \
        | grep -o '"version": *"[^"]*"' \
        | head -n 1 | sed 's/.*"version": *"\([^"]*\)".*/\1/')"

    if [[ -z "$tarball" ]]; then
        echo "Could not resolve tarball URL for @img/sharp-libvips-${platform}." >&2
        return 1
    fi

    archive="$CACHE/sharp-libvips-${platform}-${version}.tgz"
    unpack="$CACHE/sharp-libvips-unpack"
    curl -fL "$tarball" -o "$archive"
    rm -rf "$unpack" "$VIPS_DIR"
    mkdir -p "$unpack" "$VIPS_DIR/lib"
    tar -xzf "$archive" -C "$unpack"

    # Copy the single self-contained shared library and create the `libvips`
    # link-time alias that `vips-sys` asks the linker for (`-lvips`). The
    # runtime SONAME stays `libvips-cpp.so.X.Y.Z` / `@rpath/libvips-cpp.X.Y.Z.dylib`.
    lib="$(find "$unpack/package/lib" -maxdepth 1 -type f \
        \( -name 'libvips-cpp.so.*' -o -name 'libvips-cpp.*.dylib' \) | head -n 1)"
    if [[ -z "$lib" ]]; then
        echo "No libvips shared library found in @img/sharp-libvips-${platform}." >&2
        return 1
    fi

    cp -a "$lib" "$VIPS_DIR/lib/"
    case "$(basename "$lib")" in
        *.dylib) link_name="libvips.dylib" ;;
        *)       link_name="libvips.so" ;;
    esac
    ln -sfn "$(basename "$lib")" "$VIPS_DIR/lib/$link_name"

    [[ -f "$unpack/package/versions.json" ]] && cp -a "$unpack/package/versions.json" "$VIPS_DIR/"
    rm -rf "$unpack"

    {
        echo "package: @img/sharp-libvips-${platform}@${version}"
        echo "tarball: ${tarball}"
        echo "project: https://github.com/lovell/sharp-libvips"
    } > "$CACHE/vips-source.txt"

    ok "$(basename "$lib") in crates/server/tools/sources/vips/lib"
}

# --- Checks ---------------------------------------------------------------

check_vips() {
    local lib
    if lib="$(bundled_vips_library)"; then
        ok "libvips $(basename "$lib") (bundled)"
        return 0
    fi
    if command -v pkg-config >/dev/null 2>&1 && pkg-config --exists vips; then
        ok "libvips $(pkg-config --modversion vips)"
        return 0
    fi
    if command -v vips >/dev/null 2>&1; then
        ok "vips $(vips --version 2>&1 | head -n 1)"
        return 0
    fi
    fail "libvips not found (run 'just tools-fetch' for a portable bundle)"
    return 1
}

check_tools() {
    step "Checking media tools"
    local failed=0 ffmpeg="$FFMPEG" ffprobe="$FFPROBE"
    # macOS does not have a BtbN asset; fall back to the system installation.
    [[ -x "$ffmpeg" ]] || ffmpeg="$(command -v ffmpeg || true)"
    [[ -x "$ffprobe" ]] || ffprobe="$(command -v ffprobe || true)"
    check_binary "$ffmpeg" || failed=1
    check_binary "$ffprobe" || failed=1
    check_vips || failed=1
    if [[ "$failed" -ne 0 ]]; then
        echo "Media tools are incomplete. Run 'just tools-fetch'." >&2
        exit 1
    fi
}

# --- Staging --------------------------------------------------------------

stage_vips() {
    local lib
    lib="$(bundled_vips_library)" || return 0

    local dest="$TOOLS/vips/lib"
    mkdir -p "$dest"
    step "Staging bundled libvips"
    # Only the runtime library is needed; the unversioned `libvips.so`/`dylib`
    # symlink is only for linking at build time.
    cp -a "$lib" "$dest/"
    ok "staged $dest/$(basename "$lib")"
}

stage_tools() {
    step "Staging runtime tools"
    if [[ -x "$FFMPEG" && -x "$FFPROBE" ]]; then
        check_binary "$FFMPEG"
        check_binary "$FFPROBE"
    else
        echo "  no bundled FFmpeg; the server will use ffmpeg from PATH"
    fi

    # Keep the downloaded sources under `tools/sources/`; only replace the
    # assembled runtime entries at the root of `tools/`.
    local runtime_tools="$TOOLS"
    rm -rf "$TOOLS/ffmpeg" "$TOOLS/vips" "$TOOLS/LICENSES"
    mkdir -p "$runtime_tools"

    if [[ -d "$FFMPEG_DIR/bin" ]]; then
        mkdir -p "$runtime_tools/ffmpeg/bin" "$runtime_tools/ffmpeg/lib"
        cp -a "$FFMPEG_DIR/bin/." "$runtime_tools/ffmpeg/bin/"
        if [[ -d "$FFMPEG_DIR/lib" ]]; then
            # Dereference the soname symlinks: linuxdeploy copies them verbatim
            # into the AppDir and then cannot resolve the target (e.g.
            # `libavutil.so.61` -> `libavutil.so.61.x`). Drop the unversioned
            # linker alias, which is not needed at runtime.
            cp -aL "$FFMPEG_DIR/lib/." "$runtime_tools/ffmpeg/lib/"
            find "$runtime_tools/ffmpeg/lib" -maxdepth 1 -type f -name '*.so' -delete
        fi
    fi

    stage_vips

    mkdir -p "$runtime_tools/LICENSES"
    # Vendored texts keep staging working offline. The bundled tools are
    # LGPL-2.1/3.0-or-later, so ship both texts.
    for license in LGPL-2.1.txt LGPL-3.0.txt; do
        if [[ -f "$ROOT/crates/server/scripts/licenses/$license" ]]; then
            cp -f "$ROOT/crates/server/scripts/licenses/$license" "$runtime_tools/LICENSES/"
        else
            warn "missing crates/server/scripts/licenses/$license"
        fi
    done

    local lib
    {
        echo "FFmpeg"
        if [[ -f "$CACHE/ffmpeg-source.txt" ]]; then sed 's/^/  /' "$CACHE/ffmpeg-source.txt"; fi
        echo "  license: LGPL-2.1-or-later"
        echo
        if lib="$(bundled_vips_library)"; then
            echo "libvips"
            echo "  library: $(basename "$lib")"
            if [[ -f "$CACHE/vips-source.txt" ]]; then sed 's/^/  /' "$CACHE/vips-source.txt"; fi
            echo "  license: LGPL-3.0-or-later (dependencies: BSD/MIT/LGPL; no GPL/AGPL)"
            echo "  notices: https://github.com/lovell/sharp-libvips/blob/main/THIRD-PARTY-NOTICES.md"
            echo
        else
            echo "libvips is provided by the system package manager on this platform."
            echo
        fi
        echo "Keep this file with the distribution."
    } > "$runtime_tools/LICENSES/SOURCES.txt"

    ok "staged $runtime_tools"
}

case "$MODE" in
    fetch)
        fetch_ffmpeg
        fetch_vips
        ;;
    fetch-ffmpeg) fetch_ffmpeg ;;
    fetch-vips) fetch_vips ;;
    check) check_tools ;;
    stage) stage_tools ;;
    all)
        fetch_ffmpeg
        fetch_vips
        stage_tools
        ;;
    *)
        echo "usage: $0 [all|fetch|fetch-ffmpeg|fetch-vips|check|stage]" >&2
        exit 2
        ;;
esac
