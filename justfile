# Use PowerShell on Windows, default sh on Linux/macOS
set windows-shell := ["powershell.exe", "-NoLogo", "-Command"]

# Variables
# Cargo wrapper: uses tools/vips when present, otherwise the system libvips.
cargo_cmd := if os_family() == "windows" {
  'powershell.exe -NoProfile -ExecutionPolicy Bypass -File "' + justfile_directory() + '/scripts/cargo-tools.ps1"'
} else {
  'bash "' + justfile_directory() + '/scripts/cargo-tools.sh"'
}

# Built binaries and direct invocation (no rebuild).
bin_ext := if os_family() == "windows" { ".exe" } else { "" }
release_cli := justfile_directory() + "/target/release/wepics-server" + bin_ext
debug_cli := justfile_directory() + "/target/debug/wepics-server" + bin_ext
release_run := if os_family() == "windows" { "& '" + release_cli + "'" } else { "'" + release_cli + "'" }
debug_run := if os_family() == "windows" { "& '" + debug_cli + "'" } else { "'" + debug_cli + "'" }
launcher_dir := justfile_directory() + "/wepics-launcher"
target_release := justfile_directory() + "/target/release"
copy_wrappers := if os_family() == "windows" {
  "Copy-Item -Force '" + launcher_dir + "/wepics.cmd' '" + target_release + "/wepics.cmd'; Copy-Item -Force '" + launcher_dir + "/wepics.sh' '" + target_release + "/wepics.sh'"
} else {
  "cp '" + launcher_dir + "/wepics.cmd' '" + target_release + "/wepics.cmd' && cp '" + launcher_dir + "/wepics.sh' '" + target_release + "/wepics.sh' && chmod +x '" + target_release + "/wepics.sh'"
}

# List available recipes by default
[private]
default:
  @just --list --unsorted


# --- Development & Run ---

# Build and run the application in development mode
[group: 'Development & Run']
dev:
  @{{ cargo_cmd }} run

# Build and run the application in release mode
[group: 'Development & Run']
prod:
  @{{ cargo_cmd }} run --release

# Run the built release binary without rebuilding; arguments are passed through
[group: 'Development & Run']
launch *args:
  @{{ if args == "" { release_run } else { release_run + " " + args } }}

# Run the built debug binary without rebuilding; arguments are passed through
[group: 'Development & Run']
launch-dev *args:
  @{{ if args == "" { debug_run } else { debug_run + " " + args } }}

# Run the release CLI; no arguments prints --help
[group: 'Development & Run']
cli *args:
  @{{ if args == "" { release_run + " --help" } else { release_run + " " + args } }}

# Run the debug CLI; no arguments prints --help
[group: 'Development & Run']
cli-dev *args:
  @{{ if args == "" { debug_run + " --help" } else { debug_run + " " + args } }}


# --- Build & Distribution ---

# Build release binaries and copy the wepics wrappers next to them
[group: 'Build & Distribution']
[arg("WEPICS_DATA_DIR", long="data-dir")]
build $WEPICS_DATA_DIR="":
  @{{ cargo_cmd }} build --release --workspace
  @{{ copy_wrappers }}

# Build only the launcher in release mode
[group: 'Build & Distribution']
launcher:
  @{{ cargo_cmd }} build --release -p wepics-launcher
  @{{ copy_wrappers }}

# Run the built launcher without rebuilding; arguments are passed through
[group: 'Development & Run']
wepics *args:
  @{{ if os_family() == "windows" { "& '" + target_release + "/wepics.exe'" + (if args == "" { "" } else { " " + args }) } else { "'" + target_release + "/wepics'" + (if args == "" { "" } else { " " + args }) } }}

# Package the installer
[group: 'Build & Distribution']
package:
  @cargo packager --release

# Build release binary and package the installer
[group: 'Build & Distribution']
[arg("WEPICS_DATA_DIR", long="data-dir")]
dist $WEPICS_DATA_DIR="": (build WEPICS_DATA_DIR) package


# --- Media Tools ---

# Download LGPL FFMpeg and prebuilt libVIPS into tools/
[group: 'Media Tools']
tools-fetch: (_tools "fetch")

# Verify tools and reject GPL/nonfree FFMpeg builds
[group: 'Media Tools']
tools-check: (_tools "check")

# Copy tools into runtime/ so the installer can ship them
[group: 'Media Tools']
tools-stage: (_tools "stage")

# Fetch, verify and stage the portable media toolchain
[group: 'Media Tools']
tools: tools-fetch tools-check tools-stage


# --- Code Quality & Testing ---

# Check main code for compilation errors
[group: 'Code Quality & Testing']
check:
  @cargo check

# Check all targets (main code, tests, examples...) for compilation errors
[group: 'Code Quality & Testing']
check-all:
  @cargo check --workspace --all-targets

# Run all tests across the workspace
[group: 'Code Quality & Testing']
test:
  @{{ cargo_cmd }} test --workspace

# Run Clippy linter with strict warnings
[group: 'Code Quality & Testing']
lint:
  @cargo clippy --workspace --all-targets --all-features -- -D warnings


# --- Dependencies ---

# Download project dependencies to local cache without compiling
[group: 'Dependencies']
fetch:
  @cargo fetch

# Pre-compile all project dependencies (warms up target/ cache)
[group: 'Dependencies']
deps-build:
  @{{ cargo_cmd }} test --no-run

# Check for newer compatible versions in Cargo.lock
[group: 'Dependencies']
deps-check:
  @cargo update --dry-run

# Check for major version updates in Cargo.toml
[group: 'Dependencies']
outdated:
  @cargo outdated --root-deps-only

# Check Cargo.lock for known security vulnerabilities (CVE / RustSec)
[group: 'Dependencies']
audit:
  @cargo audit

# Update dependencies to latest compatible versions in Cargo.lock
[group: 'Dependencies']
update:
  @cargo update

# Display the dependency graph
[group: 'Dependencies']
tree:
  @cargo tree


# --- Environment diagnostics ---

# Check production environment (media handlers: vips, ffmpeg, ffprobe)
[group: 'Environment']
doctor: _doctor-media

# Check development environment (Rust toolchain, packager, media handlers)
[group: 'Environment']
doctor-dev: _doctor-media _doctor-dev


# --- Setup environment ---

# Install production environment: media handlers for image and video
[group: 'Environment']
setup: setup-media-handlers

# Install development environment: Rust toolchain, media handlers and packaging tools
[group: 'Environment']
setup-dev: setup-rust setup-media-handlers setup-audit-tools setup-packager


# --- Setup environment: production parts ---

# Install media handlers for image and video
[group: 'Environment']
setup-media-handlers: setup-image-handler setup-video-handler

# Install image handler (libVIPS) for thumbnailing static pictures
[group: 'Environment']
setup-image-handler: _setup-image-handler

# Install video handler (FFMpeg) for extract metainfo, extract preview frames and preview transcoding
[group: 'Environment']
setup-video-handler: _setup-video-handler


# --- Setup environment: development parts ---

# Install Rust toolchain (cargo, rustc, rustup)
[group: 'Environment']
setup-rust: _setup-rust

# Install dependency inspection tools (cargo-audit, cargo-outdated)
[group: 'Environment']
setup-audit-tools:
  @cargo install cargo-audit cargo-outdated --locked

# Install packaging tools
[group: 'Environment']
setup-packager:
  @cargo install cargo-packager --locked


# ========= OS-SPECIFIC =========

# --- Rust installation (OS-specific) ---

[unix]
[private]
_setup-rust:
  @command -v cargo >/dev/null 2>&1 || curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y

[windows]
[private]
_setup-rust:
  @if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { \
    winget install --id Rustlang.Rustup -e --source winget --accept-package-agreements --accept-source-agreements \
  }


# --- Image handler: libvips (OS-specific) ---

[macos]
[private]
_setup-image-handler:
  @command -v vips >/dev/null 2>&1 || brew install vips

[linux]
[private]
_setup-image-handler:
  @command -v vips >/dev/null 2>&1 && pkg-config --exists vips || (sudo apt-get update && sudo apt-get install -y libvips-dev libvips-tools)

[windows]
[private]
_setup-image-handler:
  @if (-not (Get-Command scoop -ErrorAction SilentlyContinue)) { irm get.scoop.sh | iex }
  @if (-not (Get-Command vips  -ErrorAction SilentlyContinue)) { scoop install libvips }


# --- Video handler: ffmpeg + ffprobe (OS-specific) ---

[macos]
[private]
_setup-video-handler:
  @command -v ffmpeg >/dev/null 2>&1 || brew install ffmpeg

[linux]
[private]
_setup-video-handler:
  @command -v ffmpeg >/dev/null 2>&1 || (sudo apt-get update && sudo apt-get install -y ffmpeg)

[windows]
[private]
_setup-video-handler:
  @if (-not (Get-Command ffmpeg -ErrorAction SilentlyContinue)) { \
    winget install --id Gyan.FFmpeg -e --source winget --accept-package-agreements --accept-source-agreements \
  }


# --- Media tools check (OS-specific) ---

[unix]
[private]
_doctor-media:
    #!/usr/bin/env bash
    for cmd in vips ffmpeg ffprobe; do
        if command -v "$cmd" >/dev/null 2>&1; then
            ver=$("$cmd" --version 2>&1 | head -n 1)
            printf "  \033[32m✓\033[0m %-15s %s\n" "$cmd" "$ver"
        else
            printf "  \033[31m✗\033[0m %-15s NOT FOUND\n" "$cmd"
        fi
    done

[windows]
[private]
_doctor-media:
    @foreach ($cmd in @('vips', 'ffmpeg', 'ffprobe')) { \
        if (Get-Command $cmd -ErrorAction SilentlyContinue) { \
            $ver = (& $cmd --version 2>&1 | Select-Object -First 1); \
            Write-Host "  [OK]      $($cmd.PadRight(15)) $ver" -ForegroundColor Green \
        } else { \
            Write-Host "  [MISSING] $($cmd.PadRight(15)) NOT FOUND" -ForegroundColor Red \
        } \
    }


# --- Dev tools check (OS-specific) ---

[unix]
[private]
_doctor-dev:
    #!/usr/bin/env bash
    for cmd in rustc cargo cargo-packager; do
        if command -v "$cmd" >/dev/null 2>&1; then
            ver=$("$cmd" --version 2>&1 | head -n 1)
            printf "  \033[32m✓\033[0m %-15s %s\n" "$cmd" "$ver"
        else
            printf "  \033[31m✗\033[0m %-15s NOT FOUND\n" "$cmd"
        fi
    done

[windows]
[private]
_doctor-dev:
    @foreach ($cmd in @('rustc', 'cargo', 'cargo-packager')) { \
        if (Get-Command $cmd -ErrorAction SilentlyContinue) { \
            $ver = (& $cmd --version 2>&1 | Select-Object -First 1); \
            Write-Host "  [OK]      $($cmd.PadRight(15)) $ver" -ForegroundColor Green \
        } else { \
            Write-Host "  [MISSING] $($cmd.PadRight(15)) NOT FOUND" -ForegroundColor Red \
        } \
    }


# --- Media tools (OS-specific) ---

[windows]
[private]
_tools mode:
  @powershell.exe -NoProfile -ExecutionPolicy Bypass -File "{{ justfile_directory() }}\scripts\fetch-tools.ps1" -Mode {{ mode }}

[unix]
[private]
_tools mode:
  @bash "{{ justfile_directory() }}/scripts/fetch-tools.sh" {{ mode }}
