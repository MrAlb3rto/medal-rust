# Estado actual

Actualizado: 29/12/2026

**Fase activa** · [[10 Fases/Fase 11 - Distribucion]] (**v0.1.0 · UI unificada sin consola**). Doble clic en `clipapp.exe` abre **una sola ventana** (`Ajustes` | `Biblioteca`) con tarjetas redondeadas claro/oscuro, sin terminal (`PE_SUBSYSTEM=2`), instancia única y ocultado a bandeja al pulsar **X**.

## Sesión 17 · Antigravity · main · 29/12/2026

- [x] Alberto pidió: (1) sin ventana de terminal al abrir, (2) una sola ventana/pestaña más agradable y (3) al pulsar **X** solo ocultarse a bandeja.
- [x] `apps/clipapp/src/main.rs` y `Cargo.toml`: `#![cfg_attr(not(test), windows_subsystem = "windows")]` + `AttachConsole(ATTACH_PARENT_PROCESS)` solo con flags CLI (`Win32_System_Console`). Arranque sin argumentos abre la app directamente.
- [x] `apps/clipapp/src/ui.rs`: rediseño completo a **ventana única** (`600×626`, centrada) con cabecera + punto de estado + pestañas **`Ajustes`** | **`Biblioteca`**, tarjetas redondeadas (`RoundRect`), botones planos (`BS_OWNERDRAW`), instancia única (`CreateMutexW` con `Win32_Security`, restaura la ventana si se abre de nuevo), y `WM_CLOSE` → `SW_HIDE`. Eliminado `apps/clipapp/src/library_ui.rs` (duplicado).
- [x] `apps/clipapp/src/encoder/mod.rs`: reexportado `extract_thumbnail_sized()` para vista previa `188×106` en la pestaña Biblioteca.
- [x] `scripts/install-local.ps1`: acceso directo limpio sin argumentos extra.
- [x] `fmt`, `check`, **`51/51` tests**, `clippy -- -D warnings`, `release` (**`1 058 816` bytes**, **`PE_SUBSYSTEM=2`**).
- [x] Smoke runtime real: abierta **`2,80 MiB`** privados (`279` handles, `CPU=0,109 s`); tras `CloseMainWindow()`: `HasExited=false`, `WindowHandle=0`, `2,80 MiB`, `CPU=0,109 s`; segunda instancia: `SecondExited=true`, `FirstRestored=true`.

## Pendiente antes de publicación pública

- [ ] Prueba visual de la nueva ventana unificada por Alberto.
- [ ] Firma digital Authenticode si se comparte públicamente.
- [ ] Pendientes de validación ampliada (Fase 10): estabilidad ≥30 min en juego real, comparativa A/B/C FPS/1 % lows, GPUs AMD/Intel y recuperación TDR física.

## Coordinación
Alberto, Codex y Antigravity · rama `main`. Sin edición paralela.
