# Estado actual

Actualizado: 29/12/2026

**Fase activa** · [[10 Fases/Fase 11 - Distribucion]] (**v0.1.0 · Captura sin borde Windows 11 + Pantalla 1 por defecto**). Barra superior integrada, selector visual con previews en vivo, logo incrustado en `clipapp.exe`, paleta medianoche/ámbar, toggles pill, fuente `Segoe UI Variable Display`, sin terminal (`PE_SUBSYSTEM=2`).

## Sesión 21 · Antigravity · main · 30/12/2026

- [x] Alberto pidió: (1) quitar el borde rojo/coloreado del sistema al capturar una pantalla y (2) iniciar siempre por defecto capturando la **Pantalla 1**.
- [x] `apps/clipapp/Cargo.toml`: añadida feature estándar `Security_Authorization_AppCapabilityAccess` al mismo crate `windows` (0 dependencias externas nuevas).
- [x] `apps/clipapp/src/capture.rs`: `try_disable_capture_border(&session)` solicita el permiso oficial `GraphicsCaptureAccess::RequestAccessAsync(GraphicsCaptureAccessKind::Borderless)` y, si Windows lo concede, llama a `session.SetIsBorderRequired(false)` antes de `StartCapture()`. Si se deniega, lo registra en stderr y continúa sin eludir protecciones.
- [x] `apps/clipapp/src/ui.rs`: al arrancar normalmente (`InitialTab::Settings`), selecciona automáticamente la **Pantalla 1 (monitor principal)** vía `session::list_monitors().into_iter().next()` y arranca la captura mostrando estado visible en cabecera y bandeja (micrófono sigue apagado por defecto).
- [x] `fmt`, `check`, **`51/51` tests**, `clippy -- -D warnings`, `release` y `dist\ClipApp-0.1.0-win11-x64.zip` regenerados (cero avisos).

## Pendiente antes de publicación pública

- [ ] Probar visualmente que el borde de captura desaparece al grabar Pantalla 1 (si no, revisar *Configuración → Privacidad y seguridad → Bordes de captura de pantalla* en Windows 11).
- [ ] Firma digital Authenticode y validaciones ampliadas de Fase 10 (soak 30 min, FPS A/B/C, AMD/Intel, TDR físico).

## Coordinación
Alberto, Codex y Antigravity · rama `main`. Sin edición paralela.
