# Estado actual

Actualizado: 29/12/2026

**Fase activa** · [[10 Fases/Fase 11 - Distribucion]] (**v0.1.0 · UI unificada totalmente redondeada y desplegable propio de fuentes**). Sin terminal (`PE_SUBSYSTEM=2`), ventana única (`Ajustes` | `Biblioteca`), instancia única y ocultado a bandeja al pulsar **X**.

## Sesión 18 · Antigravity · main · 29/12/2026

- [x] Alberto envió captura y pidió: (1) desplegable redondeado propio para elegir fuente (en lugar del diálogo grande de Windows) y (2) redondear todos los bordes cuadrados (`COMBOBOX`, `EDIT`, `LISTBOX`, miniatura).
- [x] `apps/clipapp/src/session.rs`: añadidos `MonitorCandidate`, `list_monitors()` (`EnumDisplayMonitors` + `GetMonitorInfoW`), `create_item_for_monitor()` y `pub fn create_item_for_window()`.
- [x] `apps/clipapp/src/dropdown.rs` (nuevo): desplegable popup propio redondeado (`DWMWA_WINDOW_CORNER_PREFERENCE` + `RoundRect`), tema claro/oscuro, *hover*, rueda de ratón, badges a la derecha y cierre al clicar fuera o `Esc`.
- [x] `apps/clipapp/src/ui.rs`:
  - **`Elegir fuente ▾`** abre el desplegable propio listando **pantallas** (`Pantalla 1 · 1920×1080 (principal)`), **ventanas activas** (con badge de `.exe`) y opción opcional `Abrir selector clásico de Windows...`.
  - Sustituidos los `COMBOBOX` cuadrados (`Preset` y `Posición`) por pills redondeadas owner-drawn (`▾`) que abren el mismo desplegable.
  - Eliminado `WS_EX_CLIENTEDGE` en los 6 `EDIT` y el `LISTBOX`; sustituidos por contenedores **`RoundRect`** (`r=10`).
  - Miniatura de la pestaña Biblioteca recortada con `CreateRoundRectRgn` + `SelectClipRgn`.
- [x] Cero dependencias externas y cero features nuevas en `Cargo.toml`.
- [x] `fmt`, `check`, **`51/51` tests**, `clippy -- -D warnings`, `cargo build --locked --offline` (debug): OK.
- [ ] `cargo build --release --locked --offline` pendiente porque tu `clipapp.exe` actual sigue abierto (`os error 5`; no cerrado por respeto al usuario).

## Pendiente antes de publicación pública

- [ ] Cerrar ClipApp desde bandeja → **Salir**, compilar `release` (y opcional `.\scripts\package-release.ps1` / `.\scripts\install-local.ps1`) y revisar visualmente el desplegable y todos los bordes redondeados.
- [ ] Firma digital Authenticode y validaciones ampliadas de Fase 10 (soak 30 min, FPS A/B/C, AMD/Intel, TDR físico).

## Coordinación
Alberto, Codex y Antigravity · rama `main`. Sin edición paralela.
