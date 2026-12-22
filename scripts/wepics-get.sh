#!/bin/sh
set -eu

case "$(uname -s)" in
    Linux) os=linux ;;
    Darwin) os=macos ;;
    *) echo "wepics-get: unsupported operating system: $(uname -s)" >&2; exit 1 ;;
esac

case "$(uname -m)" in
    x86_64|amd64) arch=x64 ;;
    aarch64|arm64) arch=arm64 ;;
    *) echo "wepics-get: unsupported architecture: $(uname -m)" >&2; exit 1 ;;
esac

name="wepics-get_${os}_${arch}"
base="${WEPICS_GET_BASE_URL:-https://github.com/Kopchan/wepics-axum/releases/latest/download}"
url="${base%/}/${name}"
tmp="$(mktemp "${TMPDIR:-/tmp}/wepics-get.XXXXXX")"
trap 'rm -f "$tmp"' EXIT HUP INT TERM

if command -v curl >/dev/null 2>&1; then
    curl -fsSL "$url" -o "$tmp"
elif command -v wget >/dev/null 2>&1; then
    wget -qO "$tmp" "$url"
else
    echo "wepics-get: curl or wget is required" >&2
    exit 1
fi

chmod +x "$tmp"

if [ -t 0 ] || [ ! -r /dev/tty ]; then
    "$tmp" "$@"
else
    # When this script is piped into bash (`curl ... | bash`), stdin is the
    # script itself. Reconnect the interactive installer to the terminal.
    "$tmp" "$@" </dev/tty
fi
