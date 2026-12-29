# Estado actual

Actualizado: 29/12/2026

**Fase activa** · [[10 Fases/Fase 07 - Bandeja y Configuracion]] (ventana nativa Win32 original con tema claro/oscuro, menú de bandeja completo, ocultar a bandeja al cerrar, config TOML atómica `%APPDATA%\ClipApp\config.toml`, salir de verdad). Fase 06 validada por Alberto.

## Sesión 12 · Antigravity · main · 29/12/2026

- [x] Alberto confirmó que Fase 06 funciona correctamente y `main` está sincronizado en `origin/main` (`b8e111b`).
- [x] `crates/clip-core/src/config.rs`: `VideoPreset`, `ToastPosition`, `AppConfig`, validación estricta, parser/serializador TOML propio (0 deps).
- [x] `apps/clipapp/src/config.rs`: persistencia atómica `.toml.tmp` + `sync_all` + `rename`, `open_folder()` (`ShellExecuteW`) y `--config-test`.
- [x] `apps/clipapp/src/encoder/replay.rs` y `desktop.rs`: `save_to()`, `SOURCE_CLOSED_MSG`, `WakeOwner::from_hwnd()` y `GlobalHotkey::register_hwnd()`.
- [x] `apps/clipapp/src/ui.rs` y `main.rs`: ventana Win32 original (`510×600`, Segoe UI, claro/oscuro DWM), menú de bandeja completo, swap atómico de atajo (`1 ↔ 2`), `--ui`, `--tray`, `--config-test`.
- [x] Solo 2 features estándar añadidas a `windows` (`Win32_Graphics_Dwm`, `Win32_System_Registry`). Cero dependencias externas nuevas.
- [x] `fmt`, `check`, **`41/41` tests** (`21` en `clip-core`, `20` en `clipapp`), `clippy -- -D warnings`, `release` (**`959 488` bytes**).
- [x] `--config-test` (`PASS`), `--hotkey-test` (`PASS`), smoke `--ui` (abierta: `2,98 MiB` privados; oculta tras `CloseMainWindow()`: `WindowHandle=0`, `HasExited=false`, **`2,95 MiB` privados**, `CPU=0,141 s` sin incremento).

## Pendiente

- [ ] Validación visual/interactiva de `--ui` y `--tray` por Alberto (menú contextual, persistencia, conflicto de atajo, ocultar/restaurar y salir).
- [ ] Pendientes previos: selector de dispositivo de audio con nombres amigables, loopback por proceso, recuperación física TDR, estabilidad ≥30 min y comparativa FPS/1 % lows.

## Coordinación
Alberto, Codex y Antigravity · rama `main`. Sin edición paralela. **No avanzar a Fase 08** hasta confirmación de Alberto.
