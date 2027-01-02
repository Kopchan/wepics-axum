#!/usr/bin/env bash
# Download every non-internal asset of a GitHub release into a local directory.
#
#   .github/scripts/download-release-assets.sh <release-id> <destination>
#
# Requires GITHUB_REPOSITORY and GH_TOKEN.

set -euo pipefail

release_id="${1:?usage: download-release-assets.sh <release-id> <destination>}"
destination="${2:?usage: download-release-assets.sh <release-id> <destination>}"

repo="${GITHUB_REPOSITORY:?GITHUB_REPOSITORY is required}"
: "${GH_TOKEN:?GH_TOKEN is required}"

mkdir -p "$destination"
gh api --paginate "repos/${repo}/releases/${release_id}/assets?per_page=100" \
  --jq '.[] | select((.name | startswith("wepics-release-marker-")) or (.name | ((startswith("default.wepics-") or startswith(".wepics-")) and endswith(".ready"))) | not) | "\(.id)\t\(.name)"' |
  while IFS=$'\t' read -r id name; do
    [[ -n "$id" && -n "$name" ]] || continue
    curl -fsSL --retry 3 --retry-all-errors \
      -H "Authorization: Bearer ${GH_TOKEN}" \
      -H "Accept: application/octet-stream" \
      "https://api.github.com/repos/${repo}/releases/assets/${id}" \
      -o "${destination}/${name}"
  done
