#!/usr/bin/env bash
# Build the "What's new" section of the release notes.
#
#   scripts/release-notes.sh [previous-tag] [to-ref]
#
# Lists user-visible features and fixes between <previous-tag> (default: the
# start of history) and <to-ref> (default: HEAD), without the
# conventional-commit prefix. Commits with a user-facing scope keep it as a
# short label (for example `Web: Align the circle icon`). Build, CI, Docker,
# dependency and release housekeeping commits are skipped: they are not
# something a user will see. Prints nothing when no commit matches.

set -euo pipefail

prev="${1:-}"
to="${2:-HEAD}"

if [[ -n "$prev" ]]; then
  range="${prev}..${to}"
else
  range="${to}"
fi

features=()
fixes=()
pattern='^(feat|fix)(\(([^)]+)\))?!?: (.+)$'

while IFS= read -r subject; do
  [[ -z "$subject" ]] && continue

  # feat(scope)!: text / fix: text / feat!: text
  if [[ "$subject" =~ $pattern ]]; then
    type="${BASH_REMATCH[1]}"
    scope="${BASH_REMATCH[3]}"
    text="${BASH_REMATCH[4]}"

    case "$scope" in
      build|ci|docker|release|deps) continue ;;
    esac

    case "$scope" in
      api)         label="API" ;;
      config)      label="Config" ;;
      db)          label="DB" ;;
      indexer)     label="Indexer" ;;
      log)         label="Logging" ;;
      secure-link) label="Secure links" ;;
      thumb)       label="Thumbnails" ;;
      transcode)   label="Transcoding" ;;
      video)       label="Video" ;;
      web)         label="Web" ;;
      "")          label="" ;;
      *)           label="$(printf '%s' "${scope:0:1}" | tr '[:lower:]' '[:upper:]')${scope:1}" ;;
    esac

    first="${text:0:1}"
    text="$(printf '%s' "$first" | tr '[:lower:]' '[:upper:]')${text:1}"

    if [[ -n "$label" ]]; then
      text="${label}: ${text}"
    fi

    if [[ "$type" == "feat" ]]; then
      features+=("$text")
    else
      fixes+=("$text")
    fi
  fi
done < <(git log --no-merges --reverse --format='%s' "$range")

if [[ ${#features[@]} -eq 0 && ${#fixes[@]} -eq 0 ]]; then
  exit 0
fi

echo "## What's new"
echo

if [[ ${#features[@]} -gt 0 ]]; then
  echo "### Features"
  echo
  for item in "${features[@]}"; do
    echo "- ${item}"
  done
  echo
fi

if [[ ${#fixes[@]} -gt 0 ]]; then
  echo "### Fixes"
  echo
  for item in "${fixes[@]}"; do
    echo "- ${item}"
  done
  echo
fi