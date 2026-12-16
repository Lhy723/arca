<#
.SYNOPSIS
Runs every verification step Arca can perform on a host without changing it.

.DESCRIPTION
The mutation gate (install/update/uninstall through a package manager, Task
Scheduler registration, MSIX installation) needs explicit authorization and a
disposable machine. This script runs what is allowed before that gate: package
manager probes, the inventory each manager reports, the scheduled task query,
the headless maintenance pass in dry-run mode, and the presence of the release
artifacts. It prints one line per check and exits 1 when any check fails, so it
can run before and after a mutation session.

Nothing here installs, updates, removes or registers anything. The dry-run pass
decides and records only.

.PARAMETER RepoRoot
Repository root. Defaults to the parent of this script's folder.

.PARAMETER SkipBuild
Skips building the worker and the release executable first.

.EXAMPLE
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/verify-readonly.ps1
#>
[CmdletBinding()]
param(
    [string]$RepoRoot = '',
    [switch]$SkipBuild
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$script:failures = 0
$script:checks = 0

function Report([string]$name, [bool]$ok, [string]$detail) {
    $script:checks++
    if ($ok) {
        Write-Host ("PASS  {0}  {1}" -f $name, $detail)
    } else {
        $script:failures++
        Write-Host ("FAIL  {0}  {1}" -f $name, $detail)
    }
}

function Get-CommandLine([string]$program, [string[]]$arguments) {
    # A non-zero exit is a normal answer here (a missing scheduled task writes to
    # stderr), so stderr must not abort the script.
    $previous = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $output = & $program @arguments 2>&1 | Out-String
        $code = $LASTEXITCODE
    }
    finally {
        $ErrorActionPreference = $previous
    }
    return @{ Code = $code; Text = $output.Trim() }
}

if (-not $RepoRoot) {
    $RepoRoot = Split-Path -Parent $PSScriptRoot
}
Push-Location $RepoRoot
try {
    Write-Host "Arca read-only verification at $(Get-Date -Format o)"
    Write-Host "repository: $RepoRoot"
    Write-Host ''

    if (-not $SkipBuild) {
        & cargo build -q -p arca-app --bin arca-app --bin arca-worker --locked
        Report 'build' ($LASTEXITCODE -eq 0) 'arca-app.exe and arca-worker.exe'
    }

    $winget = Get-Command winget -ErrorAction SilentlyContinue
    Report 'winget present' ($null -ne $winget) $(if ($winget) { ((Get-CommandLine 'winget' @('--version')).Text -split "`n")[0] } else { 'not on PATH' })
    if ($winget) {
        $list = Get-CommandLine 'winget' @('list', '--source', 'winget', '--output-locale', 'en-US', '--disable-interactivity')
        $rows = @($list.Text -split "`n" | Where-Object { $_ -match '\S' }).Count
        Report 'winget inventory' ($list.Code -eq 0 -and $rows -gt 3) "$($rows - 3) package line(s), exit $($list.Code)"
    }

    $scoop = Get-Command scoop -ErrorAction SilentlyContinue
    Report 'scoop present' ($null -ne $scoop) $(if ($scoop) { 'on PATH' } else { 'not on PATH' })
    if ($scoop) {
        $list = Get-CommandLine 'scoop' @('list')
        $rows = @($list.Text -split "`n" | Where-Object { $_ -match '\S' }).Count
        Report 'scoop inventory' ($list.Code -eq 0 -and $rows -ge 2) "$([Math]::Max(0, $rows - 2)) package line(s), exit $($list.Code)"
    }

    # The name must match arca_runtime::scheduler::TASK_NAME; the runtime is the
    # only thing allowed to create it, and a read-only session must not leave one.
    # The service is proved to answer before its silence is read as "no task",
    # because schtasks' "cannot find the file" text is localized.
    $registered = $null
    $taskDetail = ''
    $serviceAnswers = @(Get-ScheduledTask -TaskPath '\' -ErrorAction SilentlyContinue |
        Select-Object -First 1).Count -gt 0
    if ($serviceAnswers) {
        $found = @(Get-ScheduledTask -TaskPath '\Arca\' -ErrorAction SilentlyContinue |
            Where-Object { $_.TaskName -eq 'AutomaticUpdates' })
        $registered = $found.Count -gt 0
    }
    else {
        $taskDetail = 'the Task Scheduler service did not answer'
    }
    Report 'scheduled task query' ($null -ne $registered -and -not $registered) $(
        if ($registered) {
            'an Arca task is registered; a read-only session must leave none behind'
        }
        elseif ($null -eq $registered) {
            $taskDetail
        }
        else {
            'no Arca task registered'
        }
    )

    # The scheduler layer builds these schtasks vectors
    # (crates/arca-runtime/src/scheduler.rs); the switches must exist here.
    $schtasksHelp = Get-CommandLine 'schtasks.exe' @('/?')
    $verbs = @('/Create', '/Query', '/Delete')
    $missingVerbs = @($verbs | Where-Object { $schtasksHelp.Text -notmatch [regex]::Escape($_) })
    Report 'schtasks verbs' ($missingVerbs.Count -eq 0) $(
        if ($missingVerbs.Count -eq 0) { "$($verbs.Count) verb(s) documented" } else { "missing: $($missingVerbs -join ', ')" }
    )
    $createHelp = Get-CommandLine 'schtasks.exe' @('/Create', '/?')
    $queryHelp = Get-CommandLine 'schtasks.exe' @('/Query', '/?')
    $switches = @('/TN', '/XML', '/F', '/RU')
    $missing = @($switches | Where-Object {
            ($createHelp.Text + $queryHelp.Text) -notmatch [regex]::Escape($_)
        })
    Report 'schtasks switches' ($missing.Count -eq 0) $(
        if ($missing.Count -eq 0) { "$($switches.Count) switch(es) documented" } else { "missing: $($missing -join ', ')" }
    )

    $worker = Join-Path $RepoRoot 'target\debug\arca-worker.exe'
    if (Test-Path $worker) {
        $pass = Get-CommandLine $worker @('--dry-run')
        $waiting = @($pass.Text -split "`n" | Where-Object { $_ -match '^(waiting|queued|applied|skipped)' }).Count
        $detail = if ($pass.Text -match 'automatic installation is disabled') {
            'automatic installation is disabled, nothing to decide'
        } else {
            "$waiting decision line(s)"
        }
        Report 'headless dry pass' ($pass.Code -eq 0 -and $pass.Text -notmatch 'refused a mutation') "$detail, exit $($pass.Code)"
        if ($pass.Text -match '^(applied|queued) ') {
            Write-Host '      note: the pass recorded a non-waiting decision; dry-run is supposed to stop before mutating'
        }
    } else {
        Report 'headless dry pass' $false 'arca-worker.exe missing'
    }

    # Every flag Arca hands to winget must exist in the installed version: the
    # mutation vectors are built from these names (crates/arca-providers/src/winget.rs).
    if ($winget) {
        $verbs = @{
            'install' = @('--exact', '--source', '--id', '--version', '--scope',
                          '--disable-interactivity', '--output-locale',
                          '--accept-package-agreements', '--accept-source-agreements',
                          '--silent', '--interactive')
            'upgrade' = @('--exact', '--source', '--id', '--version',
                          '--disable-interactivity', '--output-locale',
                          '--accept-package-agreements', '--accept-source-agreements')
            'uninstall' = @('--exact', '--source', '--id',
                            '--disable-interactivity', '--output-locale',
                            '--accept-source-agreements')
        }
        foreach ($verb in $verbs.Keys) {
            $help = Get-CommandLine 'winget' @($verb, '--help')
            $missing = @($verbs[$verb] | Where-Object { $help.Text -notmatch [regex]::Escape($_) })
            Report "winget $verb flags" ($help.Code -eq 0 -and $missing.Count -eq 0) $(
                if ($missing.Count -eq 0) { "$($verbs[$verb].Count) flag(s) accepted" } else { "missing: $($missing -join ', ')" }
            )
        }
    }

    $exe = Join-Path $RepoRoot 'target\release\arca-app.exe'
    Report 'release executable' (Test-Path $exe) $(if (Test-Path $exe) { "$([Math]::Floor((Get-Item $exe).Length / 1024)) KiB" } else { 'build with: cargo build --release -p arca-app --locked' })

    $msix = Join-Path $RepoRoot 'target\msix\Arca.msix'
    Report 'msix package' (Test-Path $msix) $(if (Test-Path $msix) { "$([Math]::Floor((Get-Item $msix).Length / 1024)) KiB, unsigned" } else { 'build with: scripts/build-msix.ps1' })

    $sandbox = Get-WindowsOptionalFeature -Online -FeatureName Containers-DisposableClientVM -ErrorAction SilentlyContinue
    $state = if ($sandbox) { $sandbox.State } else { 'unavailable' }
    Write-Host "INFO  windows sandbox  $state (a disposable VM is the only authorized place for mutations)"

    Write-Host ''
    if ($script:failures -eq 0) {
        Write-Host "read-only verification passed: $($script:checks) check(s)"
    } else {
        Write-Host "read-only verification failed: $($script:failures) of $($script:checks) check(s)"
        exit 1
    }
}
finally {
    Pop-Location
}