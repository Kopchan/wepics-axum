$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$arch = switch ($env:PROCESSOR_ARCHITECTURE) {
    'AMD64' { 'x64' }
    'ARM64' { 'arm64' }
    default { throw "Unsupported Windows architecture: $env:PROCESSOR_ARCHITECTURE" }
}

$name = "wepics-get_windows_$arch.exe"
$base = if ($env:WEPICS_GET_BASE_URL) {
    $env:WEPICS_GET_BASE_URL.TrimEnd('/')
} else {
    'https://github.com/Kopchan/wepics-axum/releases/latest/download'
}
$url = "$base/$name"
$tmp = Join-Path ([IO.Path]::GetTempPath()) ("wepics-get-" + [guid]::NewGuid().ToString('N') + ".exe")

try {
    Write-Host "Downloading $name..."
    Invoke-WebRequest -Uri $url -OutFile $tmp -UseBasicParsing
    $childArgs = @($args)
    & $tmp @childArgs
    $code = $LASTEXITCODE
} finally {
    Remove-Item -Force $tmp -ErrorAction SilentlyContinue
}

if ($code -ne 0) {
    throw "wepics-get failed with exit code $code"
}
