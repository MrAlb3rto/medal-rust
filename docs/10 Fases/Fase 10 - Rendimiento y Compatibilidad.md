# Fase 10 — Rendimiento y compatibilidad

29/12/2026 · Matriz de benchmarks por preset y `--replay-test` ejecutados sobre el binario `release` (`1 071 104` bytes) con **GPU al 99 %** (`RTX 3060`, driver `621.47`, PCIe Gen 3 ×1, VRAM `5714 MiB`). Incluye corrección del crash `RefCell` en biblioteca y selector nativo de carpeta (`Examinar...`).

## Correcciones incluidas en esta sesión

- **Crash al clicar clip sin portada (`apps/clipapp/src/library_ui.rs`):** causa raíz confirmada: `reload_list()` y `on_selection_changed()` mantenían `LIB_STATE.borrow_mut()` durante llamadas síncronas Win32 (`SetWindowTextW`, `SendMessageW`) y `MFCreateSourceReaderFromURL`, que pueden despachar `WM_CTLCOLOR*`/`WM_PAINT` reentrantes que llaman a `LIB_STATE.borrow()`, disparando un pánico dentro de `extern "system"`. Corregido desacoplando todas las lecturas/escrituras de `RefCell` fuera de las llamadas Win32/MF, añadiendo `catch_unwind` al decodificar miniaturas y mostrando `"Sin portada"` cuando el clip no devuelve frame.
- **Selector nativo de carpeta (`apps/clipapp/src/config.rs`, `ui.rs`):** botón **`Examinar...`** con `IFileOpenDialog` (`FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR`); guarda automáticamente en `config.toml` y refresca la biblioteca si está abierta.
- **Test de robustez (`apps/clipapp/src/encoder/thumb.rs`):** `downscale_rejects_short_or_zero_stride_buffers`.

## Resultados reales por preset (GPU 3D al 99 %)

| Preset | Entrada → Salida | FPS real | Descartes cola | CPU | RAM privada / WS | Handles | Latencia total (p50 / p95 / max) | Error PTS |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `720p30` · 5 Mbps | 150 → **150** | **30,000** | **0** | **0,16 %** | `97,55 / 64,95 MiB` | `581` | `15,60 / 26,80 / 28,77 ms` | **0** |
| `720p60` · 8 Mbps | 300 → 211 | 41,41 | 89 | 0,34 % | `99,16 / 65,51 MiB` | `582` | `116,90 / 128,10 / 139,16 ms` | **0** |
| `1080p30` · 10 Mbps | 150 → **150** | **30,000** | **0** | **0,08 %** | `116,45 / 64,86 MiB` | `577` | `16,00 / 27,60 / 29,25 ms` | **0** |
| `1080p60` · 15 Mbps | 300 → 202 | 39,64 | 98 | 0,34 % | `118,48 / 65,73 MiB` | `582` | `119,50 / 129,10 / 147,32 ms` | **0** |

### Replay `1080p60` (15 Mbps, GOP 2 s, clip 5 s, run 8 s, GPU 99 %)

- `EXIT=0`, `327` frames codificados, `evict_gops=1` (`80` pkts liberados limpiamente).
- Snapshot exportado: `285` frames (`6,883 s`, `1 295 726` bytes, `export=1,04 s` incluyendo verificación MP4 en proceso hijo y miniatura real).
- `CPU=0,50 %`, `privada=212,61 MiB` (incluye búfer y verificación), `handles=690`, **`Error máximo PTS = 0 × 100ns`**, `DTS inferidos = 0`.

## Recomendación para equipos modestos / GPU saturada

- Con la GPU al `99 %` de carga 3D, **`1080p30` y `720p30` mantienen el 100 % de los fotogramas con 0 descartes, 16 ms p50 y <0,2 % de CPU**. No se reduce la calidad en silencio: el usuario elige preset explícitamente en la ventana de ajustes.
- En reposo / oculto en bandeja: **`2,95 MiB` privados** y `0` temporizadores activos.
- Biblioteca abierta (68 clips, miniatura real): **`6,94 MiB` privados**.

## Pendiente real antes de cerrar Fase 10

- [ ] Prueba de estabilidad continua **≥30 min** jugando con `--ui` + audio + varios clips guardados.
- [ ] Comparativa controlada A/B/C de **FPS medios y 1 % lows** del juego (sin ClipApp vs bandeja vs capturando).
- [ ] Validación en **GPU AMD e Intel** (actualmente solo probado en NVIDIA GeForce RTX 3060) y recuperación física ante TDR real.
