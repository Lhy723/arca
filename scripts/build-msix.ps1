<#
.SYNOPSIS
Builds the unsigned MSIX package for a release build of Arca.

.DESCRIPTION
Copies the release executable, the manifest template and the tile art into a
staging folder, then packs it with the Windows SDK's makeappx. The package is
unsigned on purpose: signing needs a code-signing certificate whose subject
matches the manifest Publisher, and that certificate is not in this repository.

.PARAMETER Publisher
Certificate subject the package will be signed with, e.g. "CN=Arca Development".

.PARAMETER Version
Four-part package version. Defaults to 0.1.0.0.

.PARAMETER Output
Destination .msix path. Defaults to target\msix\Arca.msix.
#>
[CmdletBinding()]
param(
    [string]$Publisher = 'CN=Arca Development',
    [string]$Version = '0.1.0.0',
    [string]$Output = ''
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'target\release\arca-app.exe'
if (-not (Test-Path $exe)) {
    throw "Release executable not found at $exe. Run: cargo build --release -p arca-app --locked"
}
if ($Version -notmatch '^\d+\.\d+\.\d+\.\d+$') {
    throw "Version '$Version' must have four numeric parts, e.g. 0.1.0.0"
}

$makeappx = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\makeappx.exe" |
    Sort-Object FullName -Descending |
    Select-Object -First 1
if (-not $makeappx) {
    throw 'makeappx.exe was not found. Install the Windows SDK.'
}

if (-not $Output) {
    $Output = Join-Path $root 'target\msix\Arca.msix'
}
$staging = Join-Path $root 'target\msix\staging'
if (Test-Path $staging) {
    Remove-Item $staging -Recurse -Force
}
New-Item -ItemType Directory -Path (Join-Path $staging 'Assets') -Force | Out-Null

Copy-Item $exe (Join-Path $staging 'arca-app.exe')
foreach ($asset in 'StoreLogo.png', 'Square44x44Logo.png', 'Square71x71Logo.png', 'Square150x150Logo.png', 'Wide310x150Logo.png') {
    Copy-Item (Join-Path $root "packaging\assets\$asset") (Join-Path $staging "Assets\$asset")
}

$manifest = Get-Content (Join-Path $root 'packaging\AppxManifest.xml') -Raw
$manifest = $manifest.Replace('{{PUBLISHER}}', [System.Security.SecurityElement]::Escape($Publisher))
$manifest = $manifest.Replace('{{VERSION}}', $Version)
Set-Content -Path (Join-Path $staging 'AppxManifest.xml') -Value $manifest -Encoding UTF8

New-Item -ItemType Directory -Path (Split-Path -Parent $Output) -Force | Out-Null
& $makeappx.FullName pack /d $staging /p $Output /o
if ($LASTEXITCODE -ne 0) {
    throw "makeappx pack failed with exit code $LASTEXITCODE"
}
# This SDK's makeappx has no validate verb; a round-trip unpack proves the
# archive is readable and carries the files we just staged.
$verify = Join-Path $root 'target\msix\verify'
if (Test-Path $verify) {
    Remove-Item $verify -Recurse -Force
}
& $makeappx.FullName unpack /p $Output /d $verify
if ($LASTEXITCODE -ne 0) {
    throw "makeappx unpack failed with exit code $LASTEXITCODE"
}
foreach ($required in 'AppxManifest.xml', 'arca-app.exe', 'Assets\StoreLogo.png') {
    if (-not (Test-Path (Join-Path $verify $required))) {
        throw "Packed package is missing $required"
    }
}
Remove-Item $verify -Recurse -Force

$size = (Get-Item $Output).Length
Write-Host "Packed unsigned package: $Output ($([math]::Round($size / 1MB, 1)) MB)"
Write-Host "Signing requires a certificate with subject '$Publisher'; installing an unsigned package is not supported."