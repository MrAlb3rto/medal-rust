# Estado actual

Actualizado: 29/12/2026

**Fase activa** · [[10 Fases/Fase 02 - Codificacion]] (auditada y optimizada por Antigravity sobre `fabe3877fba74d67e68c465f1643a35a0e8fab12`). Sin fase 03, sin audio, sin búfer circular ni UI definitiva.

## Situación al cierre

- [x] [[10 Fases/Fase 01 - Captura]] aceptada funcionalmente por Alberto (log parcial `soak-30min.log` de 390,72 s).
- [x] Cuello de botella `60 → 23,4 FPS` **demostrado con evidencia**: `CopySubresourceRegion` tarda `0,029 ms` y `VideoProcessorBlt` `0,007 ms` en GPU; con `PreConvNV12`, NVENC sostiene **`60,2 FPS` (`p50 = 1,38 ms`)** con `RustClient.exe` al `99 %` GPU y PCIe Gen 3 ×1. La caída provenía de la espera serializada (~`31–41 ms`) en la cola 3D de WDDM tras `RustClient.exe` (más `serein.exe` en Video Encode), **no** de NVENC, Media Foundation ni PCIe.
- [x] Pipeline optimizado a **conversión directa GPU `BGRA → NV12`** con `D3D11_VIDEO_USAGE_OPTIMAL_SPEED`, `Flush()`, cola acotada de `4` slots NV12 (`QUEUE_DEPTH = 4`, sin `unsafe impl Send`, sin copias BGRA intermedias) y fondo negro explícito en letterboxing.
- [x] Mejoras medidas bajo GPU saturada (`96–99 %`): **VRAM dedicada −30,6 % (`63,14` → `43,82 MiB`), GPU 3D −69,9 % (`0,638 %` → `0,192 %`), RAM privada −15,3 % (`139,15` → `117,89 MiB`), `1080p30` `23,4` → `29,8 FPS` (+27,4 %), `1080p60` `23,4` → `30,8 FPS` (+31,6 %)**.
- [x] Auditoría COM/unsafe/`PTS`/`DTS`/`IDR`/`SPS`/`PPS`/MP4 completada: `avcC` Main Profile (`L4.2`/`L3.1`), sin caja `ctts` (`PTS = DTS`), `stss` exacto en GOP de 2 s (CFR y VFR).
- [x] `fmt`, `check`, `16/16` tests, `clippy -- -D warnings`, `release` (`615 424` bytes), `--encode-fixture` ×4, `--encode-test` ×5, `measure-gpu.ps1`, `--self-test`, `--encode-window` y `--encode-external` todos **PASS**.

## Pendiente antes de cerrar Fase 02 / iniciar Fase 03

- [ ] Comparativa con un videojuego real (sin ClipApp, solo WGC y WGC + H.264: FPS medios y 1 % lows) y prueba de estabilidad de codificación ≥30 min.
- [ ] Repetir benchmark de `1080p60` sin procesos externos saturando la GPU (`RustClient.exe`/`serein.exe`) para confirmar `60 FPS` sostenidos en el nuevo pipeline directo.
- [ ] Inspección visual de fidelidad de color en reproductor independiente y valorar añadir metadatos `colr` (`nclx` BT.709) en MP4.
- [ ] Verificar el enlace PCIe observado en Gen 3 ×1 (hardware/ranura) sin modificar ajustes desde la app, y confirmar privacidad del remoto `origin` (`https://github.com/MrAlb3rto/medal-rust.git`) antes de hacer `git push` (`gh` CLI no disponible).

## Coordinación
Alberto, Codex y Antigravity · rama `main`. Commit base `fabe387`. Sin edición paralela. **No avanzar a Fase 03** hasta completar la comparativa de juego/30 min y autorización explícita de Alberto.
