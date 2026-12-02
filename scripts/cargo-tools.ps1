# Runs cargo with the bundled media tools when `tools\vips` is present, and
# falls back to the system libvips otherwise.
#
# The choice has to happen before cargo starts: `vips-sys` links libvips and
# only consults `LIBVIPS_LIB_DIR`/vcpkg, not the working directory. Setting it
# here keeps the build and the runtime DLL search on the same library.
$ErrorActionPreference = "Stop"

$Root = Split-Path -Parent $PSScriptRoot
$Vips = Join-Path $Root "tools\vips"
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

& cargo @args
exit $LASTEXITCODE