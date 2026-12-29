# Estado actual

Actualizado: 29/12/2026

**Fase activa** · [[10 Fases/Fase 03 - Replay Buffer]] (iniciada por autorización explícita de Alberto tras 2 min de prueba real en Fase 02). Sin fase 04 (hotkeys globales), sin audio, sin UI definitiva.

## Sesión 8 · Antigravity · main · 29/12/2026

- [x] Búfer circular acotado (`crates/clip-core/src/replay.rs`) por tiempo (`1–600 s`) y bytes (`128 MiB` por defecto), expulsión por GOP completo, snapshots `Arc<[u8]>` sin copiar payloads y reseteo ante cambios de segmento.
- [x] `ReplaySink` y `ReplayExporter` asíncrono sin recodificación (`apps/clipapp/src/encoder/replay.rs`, cola `MAX_PENDING_EXPORTS = 2`, `MF_READWRITE_DISABLE_CONVERTERS = 1`, verificación en proceso hijo y publicación atómica `.partial.mp4` → `.mp4`).
- [x] Modos `--replay-test` y `--replay-pick` (`S`/`F8` enfocado para guardar sin detener captura).
- [x] `fmt`, `check`, `27/27` tests (`7` en `clip-core`, `20` en `clipapp`), `clippy -- -D warnings`, `release` (`742 400` bytes).
- [x] Pruebas reales RTX 3060: `--replay-test 720p30 10 2 5 8` (`EXIT=0`, `178` frames, `6,900 s`, `evict_gops=1`, error PTS `0`) y `--replay-test 1080p60 15 2 4 7` (`EXIT=0`, `158` frames, `5,800 s`, `evict_gops=1`, error PTS `0`). Regresiones `--self-test` y `--encode-test` PASS.

## Pendiente

- [ ] Prueba interactiva `--replay-pick` con juego real (15/30/60 s, varios guardados seguidos, historial parcial y completo) y reproducción externa de `clips/clip-*.mp4`.
- [ ] Prueba de estabilidad ≥30 min con búfer lleno y comparativa de FPS/1 % lows jugando (pendientes arrastrados de Fase 02 + Fase 03).
- [ ] Verificar visibilidad privada / `git push origin main` cuando Alberto lo autorice.

## Coordinación
Alberto, Codex y Antigravity · rama `main`. Commit base `a530556`. Sin edición paralela. **No avanzar a Fase 03** hasta completar la comparativa de juego/30 min y autorización explícita de Alberto.
