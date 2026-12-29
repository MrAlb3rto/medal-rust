# Standalone WinForms source for the cross-process WGC diagnostic.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
$form = [System.Windows.Forms.Form]::new()
$form.Text = 'ClipApp - WinForms test source'
$form.ClientSize = [System.Drawing.Size]::new(768, 432)
$form.BackColor = [System.Drawing.Color]::MidnightBlue
$bar = [System.Windows.Forms.Panel]::new()
$bar.Size = [System.Drawing.Size]::new(72, 432)
$bar.BackColor = [System.Drawing.Color]::Turquoise
$form.Controls.Add($bar)
$timer = [System.Windows.Forms.Timer]::new()
$timer.Interval = 32
$clock = [System.Diagnostics.Stopwatch]::StartNew()
$timer.Add_Tick({
    $bar.Left = [int](348 * (1 + [Math]::Sin($clock.Elapsed.TotalSeconds * 3)))
    if ($clock.Elapsed.TotalSeconds -ge 5) { $form.Close() }
})
$form.Add_Shown({
    [Console]::WriteLine($form.Handle.ToInt64())
    $timer.Start()
})
try { [System.Windows.Forms.Application]::Run($form) }
finally {
    $timer.Dispose()
    $form.Dispose()
}
