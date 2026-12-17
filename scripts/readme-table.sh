#!/usr/bin/env bash
# Build the README download table for a published release.
#
#   scripts/readme-table.sh <version> <artifacts-dir> <output-file>
#
# Native links point at this version's release assets. The compose cell opens
# docker/compose.wepics-server.yaml on GitHub; its Download raw file button
# saves it under that name, and the file always pulls the `latest` image.

set -euo pipefail

version="${1:?usage: readme-table.sh <version> <artifacts-dir> <output-file>}"
artifacts="${2:?usage: readme-table.sh <version> <artifacts-dir> <output-file>}"
out="${3:?usage: readme-table.sh <version> <artifacts-dir> <output-file>}"

repo="${GITHUB_REPOSITORY:?GITHUB_REPOSITORY is required}"
script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
tmp="$(mktemp)"
trap 'rm -f "$tmp"' EXIT

GITHUB_REPOSITORY="$repo" bash "${script_dir}/release-table.sh" \
  "$version" "$artifacts" "$tmp"

latest_compose="docker/compose.wepics-server.yaml"

awk '/^<table>/{ printing = 1 } printing { print } /^<\/table>/{ printing = 0 }' "$tmp" \
  | sed -E "s#https://github\.com/${repo}/releases/download/v${version}/compose\.[^\"]+#${latest_compose}#g" \
  > "$out"

if [[ ! -s "$out" ]]; then
  echo "no download table was generated" >&2
  exit 1
fi