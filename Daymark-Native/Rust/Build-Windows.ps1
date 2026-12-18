# Build a clean, unsigned x64 preview and collect its dependency licenses.
# Run from PowerShell on Windows with a current Rust toolchain and Windows SDK.
[CmdletBinding()]
param(
    [string]$Output = (Join-Path $PSScriptRoot '../../artifacts/daymark-winui'),
    [string]$Commit = '',
    [switch]$Offline
)
$ErrorActionPreference = 'Stop'
$Output = [IO.Path]::GetFullPath($Output)
if (Test-Path -LiteralPath $Output) {
    if (Get-ChildItem -LiteralPath $Output -Force | Select-Object -First 1) {
        throw "Choose a new or empty output directory. Existing contents are never removed."
    }
}
if ($Commit -and $Commit -notmatch '^[0-9a-fA-F]{7,64}$') { throw "Expected a Git revision." }
$oldCommit = $env:DAYMARK_COMMIT
Push-Location -LiteralPath $PSScriptRoot
try {
    if (!$Commit) {
        $revision = git rev-parse HEAD
        if ($LASTEXITCODE -ne 0) { throw 'Pass the source revision with -Commit.' }
        $Commit = $revision.Trim()
    }
    $env:DAYMARK_COMMIT = $Commit
    $hostInfo = (rustc -vV | Where-Object { $_ -match '^host: ' }) -replace '^host: ',''
    if ($hostInfo -notmatch '^x86_64-pc-windows-(msvc|gnu)$') { throw 'Use a Windows x64 Rust toolchain.' }
    $flags = @('--locked')
    if ($Offline) { $flags += '--offline' }
    cargo build @flags --release -p daymark-winui
    if ($LASTEXITCODE -ne 0) { throw 'Could not build Daymark.' }
    $raw = cargo metadata @flags --format-version 1 --filter-platform $hostInfo
    if ($LASTEXITCODE -ne 0) { throw 'Missing dependency metadata.' }
    $metadata = $raw | ConvertFrom-Json
    $exe = Join-Path $metadata.target_directory 'release/daymark-winui.exe'
    if (!(Test-Path -LiteralPath $exe -PathType Leaf)) { throw 'Release executable missing.' }
    $licenses = Join-Path $Output 'licenses'
    New-Item -ItemType Directory -Force -Path $licenses | Out-Null
    Copy-Item -LiteralPath $exe -Destination (Join-Path $Output 'Daymark.exe')
    Copy-Item -LiteralPath '../../LICENSE','START-HERE.txt','README.md','QA.md' -Destination $Output
    $rustDocs = Join-Path (rustc --print sysroot) 'share/doc/rust'
    Copy-Item -LiteralPath (Join-Path $rustDocs 'COPYRIGHT-library.html') -Destination $licenses
    Copy-Item -LiteralPath (Join-Path $rustDocs 'licenses') -Destination (Join-Path $licenses 'licenses') -Recurse
    if ($hostInfo.EndsWith('-gnu')) { Copy-Item -LiteralPath 'notices/mingw-w64-COPYING.txt' -Destination $licenses }
    $index = @('# Daymark dependency notices', '', "Rust standard library and tools ($((rustc --version).Trim()))", '')
    foreach ($dep in ($metadata.packages | Where-Object source | Sort-Object name, version)) {
        $name = "$($dep.name)-$($dep.version)"
        $index += "- $name ($($dep.license))  https://crates.io/crates/$($dep.name)/$($dep.version)"
        $dir = Join-Path $licenses $name
        New-Item -ItemType Directory -Force -Path $dir | Out-Null
        $source = Split-Path -Parent $dep.manifest_path
        $notices = Get-ChildItem -LiteralPath $source -File | Where-Object { $_.Name -match '^(licen[sc]e|notice|copying|copyright|third.party)' }
        if ($dep.name -eq 'windows-timezones') {
            Copy-Item -LiteralPath 'notices/Unicode-DFS-2016.txt' -Destination $dir
            Copy-Item -LiteralPath (Join-Path $rustDocs 'licenses/Apache-2.0.txt') -Destination $dir
            Copy-Item -LiteralPath (Join-Path $source 'Cargo.toml.orig') -Destination $dir
        } elseif (!$notices) { throw "Missing license notice for $name" }
        foreach ($file in $notices) { Copy-Item -LiteralPath $file.FullName -Destination $dir }
    }
    $index | Set-Content -Encoding utf8 -LiteralPath (Join-Path $licenses 'DEPENDENCIES.md')
    $package = $metadata.packages | Where-Object name -eq 'daymark-winui'
    [ordered]@{
        version = $package.version
        revision = $Commit
        target = $hostInfo
        toolchain = (rustc --version).Trim()
        runtime = 'Microsoft.WindowsAppRuntime.2 x64 >= 2.6.4'
        signed = $false
    } | ConvertTo-Json | Set-Content -Encoding utf8 -LiteralPath (Join-Path $Output 'build.json')
    $manifest = Get-ChildItem -LiteralPath $Output -Recurse -File | Sort-Object FullName | ForEach-Object {
        $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $_.FullName).Hash.ToLowerInvariant()
        $relative = $_.FullName.Substring($Output.TrimEnd('\','/').Length + 1).Replace('\','/')
        "$hash  $relative"
    }
    $manifest | Set-Content -Encoding ascii -LiteralPath (Join-Path $Output 'SHA256SUMS.txt')
    "Unsigned preview created in $Output"
} finally {
    $env:DAYMARK_COMMIT = $oldCommit
    Pop-Location
}
