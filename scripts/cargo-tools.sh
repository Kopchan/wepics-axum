#!/usr/bin/env bash
# Runs cargo with the bundled media tools when `tools/vips` is present, and
# falls back to the system libvips otherwise.
#
# The choice has to happen *before* cargo starts: `vips-sys` links libvips and
# only consults `LIBVIPS_LIB_DIR`/pkg-config, not the working directory. Setting
# it here keeps the build and the runtime prefix (rpath/VIPSHOME) on the same
# library.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VIPS="$ROOT/tools/vips"

has_libvips=0
if [[ -d "$VIPS/lib" ]]; then
    if compgen -G "$VIPS/lib/libvips*.so*" >/dev/null \
        || compgen -G "$VIPS/lib/libvips*.dylib" >/dev/null; then
        has_libvips=1
    fi
fi

if [[ "$has_libvips" -eq 1 ]]; then
    export LIBVIPS_LIB_DIR="$VIPS/lib"
    [[ -d "$VIPS/include" ]] && export LIBVIPS_INCLUDE_DIR="$VIPS/include"
    if [[ -d "$VIPS/lib/pkgconfig" ]]; then
        export PKG_CONFIG_PATH="$VIPS/lib/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
    fi
    [[ -d "$VIPS/bin" ]] && export PATH="$VIPS/bin:$PATH"
fi

exec cargo "$@"