#requires -Version 5.1
<#
.SYNOPSIS
    Package the built desktop app as a portable archive in dist/.
#>
$ErrorActionPreference = "Stop"

$Root = Split-Path -Parent (Split-Path -Parent (Split-Path -Parent $PSScriptRoot))

$arch = switch ($env:PROCESSOR_ARCHITECTURE) {
    "AMD64" { "x64" }
    "ARM64" { "arm64" }
    default {
        if ($env:PROCESSOR_ARCHITEW6432 -eq "AMD64") {
            "x64"
        } elseif ($env:PROCESSOR_ARCHITEW6432 -eq "ARM64") {
            "arm64"
        } else {
            throw "package-app: unsupported architecture: $env:PROCESSOR_ARCHITECTURE"
        }
    }
}

$cargoToml = Join-Path $Root "Cargo.toml"
$versionLine = Select-String -Path $cargoToml -Pattern '^version\s*=\s*"([^"]+)"' |
    Select-Object -First 1
if (-not $versionLine) {
    throw "package-app: Cargo.toml has no workspace version"
}
$version = $versionLine.Matches[0].Groups[1].Value

$binary = Join-Path $Root "target\release\wepics.exe"
if (-not (Test-Path -LiteralPath $binary)) {
    throw "package-app: $binary not found; run 'just app-build' first"
}
$license = Join-Path $Root "LICENSE"
if (-not (Test-Path -LiteralPath $license)) {
    throw "package-app: LICENSE not found"
}

$name = "wepics-app_${version}_portable_windows_${arch}"
$dir = Join-Path $Root "dist\$name"
$zip = Join-Path $Root "dist\${name}.zip"

if (Test-Path -LiteralPath $dir) {
    Remove-Item -LiteralPath $dir -Recurse -Force
}
if (Test-Path -LiteralPath $zip) {
    Remove-Item -LiteralPath $zip -Force
}

New-Item -ItemType Directory -Force -Path $dir | Out-Null
Copy-Item -LiteralPath $binary -Destination (Join-Path $dir "wepics.exe")
Copy-Item -LiteralPath $license -Destination (Join-Path $dir "LICENSE")
Compress-Archive -Path "$dir\*" -DestinationPath $zip -Force
Write-Host "Created dist/${name}.zip"