#requires -Version 7.0
param(
    [string]$BaselineCore,
    [ValidateRange(1, 21)][int]$Rounds = 5,
    [string]$OutputPath = 'artifacts/performance'
)
$ErrorActionPreference = 'Stop'
$folder = (New-Item -ItemType Directory -Force -Path $OutputPath).FullName
$benchmarks = Join-Path $PSScriptRoot '../Benchmarks'
$project = Join-Path $benchmarks 'Daymark.Benchmarks.csproj'
$current = Join-Path $benchmarks 'bin/Release/net10.0/Daymark.Benchmarks.dll'
$old = Join-Path $benchmarks 'bin/Baseline/Release/net10.0/Daymark.Benchmarks.dll'
if ($BaselineCore) {
    $baseline = (Resolve-Path -LiteralPath $BaselineCore).Path
    dotnet build $project -c Release "-p:DaymarkBaselineCore=$baseline" -m:1 -v minimal
    if ($LASTEXITCODE -ne 0) { throw 'Could not build against the previous release.' }
    $copy = Join-Path (Split-Path -Parent $old) 'Daymark.Core.dll'
    if ((Get-FileHash -LiteralPath $baseline).Hash -ne (Get-FileHash -LiteralPath $copy).Hash) {
        throw 'Baseline output did not use the selected calendar library.'
    }
}
dotnet build $project -c Release -p:DaymarkRust=true -m:1 -v minimal
if ($LASTEXITCODE -ne 0) { throw 'Could not build the Rust-enabled benchmark.' }

$savedTier = $env:DOTNET_TieredCompilation
$savedEngine = $env:DAYMARK_ENGINE
$reference = $null
$data = [Collections.Generic.List[object]]::new()
try {
    $env:DOTNET_TieredCompilation = '0'
    foreach ($round in 1..$Rounds) {
        $order = if ($round % 2) { @('managed', 'rust') } else { @('rust', 'managed') }
        if ($BaselineCore) {
            $order = if ($round % 2) { @('previous') + $order } else { $order + @('previous') }
        }
        foreach ($name in $order) {
            $env:DAYMARK_ENGINE = if ($name -eq 'rust') { 'rust' } else { 'managed' }
            $program = if ($name -eq 'previous') { $old } else { $current }
            $path = Join-Path $folder "$name-$round.json"
            Write-Host "Running $name ($round of $Rounds)"
            $json = dotnet $program "--require-$env:DAYMARK_ENGINE"
            if ($LASTEXITCODE -ne 0) { throw "Failed to run $name." }
            $report = $json | ConvertFrom-Json
            if ($report.engine -ne $env:DAYMARK_ENGINE -or !$report.results.Count -or
                ($report.results | Where-Object { $_.digest -notmatch '^[A-F0-9]{64}$' })) {
                throw "Missing measurements or unexpected engine in $name."
            }
            $json | Set-Content -LiteralPath $path -Encoding utf8
            if ($null -eq $reference) { $reference = $report.results }
            $difference = Compare-Object $reference $report.results -Property scenario, events, rows, digest
            if ($difference) {
                $difference | Format-Table
                throw "Calendar results differ for $name in round $round."
            }
            foreach ($result in $report.results) {
                $data.Add([pscustomobject]@{ build = $name; result = $result })
            }
        }
    }
} finally {
    $env:DOTNET_TieredCompilation = $savedTier
    $env:DAYMARK_ENGINE = $savedEngine
}

function Get-EngineMedian([object[]]$Values) {
    $sorted = @($Values | Sort-Object)
    $mid = [int][Math]::Floor($sorted.Count / 2)
    if ($sorted.Count % 2) { return $sorted[$mid] }
    return ($sorted[$mid - 1] + $sorted[$mid]) / 2
}

$summary = foreach ($group in $data | Group-Object build, { $_.result.scenario }, { $_.result.events }) {
    $results = $group.Group.result
    if ($results.Count -ne $Rounds) { throw "Incomplete rounds for $($group.Name)." }
    [pscustomobject]@{
        build = $group.Group[0].build
        scenario = $results[0].scenario
        events = $results[0].events
        rows = $results[0].rows
        medianMs = Get-EngineMedian $results.medianMs
        p95Ms = Get-EngineMedian $results.p95Ms
        managedBytes = Get-EngineMedian $results.managedBytes
        batchCpuMs = Get-EngineMedian $results.batchCpuMs
    }
}
$summary | Export-Csv -LiteralPath (Join-Path $folder 'summary.csv')
$summary | Sort-Object scenario, events, build | Format-Table
Write-Host "All serialized results matched. Rounds completed = $Rounds."
