# Requires the release build and the Windows GPU performance counters.
# Only ClipApp's own synthetic WGC source is used.
$ErrorActionPreference = 'Stop'
$exe = Join-Path $PSScriptRoot '..\target\release\clipapp.exe'
if (-not (Test-Path -LiteralPath $exe)) {
    throw 'Build first with cargo build --release --locked'
}
$start = [System.Diagnostics.ProcessStartInfo]::new($exe, '--self-test')
$start.UseShellExecute = $false
$start.RedirectStandardOutput = $true
$start.StandardOutputEncoding = [System.Text.Encoding]::UTF8
$process = [System.Diagnostics.Process]::Start($start)
try {
    $output = $process.StandardOutput.ReadToEndAsync()
    $prefix = "pid_$($process.Id)_"
    $paths = @(
        "\GPU Engine($prefix*)\Utilization Percentage"
        "\GPU Process Memory($prefix*)\Dedicated Usage"
        "\GPU Process Memory($prefix*)\Shared Usage"
    )
    Start-Sleep -Milliseconds 750
    # GPU instances can disappear when the D3D11 session pauses. Preserve
    # successful counters, report each rejected sample and fail if coverage is lost.
    $samples = Get-Counter -Counter $paths -SampleInterval 1 -MaxSamples 3 `
        -ErrorAction SilentlyContinue -ErrorVariable counterErrors
    foreach ($problem in $counterErrors) { Write-Warning $problem.ToString() }
    $engines = 0
    $memory = 0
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
                '{0} {1} {2:N4}%' -f $time, $sample.InstanceName, $sample.CookedValue
            } else {
                $memory++
                '{0} {1} {2:N2} MiB' -f $time, $sample.Path.Split('\')[-1], ($sample.CookedValue / 1MB)
            }
        }
    }
    if (-not $engines -or -not $memory) { throw 'Missing valid GPU engine or memory counters' }
} finally {
    if (-not $process.WaitForExit(20000)) { throw 'Timeout waiting for ClipApp' }
    $output.GetAwaiter().GetResult()
    $code = $process.ExitCode
    $process.Dispose()
    if ($code -ne 0) { throw "ClipApp exited with code $code" }
}
