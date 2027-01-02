#!/usr/bin/env bash
# Package the built desktop app as a portable archive in dist/.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
cd "$ROOT"

case "$(uname -s)" in
    Linux) PLATFORM="linux" ;;
    Darwin) PLATFORM="macos" ;;
    *)
        echo "package-app: unsupported operating system: $(uname -s)" >&2
        exit 1
        ;;
esac

case "$(uname -m)" in
    x86_64|amd64) ARCH="x64" ;;
    aarch64|arm64) ARCH="arm64" ;;
    *)
        echo "package-app: unsupported architecture: $(uname -m)" >&2
        exit 1
        ;;
esac

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1 | tr -d '\r')"
if [[ -z "$VERSION" ]]; then
    echo "package-app: Cargo.toml has no workspace version" >&2
    exit 1
fi

BINARY="target/release/wepics"
if [[ ! -f "$BINARY" ]]; then
    echo "package-app: $BINARY not found; run 'just app-build' first" >&2
    exit 1
fi
if [[ ! -f LICENSE ]]; then
    echo "package-app: LICENSE not found" >&2
    exit 1
fi

NAME="wepics-app_${VERSION}_portable_${PLATFORM}_${ARCH}"
OUT="dist/$NAME"
rm -rf "$OUT" "dist/$NAME.tar.gz"
mkdir -p "$OUT"
cp "$BINARY" "$OUT/wepics"
chmod +x "$OUT/wepics"
cp LICENSE "$OUT/LICENSE"

( cd dist && tar -czf "$NAME.tar.gz" "$NAME" )
echo "Created dist/$NAME.tar.gz"