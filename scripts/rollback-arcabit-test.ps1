<#
.SYNOPSIS
  Removes the declared Arcabit.RollbackTest package if a host-mutation test left it behind.

.DESCRIPTION
  Only touches state that belongs to the declared test package:
    - uninstalls Arcabit.RollbackTest through winget when it is registered
    - removes its isolated Uninstall keys if winget no longer knows it
    - deletes C:\Program Files\ArcaRollbackTest and %TEMP%\ArcaRollbackTest

  It never touches other software. Run `reg import` with the matching snapshot
  afterwards to restore shared keys (RegisteredApplications, Run, ...).
#>
$ErrorActionPreference = 'Continue'

$package = 'Arcabit.RollbackTest'

$listed = & winget list --id $package --exact --accept-source-agreements 2>$null
if ($LASTEXITCODE -eq 0 -and $listed -notmatch 'No installed package found') {
    & winget uninstall --id $package --exact --disable-interactivity --accept-source-agreements
}

$uninstallKeys = @(
    'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\ArcaRollbackTest',
    'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\ArcaRollbackTest'
)
foreach ($key in $uninstallKeys) {
    if (Test-Path -LiteralPath $key) {
        Remove-Item -LiteralPath $key -Recurse -Force
    }
}

foreach ($directory in @('C:\Program Files\ArcaRollbackTest', 'C:\Program Files (x86)\ArcaRollbackTest')) {
    if (Test-Path -LiteralPath $directory) {
        Remove-Item -LiteralPath $directory -Recurse -Force
    }
}

$temp = Join-Path $env:TEMP 'ArcaRollbackTest'
if (Test-Path -LiteralPath $temp) {
    Remove-Item -LiteralPath $temp -Recurse -Force
}

Write-Output 'rollback complete'