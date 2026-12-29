# Estado actual

Actualizado: 29/12/2026

**Fase activa** · [[10 Fases/Fase 04 - Atajo Global]] (Primer MVP técnico: vídeo + atajo global). Fase 03 validada funcionalmente por Alberto (`S` y `F8` generaron clips reales). Sin fase 05 (audio) ni UI definitiva.

## Sesión 9 · Antigravity · main · 29/12/2026

- [x] Alberto confirmó que `--replay-pick` funciona y genera clips reales con `S` y `F8`.
- [x] Parser de atajos en `crates/clip-core/src/hotkey.rs` (`Ctrl+Alt+F8` por defecto, `MOD_NOREPEAT` siempre activo, `F1–F24`, `A–Z`, `0–9` y teclas nombradas).
- [x] `GlobalHotkey` RAII en `apps/clipapp/src/desktop.rs` con `RegisterHotKey`/`UnregisterHotKey`, mensaje claro ante conflicto (`0x80070581`) y `Event::Hotkey`.
- [x] Integrado `--hotkey <COMBINACION>` en `--replay-pick` con cooldown `250 ms` y latencia `atajo → snapshot`, más `--hotkey-test`.
- [x] `fmt`, `check`, **`30/30` tests**, `clippy -- -D warnings`, `release` (`759 808` bytes), `--hotkey-test` (defecto y `Alt+F9`) PASS y tecla inválida rechazada con código 1.

## Pendiente

- [ ] Probar `Ctrl+Alt+F8` y `--hotkey` personalizado desde dentro de un videojuego real (incluida pulsación mantenida sin duplicados).
- [ ] Pendientes de validación larga arrastrados: estabilidad ≥30 min con búfer lleno y comparativa de FPS/1 % lows jugando.
- [ ] `git push origin main` cuando Alberto lo indique.

## Coordinación
Alberto, Codex y Antigravity · rama `main`. Commit base `a530556`. Sin edición paralela. **No avanzar a Fase 03** hasta completar la comparativa de juego/30 min y autorización explícita de Alberto.
