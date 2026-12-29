$ErrorActionPreference = 'Stop'
foreach ($name in @('git', 'rustc', 'cargo', 'rustup')) {
    if (-not (Get-Command $name -ErrorAction SilentlyContinue)) {
        Write-Warning "$name no está disponible. Consulta docs/07 Entorno Windows.md."
    } else {
        & $name --version
    }
}
