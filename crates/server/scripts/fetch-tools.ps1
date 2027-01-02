#requires -Version 5.1
<#
.SYNOPSIS
    Fetch and stage the LGPL media tools used by the portable build.

.DESCRIPTION
    Downloads an LGPL shared FFmpeg build (ffmpeg + ffprobe) and the libvips
    Windows "web" development archive. The downloaded sources stay under
    `crates/server/tools/sources/`, while the assembled runtime entries live
    directly in `crates/server/tools/`:

      crates/server/tools/sources/ffmpeg/  ffmpeg.exe, ffprobe.exe and their DLLs
      crates/server/tools/sources/vips/    libvips DLLs, dependencies and vips.exe
      crates/server/tools/ffmpeg/          staged FFmpeg for runtime/packaging
      crates/server/tools/vips/            staged libvips for runtime/packaging
      crates/server/tools/LICENSES/        notices and exact source links

    `cargo packager` maps the staged entries to `tools/` beside the server.

    The script refuses GPL or nonfree FFmpeg builds. Use `-Mode check` to
    verify an existing installation without touching the network.
#>
[CmdletBinding()]
param(
    [ValidateSet("all", "fetch", "check", "stage")]
    [string] $Mode = "all",
    [switch] $Force
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

$Root = Split-Path -Parent (Split-Path -Parent (Split-Path -Parent $PSScriptRoot))
$ServerRoot = Join-Path $Root "crates\server"
$Tools = Join-Path $ServerRoot "tools"
$Sources = Join-Path $Tools "sources"
$FfmpegDir = Join-Path $Sources "ffmpeg"
$VipsDir = Join-Path $Sources "vips"
$Cache = Join-Path $Sources ".cache"

function Write-Step([string] $Message) {
    Write-Host "==> $Message" -ForegroundColor Cyan
}

function Get-LatestRelease([string] $Repository) {
    $headers = @{
        "User-Agent" = "wepics-tools"
        "Accept"     = "application/vnd.github+json"
    }
    Invoke-RestMethod -Uri "https://api.github.com/repos/$Repository/releases/latest" -Headers $headers
}

function Get-FfmpegVersion([string] $Name) {
    if ($Name -match '^ffmpeg-n([0-9.]+)-latest-') {
        return [version] $Matches[1]
    }
    return [version] "0.0"
}

function Get-VipsVersion([string] $Name) {
    if ($Name -match '-web-([0-9.]+)\.zip$') {
        return [version] $Matches[1]
    }
    return [version] "0.0"
}

function Download-File([string] $Uri, [string] $Path) {
    Write-Host "  downloading $Uri"
    Invoke-WebRequest -Uri $Uri -OutFile $Path -UseBasicParsing
}

function Expand-ArchiveFlat([string] $Archive, [string] $Destination) {
    if (Test-Path $Destination) {
        Remove-Item -LiteralPath $Destination -Recurse -Force
    }
    New-Item -ItemType Directory -Force -Path $Destination | Out-Null
    Expand-Archive -LiteralPath $Archive -DestinationPath $Destination -Force

    # Most release archives wrap everything in one top-level directory.
    $entries = @(Get-ChildItem -LiteralPath $Destination -Force)
    $directories = @($entries | Where-Object { $_.PSIsContainer })
    $files = @($entries | Where-Object { -not $_.PSIsContainer })
    if ($files.Count -eq 0 -and $directories.Count -eq 1) {
        $inner = $directories[0].FullName
        Get-ChildItem -LiteralPath $inner -Force | Move-Item -Destination $Destination -Force
        Remove-Item -LiteralPath $inner -Recurse -Force
    }
}

function Get-FfmpegAsset {
    $release = Get-LatestRelease "BtbN/FFmpeg-Builds"
    $platform = if ([Environment]::Is64BitOperatingSystem -and $env:PROCESSOR_ARCHITECTURE -eq "ARM64") {
        "winarm64"
    } else {
        "win64"
    }

    # Prefer a versioned stable build over the moving "master" one.
    $asset = $release.assets |
        Where-Object { $_.name -match "^ffmpeg-n[0-9.]+-latest-$platform-lgpl-shared-[0-9.]+\.zip$" } |
        Sort-Object { Get-FfmpegVersion $_.name } -Descending |
        Select-Object -First 1

    if (-not $asset) {
        $asset = $release.assets |
            Where-Object { $_.name -eq "ffmpeg-master-latest-$platform-lgpl-shared.zip" } |
            Select-Object -First 1
    }
    if (-not $asset) {
        throw "No LGPL shared FFmpeg asset found for $platform in BtbN/FFmpeg-Builds."
    }

    $asset
}

function Get-VipsAsset {
    $release = Get-LatestRelease "libvips/build-win64-mxe"
    $architecture = if ($env:PROCESSOR_ARCHITECTURE -eq "ARM64") { "arm64" } else { "x64" }

    $asset = $release.assets |
        Where-Object { $_.name -match "^vips-dev-$architecture-web-[0-9.]+\.zip$" } |
        Sort-Object { Get-VipsVersion $_.name } -Descending |
        Select-Object -First 1
    if (-not $asset) {
        throw "No Windows web build found for $architecture in libvips/build-win64-mxe."
    }

    $asset
}

function Assert-LgplFfmpeg([string] $Binary) {
    $lines = & $Binary -hide_banner -version 2>&1
    if ($LASTEXITCODE -ne 0) {
        throw "$Binary did not start."
    }

    $configuration = ($lines | Where-Object { $_ -match '^configuration:' } | Select-Object -First 1)
    if ($configuration -match '--enable-gpl') {
        throw "$Binary was built with --enable-gpl and cannot ship in an LGPL bundle."
    }
    if ($configuration -match '--enable-nonfree') {
        throw "$Binary was built with --enable-nonfree and cannot be redistributed."
    }

    Write-Host "  [OK] $([IO.Path]::GetFileName($Binary)) $($lines[0])"
}

function Invoke-Check {
    Write-Step "Checking bundled media tools"
    $ok = $true

    $ffmpeg = Join-Path $FfmpegDir "bin\ffmpeg.exe"
    $ffprobe = Join-Path $FfmpegDir "bin\ffprobe.exe"
    foreach ($binary in @($ffmpeg, $ffprobe)) {
        if (-not (Test-Path -LiteralPath $binary)) {
            Write-Host "  [MISSING] $binary" -ForegroundColor Red
            $ok = $false
            continue
        }
        try {
            Assert-LgplFfmpeg $binary
        } catch {
            Write-Host "  [FAIL]    $($_.Exception.Message)" -ForegroundColor Red
            $ok = $false
        }
    }

    $vips = Join-Path $VipsDir "bin\vips.exe"
    if (Test-Path -LiteralPath $vips) {
        $version = & $vips --version 2>&1
        if ($LASTEXITCODE -eq 0) {
            Write-Host "  [OK] vips.exe $version"
        } else {
            Write-Host "  [FAIL] vips.exe did not start (missing DLLs?)" -ForegroundColor Red
            $ok = $false
        }
    } else {
        Write-Host "  [MISSING] $vips" -ForegroundColor Red
        $ok = $false
    }

    if (-not $ok) {
        throw "Bundled media tools are incomplete. Run `just tools-fetch` first."
    }
}

function Invoke-Fetch {
    New-Item -ItemType Directory -Force -Path $Sources, $Cache | Out-Null

    $ffmpeg = Join-Path $FfmpegDir "bin\ffmpeg.exe"
    $vips = Join-Path $VipsDir "bin\vips.exe"
    if (-not $Force -and (Test-Path $ffmpeg) -and (Test-Path $vips)) {
        Write-Host "Tools already present; use -Force to download again."
        return
    }

    Write-Step "Fetching LGPL shared FFmpeg"
    $ffmpegAsset = Get-FfmpegAsset
    $ffmpegArchive = Join-Path $Cache $ffmpegAsset.name
    Download-File $ffmpegAsset.browser_download_url $ffmpegArchive
    Expand-ArchiveFlat $ffmpegArchive $FfmpegDir
    Set-Content -LiteralPath (Join-Path $Cache "ffmpeg-source.txt") -Value @(
        "asset: $($ffmpegAsset.name)"
        "release: $($ffmpegAsset.browser_download_url)"
    )

    Write-Step "Fetching libvips Windows web build"
    $vipsAsset = Get-VipsAsset
    $vipsArchive = Join-Path $Cache $vipsAsset.name
    Download-File $vipsAsset.browser_download_url $vipsArchive
    Expand-ArchiveFlat $vipsArchive $VipsDir
    Set-Content -LiteralPath (Join-Path $Cache "vips-source.txt") -Value @(
        "asset: $($vipsAsset.name)"
        "release: $($vipsAsset.browser_download_url)"
    )

    Invoke-Check
}

function Invoke-Stage {
    Invoke-Check
    Write-Step "Staging runtime tools"

    # Keep the downloaded sources under `tools/sources/`; only replace the
    # assembled runtime entries at the root of `tools/`.
    foreach ($entry in @("ffmpeg", "vips", "LICENSES")) {
        $staged = Join-Path $Tools $entry
        if (Test-Path $staged) {
            Remove-Item -LiteralPath $staged -Recurse -Force
        }
    }
    New-Item -ItemType Directory -Force -Path $Tools | Out-Null

    # Each project keeps its own directory so their DLLs cannot collide.
    $runtimeFfmpeg = Join-Path $Tools "ffmpeg"
    New-Item -ItemType Directory -Force -Path $runtimeFfmpeg | Out-Null
    Copy-Item -Path (Join-Path $FfmpegDir "bin\*") -Destination $runtimeFfmpeg -Recurse -Force

    # libvips loads from `tools/vips` beside the server through the delay-load hook in the
    # server; its DLLs are not placed next to the executable.
    $runtimeVips = Join-Path $Tools "vips"
    New-Item -ItemType Directory -Force -Path $runtimeVips | Out-Null
    Copy-Item -Path (Join-Path $VipsDir "bin\*") -Destination $runtimeVips -Recurse -Force

    $licenses = Join-Path $Tools "LICENSES"
    New-Item -ItemType Directory -Force -Path $licenses | Out-Null
    foreach ($name in @("LGPL-2.1.txt", "LGPL-3.0.txt")) {
        $source = Join-Path $Root "crates\server\scripts\licenses\$name"
        if (Test-Path -LiteralPath $source) {
            Copy-Item -LiteralPath $source -Destination (Join-Path $licenses $name) -Force
        } else {
            Write-Warning "Missing $source"
        }
    }

    $sources = @(
        "FFmpeg"
        "  $(Get-Content -LiteralPath (Join-Path $Cache 'ffmpeg-source.txt') -Raw)"
        ""
        "libvips"
        "  $(Get-Content -LiteralPath (Join-Path $Cache 'vips-source.txt') -Raw)"
        ""
        "libheif"
        "  source: https://github.com/strukturag/libheif"
        "  license: LGPL-3.0-or-later"
        ""
        "All projects are licensed under the GNU Lesser General Public License."
        "The exact binaries above are the ones shipped; source archives are available from"
        "the same GitHub releases. Keep this file with the distribution."
    )
    Set-Content -LiteralPath (Join-Path $licenses "SOURCES.txt") -Value $sources

    Write-Host "  staged $Tools" -ForegroundColor Green
}

switch ($Mode) {
    "fetch" { Invoke-Fetch }
    "check" { Invoke-Check }
    "stage" { Invoke-Stage }
    "all" {
        Invoke-Fetch
        Invoke-Stage
    }
}
