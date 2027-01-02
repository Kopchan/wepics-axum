# Runs cargo with the bundled media tools when `crates\server\tools\sources\vips` is present, and
# falls back to the system libvips otherwise.
#
# The choice has to happen before cargo starts: `vips-sys` links libvips and
# only consults `LIBVIPS_LIB_DIR`/vcpkg, not the working directory. Setting it
# here keeps the build and the runtime DLL search on the same library.
$ErrorActionPreference = "Stop"

$Root = Split-Path -Parent (Split-Path -Parent (Split-Path -Parent $PSScriptRoot))
$Vips = Join-Path $Root "crates\server\tools\sources\vips"
$Lib = Join-Path $Vips "lib"

$HasLib = Get-ChildItem -LiteralPath $Lib -Filter "libvips*.lib" -ErrorAction SilentlyContinue |
    Select-Object -First 1

if ($HasLib) {
    $env:LIBVIPS_LIB_DIR = $Lib

    $Include = Join-Path $Vips "include"
    if (Test-Path -LiteralPath $Include) {
        $env:LIBVIPS_INCLUDE_DIR = $Include
    }

    $PkgConfig = Join-Path $Lib "pkgconfig"
    if (Test-Path -LiteralPath $PkgConfig) {
        $env:PKG_CONFIG_PATH = $PkgConfig + ";" + $env:PKG_CONFIG_PATH
    }

    $Bin = Join-Path $Vips "bin"
    if (Test-Path -LiteralPath $Bin) {
        $env:PATH = $Bin + ";" + $env:PATH
    }
}

$HasSystem =
    ($env:LIBVIPS_LIB_DIR -and (Get-ChildItem -LiteralPath $env:LIBVIPS_LIB_DIR -Filter "libvips*.lib" -ErrorAction SilentlyContinue | Select-Object -First 1)) -or
    ($env:VCPKG_ROOT -and (Get-ChildItem -Path (Join-Path $env:VCPKG_ROOT "installed\*\lib\vips.lib") -ErrorAction SilentlyContinue | Select-Object -First 1))

$Available = [bool]($HasLib -or $HasSystem)

# Only commands that link binaries need libvips; `cargo check`/`clippy` do not.
$Sub = if ($args.Count -gt 0) { [string]$args[0] } else { "" }
$Links = $Sub -in @("build", "run", "test", "bench", "install")

if ($Links -and -not $Available) {
    Write-Host "note: libvips was not found (no crates\server\tools\sources\vips and no system libvips)." -ForegroundColor Yellow
    Write-Host "      Linking wepics-server needs libvips. Run 'just tools-fetch' for the" -ForegroundColor Yellow
    Write-Host "      portable bundle, or 'just setup-image-handler' for a system install." -ForegroundColor Yellow
}

& cargo @args
$Status = $LASTEXITCODE

if ($Status -ne 0 -and $Links -and -not $Available) {
    Write-Host "hint: the build failed without libvips. Run:" -ForegroundColor Yellow
    Write-Host "        just tools-fetch           # portable sources into crates\server\tools\sources\" -ForegroundColor Yellow
    Write-Host "        just tools                 # also stage crates/server/tools/ for packaging" -ForegroundColor Yellow
    Write-Host "        just setup-image-handler   # system libvips (vcpkg/scoop)" -ForegroundColor Yellow
}

exit $Status