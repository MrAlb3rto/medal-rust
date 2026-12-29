# Fase 11 — Distribución

29/12/2026 · Empaquetado portable, licencia MIT, guía de usuario completa e instalación/desinstalación por usuario sin administrador completados y verificados de punta a punta en directorio aislado (`v0.1.0`).

## Entregables implementados

- [x] `LICENSE` (licencia MIT, Alberto / MrAlb3rto, 2026).
- [x] `README.md` actualizado con características, consumo real medido, guía de primeros pasos, instalación/desinstalación, referencia CLI completa y limitaciones honestas.
- [x] `scripts/package-release.ps1`: genera `dist\ClipApp-0.1.0-win11-x64\` y `dist\ClipApp-0.1.0-win11-x64.zip` con `clipapp.exe`, `README.md`, `LICENSE`, `install-local.ps1`, `uninstall-local.ps1` y `SHA256SUMS.txt`.
- [x] `scripts/install-local.ps1`: instalación por usuario en `%LOCALAPPDATA%\ClipApp` (sin administrador), comprobación de si `clipapp.exe` está ejecutándose desde esa misma ruta, `SHA256SUMS.txt` y acceso directo `ClipApp.lnk` en Menú Inicio (`-CreateDesktopShortcut` y `-SkipShortcuts` opcionales).
- [x] `scripts/uninstall-local.ps1`: elimina accesos directos y binarios instalados, rechaza rutas inseguras o procesos activos en el directorio destino, y **conserva los clips y `%APPDATA%\ClipApp`** por defecto (`-RemoveConfig` opcional).
- [x] `.gitignore`: añadido `dist/`.

## Resultados reales verificados

- `.\scripts\package-release.ps1`:
  - Archivo: `dist\ClipApp-0.1.0-win11-x64.zip` (**`457 489` bytes**, ~446,8 KiB).
  - SHA-256 ZIP: `fd9233ab31589ff4b67e7fdd1fd6acd8a8da710f1c3b60c491cae2c9cb181d1a`.
- Prueba de ciclo completo en `%TEMP%` (sin tocar `%LOCALAPPDATA%` ni Menú Inicio reales):
  - `Expand-Archive` → `install-local.ps1 -TargetDir <tmp>\installed -SkipShortcuts`: OK (`clipapp.exe, LICENSE, README.md, SHA256SUMS.txt, uninstall-local.ps1`).
  - `SHA256_MATCH=True` (`29a9216a394b410c8bb78b1f65a25657b76f308cc8db2946849771869486aa20`).
  - `installed\clipapp.exe --config-test`: `EXIT=0`, **PASS**.
  - `uninstall-local.ps1 -TargetDir <tmp>\installed -SkipShortcuts`: OK (`INSTALLED_EXISTS_AFTER_UNINSTALL=False`, clips y config preservados).

## Comandos de distribución local

```powershell
# Empaquetar ZIP en dist/
.\scripts\package-release.ps1

# Instalar para tu usuario en %LOCALAPPDATA%\ClipApp
.\scripts\install-local.ps1

# Desinstalar (conservando clips y config.toml)
.\scripts\uninstall-local.ps1
```

## Pendiente antes de publicación pública (fuera del entorno actual)

- [ ] Firma digital del binario (Authenticode) para evitar avisos de SmartScreen al compartirlo fuera de este equipo.
- [ ] Validación en GPUs **AMD e Intel**, recuperación física TDR, prueba continua ≥30 min en juego real y comparativa controlada A/B/C de FPS/1 % lows (pendientes de Fase 10).
- [ ] Opcional: instalador MSI/Inno Setup si en el futuro se desea registro en *Configuración → Aplicaciones instaladas*.
