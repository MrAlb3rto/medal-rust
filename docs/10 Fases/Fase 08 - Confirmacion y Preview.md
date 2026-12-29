# Fase 08 — Confirmación y preview

29/12/2026 · Implementación y verificación automática/debug completadas (`46/46` tests, `--toast-test ok` con **`miniatura=true`** y `--toast-test error`). **Pendiente recompilar `target\release\clipapp.exe` (el proceso `clipapp.exe --ui` PID `13356` de la prueba previa sigue abierto y no se cerró) y probar en partida real.**

## Por qué no saltaba antes en Fase 07

- En la Fase 07 las casillas `Sonido al guardar`, `Aviso visual con miniatura`, duración y posición ya se guardaban en `config.toml`, pero todavía no existía el módulo de toast ni el extractor de miniatura (correspondían a esta **Fase 08**).

## Diseño implementado

- **Aviso no intrusivo (`apps/clipapp/src/toast.rs`):** ventana Win32 `WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE` + `WS_POPUP`, mostrada con `SW_SHOWNOACTIVATE` / `SWP_NOACTIVATE` y `WM_MOUSEACTIVATE -> MA_NOACTIVATE`. **Nunca roba foco ni aparece en Alt+Tab/barra de tareas.**
- **Apariencia nativa Windows 11:** esquinas redondeadas (`DWMWA_WINDOW_CORNER_PREFERENCE`), tema claro/oscuro sincronizado con Windows, barra lateral verde (`Éxito`) o roja (`Error`), sin temporizadores en reposo (`KillTimer` al ocultarse).
- **Miniatura real del clip (`apps/clipapp/src/encoder/thumb.rs`):** se extrae **solo en el hilo `mp4-export`, una sola vez y después** de renombrar el MP4 verificado. Usa `MFCreateSourceReaderFromURL` con `MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING` → `RGB32`, soporta stride positivo y negativo (top-down / bottom-up), y escala preservando relación de aspecto a `144×81` BGRA (`46 656` bytes). Un fallo en la miniatura nunca invalida el MP4 guardado.
- **Sonido asíncrono nativo:** `PlaySoundW` (`SND_ALIAS | SND_ASYNC | SND_NODEFAULT`) con `SystemAsterisk` para éxito y `SystemHand` para error (respeta el mezclador y silencio de Windows).
- **Despertar inmediato:** `ReplayExporter::start_with_wake()` envía `EXPORT_DONE_MSG` (`WM_APP + 4`) a la UI en el instante en que termina el guardado, incluso con la ventana oculta en bandeja.
- **Confirmación honesta:** el aviso y sonido de éxito solo se disparan tras `Ok(ExportSummary)` (MP4 finalizado, verificado y publicado). Si falla el guardado o la cola está llena, se muestra aviso/sonido diferenciados de error.

## Entregables implementados

- [x] `crates/clip-core/src/toast.rs` (puro Rust, cero deps): `ToastKind`, `WorkArea`, `ToastRect`, `compute_toast_rect()`, `fit_thumbnail()`, `format_clip_meta()` y 4 tests.
- [x] `apps/clipapp/src/encoder/thumb.rs`: `Thumbnail`, `extract_thumbnail()`, soporte stride ± y 1 test.
- [x] `apps/clipapp/src/encoder/replay.rs` y `mod.rs`: `ExportSummary.thumbnail` y `ReplayExporter::start_with_wake()`.
- [x] `apps/clipapp/src/desktop.rs`: `EXPORT_DONE_MSG` y `WakeOwner::notify_export_done()`.
- [x] `apps/clipapp/src/toast.rs`: `ToastWindow`, `ToastMessage`, `play_sound()` y `--toast-test [ok|error]`.
- [x] `apps/clipapp/src/ui.rs` y `main.rs`: integración completa con `sound_enabled`, `toast_enabled`, `toast_seconds`, `toast_position`, `ExportDone` y errores diferenciados.
- [x] Cero dependencias externas y cero features nuevas en `Cargo.toml`.

## Resultados reales verificados

- `cargo fmt --all -- --check`: OK.
- `cargo check --workspace --all-targets --locked --offline`: OK.
- `cargo test --workspace --locked --offline`: **46/46 OK** (`25` en `clip-core`, `21` en `clipapp`).
- `cargo clippy --workspace --all-targets --locked --offline -- -D warnings`: OK (0 avisos).
- `cargo build --locked --offline` (`debug`): OK (`1 903 104` bytes).
- `cargo build --release --locked --offline`: **bloqueado por archivo en uso** (`os error 5` al sobrescribir `target\release\clipapp.exe`, abierto en PID `13356`). Reejecutar tras cerrar ClipApp desde bandeja → **Salir**.
- `.\target\debug\clipapp.exe --toast-test ok`: `EXIT=0`, **`PASS: aviso 'exito' (miniatura=true) y sonido mostrados sin robar foco.`**
- `.\target\debug\clipapp.exe --toast-test error`: `EXIT=0`, **`PASS: aviso 'error' (miniatura=false) y sonido mostrados sin robar foco.`**

## Cómo terminar de compilar `release` y probar en juego

```powershell
# 1. Cierra la instancia actual desde bandeja -> Salir
# 2. Compila release
cargo build --release --locked --offline

# 3. Prueba rápida de aviso y sonido (opcional)
.\target\release\clipapp.exe --toast-test ok
.\target\release\clipapp.exe --toast-test error

# 4. Ejecuta la app completa
.\target\release\clipapp.exe --ui
```

## Pendiente antes de cerrar Fase 08

- [ ] Recompilar `target\release\clipapp.exe` tras cerrar PID `13356`.
- [ ] Confirmar en partida real (con juego en borderless/fullscreen) que se oye el aviso y salta la tarjeta con miniatura real; documentar si pantalla completa exclusiva oculta el toast y valorar notificación toast de Windows (`ToastNotificationManager`) como alternativa.
