# Estado actual

Actualizado: 29/12/2026

**Fase activa** · [[10 Fases/Fase 08 - Confirmacion y Preview]] (toast Win32 sin robar foco + miniatura real del MP4 con Media Foundation + sonido asíncrono nativo + despertar inmediato `EXPORT_DONE_MSG`). Fase 07 (`--ui`/`--tray`) validada visualmente por Alberto.

## Sesión 13 · Antigravity · main · 29/12/2026

- [x] Alberto probó `--ui` y confirmó que le gusta; señaló que aún no se oía ni saltaba el aviso al guardar clip (correspondía a Fase 08).
- [x] `crates/clip-core/src/toast.rs`: geometría de 4 esquinas con clamping, `fit_thumbnail()` preservando aspecto y `format_clip_meta()` (4 tests).
- [x] `apps/clipapp/src/encoder/thumb.rs`: extracción bajo demanda de 1 fotograma real (`144×81` BGRA) tras publicar el MP4, con soporte de stride positivo/negativo (1 test).
- [x] `apps/clipapp/src/encoder/replay.rs` y `desktop.rs`: `ExportSummary.thumbnail`, `ReplayExporter::start_with_wake()` y `EXPORT_DONE_MSG` para respuesta inmediata incluso oculto en bandeja.
- [x] `apps/clipapp/src/toast.rs`, `ui.rs` y `main.rs`: ventana `WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE` con bordes redondeados DWM, tema claro/oscuro, `PlaySoundW` (`SystemAsterisk` / `SystemHand`), error diferenciado y `--toast-test [ok|error]`.
- [x] Cero dependencias externas y cero features nuevas en `Cargo.toml`.
- [x] `fmt`, `check`, **`46/46` tests** (`25` en `clip-core`, `21` en `clipapp`), `clippy -- -D warnings`, `build` debug (`1 903 104` bytes).
- [x] `--toast-test ok` (`EXIT=0`, **`miniatura=true`**) y `--toast-test error` (`EXIT=0`).
- [ ] `cargo build --release --locked --offline` pendiente porque `target\release\clipapp.exe` está abierto (PID `13356`, no cerrado por respeto al usuario).

## Pendiente

- [ ] Cerrar PID `13356` desde bandeja → **Salir**, compilar `release` y probar aviso + sonido + miniatura real dentro de `--ui` con juego.
- [ ] Valorar alternativa `ToastNotificationManager` si un juego en pantalla completa exclusiva oculta el popup Win32.
- [ ] Pendientes previos: selector de dispositivo de audio con nombres amigables, loopback por proceso, recuperación física TDR, estabilidad ≥30 min y comparativa FPS/1 % lows.

## Coordinación
Alberto, Codex y Antigravity · rama `main`. Sin edición paralela. **No avanzar a Fase 09** hasta confirmación de Alberto.
