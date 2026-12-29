param(
    [string]$TargetDir = (Join-Path $env:LOCALAPPDATA "ClipApp"),
    [switch]$RemoveConfig,
    [switch]$SkipShortcuts
)

$ErrorActionPreference = "Stop"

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
    throw "ClipApp está en ejecución desde '$resolvedTarget' (PID: $($running.Id -join ', ')). Ciérralo desde bandeja -> Salir antes de desinstalar."
}

if (-not $SkipShortcuts) {
    $startMenuLnk = Join-Path ([Environment]::GetFolderPath("Programs")) "ClipApp.lnk"
    if (Test-Path $startMenuLnk) {
        Remove-Item -Path $startMenuLnk -Force
        Write-Output "Acceso directo eliminado: $startMenuLnk"
    }
    $desktopLnk = Join-Path ([Environment]::GetFolderPath("Desktop")) "ClipApp.lnk"
    if (Test-Path $desktopLnk) {
        Remove-Item -Path $desktopLnk -Force
        Write-Output "Acceso directo eliminado: $desktopLnk"
    }
}

if (Test-Path $TargetDir) {
    # Safety check: never remove unexpected root paths.
    $resolved = (Resolve-Path $TargetDir).Path
    if ($resolved.Length -lt 10) {
        throw "Ruta de desinstalación insegura: $resolved"
    }
    Remove-Item -Path $resolved -Recurse -Force
    Write-Output "Binarios eliminados: $resolved"
} else {
    Write-Output "No existe directorio instalado: $TargetDir"
}

if ($RemoveConfig) {
    $cfgDir = Join-Path $env:APPDATA "ClipApp"
    if (Test-Path $cfgDir) {
        Remove-Item -Path $cfgDir -Recurse -Force
        Write-Output "Configuración eliminada: $cfgDir"
    }
} else {
    Write-Output "Configuración conservada en %APPDATA%\ClipApp (usa -RemoveConfig para borrarla)."
}

Write-Output "Tus clips de vídeo no se han modificado ni eliminado."
