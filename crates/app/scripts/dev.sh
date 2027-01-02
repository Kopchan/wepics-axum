#!/usr/bin/env bash
# Build and run the Wepics server and desktop app together.
#
# Usage: crates/app/scripts/dev.sh <dev|prod|run|run-dev> [app args...]
#   dev     - build debug binaries and run them together
#   prod    - build release binaries and run them together
#   run     - run already-built release binaries without rebuilding
#   run-dev - run already-built debug binaries without rebuilding
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
MODE="${1:-dev}"
if [[ $# -gt 0 ]]; then
    shift
fi

case "$MODE" in
    dev)
        PROFILE="debug"
        BUILD=1
        ;;
    prod)
        PROFILE="release"
        BUILD=1
        ;;
    run)
        PROFILE="release"
        BUILD=0
        ;;
    run-dev)
        PROFILE="debug"
        BUILD=0
        ;;
    *)
        echo "usage: $0 <dev|prod|run|run-dev> [app args...]" >&2
        exit 2
        ;;
esac

cd "$ROOT"

if [[ "$BUILD" -eq 1 ]]; then
    SERVER_BUILD_ARGS=("build" "-p" "wepics-server")
    APP_BUILD_ARGS=("build" "-p" "wepics-app")
    if [[ "$PROFILE" == "release" ]]; then
        SERVER_BUILD_ARGS+=("--release")
        APP_BUILD_ARGS+=("--release")
    fi

    bash "$ROOT/crates/server/scripts/cargo-tools.sh" "${SERVER_BUILD_ARGS[@]}"
    cargo "${APP_BUILD_ARGS[@]}"
fi

SERVER="$ROOT/target/$PROFILE/wepics-server"
APP="$ROOT/target/$PROFILE/wepics"
if [[ ! -x "$SERVER" ]]; then
    echo "dev.sh: server binary not found at $SERVER; build it first" >&2
    exit 1
fi
if [[ ! -x "$APP" ]]; then
    echo "dev.sh: app binary not found at $APP; build it first" >&2
    exit 1
fi

SERVER_PID=""
APP_PID=""

cleanup() {
    local status=$?
    trap - EXIT INT TERM
    for pid in "$APP_PID" "$SERVER_PID"; do
        if [[ -n "$pid" ]] && kill -0 "$pid" 2>/dev/null; then
            kill "$pid" 2>/dev/null || true
            wait "$pid" 2>/dev/null || true
        fi
    done
    exit "$status"
}

trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

"$SERVER" &
SERVER_PID=$!
sleep 0.5
if ! kill -0 "$SERVER_PID" 2>/dev/null; then
    echo "dev.sh: server exited before the app started" >&2
    wait "$SERVER_PID" || true
    exit 1
fi

"$APP" "$@" &
APP_PID=$!
set +e
wait "$APP_PID"
APP_STATUS=$?
set -e
APP_PID=""
exit "$APP_STATUS"