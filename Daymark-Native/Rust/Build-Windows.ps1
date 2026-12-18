# Build a clean, unsigned x64 preview and collect its dependency licenses.
# Run from PowerShell on Windows with a current Rust toolchain and Windows SDK.
[CmdletBinding()]
param(
    [string]$Output = (Join-Path $PSScriptRoot '../../artifacts/daymark-winui'),
    [string]$Commit = '',
    # Repackage an already tested local executable without compiling it again.
    [string]$ExistingExecutable = '',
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
if ($ExistingExecutable) {
    if ($Commit) { throw 'The previous build has no verified revision. Omit -Commit when repackaging.' }
    $ExistingExecutable = (Resolve-Path -LiteralPath $ExistingExecutable).Path
}
$oldCommit = $env:DAYMARK_COMMIT
Push-Location -LiteralPath $PSScriptRoot
try {
    if (!$Commit -and !$ExistingExecutable) {
        $revision = git rev-parse HEAD
        if ($LASTEXITCODE -ne 0) { throw 'Pass the source revision with -Commit.' }
        $Commit = $revision.Trim()
    }
    $env:DAYMARK_COMMIT = $Commit
    $hostInfo = (rustc -vV | Where-Object { $_ -match '^host: ' }) -replace '^host: ',''
    if ($hostInfo -notmatch '^x86_64-pc-windows-(msvc|gnu)$') { throw 'Use a Windows x64 Rust toolchain.' }
    $flags = @('--locked')
    if ($Offline) { $flags += '--offline' }
    $raw = cargo metadata @flags --format-version 1 --filter-platform $hostInfo
    if ($LASTEXITCODE -ne 0) { throw 'Missing dependency metadata.' }
    $metadata = $raw | ConvertFrom-Json
    $package = $metadata.packages | Where-Object name -eq 'daymark-winui'
    if (!$ExistingExecutable) {
        # Only the packaged binary needs resources. A plain Cargo build can
        # run the UI and tests without any Windows resource compiler.
        if ($package.version -notmatch '^(\d+)\.(\d+)\.(\d+)(?:[-+].+)?$') { throw 'Unexpected package version.' }
        $numeric = "$($Matches[1]), $($Matches[2]), $($Matches[3]), 0"
        $dir = Join-Path $metadata.target_directory 'daymark-resources'
        New-Item -ItemType Directory -Force -Path $dir | Out-Null
        $icon = (Resolve-Path -LiteralPath '../Windows/Assets/Daymark.ico').Path.Replace('\','/')
        $template = Get-Content -LiteralPath 'winui/assets/Daymark.rc' -Raw -Encoding utf8
        $rc = $template.Replace('DAYMARK_NUMERIC_VERSION',$numeric).Replace('DAYMARK_PACKAGE_VERSION',$package.version).Replace('DAYMARK_ICON_PATH',$icon)
        $source = Join-Path $dir 'daymark.rc'
        [IO.File]::WriteAllText($source, $rc, [Text.UTF8Encoding]::new($false))
        if ($hostInfo.EndsWith('-gnu')) {
            $resource = Join-Path $dir 'daymark.o'
            # All substitutions were made above. No C headers or C compiler needed.
            $intermediate = Join-Path $dir 'daymark.res'
            llvm-rc.exe /no-preprocess /C 65001 /FO $intermediate $source
            if ($LASTEXITCODE -ne 0) { throw 'Could not compile the resource template.' }
            llvm-cvtres.exe /MACHINE:X64 /TIMESTAMP:0 "/OUT:$resource" $intermediate
        } else {
            $resource = Join-Path $dir 'daymark.res'
            $compiler = (Get-Command 'rc.exe' -ErrorAction SilentlyContinue).Source
            if (!$compiler) { throw 'Open Developer PowerShell with the Windows SDK installed.' }
            & $compiler /nologo /fo $resource $source
        }
        if ($LASTEXITCODE -ne 0) { throw 'Could not compile the Windows resources.' }
        cargo rustc @flags --release -p daymark-winui --bin daymark-winui -- "-Clink-arg=$resource"
        if ($LASTEXITCODE -ne 0) { throw 'Could not build Daymark.' }
    }
    $exe = if ($ExistingExecutable) { $ExistingExecutable } else { Join-Path $metadata.target_directory 'release/daymark-winui.exe' }
    if (!(Test-Path -LiteralPath $exe -PathType Leaf)) { throw 'Release executable missing.' }
    $info = (Get-Item -LiteralPath $exe).VersionInfo
    if ($info.OriginalFilename -ne 'Daymark.exe' -or $info.ProductName -ne 'Daymark' -or $info.ProductVersion -ne $package.version) {
        throw 'The executable needs Daymark resources matching this workspace version.'
    }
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
    [ordered]@{
        version = $package.version
        revision = if ($ExistingExecutable) { $null } else { $Commit }
        repackaged = [bool]$ExistingExecutable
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
