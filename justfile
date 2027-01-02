# Use PowerShell on Windows, default sh on Linux/macOS
set windows-shell := ["powershell.exe", "-NoLogo", "-Command"]

# Server package recipes.
[private]
mod backend 'crates/server/justfile'
# Desktop app package recipes.
[private]
mod desktop 'crates/app/justfile'
# Web client package recipes.
[private]
mod web 'web/justfile'

# Variables
# Cargo wrapper: uses crates/server/tools/sources/vips when present, otherwise the system libvips.
cargo_cmd := if os_family() == "windows" {
  'powershell.exe -NoProfile -ExecutionPolicy Bypass -File "' + justfile_directory() + '/crates/server/scripts/cargo-tools.ps1"'
} else {
  'bash "' + justfile_directory() + '/crates/server/scripts/cargo-tools.sh"'
}

# Built binaries and direct invocation (no rebuild).
bin_ext := if os_family() == "windows" { ".exe" } else { "" }
target_release := justfile_directory() + "/target/release"
release_launcher := target_release + "/wepics-launcher" + bin_ext
release_installer := target_release + "/wepics-get" + bin_ext
launcher_run := if os_family() == "windows" { "& '" + release_launcher + "'" } else { "'" + release_launcher + "'" }
installer_run := if os_family() == "windows" { "& '" + release_installer + "'" } else { "'" + release_installer + "'" }

# Combined server + app dev runner.
dev_runner := if os_family() == "windows" {
  'powershell.exe -NoProfile -ExecutionPolicy Bypass -File "' + justfile_directory() + '/crates/app/scripts/dev.ps1" -Mode '
} else {
  'bash "' + justfile_directory() + '/crates/app/scripts/dev.sh" '
}

# Short aliases for the release run recipes.
alias server := server-run
alias app := app-run
alias launcher := launcher-run
alias web-run := web-preview

# List available recipes by default
[private]
default:
  @just --list --unsorted


# --- Combined (workspace / product) ---

# Build and run the server and desktop app together in development mode
[group: 'Development & Run']
dev *args:
  @{{ dev_runner }}dev{{ if args == "" { "" } else { " " + args } }}

# Build and run the server and desktop app together in release mode
[group: 'Production & Run']
prod *args:
  @{{ dev_runner }}prod{{ if args == "" { "" } else { " " + args } }}

# Run the built release server and desktop app together without rebuilding
[group: 'Production & Run']
run *args:
  @{{ dev_runner }}run{{ if args == "" { "" } else { " " + args } }}

# Run the built debug server and desktop app together without rebuilding
[group: 'Development & Run']
run-dev *args:
  @{{ dev_runner }}run-dev{{ if args == "" { "" } else { " " + args } }}

# Build the full release: web client and all Rust workspace binaries
[group: 'Build & Distribution']
[arg("WEPICS_DATA_DIR", long="data-dir")]
build $WEPICS_DATA_DIR="": web::build
  @{{ cargo_cmd }} build --release --workspace

# Package the built server and desktop app separately
[group: 'Build & Distribution']
package: backend::package desktop::package

# Build the full release and package both server and app
[group: 'Build & Distribution']
[arg("WEPICS_DATA_DIR", long="data-dir")]
dist $WEPICS_DATA_DIR="": (build WEPICS_DATA_DIR) package


# --- Launcher & installer ---

# Build the launcher release binary
[group: 'Build & Distribution']
launcher-build:
  @{{ cargo_cmd }} build --release -p wepics-launcher

# Run the built release launcher without rebuilding; arguments are passed through
[group: 'Production & Run']
launcher-run *args:
  @{{ if args == "" { launcher_run } else { launcher_run + " " + args } }}

# Build the interactive installer release binary
[group: 'Build & Distribution']
installer-build:
  @cargo build --release -p wepics-installer

# Run the built interactive installer without rebuilding
[group: 'Production & Run']
wepics-get *args:
  @{{ if args == "" { installer_run } else { installer_run + " " + args } }}


# --- Server package recipes ---

# Build and run the server in development mode
[group: 'Development & Run']
server-dev: backend::dev

# Build and run the server in release mode
[group: 'Production & Run']
server-prod: backend::prod

# Run the built release server without rebuilding
[group: 'Production & Run']
server-run *args: (backend::run args)

# Run the built debug server without rebuilding
[group: 'Development & Run']
server-run-dev *args: (backend::run-dev args)

# Run the release server CLI; no arguments prints --help
[group: 'Production & Run']
server-cli *args: (backend::cli args)

# Run the debug server CLI; no arguments prints --help
[group: 'Development & Run']
server-cli-dev *args: (backend::cli-dev args)

# Build the server release binary
[group: 'Build & Distribution']
[arg("WEPICS_DATA_DIR", long="data-dir")]
server-build $WEPICS_DATA_DIR="": (backend::build WEPICS_DATA_DIR)

# Package the built server and launcher with cargo-packager
[group: 'Build & Distribution']
server-package: backend::package

# Build the server, launcher and web bundle, then package the server
[group: 'Build & Distribution']
[arg("WEPICS_DATA_DIR", long="data-dir")]
server-dist $WEPICS_DATA_DIR="": (backend::dist WEPICS_DATA_DIR)


# --- App package recipes ---

# Build and run the desktop app in development mode
[group: 'Development & Run']
app-dev: desktop::dev

# Build and run the desktop app in release mode
[group: 'Production & Run']
app-prod: desktop::prod

# Run the built release app without rebuilding
[group: 'Production & Run']
app-run *args: (desktop::run args)

# Run the built debug app without rebuilding
[group: 'Development & Run']
app-run-dev *args: (desktop::run-dev args)

# Build the desktop app release binary
[group: 'Build & Distribution']
app-build: desktop::build

# Package the built desktop app as a portable archive in dist/
[group: 'Build & Distribution']
app-package: desktop::package

# Build the desktop app and package it as a portable archive
[group: 'Build & Distribution']
app-dist: desktop::dist


# --- Web package recipes ---

# Run the Vite development server
[group: 'Development & Run']
web-dev: web::dev

# Run the Vite development server exposed on the LAN
[group: 'Development & Run']
web-dev-host: web::dev-host

# Build the web client into crates/server/site
[group: 'Build & Distribution']
web-build: web::build

# Preview the built web client
[group: 'Production & Run']
web-preview: web::preview


# --- Media Tools ---

# Download LGPL FFmpeg and prebuilt libvips sources into crates/server/tools/sources/
[group: 'Media Tools']
tools-fetch: (_tools "fetch")

# Verify tools and reject GPL/nonfree FFmpeg builds
[group: 'Media Tools']
tools-check: (_tools "check")

# Stage tools into crates/server/tools/ so the server and installer can use them
[group: 'Media Tools']
tools-stage: (_tools "stage")

# Fetch, verify and stage the portable media toolchain
[group: 'Media Tools']
tools: tools-fetch tools-check tools-stage


# --- Code Quality & Testing ---

# Type-check the full workspace
[group: 'Code Quality & Testing']
check:
  @cargo check --workspace

# Type-check all workspace targets (tests, examples, ...)
[group: 'Code Quality & Testing']
check-all:
  @cargo check --workspace --all-targets

# Run all workspace tests
[group: 'Code Quality & Testing']
test:
  @{{ cargo_cmd }} test --workspace

# Run Clippy on the full workspace with strict warnings
[group: 'Code Quality & Testing']
lint:
  @cargo clippy --workspace --all-targets --all-features -- -D warnings

# Type-check the server crate
[group: 'Code Quality & Testing']
server-check: backend::check

# Type-check all server targets
[group: 'Code Quality & Testing']
server-check-all: backend::check-all

# Run server tests
[group: 'Code Quality & Testing']
server-test: backend::test

# Run Clippy on the server crate with strict warnings
[group: 'Code Quality & Testing']
server-lint: backend::lint

# Type-check the desktop app crate
[group: 'Code Quality & Testing']
app-check: desktop::check

# Type-check all desktop app targets
[group: 'Code Quality & Testing']
app-check-all: desktop::check-all

# Run desktop app tests
[group: 'Code Quality & Testing']
app-test: desktop::test

# Run Clippy on the desktop app crate with strict warnings
[group: 'Code Quality & Testing']
app-lint: desktop::lint

# Type-check the web client
[group: 'Code Quality & Testing']
web-typecheck: web::typecheck

# Lint the web client
[group: 'Code Quality & Testing']
web-lint: web::lint


# --- Dependencies ---

# Install web dependencies from the frozen pnpm lockfile
[group: 'Dependencies']
web-install: web::install

# Download project dependencies to local cache without compiling
[group: 'Dependencies']
fetch:
  @cargo fetch

# Pre-compile workspace dependencies (warms up target/ cache)
[group: 'Dependencies']
deps-build:
  @{{ cargo_cmd }} test --workspace --no-run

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
  @cargo tree --workspace


# --- Environment diagnostics ---

# Check production environment (media handlers: vips, ffmpeg, ffprobe)
[group: 'Environment']
doctor: _doctor-media

# Check development environment (Rust, packager, Node/pnpm and media handlers)
[group: 'Environment']
doctor-dev: _doctor-media _doctor-dev


# --- Setup environment ---

# Install production environment: media handlers for image and video
[group: 'Environment']
setup: setup-media-handlers

# Install development environment: Rust toolchain, media handlers, packaging tools and git hooks
[group: 'Environment']
setup-dev: setup-rust setup-media-handlers setup-audit-tools setup-packager setup-git-hooks

# Install repository git hooks for commit message checks
[group: 'Environment']
setup-git-hooks:
  @git config core.hooksPath .githooks


# --- Setup environment: production parts ---

# Install media handlers for image and video
[group: 'Environment']
setup-media-handlers: setup-image-handler setup-video-handler

# Install image handler (libvips) for thumbnailing static pictures
[group: 'Environment']
setup-image-handler: _setup-image-handler

# Install video handler (FFmpeg) for extracting metadata, preview frames and preview transcoding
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
            printf "  \033[32m?\033[0m %-15s %s\n" "$cmd" "$ver"
        else
            printf "  \033[31m?\033[0m %-15s NOT FOUND\n" "$cmd"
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
    for cmd in rustc cargo cargo-packager node pnpm; do
        if command -v "$cmd" >/dev/null 2>&1; then
            ver=$("$cmd" --version 2>&1 | head -n 1)
            printf "  \033[32m?\033[0m %-15s %s\n" "$cmd" "$ver"
        else
            printf "  \033[31m?\033[0m %-15s NOT FOUND\n" "$cmd"
        fi
    done

[windows]
[private]
_doctor-dev:
    @foreach ($cmd in @('rustc', 'cargo', 'cargo-packager', 'node', 'pnpm')) { \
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
  @powershell.exe -NoProfile -ExecutionPolicy Bypass -File "{{ justfile_directory() }}\crates\server\scripts\fetch-tools.ps1" -Mode {{ mode }}

[unix]
[private]
_tools mode:
  @bash "{{ justfile_directory() }}/crates/server/scripts/fetch-tools.sh" {{ mode }}
