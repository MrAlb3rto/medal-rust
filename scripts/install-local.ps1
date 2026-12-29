param(
    [string]$TargetDir = (Join-Path $env:LOCALAPPDATA "ClipApp"),
    [string]$SourceExe = "",
    [switch]$CreateDesktopShortcut,
    [switch]$SkipShortcuts
)

$ErrorActionPreference = "Stop"

$scriptRoot = $PSScriptRoot
$repoRoot = Split-Path -Parent $scriptRoot

if ([string]::IsNullOrWhiteSpace($SourceExe)) {
    $bundledExe = Join-Path $scriptRoot "clipapp.exe"
    $releaseExe = Join-Path $repoRoot "target\release\clipapp.exe"
    if (Test-Path $bundledExe) {
        $SourceExe = $bundledExe
    } elseif (Test-Path $releaseExe) {
        $SourceExe = $releaseExe
    } else {
        throw "No se encontró clipapp.exe. Ejecuta primero 'cargo build --release --locked' o usa el paquete ZIP."
    }
}

if (-not (Test-Path $SourceExe)) {
    throw "No existe el ejecutable origen: $SourceExe"
}

$resolvedTarget = [System.IO.Path]::GetFullPath($TargetDir).TrimEnd('\')
$running = Get-Process -Name "clipapp" -ErrorAction SilentlyContinue | Where-Object {
    try {
        $p = $_.Path
        $p -and [System.IO.Path]::GetFullPath((Split-Path -Parent $p)).TrimEnd('\').Equals($resolvedTarget, [System.StringComparison]::OrdinalIgnoreCase)
    } catch {
        $false
    }
}
if ($running) {
    throw "ClipApp está en ejecución desde '$resolvedTarget' (PID: $($running.Id -join ', ')). Ciérralo desde bandeja -> Salir antes de instalar o actualizar."
}

New-Item -ItemType Directory -Path $TargetDir -Force | Out-Null

$destExe = Join-Path $TargetDir "clipapp.exe"
Copy-Item -Path $SourceExe -Destination $destExe -Force

foreach ($name in @("README.md", "LICENSE")) {
    $bundledDoc = Join-Path $scriptRoot $name
    $repoDoc = Join-Path $repoRoot $name
    if (Test-Path $bundledDoc) {
        Copy-Item -Path $bundledDoc -Destination (Join-Path $TargetDir $name) -Force
    } elseif (Test-Path $repoDoc) {
        Copy-Item -Path $repoDoc -Destination (Join-Path $TargetDir $name) -Force
    }
}

$uninstallSrc = Join-Path $scriptRoot "uninstall-local.ps1"
if (Test-Path $uninstallSrc) {
    Copy-Item -Path $uninstallSrc -Destination (Join-Path $TargetDir "uninstall-local.ps1") -Force
}

$hash = (Get-FileHash -Path $destExe -Algorithm SHA256).Hash.ToLowerInvariant()
Set-Content -Path (Join-Path $TargetDir "SHA256SUMS.txt") -Value "$hash  clipapp.exe" -Encoding UTF8

if (-not $SkipShortcuts) {
    $shell = New-Object -ComObject WScript.Shell
    $startMenu = [Environment]::GetFolderPath("Programs")
    $lnkPath = Join-Path $startMenu "ClipApp.lnk"
    $shortcut = $shell.CreateShortcut($lnkPath)
    $shortcut.TargetPath = $destExe
    $shortcut.Arguments = "--ui"
    $shortcut.WorkingDirectory = $TargetDir
    $shortcut.Description = "ClipApp — Grabadora local ligera de repetición"
    $shortcut.Save()
    Write-Output "Acceso directo creado: $lnkPath"

    if ($CreateDesktopShortcut) {
        $desktop = [Environment]::GetFolderPath("Desktop")
        $deskLnk = Join-Path $desktop "ClipApp.lnk"
        $deskShortcut = $shell.CreateShortcut($deskLnk)
        $deskShortcut.TargetPath = $destExe
        $deskShortcut.Arguments = "--ui"
        $deskShortcut.WorkingDirectory = $TargetDir
        $deskShortcut.Description = "ClipApp — Grabadora local ligera de repetición"
        $deskShortcut.Save()
        Write-Output "Acceso directo en escritorio: $deskLnk"
    }
}

Write-Output "Instalado en: $TargetDir"
Write-Output "SHA256: $hash"
Write-Output "Nota: No se requiere administrador. Para desinstalar ejecuta uninstall-local.ps1."
