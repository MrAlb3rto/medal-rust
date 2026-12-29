# Estado actual

Actualizado: 29/12/2026

**Fase activa** · [[10 Fases/Fase 06 - Gestion de Sesion]] (máquina de estados, `--windows`, `--match` opt-in con protección ante ambigüedad, cambio de fuente en vivo con `N`, pausa/recuperación y bandeja por estado). Fase 05 (audio del juego + micrófono opt-in) validada por Alberto en juego real.

## Sesión 11 · Antigravity · main · 29/12/2026

- [x] Alberto confirmó que Fase 05 funciona en juego real (se escucha el juego y su micrófono).
- [x] `crates/clip-core/src/session.rs`: `SessionState`, `SessionEvent`, `transition()`, `MAX_DEVICE_RESETS`, `recovery_backoff_ms()`, `WindowCandidate`, `MatchOutcome`, `resolve_candidates()` y `is_capturable_window_filter()`.
- [x] `apps/clipapp/src/session.rs`: enumeración acotada (256 ventanas, solo nombre base de `.exe`), `--windows` y `resolve_source()` (si hay ambigüedad o 0 coincidencias exige selector manual).
- [x] `apps/clipapp/src/capture.rs`: política de recuperación unificada con `clip-core` y campo `Stats::recovering`.
- [x] `apps/clipapp/src/desktop.rs` y `main.rs`: `WindowMode`, tecla `N` (`Event::ChangeSource`), `Tray::set_state(SessionState)`, permanencia en `Fuente cerrada` en `--replay-pick` y `--match <texto>`.
- [x] Cero dependencias externas y cero features nuevas en `Cargo.toml`.
- [x] `fmt`, `check`, **`37/37` tests** (`17` en `clip-core`, `20` en `clipapp`), `clippy -- -D warnings`, `release` (`875 008` bytes).
- [x] `--windows` (`EXIT=0`, 10 ventanas limpias), `--hotkey-test` (`PASS`), `--self-test` (`PASS`).

## Pendiente

- [ ] Probar manualmente `--match` (único y ambiguo), tecla `N` (cancelar y cambiar) y cierre de fuente en `--replay-pick`.
- [ ] Pendientes de fases previas: loopback por proceso específico, nombres amigables de audio (Fase 07), recuperación física TDR, estabilidad ≥30 min y comparativa FPS/1 % lows.
- [ ] `git push origin main` cuando Alberto lo indique.

## Coordinación
Alberto, Codex y Antigravity · rama `main`. Sin edición paralela. **No avanzar a Fase 07** hasta confirmación de Alberto.
