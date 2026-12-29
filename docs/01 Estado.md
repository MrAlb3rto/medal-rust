# Estado actual

Actualizado: 29/12/2026

**Fase activa** · [[10 Fases/Fase 05 - Audio]] (WASAPI loopback + micrófono opcional apagado por defecto + AAC-LC + multiplexado intercalado). Fase 04 (`Ctrl+Alt+F8` global) validada por Alberto dentro del juego.

## Sesión 10 · Antigravity · main · 29/12/2026

- [x] Alberto confirmó que el atajo global `Ctrl+Alt+F8` funciona dentro del juego.
- [x] `crates/clip-core/src/audio.rs`: `AudioRingBuffer` (`16 MiB`), `snapshot_aligned()` por época QPC común, mezcla estéreo `f32`, conversión `i16` con clamp y resampler lineal.
- [x] `apps/clipapp/src/audio/aac.rs` y `mod.rs`: encoder nativo **AAC Encoder MFT** (`48 kHz` estéreo `192 kbps` LC), captura WASAPI shared-mode (loopback con `--audio`, micrófono opt-in estricto con `--mic`), `--audio-devices` y `--audio-test`.
- [x] `encoder/replay.rs` y `encoder/mod.rs`: multiplexado intercalado vídeo H.264 + audio AAC con `MF_READWRITE_DISABLE_CONVERTERS = 1` (cero recodificación) y verificador `verify_audio_track()`.
- [x] `fmt`, `check`, **`33/33` tests** (`13` en `clip-core`, `20` en `clipapp`), `clippy -- -D warnings`, `release` (`827 904` bytes).
- [x] `--audio-devices` (`8` salidas, `3` micros) y `--audio-test 4` (`EXIT=0`, `118` frames `4,0000 s` vídeo error PTS `0`, `188` bloques `4,0107 s` AAC pico `8656/32767`, **desfase A/V `10,67 ms`**).

## Pendiente

- [ ] Probar `--replay-pick ... --audio` y `--audio --mic` en juego real y confirmar sincronía auditiva.
- [ ] Pendientes de fases previas: loopback por proceso específico, nombres amigables de audio (Fase 07), estabilidad ≥30 min y comparativa FPS/1 % lows.
- [ ] `git push origin main` cuando Alberto lo indique.

## Coordinación
Alberto, Codex y Antigravity · rama `main`. Commit base `a530556`. Sin edición paralela. **No avanzar a Fase 03** hasta completar la comparativa de juego/30 min y autorización explícita de Alberto.
