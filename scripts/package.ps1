$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
& (Join-Path $PSScriptRoot 'build-release.ps1')
if ($LASTEXITCODE -ne 0) { throw 'release build failed' }

$dist = Join-Path $root 'dist'
if (Test-Path -LiteralPath $dist) {
    $resolved = (Resolve-Path -LiteralPath $dist).Path
    if ($resolved -ne (Join-Path $root 'dist')) { throw "unexpected dist path: $resolved" }
    Remove-Item -LiteralPath $dist -Recurse -Force
}
New-Item -ItemType Directory -Force -Path $dist, (Join-Path $dist 'docs\screenshots') | Out-Null

Copy-Item -LiteralPath (Join-Path $root 'target\release\enginepk.exe') -Destination $dist
Copy-Item -LiteralPath (Join-Path $root 'target\release\enginepk-gui.exe') -Destination $dist
Copy-Item -LiteralPath (Join-Path $root 'config.json') -Destination $dist
Copy-Item -LiteralPath (Join-Path $root 'README.md') -Destination $dist
Copy-Item -LiteralPath (Join-Path $root 'README.en.md') -Destination $dist
Copy-Item -LiteralPath (Join-Path $root 'LICENSE') -Destination $dist
Copy-Item -LiteralPath (Join-Path $root 'THIRD_PARTY_NOTICES.md') -Destination $dist
Copy-Item -LiteralPath (Join-Path $root 'CHANGELOG.md') -Destination $dist
Copy-Item -LiteralPath (Join-Path $root 'docs\RULES.md') -Destination (Join-Path $dist 'docs')
Copy-Item -LiteralPath (Join-Path $root 'docs\ARCHITECTURE.md') -Destination (Join-Path $dist 'docs')
Copy-Item -LiteralPath (Join-Path $root 'docs\TEST_REPORT.md') -Destination (Join-Path $dist 'docs')
Get-ChildItem -LiteralPath (Join-Path $root 'docs\screenshots') -File -ErrorAction SilentlyContinue | ForEach-Object {
    Copy-Item -LiteralPath $_.FullName -Destination (Join-Path $dist 'docs\screenshots')
}
if (Test-Path -LiteralPath (Join-Path $root 'samples')) {
    New-Item -ItemType Directory -Force -Path (Join-Path $dist 'samples') | Out-Null
    Get-ChildItem -LiteralPath (Join-Path $root 'samples') -File | ForEach-Object {
        Copy-Item -LiteralPath $_.FullName -Destination (Join-Path $dist 'samples')
    }
}
if (Test-Path -LiteralPath (Join-Path $root 'assets')) {
    New-Item -ItemType Directory -Force -Path (Join-Path $dist 'assets') | Out-Null
    Get-ChildItem -LiteralPath (Join-Path $root 'assets') -File | ForEach-Object {
        Copy-Item -LiteralPath $_.FullName -Destination (Join-Path $dist 'assets')
    }
}

$release = Join-Path $root 'release'
New-Item -ItemType Directory -Force -Path $release | Out-Null
$cargoToml = Get-Content -LiteralPath (Join-Path $root 'Cargo.toml') -Raw
if ($cargoToml -notmatch '(?m)^version\s*=\s*"([^"]+)"') { throw 'cannot read version from Cargo.toml' }
$version = $Matches[1]
$zip = Join-Path $release "enginepk-$version-windows-x64.zip"
if (Test-Path -LiteralPath $zip) { Remove-Item -LiteralPath $zip -Force }
$oldNames = @(
    'enginepk-1.0.0-windows-x64.zip',
    'enginepk-0.3.0-windows-x64.zip',
    'enginepk-0.2.0-windows-x64.zip',
    'enginepk-0.1beta-windows-x64.zip',
    'enginepk-0.1.0-windows-x64.zip',
    'jidou-0.1.0-windows-x64.zip'
)
foreach ($oldName in $oldNames) {
    $oldZip = Join-Path $release $oldName
    if (Test-Path -LiteralPath $oldZip) {
        $resolvedOld = (Resolve-Path -LiteralPath $oldZip).Path
        if ($resolvedOld -ne $oldZip) { throw "unexpected old archive path: $resolvedOld" }
        Remove-Item -LiteralPath $resolvedOld -Force
    }
}
Write-Host 'Compressing release archive...'
Compress-Archive -Path (Join-Path $dist '*') -DestinationPath $zip -CompressionLevel Optimal
Write-Host "Packaged $zip"
Get-ChildItem -LiteralPath $dist | Select-Object Name, Length
Get-Item -LiteralPath $zip | Select-Object FullName, Length
$sums = Join-Path $release "SHA256SUMS-$version.txt"
$lines = @(
    "$((Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash)  $zip",
    "$((Get-FileHash -LiteralPath (Join-Path $dist 'enginepk-gui.exe') -Algorithm SHA256).Hash)  $(Join-Path $dist 'enginepk-gui.exe')",
    "$((Get-FileHash -LiteralPath (Join-Path $dist 'enginepk.exe') -Algorithm SHA256).Hash)  $(Join-Path $dist 'enginepk.exe')"
)
[IO.File]::WriteAllLines($sums, $lines, [Text.UTF8Encoding]::new($false))
Write-Host "Checksums written to $sums"
