#!/usr/bin/env bash
# Upload files to a GitHub release by numeric id, replacing same-name assets.
#
#   .github/scripts/upload-release-assets.sh <release-id> <file>...
#
# Requires GITHUB_REPOSITORY and GH_TOKEN.

set -euo pipefail

release_id="${1:?usage: upload-release-assets.sh <release-id> <file>...}"
shift

repo="${GITHUB_REPOSITORY:?GITHUB_REPOSITORY is required}"
: "${GH_TOKEN:?GH_TOKEN is required}"

for file in "$@"; do
  [[ -f "$file" ]] || continue
  name="$(basename "$file")"

  existing="$(gh api --paginate \
    "repos/${repo}/releases/${release_id}/assets?per_page=100" \
    --jq ".[] | select(.name == \"${name}\") | .id" 2>/dev/null || true)"
  for id in $existing; do
    gh api -X DELETE "repos/${repo}/releases/assets/${id}" >/dev/null
  done

  # Release asset names produced here contain no spaces or reserved characters.
  url="https://uploads.github.com/repos/${repo}/releases/${release_id}/assets?name=${name}"
  curl -fsS --retry 3 --retry-all-errors -X POST \
    -H "Authorization: Bearer ${GH_TOKEN}" \
    -H "Accept: application/vnd.github+json" \
    -H "Content-Type: application/octet-stream" \
    --data-binary "@${file}" \
    "${url}" >/dev/null
done
