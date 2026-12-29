# Fase 03 — Búfer circular y exportación MP4

29/12/2026 · Implementación inicial y validación sintética local completadas. **Pendiente prueba interactiva con juego real (`--replay-pick`) y prueba de estabilidad ≥30 min.** Fase 04 (atajos globales) sin iniciar.

## Autorización y cierre parcial de Fase 02

Alberto confirmó 2 minutos de grabación real en Fase 02 sin incidencias y autorizó iniciar Fase 03. Los criterios de 30 minutos de codificación continua y la comparativa de FPS/1 % lows en juego quedan registrados como pendientes en [[10 Fases/Fase 02 - Codificacion]].

## Entregables implementados

- [x] Búfer circular acotado por tiempo y bytes en `crates/clip-core/src/replay.rs` (puro Rust, cero dependencias externas, presupuesto por defecto **128 MiB**, duración `1–600 s` — incluye `15`, `30`, `60` s y personalizada).
- [x] Invariantes garantizadas: primer paquete siempre keyframe (IDR), `PTS` estrictamente creciente, `DTS == PTS`, expulsión por GOP completo, `total_bytes <= max_bytes`, limpieza automática al cambiar SPS/PPS/resolución/FPS/pausa/reanudar (`StreamConfig`).
- [x] Snapshots de coste mínimo (`Arc<[u8]>` compartidos sin copiar payloads), indicador `truncated` cuando el historial es menor al solicitado y `origin_pts` para rebobinar a `0`.
- [x] `ReplaySink` en `apps/clipapp/src/encoder/replay.rs`: guarda paquetes comprimidos en RAM sin escritura a disco durante la captura y retiene 1 paquete para calcular la duración VFR exacta.
- [x] `ReplayExporter` en `apps/clipapp/src/encoder/replay.rs`: trabajador asíncrono dedicado (`mp4-export`) con cola acotada (`MAX_PENDING_EXPORTS = 2`). Escribe a `clips/clip-*.partial.mp4` usando `IMFSinkWriter` con `MF_READWRITE_DISABLE_CONVERTERS = 1` (**cero recodificación**), verifica mediante decodificación completa en proceso hijo y solo entonces publica `.mp4`.
- [x] Modos `--replay-test` y `--replay-pick` en `apps/clipapp/src/main.rs` (`S` o `F8` enfocado guarda los últimos `clip_s` mientras continúa la captura; `Espacio` pausa y reinicia el segmento; `Esc`/`X`/clic derecho espera las exportaciones pendientes y sale limpiamente).
- [x] 7 pruebas unitarias en `clip-core` (total workspace **27/27**), `fmt`, `check`, `clippy -- -D warnings`, `release` (`742 400` bytes).
- [x] Pruebas reales RTX 3060: `--replay-test 720p30 10 2 5 8` (`EXIT=0`, `178` frames, `6,900 s`, `evict_gops=1`, error PTS `0`, `export=859 ms`) y `--replay-test 1080p60 15 2 4 7` (`EXIT=0`, `158` frames, `5,800 s`, `evict_gops=1`, error PTS `0`, `export=797 ms`).

## Cómo probar manualmente con un juego

```powershell
# Guardar los últimos 30 s en RAM (128 MiB máx.), 1080p60, 15 Mbps, GOP 2 s
.\target\release\clipapp.exe --replay-pick 1080p60 15 2 30
```

- Con la ventana de diagnóstico enfocada, pulsa **`S`** o **`F8`** para guardar un clip de los últimos 30 s sin detener la captura. *(Atajo global en segundo plano corresponde a Fase 04.)*
- Pulsa **`Espacio`** (o clic izquierdo en bandeja) para pausar/reanudar (limpia el búfer para no mezclar segmentos).
- Pulsa **`Esc`**, **`X`** o clic derecho en bandeja para finalizar limpiamente.
- Los archivos verificados se guardan en `clips/clip-*.mp4` (excluidos de Git).

## Pendiente antes de cerrar Fase 03

- [ ] Prueba interactiva `--replay-pick` con juego real (15 s, 30 s, 60 s y múltiples guardados consecutivos, incluidos `truncado=true` y `truncado=false`).
- [ ] Verificar reproducción de `clips/clip-*.mp4` en reproductor externo y confirmar que pausar/reanudar o redimensionar nunca mezcla segmentos.
- [ ] Prueba de estabilidad con búfer lleno (presupuesto de 128 MiB alcanzado y expulsión continua de GOPs) durante ≥30 min.
- [ ] Medir impacto del guardado en segundo plano sobre FPS/frametime del juego (en Fase 04 se añadirá el atajo global real).
