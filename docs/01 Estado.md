# Estado actual

Actualizado: 29/12/2026

**Fase activa** · [[10 Fases/Fase 10 - Rendimiento y Compatibilidad]] (benchmarks reales por preset y replay con GPU al 99 % + fix crash `RefCell` en biblioteca + selector nativo de carpeta `Examinar...`). Fase 09 validada por Alberto.

## Sesión 15 · Antigravity · main · 29/12/2026

- [x] Alberto confirmó que la galería va bien y pidió: (1) poder elegir carpeta de clips y (2) evitar crash al clicar clips sin portada. También autorizó pasar a Fase 10.
- [x] **Fix crash `library_ui.rs`:** eliminada reentrada `RefCell` (`borrow_mut` mantenido durante `SetWindowTextW`/`SendMessageW`/`MFCreateSourceReaderFromURL`), añadido `catch_unwind` y etiqueta `"Sin portada"`.
- [x] **Test `thumb.rs`:** `downscale_rejects_short_or_zero_stride_buffers`.
- [x] **Selector de carpeta nativo (`config.rs`, `ui.rs`):** `pick_folder()` con `IFileOpenDialog` (`FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR`) y botón **`Examinar...`** (guarda en `config.toml` y refresca biblioteca).
- [x] Cero dependencias externas y cero features nuevas en `Cargo.toml`.
- [x] `fmt`, `check`, **`51/51` tests** (`28` en `clip-core`, `23` en `clipapp`), `clippy -- -D warnings`, `release` (**`1 071 104` bytes**).
- [x] **Benchmarks Fase 10 (RTX 3060, GPU 99 %, PCIe 3.0 ×1):**
  - `720p30`: `150/150` (**0 drops**), `CPU 0,16 %`, `97,55 MiB`, `p50 15,60 ms`, `PTS err 0`.
  - `720p60`: `211/300` (`89` drops), `CPU 0,34 %`, `99,16 MiB`, `p50 116,90 ms`, `PTS err 0`.
  - `1080p30`: `150/150` (**0 drops**), `CPU 0,08 %`, `116,45 MiB`, `p50 16,00 ms`, `PTS err 0`.
  - `1080p60`: `202/300` (`98` drops), `CPU 0,34 %`, `118,48 MiB`, `p50 119,50 ms`, `PTS err 0`.
  - `--replay-test 1080p60 15 2 5 8`: `285` frames exportados (`6,883 s`, `1,04 s`), `CPU 0,50 %`, `evict_gops=1`, `PTS err 0`.

## Pendiente

- [ ] Probar manualmente botón **`Examinar...`** y clicar clips sin portada en `--ui` / `--library`.
- [ ] Estabilidad ≥30 min en juego real, comparativa A/B/C FPS y 1 % lows, GPUs AMD/Intel y TDR físico.

## Coordinación
Alberto, Codex y Antigravity · rama `main`. Sin edición paralela. **No avanzar a Fase 11** hasta confirmación de Alberto.
