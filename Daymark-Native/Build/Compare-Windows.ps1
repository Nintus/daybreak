#requires -Version 7.0
param(
    [string]$BaselineWindows,
    [ValidateRange(1, 21)][int]$Rounds = 5,
    [string]$OutputPath = 'artifacts/performance/windows',
    [switch]$ReducedMotion
)
$ErrorActionPreference = 'Stop'
if (-not $IsWindows) { throw 'The native Windows benchmark requires a Windows desktop.' }
$folder = (New-Item -ItemType Directory -Force -Path $OutputPath).FullName
$checks = Join-Path $PSScriptRoot '../WindowsChecks'
$project = Join-Path $checks 'Daymark.WindowsChecks.csproj'
$current = Join-Path $checks 'bin/Release/net10.0-windows/Daymark.WindowsChecks.dll'
$old = Join-Path $checks 'bin/Baseline/Release/net10.0-windows/Daymark.WindowsChecks.dll'
if ($BaselineWindows) {
    $baseline = (Resolve-Path -LiteralPath $BaselineWindows).Path
    dotnet build $project -c Release "-p:DaymarkBaselineWindows=$baseline" -m:1 -v minimal
    if ($LASTEXITCODE -ne 0) { throw 'Could not build against the previous Windows project.' }
    foreach ($file in 'Daymark.dll','Daymark.Core.dll') {
        $built = Join-Path (Split-Path -Parent $baseline) "bin/Release/net10.0-windows/$file"
        $copy = Join-Path (Split-Path -Parent $old) $file
        if ((Get-FileHash -LiteralPath $built).Hash -ne (Get-FileHash -LiteralPath $copy).Hash) {
            throw "Baseline output did not use the selected $file."
        }
    }
}
dotnet build $project -c Release -p:DaymarkRust=true -m:1 -v minimal
if ($LASTEXITCODE -ne 0) { throw 'Could not build the Windows benchmark.' }

$savedEngine = $env:DAYMARK_ENGINE
$argument = if ($ReducedMotion) { '--benchmark-reduced-motion' } else { '--benchmark' }
$reference = $null
$data = [Collections.Generic.List[object]]::new()
try {
    foreach ($round in 1..$Rounds) {
        $order = if ($round % 2) { @('managed', 'rust') } else { @('rust', 'managed') }
        if ($BaselineWindows) {
            # Rotate all three positions, so every build runs first, second and last.
            $order = @('previous', 'managed', 'rust')
            $order = $order[(($round - 1) % 3), ($round % 3), (($round + 1) % 3)]
        }
        foreach ($name in $order) {
            $env:DAYMARK_ENGINE = if ($name -eq 'rust') { 'rust' } else { 'managed' }
            $program = if ($name -eq 'previous') { $old } else { $current }
            Write-Host "Running $name ($round of $Rounds)"
            $json = dotnet $program $argument
            if ($LASTEXITCODE -ne 0) { throw "Failed to run $name." }
            $run = $json | ConvertFrom-Json
            if ($run.engine -ne $env:DAYMARK_ENGINE -or $run.events -ne 10000 -or $run.pages.Count -ne 64 -or
                ($run.otherViews.mode -join ',') -ne 'Week,Day,Agenda' -or ($ReducedMotion -and $run.animations)) {
                throw "Wrong calendar engine or incomplete measurements for $name."
            }
            $json | Set-Content -LiteralPath (Join-Path $folder "$name-$round.json") -Encoding utf8
            if ($null -eq $reference) { $reference = $run }
            if ($reference.animations -ne $run.animations -or $reference.anchor -ne $run.anchor -or
                ($reference.pages -join ',') -ne ($run.pages -join ',')) {
                throw "Different dates, counts or motion settings for $name in round $round. Check for a date change."
            }
            $data.Add([pscustomobject]@{
                build = $name
                round = $round
                firstMs = $run.firstContentRenderedMs
                monthMs = $run.medianMonthLayoutMs
                monthP95Ms = $run.p95MonthLayoutMs
                weekMs = $run.otherViews[0].medianLayoutMs
                dayMs = $run.otherViews[1].medianLayoutMs
                agendaMs = $run.otherViews[2].medianLayoutMs
                privateMiB = $run.privateMiB
                workingSetMiB = $run.workingSetMiB
                monthPausesOver100ms = $run.pauses.Count
            })
        }
    }
} finally {
    $env:DAYMARK_ENGINE = $savedEngine
}
$data | Export-Csv -LiteralPath (Join-Path $folder 'rounds.csv')
$summary = foreach ($group in $data | Group-Object build) {
    $row = [ordered]@{ build = $group.Name }
    foreach ($key in 'firstMs','monthMs','monthP95Ms','weekMs','dayMs','agendaMs','privateMiB','workingSetMiB') {
        $values = @($group.Group.$key | Sort-Object)
        $mid = [int][Math]::Floor($values.Count / 2)
        $row[$key] = if ($values.Count % 2) { $values[$mid] } else { [Math]::Round(($values[$mid - 1] + $values[$mid]) / 2, 3) }
    }
    $row.monthPausesOver100ms = ($group.Group | Measure-Object -Property monthPausesOver100ms -Sum).Sum
    [pscustomobject]$row
}
$summary | Export-Csv -LiteralPath (Join-Path $folder 'summary.csv')
$summary | Format-Table
Write-Host "All 64 pages matched by view, date and event count in each of $Rounds rounds."
