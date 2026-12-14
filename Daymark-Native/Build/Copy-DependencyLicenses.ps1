param([Parameter(Mandatory)][string]$AssetsPath, [Parameter(Mandatory)][string]$Destination)
$ErrorActionPreference = 'Stop'
$assets = Get-Content -LiteralPath $AssetsPath -Raw | ConvertFrom-Json
New-Item -ItemType Directory -Force $Destination | Out-Null
$index = @('# Daymark dependency notices', '', 'Pinned packages from the publish assets. Package metadata records each license expression or upstream license URL.', '')
if (Test-Path -LiteralPath (Join-Path (Split-Path -Parent (Resolve-Path $Destination).Path) 'daymark_engine.dll')) {
    $rustDocs = Join-Path (rustc --print sysroot) 'share/doc/rust'
    Copy-Item -LiteralPath (Join-Path $rustDocs 'COPYRIGHT-library.html') -Destination (Join-Path $Destination 'Rust-COPYRIGHT-library.html')
    $rustLicenses = Join-Path $Destination 'Rust-licenses'
    New-Item -ItemType Directory -Force $rustLicenses | Out-Null
    Get-ChildItem -LiteralPath (Join-Path $rustDocs 'licenses') | Copy-Item -Destination $rustLicenses -Recurse -Force
    $index += "- Rust standard library ($(rustc --version)) — see [copyright and licenses](Rust-COPYRIGHT-library.html)."
}
foreach ($library in $assets.libraries.PSObject.Properties) {
    if ($library.Value.type -ne 'package') { continue }
    $found = $false
    foreach ($root in $assets.packageFolders.PSObject.Properties.Name) {
        $package = Join-Path $root $library.Value.path
        if (-not (Test-Path -LiteralPath $package)) { continue }
        $target = Join-Path $Destination ($library.Name.Replace('/', '-'))
        New-Item -ItemType Directory -Force $target | Out-Null
        Get-ChildItem -LiteralPath $package -File -Recurse | Where-Object { $_.Name -match '^(LICENSE|LICENCE|NOTICE|COPYING|THIRD.PARTY)' -or $_.Extension -eq '.nuspec' } | ForEach-Object {
            $relative = $_.FullName.Substring($package.Length).TrimStart('\','/').Replace('\','_').Replace('/','_')
            Copy-Item -LiteralPath $_.FullName -Destination (Join-Path $target $relative)
        }
        $index += "- $($library.Name): https://www.nuget.org/packages/$($library.Name)"
        $found = $true; break
    }
    if (-not $found) { throw "Missing restored license metadata: $($library.Name)" }
}
$index | Set-Content -LiteralPath (Join-Path $Destination 'DEPENDENCIES.md') -Encoding utf8
