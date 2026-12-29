# Estado actual

Actualizado: 29/12/2026

**Fase activa** · [[10 Fases/Fase 11 - Distribucion]] (**v0.1.0 · Barra superior integrada sin bordes, selector visual con previews en vivo y fuente `Segoe UI Variable Display`**). Logo incrustado en `clipapp.exe`, paleta medianoche/ámbar, toggles pill, sin terminal (`PE_SUBSYSTEM=2`), ventana única (`Ajustes` | `Biblioteca`) y ocultado a bandeja al pulsar **X**.

## Sesión 20 · Antigravity · main · 29/12/2026

- [x] Alberto pidió: (1) integrar la barra superior con logo, título y botones en una sola pieza, (2) añadir vista previa real bonita de cada ventana/pantalla al elegir fuente y (3) usar una fuente más redondeada y gordita.
- [x] **Barra integrada sin marco (`apps/clipapp/src/ui.rs`):** `WS_POPUP | WS_MINIMIZEBOX | WS_SYSMENU` + `DWMWA_WINDOW_CORNER_PREFERENCE` + `DWMWA_BORDER_COLOR`, controles **`—`** (minimizar) y **`×`** (ocultar a bandeja) integrados en la misma cabecera (`584×588`), y arrastre nativo con `WM_NCHITTEST -> HTCAPTION`.
- [x] **Selector visual con previews reales (`apps/clipapp/src/source_picker.rs`, `session.rs`):** galería redondeada de 2 columnas (`576×478`, scroll con rueda, borde ámbar en *hover*) con **miniaturas reales `238×122`** capturadas bajo demanda para cada monitor (`StretchBlt` `HALFTONE`) y ventana (`PrintWindow` `PW_RENDERFULLCONTENT` con fallback a pantalla o insignia si está minimizada/protegida), más botón **`Selector clásico de Windows...`**.
- [x] **Tipografía más redondeada y gordita (`ui.rs`, `dropdown.rs`, `source_picker.rs`, `toast.rs`):** `Segoe UI Variable Display` con pesos **`500 / 600 / 700`**.
- [x] Cero dependencias externas y cero features nuevas en `Cargo.toml`.
- [x] `fmt`, `check`, **`51/51` tests**, `clippy -- -D warnings`, `release` y `dist\ClipApp-0.1.0-win11-x64.zip` regenerados (cero avisos).

## Pendiente antes de publicación pública

- [ ] Cerrar la instancia previa si está abierta, ejecutar `.\scripts\install-local.ps1` y validar visualmente la nueva barra integrada y el selector con previews.
- [ ] Firma digital Authenticode y validaciones ampliadas de Fase 10 (soak 30 min, FPS A/B/C, AMD/Intel, TDR físico).

## Coordinación
Alberto, Codex y Antigravity · rama `main`. Sin edición paralela.
