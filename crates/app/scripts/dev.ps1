#requires -Version 5.1
<#
.SYNOPSIS
    Build and run the Wepics server and desktop app together.

.DESCRIPTION
    Builds the server and app for the selected profile in dev/prod mode, or
    runs already-built release/debug binaries in run/run-dev mode. Starts the server in the
    background, runs the app in the foreground, and stops both processes when
    the app exits or the script is interrupted with Ctrl+C.
#>
[CmdletBinding()]
param(
    [Parameter(Position = 0)]
    [ValidateSet("dev", "prod", "run", "run-dev")]
    [string] $Mode = "dev",
    [Parameter(ValueFromRemainingArguments = $true)]
    [string[]] $AppArgs = @()
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent (Split-Path -Parent (Split-Path -Parent $PSScriptRoot))
$BuildProfile = if ($Mode -in @("dev", "run-dev")) { "debug" } else { "release" }
$ShouldBuild = $Mode -in @("dev", "prod")

if ($ShouldBuild) {
    $ServerBuildArgs = @("build", "-p", "wepics-server")
    $AppBuildArgs = @("build", "-p", "wepics-app")
    if ($BuildProfile -eq "release") {
        $ServerBuildArgs += "--release"
        $AppBuildArgs += "--release"
    }

    $CargoTools = Join-Path $Root "crates\server\scripts\cargo-tools.ps1"
    & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $CargoTools @ServerBuildArgs
    if ($LASTEXITCODE -ne 0) {
        throw "dev.ps1: server build failed with exit code $LASTEXITCODE"
    }

    & cargo @AppBuildArgs
    if ($LASTEXITCODE -ne 0) {
        throw "dev.ps1: app build failed with exit code $LASTEXITCODE"
    }
}

$Server = Join-Path $Root "target\$BuildProfile\wepics-server.exe"
$App = Join-Path $Root "target\$BuildProfile\wepics.exe"
if (-not (Test-Path -LiteralPath $Server)) {
    throw "dev.ps1: server binary not found at $Server; build it first"
}
if (-not (Test-Path -LiteralPath $App)) {
    throw "dev.ps1: app binary not found at $App; build it first"
}

$script:DevServerProcess = $null
$script:DevAppProcess = $null

$onCancel = [ConsoleCancelEventHandler]{
    param($sender, $eventArgs)
    foreach ($process in @($script:DevAppProcess, $script:DevServerProcess)) {
        if ($null -ne $process -and -not $process.HasExited) {
            Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue
        }
    }
}

[Console]::add_CancelKeyPress($onCancel)
$appStatus = 0
try {
    $script:DevServerProcess = Start-Process -FilePath $Server `
        -WorkingDirectory $Root -NoNewWindow -PassThru
    Start-Sleep -Milliseconds 500
    if ($script:DevServerProcess.HasExited) {
        throw "dev.ps1: server exited before the app started"
    }

    if ($AppArgs.Count -gt 0) {
        $script:DevAppProcess = Start-Process -FilePath $App `
            -ArgumentList $AppArgs -WorkingDirectory $Root -PassThru
    } else {
        $script:DevAppProcess = Start-Process -FilePath $App `
            -WorkingDirectory $Root -PassThru
    }
    $script:DevAppProcess.WaitForExit()
    $appStatus = $script:DevAppProcess.ExitCode
} finally {
    [Console]::remove_CancelKeyPress($onCancel)
    foreach ($process in @($script:DevAppProcess, $script:DevServerProcess)) {
        if ($null -ne $process -and -not $process.HasExited) {
            Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue
        }
    }
}

if ($appStatus -ne 0) {
    exit $appStatus
}