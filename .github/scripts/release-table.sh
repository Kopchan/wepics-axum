#!/usr/bin/env bash
# Build the release install section and download tables.
#
#   .github/scripts/release-table.sh <version> <artifacts-dir> <output-file>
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
    ps1)               printf '%s' "https://img.shields.io/badge/-wepics--get.ps1-5391FE?style=flat&amp;logo=powershell&amp;logoColor=white" ;;
    sh)                printf '%s' "https://img.shields.io/badge/-wepics--get.sh-4EAA25?style=flat&amp;logo=gnu-bash&amp;logoColor=white" ;;
    *)                 printf '%s' "" ;;
  esac
}

declare -A setup=()
declare -A portable=()
declare -A app=()
other=()
scripts=()

for f in "$artifacts"/*; do
  [[ -f "$f" ]] || continue
  name="$(basename "$f")"

  case "$name" in
    wepics-get.ps1|wepics-get.sh)
      scripts+=("$name")
      continue
      ;;
    wepics-setup.exe)
      setup[x64]="$name"
      continue
      ;;
    wepics-setup-arm64.exe)
      setup[arm64]="$name"
      continue
      ;;
  esac

  case "$name" in
    wepics-app_*portable_linux*x64*.tar.gz|wepics-app_*portable_linux*x86_64*.tar.gz) app[x64_linux]="$name" ;;
    wepics-app_*portable_linux*arm64*.tar.gz|wepics-app_*portable_linux*aarch64*.tar.gz) app[arm64_linux]="$name" ;;
    wepics-app_*portable_macos*arm64*.tar.gz|wepics-app_*portable_macos*aarch64*.tar.gz) app[arm64_macos]="$name" ;;
    wepics-app_*portable_windows*x64*.zip|wepics-app_*portable_windows*amd64*.zip) app[x64_windows]="$name" ;;
    wepics-app_*portable_windows*arm64*.zip) app[arm64_windows]="$name" ;;
    *portable_linux*x64*.tar.gz|*portable_linux*x86_64*.tar.gz)  portable[x64_linux]="$name" ;;
    *portable_linux*arm64*.tar.gz|*portable_linux*aarch64*.tar.gz) portable[arm64_linux]="$name" ;;
    *portable_macos*arm64*.tar.gz) portable[arm64_macos]="$name" ;;
    *portable_windows*x64*.zip|*portable_windows*amd64*.zip) portable[x64_windows]="$name" ;;
    *portable_windows*arm64*.zip) portable[arm64_windows]="$name" ;;
    *) other+=("$name") ;;
  esac
done

link() {
  local name="$1" label="$2"
  if [[ -n "${name:-}" ]]; then
    printf '<a href="%s/%s"><img src="%s" alt="%s"></a>' "$base" "$name" "$(badge "$label")" "$label"
  elif [[ -n "${WEPICS_PENDING_URL:-}" ]]; then
    printf '<a href="%s">Pending</a>' "$WEPICS_PENDING_URL"
  fi
}

script_name() {
  [[ -f "${artifacts}/$1" ]] && printf '%s' "$1"
}

portable_cell() {
  local name="${portable[$1]:-}"
  if [[ -z "$name" ]]; then
    if [[ "$1" == "x64_macos" ]]; then
      printf '&mdash;'
    elif [[ -n "${WEPICS_PENDING_URL:-}" ]]; then
      link "" "portable tar.gz"
    fi
    return 0
  fi
  local label="portable tar.gz"
  [[ "$name" == *.zip ]] && label="portable zip"
  link "$name" "$label"
}

app_cell() {
  local name="${app[$1]:-}"
  if [[ -z "$name" ]]; then
    if [[ "$1" == "x64_macos" ]]; then
      printf '&mdash;'
    elif [[ -n "${WEPICS_PENDING_URL:-}" ]]; then
      link "" "portable tar.gz"
    fi
    return 0
  fi
  local label="portable tar.gz"
  [[ "$name" == *.zip ]] && label="portable zip"
  link "$name" "$label"
}

{
  echo "## Install"
  echo
  echo "**Windows**"
  echo '```powershell'
  echo "irm ${base}/wepics-get.ps1 | iex"
  echo '```'
  echo
  echo "**Linux / macOS**"
  echo '```bash'
  echo "curl -fsSL ${base}/wepics-get.sh | bash"
  echo '```'
  echo
  echo "<details>"
  echo "<summary>Interactive installer (Windows)</summary>"
  echo
  echo "<table>"
  echo "  <thead><tr><th>Windows x64</th><th>Windows arm64</th></tr></thead>"
  echo "  <tbody><tr>"
  echo "    <td>$(link "${setup[x64]:-}" setup.exe)</td>"
  echo "    <td>$(link "${setup[arm64]:-}" setup.exe)</td>"
  echo "  </tr></tbody>"
  echo "</table>"
  echo
  echo "</details>"
  echo
  echo "<details>"
  echo "<summary>Easy install scripts</summary>"
  echo
  echo "<table>"
  echo "  <thead><tr><th>Windows</th><th>Linux / macOS</th></tr></thead>"
  echo "  <tbody><tr>"
  echo "    <td>$(link "$(script_name wepics-get.ps1)" ps1)</td>"
  echo "    <td>$(link "$(script_name wepics-get.sh)" sh)</td>"
  echo "  </tr></tbody>"
  echo "</table>"
  echo
  echo "</details>"
  echo
  echo "<details>"
  echo "<summary>Portable archives</summary>"
  echo
  echo "<table>"
  echo "  <thead>"
  echo "    <tr>"
  echo "      <th></th>"
  echo "      <th><img src=\"${devicon}/linux/linux-original.svg\" height=\"22\" alt=\"Linux\"><br>Linux</th>"
  echo "      <th><img src=\"${devicon}/windows8/windows8-original.svg\" height=\"22\" alt=\"Windows\"><br>Windows</th>"
  echo "      <th><img src=\"${apple}\" height=\"22\" alt=\"macOS\"><br>macOS</th>"
  echo "    </tr>"
  echo "  </thead>"
  echo "  <tbody>"
  echo "    <tr><th>x64</th><td>$(portable_cell x64_linux)</td><td>$(portable_cell x64_windows)</td><td>$(portable_cell x64_macos)</td></tr>"
  echo "    <tr><th>arm64</th><td>$(portable_cell arm64_linux)</td><td>$(portable_cell arm64_windows)</td><td>$(portable_cell arm64_macos)</td></tr>"
  echo "  </tbody>"
  echo "</table>"
  echo
  echo "</details>"
  echo
  echo "<details>"
  echo "<summary>Wepics App</summary>"
  echo
  echo "<table>"
  echo "  <thead>"
  echo "    <tr>"
  echo "      <th></th>"
  echo "      <th><img src=\"${devicon}/linux/linux-original.svg\" height=\"22\" alt=\"Linux\"><br>Linux</th>"
  echo "      <th><img src=\"${devicon}/windows8/windows8-original.svg\" height=\"22\" alt=\"Windows\"><br>Windows</th>"
  echo "      <th><img src=\"${apple}\" height=\"22\" alt=\"macOS\"><br>macOS</th>"
  echo "    </tr>"
  echo "  </thead>"
  echo "  <tbody>"
  echo "    <tr><th>x64</th><td>$(app_cell x64_linux)</td><td>$(app_cell x64_windows)</td><td>$(app_cell x64_macos)</td></tr>"
  echo "    <tr><th>arm64</th><td>$(app_cell arm64_linux)</td><td>$(app_cell arm64_windows)</td><td>$(app_cell arm64_macos)</td></tr>"
  echo "  </tbody>"
  echo "</table>"
  echo
  echo "</details>"

  if [[ ${#other[@]} -gt 0 ]]; then
    echo
    echo "<details>"
    echo "<summary>Other downloads</summary>"
    echo
    for name in "${other[@]}"; do
      echo "- [${name}](${base}/${name})"
    done
    echo
    echo "</details>"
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
