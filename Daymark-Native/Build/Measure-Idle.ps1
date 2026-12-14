param(
    [Parameter(Mandatory)][string]$Executable,
    [Parameter(Mandatory)][string]$OutputPath,
    [int]$WarmupSeconds = 20,
    [int]$SampleSeconds = 20,
    [ValidateRange(0, 10)][int]$Relaunches = 0,
    [switch]$Populated
)
$ErrorActionPreference = 'Stop'
if ($WarmupSeconds -lt 5 -or $SampleSeconds -lt 10) { throw 'Use at least 5 seconds warmup and 10 seconds sampling.' }
$path = (Resolve-Path -LiteralPath $Executable).Path
$temporaryRoot = [IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd('\','/')
$benchmarkRoot = [IO.Path]::Combine($temporaryRoot, 'daymark-idle-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $benchmarkRoot | Out-Null
$process = $null
try {
    # Measure a fresh isolated copy; never add QA files to the distributable package.
    Get-ChildItem -LiteralPath (Split-Path -Parent $path) -Force |
        Where-Object { $_.Name -notin @('TestCalendar', 'credentials') -and $_.Name -notlike 'accounts.sqlite*' } |
        Copy-Item -Destination $benchmarkRoot -Recurse
    $benchmarkExecutable = Join-Path $benchmarkRoot ([IO.Path]::GetFileName($path))
    $eventCount = 0
    if ($Populated) {
        $checks = Join-Path $PSScriptRoot '../WindowsChecks/bin/Release/net10.0-windows/Daymark.WindowsChecks.dll'
        if (-not (Test-Path -LiteralPath $checks -PathType Leaf)) { throw 'Build WindowsChecks in Release mode first.' }
        dotnet $checks --write-test-calendar $benchmarkRoot
        if ($LASTEXITCODE -ne 0) { throw 'Could not create the synthetic test calendar.' }
        $eventCount = 10000
    }
    $runtime = Get-Content -LiteralPath (Join-Path $benchmarkRoot 'Daymark.runtimeconfig.json') -Raw | ConvertFrom-Json
    $expectRust = $runtime.runtimeOptions.configProperties.'Daymark.RustEngine' -eq $true -and $env:DAYMARK_ENGINE -ne 'managed'
    $launches = @()
    foreach ($attempt in 0..$Relaunches) {
        $launch = [Diagnostics.Stopwatch]::StartNew()
        $process = Start-Process -FilePath $benchmarkExecutable -ArgumentList '--test-calendar' -PassThru -WindowStyle Normal
        $deadline = [DateTime]::UtcNow.AddSeconds(30)
        do {
            Start-Sleep -Milliseconds 50
            $process.Refresh()
            if ($process.HasExited) { throw 'The test app exited before opening its calendar.' }
            if ($process.MainWindowTitle -like '*startup failed*') { throw 'The app displayed a startup error. This is not an idle-calendar measurement.' }
        } until ($process.MainWindowTitle -eq 'Daymark — Test calendar' -or [DateTime]::UtcNow -gt $deadline)
        if ($process.MainWindowTitle -ne 'Daymark — Test calendar') { throw 'The test-calendar window was not observed. Refusing to benchmark a dialog or failed launch.' }
        $launches += [Math]::Round($launch.Elapsed.TotalMilliseconds, 1)
        if ($attempt -lt $Relaunches) {
            if (-not $process.WaitForInputIdle(10000)) { throw 'The test calendar did not finish initialization.' }
            Start-Sleep -Seconds 1
            if (-not $process.CloseMainWindow() -or -not $process.WaitForExit(10000)) { throw 'The isolated test calendar did not close.' }
            $process.Dispose()
            $process = $null
        }
    }
    Start-Sleep -Seconds $WarmupSeconds
    $process.Refresh()
    $rustLoaded = $null -ne ($process.Modules | Where-Object { $_.ModuleName -eq 'daymark_engine.dll' })
    if ($rustLoaded -ne $expectRust) { throw 'Loaded calendar engine differs from the requested package configuration.' }
    $samples = @()
    foreach ($index in 1..2) {
        $process.Refresh(); $cpu = $process.TotalProcessorTime.TotalSeconds; $watch = [Diagnostics.Stopwatch]::StartNew()
        Start-Sleep -Seconds $SampleSeconds
        $process.Refresh()
        if ($process.HasExited -or $process.MainWindowTitle -ne 'Daymark — Test calendar') { throw 'Calendar exited or changed to an error dialog during measurement.' }
        $elapsed = $watch.Elapsed.TotalSeconds; $used = $process.TotalProcessorTime.TotalSeconds - $cpu
        $samples += @{ sample = $index; seconds = $elapsed; cpuSeconds = $used; oneCoreCpuPercent = 100 * $used / $elapsed;
            workingSetMiB = $process.WorkingSet64 / 1MB; privateBytesMiB = $process.PrivateMemorySize64 / 1MB }
    }
    @{ version = $process.MainModule.FileVersionInfo.ProductVersion; warmupSeconds = $WarmupSeconds; samples = $samples;
        rustLoaded = $rustLoaded; titleObservedMs = $launches[0]; repeatTitleObservedMs = @($launches | Select-Object -Skip 1);
        events = $eventCount;
        note = 'Fresh isolated copy with a QA calendar. Window title sampled every 50 ms. CPU percentages refer to one core.' } |
        ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $OutputPath -Encoding utf8
    Get-Content -LiteralPath $OutputPath
} finally {
    # Only the process this script created; never close a separately running personal calendar.
    if ($process -and -not $process.HasExited) { Stop-Process -Id $process.Id; $process.WaitForExit() }
    $resolvedBenchmarkRoot = [IO.Path]::GetFullPath($benchmarkRoot)
    if ([IO.Path]::GetDirectoryName($resolvedBenchmarkRoot) -ne $temporaryRoot -or [IO.Path]::GetFileName($resolvedBenchmarkRoot) -notmatch '^daymark-idle-[a-f0-9]{32}$') { throw 'Refusing to clean an unexpected benchmark directory.' }
    Remove-Item -LiteralPath $resolvedBenchmarkRoot -Recurse -Force
}
