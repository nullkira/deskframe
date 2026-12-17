[CmdletBinding()]
param(
    [string]$Executable = (Join-Path $PSScriptRoot 'deskframe.exe'),
    [int]$IdleSeconds = 10
)
$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path -LiteralPath $Executable).Path
$stats = [System.IO.Path]::GetTempFileName()
$std = [System.IO.Path]::GetTempFileName()
$old = $env:DESKFRAME_CONFIG
$env:DESKFRAME_CONFIG = "$stats.json"
$proc = $null
try {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $proc = Start-Process -FilePath $exe -WindowStyle Hidden -PassThru -RedirectStandardError $stats -RedirectStandardOutput $std
    do {
        Start-Sleep -Milliseconds 10
        if ($proc.HasExited) { throw "Deskframe exited with $($proc.ExitCode)." }
        $ready = (Get-Content -LiteralPath $stats -Raw -ErrorAction SilentlyContinue) -match 'controller ready'
    } until ($ready -or $timer.ElapsedMilliseconds -ge 5000)
    if (!$ready) { throw 'Controller readiness marker was not observed.' }
    'Controller launch to ready marker (10 ms sampling): {0:N1} ms' -f $timer.Elapsed.TotalMilliseconds

    Start-Sleep -Milliseconds 350
    $proc.Refresh()
    $cpuBefore = $proc.TotalProcessorTime.TotalMilliseconds
    $timer.Restart()
    Start-Sleep -Seconds $IdleSeconds
    $proc.Refresh()
    if ($proc.HasExited) { throw 'Deskframe exited during sampling.' }
    $wall = $timer.Elapsed.TotalMilliseconds
    $delta = $proc.TotalProcessorTime.TotalMilliseconds - $cpuBefore
    'Idle duration: {0:N0} ms' -f $wall
    'Idle process CPU: {0:N3} ms, {1:N3}% of one logical CPU' -f $delta,(100*$delta/$wall)
    'Idle working set: {0:N2} MiB' -f ($proc.WorkingSet64 / 1MB)
    'Idle private memory: {0:N2} MiB' -f ($proc.PrivateMemorySize64 / 1MB)
} finally {
    if ($null -ne $proc -and !$proc.HasExited) { Stop-Process -Id $proc.Id; $proc.WaitForExit() }
    $env:DESKFRAME_CONFIG = $old
    Remove-Item -LiteralPath $stats,$std -Force
}
