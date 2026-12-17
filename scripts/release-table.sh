#!/usr/bin/env bash
# Build the release download matrix.
#
#   scripts/release-table.sh <version> <artifacts-dir> <output-file>
#
# Expects GITHUB_REPOSITORY (set by GitHub Actions) to build asset URLs.

set -euo pipefail

version="${1:?usage: release-table.sh <version> <artifacts-dir> <output-file>}"
artifacts="${2:?usage: release-table.sh <version> <artifacts-dir> <output-file>}"
out="${3:?usage: release-table.sh <version> <artifacts-dir> <output-file>}"

repo="${GITHUB_REPOSITORY:?GITHUB_REPOSITORY is required}"
base="https://github.com/${repo}/releases/download/v${version}"

devicon="https://cdn.jsdelivr.net/gh/devicons/devicon@2.16.0/icons"
apple="https://cdn.simpleicons.org/apple/ffffff"
win_logo="data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCI+PHBhdGggZmlsbD0iI2ZmZiIgZD0iTTAgMy42IDkuNiAyLjN2OUgwek0xMC44IDIuMSAyNCAwdjExLjNIMTAuOHpNMCAxMi43aDkuNnY5TDAgMjAuNHpNMTAuOCAxMi43SDI0VjI0bC0xMy4yLTEuN3oiLz48L3N2Zz4="

badge() {
  case "$1" in
    compose)           printf '%s' "https://img.shields.io/badge/-compose.yaml-2496ED?style=flat&amp;logo=docker&amp;logoColor=white" ;;
    AppImage)          printf '%s' "https://img.shields.io/badge/-AppImage-4E9A06?style=flat&amp;logo=appimage&amp;logoColor=white" ;;
    deb)               printf '%s' "https://img.shields.io/badge/-deb-A80030?style=flat&amp;logo=debian&amp;logoColor=white" ;;
    "portable tar.gz") printf '%s' "https://img.shields.io/badge/-portable%20tar.gz-6E6E6E?style=flat&amp;logo=gnu&amp;logoColor=white" ;;
    "portable zip")    printf '%s' "https://img.shields.io/badge/-portable%20zip-6E6E6E?style=flat&amp;logo=7zip&amp;logoColor=white" ;;
    dmg)               printf '%s' "https://img.shields.io/badge/-dmg-000000?style=flat&amp;logo=apple&amp;logoColor=white" ;;
    setup.exe)         printf '%s' "https://img.shields.io/badge/-setup.exe-0078D4?style=flat&amp;logo=${win_logo}&amp;logoColor=white" ;;
    msi)               printf '%s' "https://img.shields.io/badge/-msi-005A9E?style=flat&amp;logo=${win_logo}&amp;logoColor=white" ;;
    *)                 printf '%s' "" ;;
  esac
}

rank() {
  case "$1/$2" in
    linux/AppImage)          echo 1 ;;
    linux/deb)               echo 2 ;;
    linux/"portable tar.gz") echo 3 ;;
    macos/dmg)               echo 1 ;;
    macos/"portable tar.gz") echo 2 ;;
    windows/setup.exe)       echo 1 ;;
    windows/msi)             echo 2 ;;
    windows/"portable zip")  echo 3 ;;
    *)                       echo 99 ;;
  esac
}

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

compose_file=""
unknown=()

for f in "$artifacts"/*; do
  [[ -f "$f" ]] || continue
  name="$(basename "$f")"

  if [[ "$name" == compose.* ]]; then
    compose_file="$f"
    continue
  fi

  case "$name" in
    *linux*)   platform=linux ;;
    *windows*) platform=windows ;;
    *macos*)   platform=macos ;;
    *)         unknown+=("$f"); continue ;;
  esac

  case "$name" in
    *x86_64*|*x64*|*amd64*) arch=x64 ;;
    *aarch64*|*arm64*)      arch=arm64 ;;
    *)                      unknown+=("$f"); continue ;;
  esac

  case "$name" in
    *.AppImage)  format=AppImage ;;
    *.deb)       format=deb ;;
    *.dmg)       format=dmg ;;
    *.msi)       format=msi ;;
    *-setup.exe) format=setup.exe ;;
    *.zip)       format="portable zip" ;;
    *.tar.gz)    format="portable tar.gz" ;;
    *)           unknown+=("$f"); continue ;;
  esac

  html="<a href=\"${base}/${name}\"><img src=\"$(badge "$format")\" alt=\"${format}\"></a>"
  printf '%s|%s\n' "$(rank "$platform" "$format")" "$html" >> "$tmp/${arch}_${platform}"
done

cell() {
  local file="$tmp/$1"
  if [[ ! -s "$file" ]]; then
    # macOS is Apple Silicon only; show an explicit gap in the x64 row.
    [[ "$1" == "x64_macos" ]] && printf '&mdash;'
    return 0
  fi
  sort -n -t'|' -k1 "$file" | cut -d'|' -f2- | awk 'NR > 1 { printf "<br>" } { printf "%s", $0 }'
}

compose_cell=""
if [[ -n "$compose_file" ]]; then
  compose_name="$(basename "$compose_file")"
  compose_cell="<a href=\"${base}/${compose_name}\"><img src=\"$(badge compose)\" alt=\"compose.yaml\"></a>"
fi

{
  echo "## Download"
  echo
  echo "<table>"
  echo "  <thead>"
  echo "    <tr>"
  echo "      <th></th>"
  echo "      <th><img src=\"${devicon}/docker/docker-original.svg\" height=\"22\" alt=\"Docker\"><br>Docker</th>"
  echo "      <th><img src=\"${devicon}/linux/linux-original.svg\" height=\"22\" alt=\"Linux\"><br>Linux</th>"
  echo "      <th><img src=\"${devicon}/windows8/windows8-original.svg\" height=\"22\" alt=\"Windows\"><br>Windows</th>"
  echo "      <th><img src=\"${apple}\" height=\"22\" alt=\"macOS\"><br>macOS</th>"
  echo "    </tr>"
  echo "  </thead>"
  echo "  <tbody>"
  echo "    <tr>"
  echo "      <th>x64</th>"
  echo "      <td rowspan=\"2\">${compose_cell}</td>"
  echo "      <td>$(cell x64_linux)</td>"
  echo "      <td>$(cell x64_windows)</td>"
  echo "      <td>$(cell x64_macos)</td>"
  echo "    </tr>"
  echo "    <tr>"
  echo "      <th>arm64</th>"
  echo "      <td>$(cell arm64_linux)</td>"
  echo "      <td>$(cell arm64_windows)</td>"
  echo "      <td>$(cell arm64_macos)</td>"
  echo "    </tr>"
  echo "  </tbody>"
  echo "</table>"

  if [[ ${#unknown[@]} -gt 0 ]]; then
    echo
    echo "**Other assets**"
    echo
    for f in "${unknown[@]}"; do
      name="$(basename "$f")"
      echo "- [${name}](${base}/${name})"
    done
  fi

  owner="${repo%%/*}"
  echo
  echo "<details>"
  echo "<summary>Verify downloads</summary>"
  echo
  echo "Every download and the container image carry a GitHub build provenance"
  echo "attestation. Verify them with the [GitHub CLI](https://cli.github.com):"
  echo
  echo '```bash'
  echo "gh attestation verify <file> --repo ${repo}"
  echo "gh attestation verify oci://ghcr.io/${owner,,}/wepics-server:${version} --repo ${repo}"
  echo '```'
  echo
  echo "</details>"
} > "$out"
