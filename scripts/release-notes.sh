#!/usr/bin/env bash
# Build the "What's new" section of the release notes.
#
#   scripts/release-notes.sh [previous-tag] [to-ref]
#
# Lists user-visible features and fixes between <previous-tag> (default: the
# start of history) and <to-ref> (default: HEAD), without the
# conventional-commit prefix. Build, CI, Docker, dependency and release
# housekeeping commits are skipped: they are not something a user will see.
# Prints nothing when no commit matches.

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

    first="${text:0:1}"
    text="$(printf '%s' "$first" | tr '[:lower:]' '[:upper:]')${text:1}"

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