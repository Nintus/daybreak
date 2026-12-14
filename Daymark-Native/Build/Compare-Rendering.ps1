#requires -Version 7.0
param([string]$OutputPath = 'artifacts/performance/rendering')
$ErrorActionPreference = 'Stop'
if (-not $IsWindows) { throw 'The rendering comparison requires a Windows desktop.' }
$checks = Join-Path $PSScriptRoot '../WindowsChecks/bin/Release/net10.0-windows/Daymark.WindowsChecks.dll'
if (-not (Test-Path -LiteralPath $checks -PathType Leaf)) { throw 'Build WindowsChecks in Release mode with DaymarkRust=true first.' }
$folder = (New-Item -ItemType Directory -Force -Path $OutputPath).FullName
$run = New-Item -ItemType Directory -Path (Join-Path $folder ([Guid]::NewGuid().ToString('N')))
$savedEngine = $env:DAYMARK_ENGINE
$frames = @('month', 'month-next', 'week', 'week-next', 'day', 'agenda', 'week-compact')
try {
    foreach ($name in 'managed','rust') {
        $env:DAYMARK_ENGINE = $name
        $json = dotnet $checks --render-calendars (Join-Path $run.FullName $name)
        if ($LASTEXITCODE -ne 0) { throw "Could not render the $name calendar." }
        $result = $json | ConvertFrom-Json
        $json | Set-Content -LiteralPath (Join-Path $run.FullName "$name.json") -Encoding utf8
        if ($result.engine -ne $name) { throw "Expected $name. Build WindowsChecks with DaymarkRust=true." }
        if ($name -eq 'managed') { $reference = $result }
        if ($reference.date -ne $result.date) { throw 'Test date changed. Run again on the same day.' }
        foreach ($frame in $frames) {
            if ($result.hashes.$frame -notmatch '^[A-F0-9]{64}$' -or $result.hashes.$frame -ne $reference.hashes.$frame) {
                throw "Pixel mismatch or missing frame for $frame. Inspect $($run.FullName)."
            }
        }
    }
} finally {
    $env:DAYMARK_ENGINE = $savedEngine
}
Write-Host "All $($frames.Count) Windows views matched pixel for pixel. Images saved in $($run.FullName)."
