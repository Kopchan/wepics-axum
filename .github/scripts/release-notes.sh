#!/usr/bin/env bash
# Build the "What's new" section of the release notes.
#
#   .github/scripts/release-notes.sh [previous-tag] [to-ref]
#
# Lists user-visible features and fixes between <previous-tag> (default: the
# start of history) and <to-ref> (default: HEAD). Entries lose the
# conventional-commit prefix, keep a short scope label (for example
# `Web: Align the circle icon`) and end with the commit hash in parentheses.
# Entries are grouped by that label; groups are ordered by the number of
# changed lines. Build, CI, Docker, dependency and release housekeeping commits
# are skipped: they are not something a user will see. Prints nothing when no
# commit matches.

set -euo pipefail

prev="${1:-}"
to="${2:-HEAD}"

if [[ -n "$prev" ]]; then
  range="${prev}..${to}"
else
  range="${to}"
fi

pattern='^(feat|fix)(\(([^)]+)\))?!?: (.+)$'

entry_type=()
entry_label=()
entry_text=()
entry_hash=()
declare -A group_churn=()

while IFS=$'\x1f' read -r hash subject; do
  [[ -z "$subject" ]] && continue
  [[ "$subject" =~ $pattern ]] || continue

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

  # Changed lines (added + deleted) of this commit, including tests and docs.
  churn=0
  while IFS=$'\t' read -r add del _path; do
    if [[ "$add" =~ ^[0-9]+$ ]]; then churn=$((churn + add)); fi
    if [[ "$del" =~ ^[0-9]+$ ]]; then churn=$((churn + del)); fi
  done < <(git show --numstat --format='' "$hash")

  entry_type+=("$type")
  entry_label+=("$label")
  entry_text+=("$text")
  entry_hash+=("${hash:0:7}")
  group_churn["$type|$label"]=$(( ${group_churn["$type|$label"]:-0} + churn ))
done < <(git log --no-merges --reverse --format='%H%x1f%s' "$range")

if [[ ${#entry_type[@]} -eq 0 ]]; then
  exit 0
fi

print_section() {
  local type="$1" heading="$2"
  local -a labels=()
  local -A seen=()
  local i label skey

  for i in "${!entry_type[@]}"; do
    [[ "${entry_type[$i]}" == "$type" ]] || continue
    label="${entry_label[$i]}"
    skey="${label:-@none}"
    if [[ -z "${seen[$skey]:-}" ]]; then
      seen[$skey]=1
      labels+=("$label")
    fi
  done

  [[ ${#labels[@]} -eq 0 ]] && return 0

  echo "### ${heading}"
  echo

  # Group order: most changed lines first, then the label name. Entries inside
  # a group stay chronological.
  while IFS=$'\t' read -r _ label; do
    for i in "${!entry_type[@]}"; do
      [[ "${entry_type[$i]}" == "$type" ]] || continue
      [[ "${entry_label[$i]}" == "$label" ]] || continue
      printf -- '- %s (%s)\n' "${entry_text[$i]}" "${entry_hash[$i]}"
    done
  done < <(
    for label in "${labels[@]}"; do
      printf '%s\t%s\n' "${group_churn["$type|$label"]}" "$label"
    done | sort -t $'\t' -k1,1nr -k2,2
  )
  echo
}

echo "## What's new"
echo
print_section feat "Features"
print_section fix "Fixes"