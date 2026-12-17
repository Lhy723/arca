<#
.SYNOPSIS
    Builds the release pack Arca publishes: a portable ZIP, its SHA-256
    checksums, and - when an installer compiler is present - an unsigned EXE
    installer.

.DESCRIPTION
    The maintainer's distribution decision (2026-12-17) is an unsigned x64 EXE
    installer plus a portable ZIP through GitHub Releases, with SHA-256
    checksums published beside them, and never a self-signed certificate
    imported into a trust store. This script therefore only packs and hashes; it
    signs nothing and installs nothing on the machine it runs on.

    The installer is optional on purpose: Inno Setup's `ISCC.exe` is looked up in
    PATH and in its two usual install roots. When it is absent the script says
    so and still produces the ZIP and the checksums, so a release is never
    blocked on a compiler the release machine does not have.

.PARAMETER Version
    Version stamped into the artifact names and the installer. Defaults to
    `0.1.0-alpha.1`, matching the first preview line.

.PARAMETER Output
    Directory that receives the artifacts. Defaults to `target/dist`.

.PARAMETER NoBuild
    Reuse `target/release/arca-app.exe` instead of running cargo.

.EXAMPLE
    powershell -NoProfile -ExecutionPolicy Bypass -File scripts/package-release.ps1
#>
[CmdletBinding()]
param(
    [string] $Version = '0.1.0-alpha.1',
    [string] $Output = 'target/dist',
    [switch] $NoBuild
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

if ($Version -notmatch '^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$') {
    throw "version '$Version' is not a dotted version with an optional suffix"
}

$exe = Join-Path $root 'target/release/arca-app.exe'
if (-not $NoBuild) {
    Write-Host 'building the release executable'
    & cargo build --release --locked -p arca-app
    if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
}
if (-not (Test-Path $exe)) { throw "missing $exe; run without -NoBuild" }

$dist = Join-Path $root $Output
if (Test-Path $dist) { Remove-Item -Recurse -Force $dist }
New-Item -ItemType Directory -Path $dist | Out-Null

# The pack carries the licence and the dependency notices: distributing the
# executable without them would misstate Arca's terms.
$stage = Join-Path $dist 'stage'
New-Item -ItemType Directory -Path $stage | Out-Null
Copy-Item $exe (Join-Path $stage 'Arca.exe')
foreach ($file in @('LICENSE', 'README.md', 'docs/third-party-notices.md')) {
    $source = Join-Path $root $file
    if (-not (Test-Path $source)) { throw "missing $file" }
    Copy-Item $source (Join-Path $stage (Split-Path -Leaf $file))
}

$zip = Join-Path $dist "arca-$Version-x64-portable.zip"
Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zip -CompressionLevel Optimal
Remove-Item -Recurse -Force $stage

$artifacts = @($zip)

$iscc = Get-Command ISCC.exe -ErrorAction SilentlyContinue |
    Select-Object -ExpandProperty Source -First 1
if (-not $iscc) {
    $iscc = @(
        'C:\Program Files (x86)\Inno Setup 6\ISCC.exe',
        'C:\Program Files\Inno Setup 6\ISCC.exe'
    ) | Where-Object { Test-Path $_ } | Select-Object -First 1
}
if ($iscc) {
    $script = Join-Path $root 'packaging/arca.iss'
    Write-Host "building the installer with $iscc"
    & $iscc "/DAppVersion=$Version" "/DAppExe=$exe" "/DOutputDir=$dist" $script
    if ($LASTEXITCODE -ne 0) { throw 'ISCC failed' }
    $installer = Get-ChildItem -Path $dist -Filter 'arca-*-x64-setup.exe' | Select-Object -First 1
    if (-not $installer) { throw 'ISCC reported success but produced no installer' }
    $artifacts += $installer.FullName
} else {
    Write-Host 'no installer compiler found: the ZIP is the only artifact this run produced'
    Write-Host 'install Inno Setup 6 (ISCC.exe) to also build the EXE installer'
}

$sums = Join-Path $dist 'SHA256SUMS.txt'
$lines = foreach ($artifact in $artifacts) {
    $hash = (Get-FileHash -Algorithm SHA256 -Path $artifact).Hash.ToLowerInvariant()
    $name = Split-Path -Leaf $artifact
    $size = (Get-Item $artifact).Length
    Write-Host ("{0}  {1}  ({2} bytes)" -f $hash, $name, $size)
    "$hash  $name"
}
Set-Content -Path $sums -Value $lines -Encoding ascii

Write-Host "artifacts in $dist"