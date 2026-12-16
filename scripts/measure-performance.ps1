# Measures the points the plan names for M3: how long a cold start takes to
# put a window on screen, the memory the app holds afterwards, and CPU it burns
# while nobody touches it. It launches the release binary itself, so run a
# release build first:
#
#   cargo build --release -p arca-app --locked
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts/measure-performance.ps1
#
# The numbers are only meaningful on the machine that produced them. Record
# the hardware and build in the commit or the performance notes when you use
# them.

param(
    [string] $Exe = "target\release\arca-app.exe",
    [int] $SettleSeconds = 4,
    [int] $IdleSeconds = 10
)

$ErrorActionPreference = "Stop"

if (-not (Test-Path $Exe)) {
    throw "$Exe is missing; run 'cargo build --release -p arca-app --locked' first."
}

Add-Type -Namespace ArcaPerf -Name Native -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
'@

$watch = [System.Diagnostics.Stopwatch]::StartNew()
$process = Start-Process -FilePath $Exe -PassThru
while (-not $process.HasExited -and -not [ArcaPerf.Native]::IsWindowVisible($process.MainWindowHandle)) {
    Start-Sleep -Milliseconds 25
    $process.Refresh()
}
$startMs = $watch.Elapsed.TotalMilliseconds

if ($process.HasExited) {
    throw "The app exited before showing a window."
}

Start-Sleep -Seconds $SettleSeconds
$process.Refresh()
$settledWorkingSet = $process.WorkingSet64
$settledPrivate = $process.PrivateMemorySize64

$cpuBefore = $process.TotalProcessorTime
Start-Sleep -Seconds $IdleSeconds
$process.Refresh()
$cpuAfter = $process.TotalProcessorTime
$idleCpu = ($cpuAfter - $cpuBefore).TotalMilliseconds / ($IdleSeconds * 1000.0) * 100.0

$cores = [Environment]::ProcessorCount

$process.CloseMainWindow() | Out-Null
if (-not $process.WaitForExit(5000)) {
    $process.Kill()
}

[pscustomobject]@{
    StartedAtMs            = [math]::Round($startMs, 0)
    WorkingSetMiB          = [math]::Round($settledWorkingSet / 1MB, 1)
    PrivateMemoryMiB       = [math]::Round($settledPrivate / 1MB, 1)
    IdleCpuPercent         = [math]::Round($idleCpu, 2)
    LogicalCores           = $cores
    Os                     = (Get-CimInstance Win32_OperatingSystem).Version
    Exe                    = (Resolve-Path $Exe).Path
} | Format-List