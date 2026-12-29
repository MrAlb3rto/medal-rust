param(
    [string]$Version = "0.1.0",
    [string]$OutDir = "",
    [switch]$Build
)

$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
if ([string]::IsNullOrWhiteSpace($OutDir)) {
    $OutDir = Join-Path $repoRoot "dist"
}

if ($Build) {
    Push-Location $repoRoot
    try {
        cargo build --release --locked --offline
        if ($LASTEXITCODE -ne 0) {
            throw "cargo build --release falló con código $LASTEXITCODE"
        }
    } finally {
        Pop-Location
    }
}

$exe = Join-Path $repoRoot "target\release\clipapp.exe"
if (-not (Test-Path $exe)) {
    throw "No se encontró $exe. Ejecuta primero 'cargo build --release --locked' o pasa -Build."
}

$bundleName = "ClipApp-$Version-win11-x64"
$stageDir = Join-Path $OutDir $bundleName
$zipPath = Join-Path $OutDir "$bundleName.zip"

if (Test-Path $stageDir) {
    Remove-Item -Path $stageDir -Recurse -Force
}
if (Test-Path $zipPath) {
    Remove-Item -Path $zipPath -Force
}

New-Item -ItemType Directory -Path $stageDir -Force | Out-Null

Copy-Item -Path $exe -Destination (Join-Path $stageDir "clipapp.exe") -Force
Copy-Item -Path (Join-Path $repoRoot "README.md") -Destination (Join-Path $stageDir "README.md") -Force
Copy-Item -Path (Join-Path $repoRoot "LICENSE") -Destination (Join-Path $stageDir "LICENSE") -Force
Copy-Item -Path (Join-Path $repoRoot "scripts\install-local.ps1") -Destination (Join-Path $stageDir "install-local.ps1") -Force
Copy-Item -Path (Join-Path $repoRoot "scripts\uninstall-local.ps1") -Destination (Join-Path $stageDir "uninstall-local.ps1") -Force

$lines = @()
foreach ($file in (Get-ChildItem -Path $stageDir -File | Sort-Object Name)) {
    $h = (Get-FileHash -Path $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    $lines += "$h  $($file.Name)"
}
Set-Content -Path (Join-Path $stageDir "SHA256SUMS.txt") -Value $lines -Encoding UTF8

Compress-Archive -Path $stageDir -DestinationPath $zipPath -Force

$zipItem = Get-Item $zipPath
$zipHash = (Get-FileHash -Path $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()

Write-Output "Paquete creado: $zipPath"
Write-Output "Tamaño ZIP: $($zipItem.Length) bytes"
Write-Output "SHA256 ZIP: $zipHash"
