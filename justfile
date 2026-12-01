# Use PowerShell on Windows, default sh on Linux/macOS
set windows-shell := ["powershell.exe", "-NoLogo", "-Command"]

# Variables
vips_dir := justfile_directory() / "tools/vips"
path_sep := if os_family() == "windows" { ";" } else { ":" }
pkg_config_path := if env("PKG_CONFIG_PATH", "") != "" {
  vips_dir / "lib/pkgconfig" + path_sep + env("PKG_CONFIG_PATH", "")
} else {
  vips_dir / "lib/pkgconfig"
}

# List available recipes by default
[private]
default:
  @just --list --unsorted


# --- Development & Run ---

# Build and run the application in development mode
[group: 'Development & Run']
dev:
  @cargo run

# Build and run the application in development mode with bundled media tools
[group: 'Development & Run']
[env("PATH", vips_dir / "bin" + path_sep + env("PATH"))]
[env("LIBVIPS_LIB_DIR",     vips_dir / "lib")]
[env("LIBVIPS_INCLUDE_DIR", vips_dir / "include")]
[env("PKG_CONFIG_PATH",     pkg_config_path)]
dev-bundled: tools
  @cargo run

# Build and run the application in release mode
[group: 'Development & Run']
prod:
  @cargo run --release


# Build and run the application in release mode with bundled media tools
[group: 'Development & Run']
[env("PATH", vips_dir / "bin" + path_sep + env("PATH"))]
[env("LIBVIPS_LIB_DIR",     vips_dir / "lib")]
[env("LIBVIPS_INCLUDE_DIR", vips_dir / "include")]
[env("PKG_CONFIG_PATH",     pkg_config_path)]
prod-bundled: tools
  @cargo run --release


# --- Build & Distribution ---

# Build release binary (optionally: just build --data-dir=<>)
[group: 'Build & Distribution']
[arg("WEPICS_DATA_DIR", long="data-dir")]
build $WEPICS_DATA_DIR="":
  @cargo build --release

# Build release binary with bundled FFmpeg and libVIPS
[group: 'Build & Distribution']
[arg("WEPICS_DATA_DIR", long="data-dir")]
[env("PATH", vips_dir / "bin" + path_sep + env("PATH"))]
[env("LIBVIPS_LIB_DIR",     vips_dir / "lib")]
[env("LIBVIPS_INCLUDE_DIR", vips_dir / "include")]
[env("PKG_CONFIG_PATH",     pkg_config_path)]
build-bundled $WEPICS_DATA_DIR="": tools
  @cargo build --release

# Package the installer
[group: 'Build & Distribution']
package:
  @cargo packager --release

# Package the installer with tools/ next to the server
[group: 'Build & Distribution']
[env("LIBVIPS_LIB_DIR",     vips_dir / "lib")]
[env("LIBVIPS_INCLUDE_DIR", vips_dir / "include")]
[env("PKG_CONFIG_PATH",     pkg_config_path)]
package-bundled:
  @cargo packager --release

# Build release binary and package the installer
[group: 'Build & Distribution']
[arg("WEPICS_DATA_DIR", long="data-dir")]
dist $WEPICS_DATA_DIR="": (build WEPICS_DATA_DIR) package

# Build release binary and package the installer with tools
[group: 'Build & Distribution']
[arg("WEPICS_DATA_DIR", long="data-dir")]
dist-bundled $WEPICS_DATA_DIR="": (build-bundled WEPICS_DATA_DIR) package-bundled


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
  @cargo check --all-targets

# Run all tests across the workspace
[group: 'Code Quality & Testing']
test:
  @cargo test

# Run Clippy linter with strict warnings
[group: 'Code Quality & Testing']
lint:
  @cargo clippy --all-targets --all-features -- -D warnings


# --- Dependencies ---

# Download project dependencies to local cache without compiling
[group: 'Dependencies']
fetch:
  @cargo fetch

# Pre-compile all project dependencies (warms up target/ cache)
[group: 'Dependencies']
deps-build:
  @cargo test --no-run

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


# --- Bundled media tools (OS-specific) ---

[windows]
[private]
_tools mode:
  @powershell.exe -NoProfile -ExecutionPolicy Bypass -File "{{ justfile_directory() }}\scripts\fetch-tools.ps1" -Mode {{ mode }}

[unix]
[private]
_tools mode:
  @bash "{{ justfile_directory() }}/scripts/fetch-tools.sh" {{ mode }}
