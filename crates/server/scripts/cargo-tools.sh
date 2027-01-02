#!/usr/bin/env bash
# Runs cargo with the bundled media tools when `crates/server/tools/sources/vips` is present, and
# falls back to the system libvips otherwise.
#
# The choice has to happen *before* cargo starts: `vips-sys` links libvips and
# only consults `LIBVIPS_LIB_DIR`/pkg-config, not the working directory. Setting
# it here keeps the build and the runtime prefix (rpath/VIPSHOME) on the same
# library.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
VIPS="$ROOT/crates/server/tools/sources/vips"

has_libvips=0
if [[ -d "$VIPS/lib" ]]; then
    if compgen -G "$VIPS/lib/libvips*.so*" >/dev/null \
        || compgen -G "$VIPS/lib/libvips*.dylib" >/dev/null; then
        has_libvips=1
    fi
fi

if [[ "$has_libvips" -eq 1 ]]; then
    export LIBVIPS_LIB_DIR="$VIPS/lib"
    # Some cargo layouts (e.g. test harnesses under `target/<profile>/build/`)
    # sit outside the baked-in rpath. Make the bundled library discoverable at
    # run time too, not just at link time.
    case "$(uname -s)" in
        Darwin) export DYLD_LIBRARY_PATH="$VIPS/lib${DYLD_LIBRARY_PATH:+:$DYLD_LIBRARY_PATH}" ;;
        *) export LD_LIBRARY_PATH="$VIPS/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" ;;
    esac
    [[ -d "$VIPS/include" ]] && export LIBVIPS_INCLUDE_DIR="$VIPS/include"
    if [[ -d "$VIPS/lib/pkgconfig" ]]; then
        export PKG_CONFIG_PATH="$VIPS/lib/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
    fi
    [[ -d "$VIPS/bin" ]] && export PATH="$VIPS/bin:$PATH"
else
    # Best-effort check for a system libvips (the same sources `vips-sys` uses).
    if [[ -n "${LIBVIPS_LIB_DIR:-}" ]] && compgen -G "$LIBVIPS_LIB_DIR/libvips*" >/dev/null; then
        has_libvips=1
    elif pkg-config --exists vips 2>/dev/null; then
        has_libvips=1
    fi
fi

# Only commands that link binaries need libvips; `cargo check`/`clippy` do not.
case "${1:-}" in
    build|run|test|bench|install) links=1 ;;
    *) links=0 ;;
esac

if [[ "$links" -eq 1 && "$has_libvips" -eq 0 ]]; then
    cat >&2 <<'EOF'
note: libvips was not found (no crates/server/tools/sources/vips and no system libvips).
      Linking wepics-server needs libvips. Run `just tools-fetch` for the
      portable bundle, or `just setup-image-handler` for a system install.
EOF
fi

set +e
cargo "$@"
status=$?
set -e

if [[ "$status" -ne 0 && "$links" -eq 1 && "$has_libvips" -eq 0 ]]; then
    cat >&2 <<'EOF'
hint: the build failed without libvips. Run:
        just tools-fetch           # portable sources into crates/server/tools/sources/
        just tools                 # also stage crates/server/tools/ for packaging
        just setup-image-handler   # system libvips (may need sudo)
EOF
fi

exit "$status"