# Fase 07 — Bandeja y configuración

29/12/2026 · Implementación y verificación automática/CLI/runtime completadas (`41/41` tests, `--config-test`, `--ui` abierto/oculto a bandeja con **2,95 MiB** privados y `0,000 s` de CPU adicional). **Pendiente prueba interactiva visual de Alberto (menú contextual, tema claro/oscuro, cambio de atajo, guardar config y salir de verdad).**

## Diseño elegido (ADR-003)

- **UI nativa Win32 pura** (Segoe UI, cero Electron, cero WebView2, cero contexto GPU en la ventana de ajustes).
- **Tema claro/oscuro automático** leyendo `HKCU\...\Themes\Personalize\AppsUseLightTheme` y aplicando `DWMWA_USE_IMMERSIVE_DARK_MODE` en la barra de título.
- **Sin repintado ni temporizadores en reposo:** el `WM_TIMER` de 1 s solo existe mientras hay una sesión activa; al pausar, cerrarse la fuente o estar sin fuente se llama `KillTimer`.
- **Consentimiento explícito:** `--ui` y `--tray` arrancan en `Sin fuente` con audio del sistema y micrófono **desactivados** hasta que el usuario los active y elija una fuente.
- **Cerrar (`X`) oculta a bandeja** (`SW_HIDE`) sin detener la captura; **Salir** desde el menú de bandeja detiene captura/audio, libera hotkey, drena exportaciones pendientes, elimina el icono y cierra el proceso.
- **Persistencia local atómica:** `%APPDATA%\ClipApp\config.toml` con parser/serializador propio sin dependencias externas, validación estricta y escritura mediante `.toml.tmp` + `sync_all()` + `rename`.
- **Cambio atómico de atajo global:** registra el nuevo atajo bajo un ID alterno (`1 ↔ 2`) antes de liberar el anterior; si hay conflicto (`0x80070581`), conserva el atajo previo intacto.

## Entregables implementados

- [x] `crates/clip-core/src/config.rs` (puro Rust, cero deps): `VideoPreset`, `ToastPosition`, `AppConfig`, `validate()`, `capture_pipeline_changed()`, `to_toml()`, `parse_toml()` y 4 tests unitarios.
- [x] `apps/clipapp/src/config.rs`: `default_config_path()`, `load()`, `save_atomic()`, `open_folder()` (`ShellExecuteW`), `to_encoder_config()` y `--config-test`.
- [x] `apps/clipapp/src/encoder/replay.rs`: `ReplayExporter::save_to()` para respetar la carpeta de clips configurada.
- [x] `apps/clipapp/src/desktop.rs`: `SOURCE_CLOSED_MSG`, `WakeOwner::from_hwnd()` y `GlobalHotkey::register_hwnd()` compartidos con la UI.
- [x] `apps/clipapp/src/ui.rs`: ventana compacta original (`510×600`), controles de calidad/duración/atajo/audio/carpeta/avisos, menú contextual nativo en bandeja (`Configuración`, `Elegir/Cambiar fuente`, `Pausar/Reanudar`, `Guardar clip ahora`, `Abrir carpeta de clips`, `Salir`), y gestión completa de ciclo de vida.
- [x] `apps/clipapp/src/main.rs`: `--ui`, `--tray`, `--config-test`.
- [x] Solo dos features estándar añadidas al crate `windows` existente (`Win32_Graphics_Dwm`, `Win32_System_Registry`). Cero dependencias externas nuevas.

## Resultados reales verificados

- `cargo fmt --all -- --check`: OK.
- `cargo check --workspace --all-targets --locked --offline`: OK.
- `cargo test --workspace --locked --offline`: **41/41 OK** (`21` en `clip-core`, `20` en `clipapp`).
- `cargo clippy --workspace --all-targets --locked --offline -- -D warnings`: OK (0 avisos).
- `cargo build --release --locked --offline`: OK (**`959 488` bytes**).
- `.\target\release\clipapp.exe --config-test`: `EXIT=0`, **PASS** (valores por defecto, escritura atómica, sobrescritura y recarga sin residuales `.tmp`).
- `.\target\release\clipapp.exe --hotkey-test`: `EXIT=0`, **PASS**.
- Smoke test automatizado de `--ui`:
  - Abierta en reposo: `Title="ClipApp · Configuración"`, `PrivateMiB=2,98`, `WorkingSetMiB=19,86`, `Handles=304`, `CPU=0,141 s`.
  - Tras `CloseMainWindow()`: `CloseReturned=true`, **`HasExited=false`**, **`WindowHandle=0`** (oculta a bandeja), `PrivateMiB=2,95`, `Handles=304`, **`CPU=0,141 s`** (cero CPU adicional en 800 ms).

## Cómo probar manualmente

```powershell
# Abrir ventana de configuración + icono de bandeja
.\target\release\clipapp.exe --ui

# O iniciar directamente oculto en bandeja
.\target\release\clipapp.exe --tray
```

Comprueba:
1. Apariencia clara/oscura según tu Windows 11.
2. Guardar config (se crea `%APPDATA%\ClipApp\config.toml`) y reabrir para ver que persiste.
3. Probar un atajo ocupado o inválido (muestra error y mantiene el anterior).
4. Botón **Abrir carpeta** abre el Explorador en la carpeta configurada.
5. Pulsar **Elegir fuente**, capturar y pulsar la **X** → se oculta a bandeja y el atajo sigue guardando clips.
6. Clic derecho en bandeja → **Configuración** restaura la ventana; **Salir** detiene y cierra el proceso de verdad.

## Pendiente antes de cerrar Fase 07

- [ ] Validación visual e interactiva manual por Alberto (`--ui` / `--tray`).
- [ ] Nombres amigables de dispositivos de audio (pendiente de Fase 05; actualmente se usa el dispositivo predeterminado en la UI).
