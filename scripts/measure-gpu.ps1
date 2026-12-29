# Requires the release build and the Windows GPU performance counters.
# Only ClipApp's own synthetic sources are used.
param(
    [ValidateSet('capture','720p30','720p60','1080p30','1080p60')]
    [string]$Preset = 'capture'
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'target\release\clipapp.exe'
if (-not (Test-Path -LiteralPath $exe)) {
    throw 'Build first with cargo build --release --locked'
}
$options = if ($Preset -eq 'capture') { '--self-test' } else { "--encode-test $Preset 15 2 7" }
$start = [System.Diagnostics.ProcessStartInfo]::new($exe, $options)
$start.UseShellExecute = $false
# .NET's current directory can differ from $PWD after Set-Location.
# ClipApp and its verifier resolve clips/ relative to this directory.
$start.WorkingDirectory = $root
$start.RedirectStandardOutput = $true
$start.StandardOutputEncoding = [System.Text.Encoding]::UTF8
$start.RedirectStandardError = $true
$start.StandardErrorEncoding = [System.Text.Encoding]::UTF8
$process = [System.Diagnostics.Process]::Start($start)
try {
    $output = $process.StandardOutput.ReadToEndAsync()
    $diagnostics = $process.StandardError.ReadToEndAsync()
    "ClipApp PID=$($process.Id) cwd=$root"
    $prefix = "pid_$($process.Id)_"
    $paths = @(
        "\GPU Engine($prefix*)\Utilization Percentage"
        "\GPU Process Memory($prefix*)\Dedicated Usage"
        "\GPU Process Memory($prefix*)\Shared Usage"
    )
    Start-Sleep -Milliseconds 750
    # GPU instances can disappear when the D3D11 session pauses. Preserve
    # successful counters, report each rejected sample and fail if coverage is lost.
    $count = if ($Preset -eq 'capture') { 3 } else { 5 }
    $samples = Get-Counter -Counter $paths -SampleInterval 1 -MaxSamples $count `
        -ErrorAction SilentlyContinue -ErrorVariable counterErrors
    foreach ($problem in $counterErrors) { Write-Warning $problem.ToString() }
    $engines = 0
    $memory = 0
    $encode = 0
    foreach ($set in $samples) {
        $time = $set.Timestamp.ToString('HH:mm:ss.fff')
        foreach ($sample in $set.CounterSamples) {
            if ($sample.InstanceName -notlike "$prefix*") { continue }
            $value = $sample.CookedValue
            $finite = -not [double]::IsNaN($value) -and -not [double]::IsInfinity($value)
            if ($sample.Status -notin 0,1 -or -not $finite) {
                Write-Warning "$time Invalid sample $($sample.Path), status $($sample.Status)"
                continue
            }
            if ($sample.Path -like '*utilization percentage') {
                $engines++
                if ($sample.InstanceName -like '*engtype_videoencode*' -and $value -gt 0) { $encode++ }
                if ($Preset -ne 'capture' -and $sample.InstanceName -notmatch 'engtype_(3d|videoencode|videoprocessing)' -and $value -eq 0) { continue }
                '{0} {1} {2:N4}%' -f $time, $sample.InstanceName, $sample.CookedValue
            } else {
                $memory++
                '{0} {1} {2:N2} MiB' -f $time, $sample.Path.Split('\')[-1], ($sample.CookedValue / 1MB)
            }
        }
    }
    if (-not $engines -or -not $memory) { throw 'Missing valid GPU engine or memory counters' }
    if ($Preset -ne 'capture' -and -not $encode) { Write-Warning 'No positive Video Encode sample attributed to this PID.' }
} finally {
    try {
        if (-not $process.WaitForExit(20000)) { throw 'Timeout waiting for ClipApp' }
        $output.GetAwaiter().GetResult()
        $stderr = $diagnostics.GetAwaiter().GetResult()
        if ($stderr) { [Console]::Error.Write($stderr) }
        if ($process.ExitCode -ne 0) { throw "ClipApp exited with code $($process.ExitCode) (cwd=$root)" }
    } finally {
        $process.Dispose()
    }
}
