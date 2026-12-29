# Estado actual

Actualizado: 29/12/2026

**Fase activa** · [[10 Fases/Fase 02 - Codificacion]] (auditada y optimizada por Antigravity sobre `fabe3877fba74d67e68c465f1643a35a0e8fab12`). Sin fase 03, sin audio, sin búfer circular ni UI definitiva.

## Sesión 7 · Codex · main · 29/12/2026

Base limpia `a530556`. Script GPU corregido y validado 5/5 en PowerShell 7 y una vez más en 5.1. `--encode-pick` admite 1–3600 s. Tiempo y latencias con RAM acotada en Rust. Ver [[06 Benchmarks]] para diferencias por carga.

- [x] Alberto confirma PCIe 3.0 ×16, Spotify correcto, 30 s de juego visualmente correctos y 420/420 a 1080p60 y 210/210 a 720p30, sin descartes ni errores PTS.
- [x] API de GitHub verificada para `MrAlb3rto/medal-rust`, privado, permiso de escritura, `main` en `a530556` antes del hito.
- [x] Calidad de la revisión, 21/21 tests, fmt, check, Clippy estricto y release de 617 472 bytes.

## Evidencia previa de Antigravity en a530556

- [x] [[10 Fases/Fase 01 - Captura]] aceptada funcionalmente por Alberto (log parcial `soak-30min.log` de 390,72 s).
- [x] Cuello de botella `60 → 23,4 FPS` **demostrado con evidencia**: `CopySubresourceRegion` tarda `0,029 ms` y `VideoProcessorBlt` `0,007 ms` en GPU; con `PreConvNV12`, NVENC sostiene **`60,2 FPS` (`p50 = 1,38 ms`)** con `RustClient.exe` al `99 %` GPU y PCIe Gen 3 ×1. La caída provenía de la espera serializada (~`31–41 ms`) en la cola 3D de WDDM tras `RustClient.exe` (más `serein.exe` en Video Encode), **no** de NVENC, Media Foundation ni PCIe.
- [x] Pipeline optimizado a **conversión directa GPU `BGRA → NV12`** con `D3D11_VIDEO_USAGE_OPTIMAL_SPEED`, `Flush()`, cola acotada de `4` slots NV12 (`QUEUE_DEPTH = 4`, sin `unsafe impl Send`, sin copias BGRA intermedias) y fondo negro explícito en letterboxing.
- [x] Mejoras medidas bajo GPU saturada (`96–99 %`): **VRAM dedicada −30,6 % (`63,14` → `43,82 MiB`), GPU 3D −69,9 % (`0,638 %` → `0,192 %`), RAM privada −15,3 % (`139,15` → `117,89 MiB`), `1080p30` `23,4` → `29,8 FPS` (+27,4 %), `1080p60` `23,4` → `30,8 FPS` (+31,6 %)**.
- [x] Auditoría COM/unsafe/`PTS`/`DTS`/`IDR`/`SPS`/`PPS`/MP4 completada: `avcC` Main Profile (`L4.2`/`L3.1`), sin caja `ctts` (`PTS = DTS`), `stss` exacto en GOP de 2 s (CFR y VFR).
- [x] `fmt`, `check`, `16/16` tests, `clippy -- -D warnings`, `release` (`615 424` bytes), `--encode-fixture` ×4, `--encode-test` ×5, `measure-gpu.ps1`, `--self-test`, `--encode-window` y `--encode-external` todos **PASS**.

## Pendiente antes de cerrar Fase 02 / iniciar Fase 03

- [ ] Comparativa con un videojuego real (sin ClipApp, solo WGC y WGC + H.264: FPS medios y 1 % lows) y prueba de estabilidad de codificación ≥30 min.
- [ ] Inspección visual de fidelidad de color en reproductor independiente y valorar añadir metadatos `colr` (`nclx` BT.709) en MP4.
- [ ] Contrastar la lectura NVIDIA-SMI Gen 3 ×1 bajo carga con el ×16 confirmado por el usuario, sin atribuir las pérdidas a PCIe.

## Coordinación
Alberto, Codex y Antigravity · rama `main`. Commit base `a530556`. Sin edición paralela. **No avanzar a Fase 03** hasta completar la comparativa de juego/30 min y autorización explícita de Alberto.
