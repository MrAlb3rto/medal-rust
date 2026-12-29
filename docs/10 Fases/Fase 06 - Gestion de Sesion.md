# Fase 06 — Gestión de sesión

29/12/2026 · Implementación y verificación automática/CLI completadas (`37/37` tests, `--windows`, `--hotkey-test`, `--self-test`). **Pendiente prueba interactiva manual de `--match`, cambio de fuente (`N`) y cierre de ventana durante `--replay-pick`.**

## Objetivos y diseño

- **Máquina de estados explícita (`clip-core`):** `NoSource`, `Active`, `Paused`, `SourceClosed`, `Recovering { attempt, max_attempts }`, `Error` con transiciones validadas y etiquetas en español para consola, bandeja y futura UI (Fase 07).
- **Detección opcional, nunca a ciegas:** `--match <texto>` busca coincidencia insensible a mayúsculas por nombre base de ejecutable o título de ventana.
  - **Coincidencia única:** abre la ventana directamente mediante `IGraphicsCaptureItemInterop::CreateForWindow` tras verificar `IsWindow`.
  - **Coincidencia ambigua (>1) o nula (0):** lista los candidatos (si hay ambigüedad) y exige selección explícita en el selector de Windows (`GraphicsCapturePicker`).
- **Privacidad y mínimo privilegio:** `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` + `QueryFullProcessImageNameW` guarda únicamente el **nombre base del ejecutable** (sin rutas completas). Enumeración acotada a 256 ventanas y exclusión de ventanas del shell, ocultas, *tool windows*, dependientes y del propio proceso.
- **Cambio de fuente y recuperación en vivo (`--replay-pick`):**
  - Al cerrarse la fuente capturada, `clipapp` ya no se cierra: detiene captura/audio, resetea los búferes para no mezclar streams, pasa a `Fuente cerrada` y espera tecla `N` (o clic en bandeja) para elegir otra fuente o `Esc` para salir drenando exportaciones pendientes.
  - Pulsar `N` permite cambiar de fuente en caliente; cancelar el selector mantiene intacta la fuente y el estado previos.
  - La pérdida de dispositivo DXGI (`device_resets` / `recovering`) refleja `Recuperando GPU (i/3)` en la bandeja y vuelve a `Activa` al recuperarse.

## Entregables implementados

- [x] `crates/clip-core/src/session.rs` (puro Rust, cero deps): `SessionState`, `SessionEvent`, `transition()`, `MAX_DEVICE_RESETS`, `recovery_backoff_ms()`, `should_retry_recovery()`, `WindowCandidate`, `MatchOutcome`, `resolve_candidates()` y `is_capturable_window_filter()`.
- [x] `apps/clipapp/src/session.rs`: `list_windows()`, `print_windows()` (`--windows`), `create_item_for_window()` y `resolve_source()` (con fallback seguro al selector manual).
- [x] `apps/clipapp/src/capture.rs`: reutiliza `MAX_DEVICE_RESETS`, `recovery_backoff_ms()` y `should_retry_recovery()` de `clip-core` y expone `Stats::recovering`.
- [x] `apps/clipapp/src/desktop.rs`: `WindowMode` (`Inspect`/`Encode`/`Replay`) con banner preciso, tecla `N` (`Event::ChangeSource`) sin repetición, y `Tray::set_state(SessionState)`.
- [x] `apps/clipapp/src/main.rs`: `CliFlags`, `--windows`, `--match <texto>`, ciclo de vida interactivo en `--replay-pick` (`SourceClosed` sin salir, `N` para cambiar fuente, `Esc` para salir).
- [x] Cero dependencias externas y cero features nuevas en `Cargo.toml`.

## Resultados reales verificados

- `cargo fmt --all -- --check`: OK.
- `cargo check --workspace --all-targets --locked --offline`: OK.
- `cargo test --workspace --locked --offline`: **37/37 OK** (`17` en `clip-core`, `20` en `clipapp`).
- `cargo clippy --workspace --all-targets --locked --offline -- -D warnings`: OK (0 avisos).
- `cargo build --release --locked --offline`: OK (`875 008` bytes).
- `.\target\release\clipapp.exe --windows`: `EXIT=0`, **10 ventanas capturables** filtradas y ordenadas solo con nombre base de ejecutable (incluyendo `RustClient.exe · Rust` y `Antigravity.exe · Rust D3D11 Capture Audit ...`, caso real de ambigüedad para `--match rust`).
- `.\target\release\clipapp.exe --hotkey-test`: `EXIT=0`, **PASS**.
- `.\target\release\clipapp.exe --self-test`: `EXIT=0`, **PASS** (`122` frames antes de pausa, `78` tras reanudar, `0` `fmt_err`, `0` `resets`, `449` handles).

## Cómo probar manualmente

```powershell
# 1. Ver ventanas detectables y comprobar nombres
.\target\release\clipapp.exe --windows

# 2. Ambigüedad real (no adivina; lista coincidencias y abre el selector de Windows)
.\target\release\clipapp.exe --replay-pick 1080p60 15 2 30 --audio --match rust

# 3. Coincidencia única (sustituye por una parte única de tu juego, p. ej. RustClient)
.\target\release\clipapp.exe --replay-pick 1080p60 15 2 30 --audio --match RustClient

# 4. Durante la sesión:
#    - Pulsa N y cancela el selector -> debe conservar la captura actual.
#    - Pulsa N y elige otra ventana -> cambia en vivo y resetea búferes sin mezclar clips.
#    - Cierra la ventana capturada -> pasa a "Fuente cerrada" sin salir; clic en bandeja o N elige otra.
```

## Pendiente antes de cerrar Fase 06

- [ ] Probar manualmente `--match` (único y ambiguo), tecla `N` (cancelar y cambiar) y cierre de fuente durante `--replay-pick`.
- [ ] Recuperación física tras TDR real de GPU (solo probada por lógica/unit tests).
