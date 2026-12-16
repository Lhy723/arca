<#
.SYNOPSIS
  Exports the registry keys that the declared host-mutation tests may touch.

.DESCRIPTION
  Runs read-only. Writes one .reg file per key into target\smoke\registry\<stamp>\.
  A key that does not exist is recorded as missing instead of failing the run, so the
  snapshot always reflects the real baseline.

  Restore with:  reg import <file>
#>
param(
    [string]$Destination = (Join-Path $PSScriptRoot '..\target\smoke\registry')
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false

$keys = @(
    'HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\ArcaRollbackTest',
    'HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\ArcaRollbackTest',
    'HKLM\SOFTWARE\RegisteredApplications',
    'HKLM\SOFTWARE\win32',
    'HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Run',
    'HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Run',
    'HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\RunOnce',
    'HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\FileExts'
)

$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$directory = Join-Path $Destination $stamp
New-Item -ItemType Directory -Path $directory -Force | Out-Null

$index = 0
foreach ($key in $keys) {
    $index++
    $name = ('{0:D2}-{1}.reg' -f $index, ($key -replace '[\\/:*?"<>|]', '_'))
    $path = Join-Path $directory $name
    $ErrorActionPreference = 'SilentlyContinue'
    & reg.exe export $key $path /y 2>&1 | Out-Null
    $ErrorActionPreference = 'Stop'
    if ($LASTEXITCODE -ne 0) {
        Remove-Item -LiteralPath $path -Force -ErrorAction SilentlyContinue
        Set-Content -LiteralPath ($path + '.missing') -Value $key
    }
}

Write-Output $directory