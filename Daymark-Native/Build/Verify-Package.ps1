param(
    [Parameter(Mandatory)][string]$PackagePath,
    [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{40}$')][string]$Commit,
    [string]$RunId = 'local'
)
$ErrorActionPreference = 'Stop'
$packageRoot = (Resolve-Path -LiteralPath $PackagePath).Path
$runtime = Get-Content -LiteralPath (Join-Path $packageRoot 'Daymark.runtimeconfig.json') -Raw | ConvertFrom-Json
$rustEnabled = $runtime.runtimeOptions.configProperties.'Daymark.RustEngine' -eq $true
if ($rustEnabled -ne (Test-Path -LiteralPath (Join-Path $packageRoot 'daymark_engine.dll') -PathType Leaf)) {
    throw 'The packaged calendar engine does not match the runtime configuration.'
}
if ($rustEnabled -and -not (Test-Path -LiteralPath (Join-Path $packageRoot 'licenses/Rust-COPYRIGHT-library.html') -PathType Leaf)) {
    throw 'The Rust-enabled package is missing its Rust library notices.'
}
$binaries = @('Daymark.exe', 'Daymark.dll', 'Daymark.Core.dll', 'Daymark.Providers.dll', 'Daymark.Migration.dll')
$reference = [System.Diagnostics.FileVersionInfo]::GetVersionInfo((Join-Path $packageRoot 'Daymark.dll'))
if (-not $reference.ProductVersion.Contains($Commit, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'The package must embed the supplied source commit.'
}
foreach ($name in $binaries) {
    $metadata = [System.Diagnostics.FileVersionInfo]::GetVersionInfo((Join-Path $packageRoot $name))
    if ($metadata.ProductName -ne 'Daymark' -or $metadata.ProductVersion -ne $reference.ProductVersion -or
        $metadata.FileVersion -ne $reference.FileVersion) {
        throw "Inconsistent Daymark product/version metadata: $name"
    }
}
if (Test-Path -LiteralPath (Join-Path $packageRoot 'TestCalendar')) { throw 'Do not distribute QA calendar data.' }
if (Get-ChildItem -LiteralPath $packageRoot -Recurse -Force | Where-Object { $_.Name -in @('credentials', 'imported-accounts.json', 'reminder-state.json', 'keep-in-tray.txt', 'calendar-sets.json', 'hidden-calendars.json') -or $_.Name -like 'accounts.sqlite*' }) { throw 'Do not distribute account data, credential caches or profile preferences.' }
foreach ($required in @('Assets/Manrope-OFL.txt', 'docs/BRAND.md', 'LICENSE.txt', 'README.md', 'ROADMAP.md', 'INTEGRATION-MILESTONE.md', 'docs/ACCOUNT_SETUP.md', 'docs/PROVIDER_INTEGRATION.md', 'QA/QA-INTEGRATION-READINESS.md', 'docs/CODE_SIGNING.md',
        'docs/PRIVACY.md', 'docs/IMPORT.md', 'docs/SIGNPATH_READINESS.md', 'docs/NEAR_TERM_BACKLOG.md', 'docs/ENGINE_PERFORMANCE.md')) {
    if (-not (Test-Path -LiteralPath (Join-Path $packageRoot $required) -PathType Leaf)) {
        throw "Missing package documentation: $required"
    }
}
@{ commit = $Commit; run = $RunId; product = 'Daymark'; version = $reference.ProductVersion;
    signatureStatus = 'unsigned'; configuration = 'Release'; rustEngine = $rustEnabled } |
    ConvertTo-Json | Set-Content -LiteralPath (Join-Path $packageRoot 'build.json') -Encoding utf8
$sumsPath = Join-Path $packageRoot 'SHA256SUMS'
$lines = Get-ChildItem -LiteralPath $packageRoot -Recurse -File |
    Where-Object { $_.FullName -ne $sumsPath } | Sort-Object FullName | ForEach-Object {
        $relative = $_.FullName.Substring($packageRoot.Length + 1).Replace('\', '/')
        (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant() + " *$relative"
    }
$lines | Set-Content -LiteralPath $sumsPath -Encoding ascii
Write-Output "Verified $($binaries.Count) Daymark binaries, packaged documentation and $(@($lines).Count) checksums."
