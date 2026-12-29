# Benchmarks y rendimiento

## Referencia local · 29/12/2026

Windows 11 Pro x64 26H2, compilación 26300.10251. AMD Ryzen 5 5600X (6 núcleos, 12 hilos), dos módulos con 32 GiB instalados en total. NVIDIA GeForce RTX 3060, 12 288 MiB de VRAM, controlador 621.47 (32.0.16.2147). **Dos monitores** `\\.\DISPLAY1` (primario) y `\\.\DISPLAY2`, ambos `1920 × 1080 @ 180 Hz` según `EnumDisplaySettings` (CIM redondeó a 179 Hz). `QueryPerformanceFrequency` = `10 000 000 Hz`. `DwmGetCompositionTimingInfo` (`cbSize=292`, `hr=0`) devolvió `rateRefresh=10000000/55555 (180,002 Hz)` y `qpcRefreshPeriod=55555 (5,5555 ms)`. La ventana de prueba es menor que la pantalla.

### Causa demostrada del desfase de timestamps (`QPC - PTS`)

En las ejecuciones anteriores se observaron valores medios de `QPC - PTS` negativos (`−2,527 ms`, `−2,702 ms`, `−1,362 ms`) y `adelantados` altos. Al medir `DwmGetCompositionTimingInfo`, `qpcVBlank` y `qpcCompose` aparecen por delante del QPC actual (`+4,867 ms` en la lectura puntual). En ejecución real con `metrics.rs` ampliado, **todos los valores mínimos y máximos de `dPTS_ms` fueron múltiplos exactos de `5,5555 ms` (`1/180 Hz`)**: `16,67`, `50,00`, `55,56`, `61,11` y `66,67 ms`, y el valor mínimo de `QPC - PTS` fue `−4,80 ms` (dentro de 1 VBlank de `5,5555 ms`). **Conclusión:** `Direct3D11CaptureFrame.SystemRelativeTime` es el timestamp QPC de presentación/composición programado por DWM para el VBlank objetivo; no es un error de conversión ni deriva de reloj.

### Comparativa antes y después de la auditoría · Autoprueba WGC con fuente propia

| Versión | Binario (bytes) | Sesión | Tiempo | Frames | FPS | Descartes | CPU acum. (inst.) | Privada / WS (MiB) | Handles | Aviso→lectura media / máx. (ms) | `QPC-PTS_ms` | `dPTS_ms` |
|---|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| **Antes** (`ae18adc`, 13:07) | 318 976 | Inicial | 4,98 s | 119 | 23,87 | 1 | 0,60 % | 52,77 / 52,22 | n/m | 0,012 / 0,017 | −2,527 | n/m |
| **Antes** (`ae18adc`, 13:07) | 318 976 | Reanudada | 3,01 s | 76 | 25,27 | 0 | 0,65 % | 52,96 / 53,27 | n/m | 0,013 / 0,039 | −2,702 | n/m |
| **Antes** (`ae18adc`, 13:17) | 318 976 | Inicial | 4,97 s | 157 | 31,62 | 1 | 0,71 % | 52,26 / 48,39 | n/m | 0,014 / 0,079 | −1,362 | n/m |
| **Antes** (`ae18adc`, 13:17) | 318 976 | Reanudada | 3,01 s | 109 | 36,16 | 0 | 0,78 % | 52,91 / 49,70 | n/m | 0,015 / 0,248 | −1,276 | n/m |
| **Después** (`measure-gpu.ps1`) | 324 608 | Inicial | 4,96 s | 133 | 26,83 | 1 | 0,58 % (0,00 %) | 52,43 / 48,32 | 421 | 0,013 / 0,036 | 0,047 [−4,10..8,77] | 34,72 [16,66..66,66] |
| **Después** (`measure-gpu.ps1`) | 324 608 | Reanudada | 3,00 s | 91 | 30,33 | 0 | 0,69 % (0,00 %) | 52,65 / 49,29 | 421 | 0,015 / 0,111 | 0,171 [−4,51..5,35] | 29,94 [16,67..55,56] |
| **Después** (repetición 1) | 324 608 | Reanudada | 3,00 s | 89 | 29,66 | 0 | 0,69 % (0,00 %) | 53,52 / 49,56 | 421 | 0,012 / 0,023 | −2,333 [−4,44..2,63] | 31,06 [16,67..55,55] |
| **Después** (repetición 2) | 324 608 | Inicial | 4,96 s | 140 | 28,20 | 1 | 0,66 % (0,00 %) | 51,63 / 48,44 | 421 | 0,014 / 0,196 | −2,639 [−4,80..4,59] | 33,25 [16,67..66,67] |
| **Después** (repetición 2) | 324 608 | Reanudada | 3,00 s | 72 | 24,01 | 0 | 0,78 % (0,13 %) | 53,08 / 49,49 | 421 | 0,013 / 0,044 | −1,592 [−4,61..3,33] | 38,50 [16,67..61,11] |
| **Después** (repetición 3) | 324 608 | Inicial | 4,97 s | 117 | 23,56 | 1 | 0,52 % (0,00 %) | 51,25 / 48,47 | 421 | 0,012 / 0,028 | −1,391 [−4,51..3,49] | 39,80 [16,67..55,56] |

- En **todas** las pasadas posteriores: `PASS`, `fmt_err=0`, `resets=0`, `spur=0`, `retrocesos=0`, `handles=421` constantes y `tex` igual al tamaño de contenido (`626×353` → `786×443`). El único descarte corresponde a la transición de tamaño.
- `measure-gpu.ps1` (ejecutado en Windows PowerShell 5.1 tras corregir `[double]::IsFinite`) registró 3 muestras separadas por ~1 s:
  - Captura activa (13:21:08.733 y 13:21:09.740): VRAM dedicada **11,67 MiB**, compartida **0,86 MiB**, motores atribuidos al PID **0,0000 %**.
  - Durante pausa (13:21:10.743, tras `Pausa. Sesión liberada.`): VRAM dedicada bajó a **2,31 MiB** y compartida a **0,00 MiB**, confirmando liberación real del pool y superficies D3D11. Los contadores de motor marcaron estado `3221228486` (`PDH_INVALID_DATA`) por desaparición de instancias durante el teardown y fueron excluidos correctamente con advertencia.
- La CPU instantánea tras la creación del dispositivo cayó a `0,00 %`–`0,13 %` (sobre 12 hilos lógicos). Privada `51,25–53,52 MiB`, WS `48,32–49,56 MiB`.

Esta prueba corta acredita el funcionamiento y limpieza básica del prototipo auditado. Quedan **sin medir** captura a `1920×1080 ≥60 FPS` con contenido dinámico, aplicaciones externas vía `--pick`, monitores completos, impacto en videojuegos, HDR, asignaciones internas del controlador, fugas durante ≥30 minutos y otros equipos.

## Fase 01 · Validación de Alberto y análisis del registro

Alberto confirma 10 pruebas funcionales superadas, incluido juego sin tirones apreciables y 30 min estables. El archivo local ignorado `soak-30min.log` contiene 391 líneas, cabecera y 390 lecturas. Una única secuencia de tiempos de 0,04 a 390,72 s (6 min 30,72 s desde arranque). No contiene 1800 s de evidencia. Se excluyó solo la fila inicial de 0×0 para los rangos de memoria y handles.

- Última lectura a 1920×1080, 22 518 frames, 57,63 FPS medios, CPU acumulada 0,09 %, memoria privada 51,07 MiB, WS 48,95 MiB, 416 handles. Durante 389 lecturas con imagen, privada 50,84–51,08 MiB, WS 48,43–48,95 MiB y 416–431 handles.
- Cero descartes propios, cambios, errores de formato, resets y retrocesos. Dos avisos espurios. Aviso → lectura media 0,014 ms y máxima 25,792 ms. dPTS medio 17,34 ms y máximo 155,57 ms. No se puede concluir que no hubiera pérdidas internas o que los FPS del juego se mantuvieran.
- Sin mediciones de VRAM prolongada, deltas de FPS del juego, 1 % lows, TDR real o de las operaciones internas del driver. El registro corresponde al motor de captura, sin encoder.

## Fase 02 · RTX 3060 · 29/12/2026

### Verificación de formato, sin sincronización con tiempo de pared

`clipapp.exe --encode-fixture PRESET 15 2 3` en release. Cada archivo se reabrió con Media Foundation y se decodificó entero a NV12 DXGI. En los cuatro se verificaron tamaño, H.264, SPS/PPS, PTS de origen cero estrictamente crecientes, DTS explícito igual al PTS y EOS. Error máximo de PTS respecto a la entrada de 0 ticks. Sin descartes ni necesidad de inferir DTS.

| Preset | Frames | Duración | FPS del MP4 | Claves (índices) |
|---|---:|---:|---:|---|
| 720p30 | 90 | 3,000 s | 30 | 0, 60 |
| 720p60 | 180 | 3,000 s | 60 | 0, 120 |
| 1080p30 | 90 | 3,000 s | 30 | 0, 60 |
| 1080p60 | 180 | 3,000 s | 60 | 0, 120 |

Con `--encode-test 720p30 5 1 3` se verificó además el cambio a 5 Mbps solicitados, 90/90, claves 0, 30 y 60, duración 3 s. Los Mbps son el objetivo configurado y negociado. El contenido sintético se comprime de manera variable.

### Tiempo real · patrón GPU 1080p60, 15 Mbps, GOP 2 s

`.\scripts\measure-gpu.ps1 -Preset 1080p60`, PID 12836, muestras del 29/12/2026 de 13:50:49 a 13:50:53. Ventana de generación de 7,000 s, 420 entradas, 420 salidas, cero descartes, 59,98 FPS de pared incluido drenaje y MP4 de 7,000 s a 60/1. Claves 0, 120, 240 y 360. 1 851 172 bytes H.264. Archivo local `clips/diagnostic-1080p60-1798548647470131400.mp4`.

| Medida | Resultado |
|---|---|
| CPU del proceso de generación y codificación sobre 12 hilos | 0,19 % acumulada |
| Memoria privada / WS / handles antes de drenar | 137,04 MiB / 68,74 MiB / 586 |
| Video Encode por PID, cinco muestras (%) | 7,2368 · 7,1244 · 7,2372 · 7,2214 · 7,2491 |
| 3D por PID, cinco muestras (%) | 0,8073 · 0,7967 · 0,8109 · 0,8077 · 0,8066 |
| Memoria GPU dedicada / compartida por PID | 63,14 / 11,20 MiB en las cinco |
| Admisión previa a copia → salida H.264 media / máx. | 3,764 / 7,101 ms |
| Retorno de ProcessInput → salida media / máx. | 3,391 / 4,492 ms |

No hay WGC en este patrón. El muestreo de proceso excluye inicio del MFT, drenaje y verificador separado. No se midió el máximo de memoria del conjunto de procesos. La serie de Video Encode positiva respalda el uso real de hardware. No se midió el uso global simultáneo de esta pasada.

### Variación con la carga

`nvidia-smi dmon -s pucet -c 4` sin ClipApp mostró SM 99, 99, 99 y 94 %, encoder 0 %. El enlace consultado fue PCIe Gen 3 ×1 con máximo ×16. Es una observación, no un diagnóstico de la causa. No se cerraron aplicaciones ni se cambiaron prioridades o ajustes del sistema.

Repetición `--encode-test PRESET 15 2 5` en serie. La GPU global marcó 99 % antes y después del lote. No se muestreó de forma continua en cada fila. Todos los MP4 duraron 5 s, tres claves y error máximo PTS cero. Los descartes corresponden a frames obsoletos sustituidos por otros más recientes, sin agotar cola ni allocator. Datos de la compilación final.

| Preset | Entrada → salida | Descartes | FPS del MP4 | CPU | Privada / WS MiB | Latencia total media / máx. ms |
|---|---:|---:|---:|---:|---:|---:|
| 720p30 | 150 → 149 | 1 | 29,80 | 0,10 % | 106,14 / 68,70 | 13,483 / 71,578 |
| 720p60 | 300 → 159 | 141 | 31,80 | 0,21 % | 107,69 / 69,32 | 37,284 / 69,788 |
| 1080p30 | 150 → 117 | 33 | 23,40 | 0,31 % | 134,87 / 68,97 | 57,525 / 76,911 |
| 1080p60 | 300 → 117 | 183 | 23,40 | 0,26 % | 137,17 / 68,34 | 52,705 / 86,600 |

En desarrollo se observaron 211/420 y 120,541 ms de latencia media con cola FIFO, luego 218/420 y 39,703 ms tras sustituir pendientes obsoletos. La carga no estuvo controlada entre pasadas. No se atribuye toda la diferencia a ese cambio. No se certifican 60 FPS sostenidos bajo carga.

### WGC + H.264 · compilación final

- `--self-test` sin encoder, PASS. `--encode-window`, PASS con 626×353 → 786×443 y salida fija 1920×1080. Inicial 120 entradas válidas, 5 obsoletos, 115 decodificados en 4,3888 s. Un descarte de transición WGC adicional. Reanudada 67 entradas, 1 obsoleto y 66 decodificados en 2,6055 s. Error PTS máximo 0,0161 / 0,0162 ms. Privada en última muestra 106,05 / 107,08 MiB. En una versión anterior con verificación en el mismo proceso se observaron hasta 221,54 MiB al reanudar. Las dos sesiones breves no demuestran ausencia de fugas.
- `--encode-external` con una aplicación WinForms de prueba en proceso distinto, cierre detectado y PASS. 770×464 → 1280×720, 107 entradas, 7 descartes de cadencia, 100 decodificados en 4,4388 s, 22,529 FPS, error PTS máx. 0,0333 ms. CPU acumulada 1,07 %, privada 95,73 MiB y WS 76,25 MiB en última lectura de ClipApp. Archivo `clips/diagnostic-720p30-1798548749539112900.mp4`.
- Ni la prueba de ventana ni la de patrón cuantifican el impacto de codificar un juego real. No se evaluó visualmente la fidelidad de color o movimiento en un reproductor independiente.

### Auditoría y optimización Fase 02 (Antigravity) · GPU saturada · 29/12/2026

**Diagnóstico del cuello de botella (`RustClient.exe` PID 12620 al `95–99 %` SM / `76–99 %` 3D + `serein.exe` PID 18900 en Video Encode + PCIe Gen 3 ×1, HAGS ausente, plan Alto rendimiento):**

| Experimento aislado (`1080p60`, 15 Mbps) | Resultado | `ProcessInput→Out` (avg / p50 / p95 / max) |
|---|---|---|
| `D3D11_QUERY_TIMESTAMP` (n=20) | `CopySubresourceRegion = 0,029 ms`, `VideoProcessorBlt = 0,007 ms` | Espera de reloj en cola 3D WDDM: **`31,703 / 33,829 ms`** |
| `MODE A: Copy+Blit+MF (p=0)` | 120/120 (`41,1 FPS`) | `22,83 / 32,93 / 41,21 / 44,26 ms` |
| `MODE B: BlitOnly+MF (p=0)` | 120/120 (`26,7 FPS`) | `37,15 / 39,61 / 43,08 / 44,19 ms` |
| `MODE C: PreConvNV12+MF (p=0)` | **120/120 (`60,2 FPS`)** | **`1,94 / 1,38 / 4,38 / 21,20 ms`** |
| `MODE D: BlitOnly+MF (p=-7)` | 120/120 (`28,6 FPS`) | `34,58 / 36,12 / 43,80 / 54,69 ms` |
| `MODE E: BlitOnly+MF (p=+1)` | 120/120 (`27,2 FPS`) | `36,52 / 37,64 / 43,00 / 54,47 ms` |
| `PIPE F1: d=1 normal` | 80/180, `drop=99` (`26,7 FPS`) | e2e `58,5 / p95=75,3 ms`, mft `36,9 / p95=43,1 ms` |
| `PIPE F2: d=3 normal` | 148/180, `drop=30` (`49,0 FPS`) | e2e `51,7 / p95=70,9 ms`, mft `19,6 / p95=41,8 ms` |
| `PIPE F3: d=3 OPT_SPEED` | 148/180, `drop=29` (`49,6 FPS`) | e2e `53,5 / p95=78,2 ms`, mft `19,7 / p95=40,3 ms` |
| `PIPE F4: d=3 OPT_SPEED+Flush` | **176/180, `drop=2` (`59,0 FPS`)** | **e2e `25,6 / p95=42,4 ms`, mft `15,6 / p95=40,3 ms`** |

**Conclusión:** el cuello de botella era el **99,89 % de espera en la cola 3D de WDDM** al ejecutar `VideoProcessorBlt` de forma serializada tras `RustClient.exe`, **no** NVENC (`~1,38 ms p50` a `60,2 FPS`), **no** Media Foundation y **no** PCIe Gen 3 ×1. No procede migrar a NVENC directo ni elevar prioridad GPU.

**Comparativa antes (`fabe387`) vs después (NV12 directo + `OPTIMAL_SPEED` + `Flush` + `QUEUE_DEPTH=4`), ambos bajo `96–99 %` GPU:**

| Prueba (`measure-gpu.ps1 -Preset 1080p60`, 7 s) | Antes (`fabe387`, `enc=6%`) | Después (`enc=19%`) | Mejora |
|---|---:|---:|---:|
| GPU 3D (PID clipapp) | `0,638 %` | **`0,192 %`** | **−69,9 %** |
| VRAM dedicada (PID clipapp) | `63,14 MiB` | **`43,82 MiB`** | **−19,32 MiB (−30,6 %)** |
| VRAM compartida (PID clipapp) | `11,20 MiB` | `11,72 MiB` | `+0,52 MiB` |
| RAM privada / WS | `139,15 / 65,09 MiB` | **`117,89 / 65,38 MiB`** | **−21,26 MiB (−15,3 %)** |
| FPS salida (420 entradas) | `232` (`33,14 FPS`) | **`241` (`34,51 FPS`)** | `+1,37 FPS` (con `serein` enc `19 %` vs `6 %`) |
| `ProcessInput→salida` avg / max | `29,832 / 42,493 ms` | **`28,870 / 44,736 ms`** (`p50=37,38, p95=41,51`) | `−0,96 ms` |
| Video Encode (PID clipapp) | `3,98 %` | `3,76 %` | equivalente |

| Preset (`--encode-test 15 2 5`, GPU `99 %`) | Antes FPS (`fabe387`) | Después FPS | Antes Privada | Después Privada | `latencia_ms` media/p50/p95/max (después) | `ProcessInput→Out` media/p50/p95/max (después) |
|---|---:|---:|---:|---:|---|---|
| `720p30` | `149` (`29,80`) | `147` (`29,40`) | `106,14 MiB` | **`97,52 MiB`** | `81,2 / 71,5 / 171,2 / 191,4` | `28,8 / 37,5 / 40,7 / 42,3` |
| `720p60` | `159` (`31,80`) | **`173` (`34,60`)** | `107,69 MiB` | **`98,26 MiB`** | `120,9 / 148,2 / 187,0 / 189,8` | `27,9 / 36,5 / 40,0 / 42,8` |
| `1080p30` | `117` (`23,40`) | **`149` (`29,80`)** | `134,87 MiB` | **`117,35 MiB`** | `81,9 / 74,9 / 158,6 / 187,6` | `31,6 / 37,0 / 41,2 / 44,3` |
| `1080p60` | `117` (`23,40`) | **`154` (`30,80`)** | `137,17 MiB` | **`117,17 MiB`** | `149,4 / 173,3 / 191,0 / 252,8` | `33,2 / 38,0 / 41,2 / 120,1` |

- **Pruebas adicionales post-optimización:**
  - `--encode-fixture` ×4 (`720p30`, `720p60`, `1080p30`, `1080p60`): todos `90/90` o `180/180`, `3,0000 s`, error PTS **`0`**, claves exactas `[0, 60]` / `[0, 120]`, `blit_flush = 19,3–35,4 ms`.
  - `--encode-test 720p30 5 1 3`: `90/90`, `3,0000 s`, claves `[0, 30, 60]`, error PTS `0`.
  - `--self-test`: `PASS`, `handles=464` constantes.
  - `--encode-window` (`626×353 → 786×443 → 1080p60`): `PASS`, `0` descartes de cola/obsoletos, `latencia_ms 22,1/22,8/40,1/40,8`, `privada=110,54 MiB`, `handles=639`, error PTS `0,0164 ms`.
  - `--encode-external` (WinForms `770×464 → 720p30`): `PASS`, `0` descartes de cola/obsoletos, `latencia_ms 21,6/21,5/40,3/54,2`, `privada=93,46 MiB`, `WS=72,16 MiB`, `CPU=0,95 %`, `handles=635`, error PTS `0,0331 ms`.
- **Nota de latencia:** con `QUEUE_DEPTH = 4` y GPU saturada por debajo de 60 FPS reales, la cola absorbe hasta 4 frames (`~120–149 ms` e2e en `60 FPS`). Evaluar `QUEUE_DEPTH = 2–3` o política de descarte adaptativo en Fase 03/10 según se priorice throughput frente a latencia de codificación.
- **Nota de pruebas pendientes:** `1080p60` con GPU despejada, juego real (sin/con captura/con encoder y 1 % lows), estabilidad de codificación ≥30 min y verificación visual de color en reproductor independiente siguen pendientes.

## Corrección de diagnósticos · Codex sobre a530556 · 29/12/2026

### Evidencia manual comunicada por Alberto

Alberto confirma que la RTX 3060 funciona en PCIe 3.0 ×16. Informa de una grabación externa correcta de Spotify y de 30 s de videojuego real visualmente correctos. Son observaciones del usuario. No se midieron aquí FPS del juego, 1 % lows, consumo de GPU simultáneo ni fidelidad de color.

| Prueba sintética | Salida / entrada | CPU | RAM privada | Latencia media comunicada | Descartes | Errores PTS |
|---|---:|---:|---:|---:|---:|---:|
| 1080p60 | 420/420 | 0,50 % | 116,02 MiB | 3,244 ms | 0 | 0 |
| 720p30 | 210/210 | 0,07 % | 96,64 MiB | 1,781 ms | 0 | 0 |

### Reproducción del acceso denegado

Con `$PWD` y `[Environment]::CurrentDirectory` en la raíz, el comando directo y el script original en PS 7 y 5.1 funcionaron. Dejando `$PWD` en el proyecto y heredando `C:\Program Files` como directorio del proceso, el script original falló tras SPS/PPS, HRESULT 0x80004005, error 5 y salida 1. Se reprodujo sin elevación. Control con el nuevo diagnóstico, sin PDH ni redirecciones adicionales, `Crear directorio de clips 'C:\Program Files\clips'`, 0x80070005. La misma consola lanzó correctamente el ejecutable directo. La operación fallida era `std::fs::create_dir_all` antes de abrir cualquier archivo del segmento. La ruta protegida es la de la reproducción controlada, no se conoce la ruta original de la consola del usuario.

### Cinco ejecuciones consecutivas corregidas

`.\scripts\measure-gpu.ps1 -Preset 1080p60` en PowerShell 7.7.0 con directorio .NET protegido. 15 Mbps objetivo, GOP 2 s, tiempo real 7 s. 5/5 con salida 0, MP4 decodificado completamente, error PTS 0 y cinco muestras PDH válidas de cada contador por PID. Los 420 frames de entrada de cada pasada se reparten entre salida y cola. Sin descartes de cadencia ni de obsoletos.

| PID | Salida | Cola | FPS MP4 | CPU | Privada MiB | Latencia media entrada → salida ms |
|---|---:|---:|---:|---:|---:|---:|
| 25800 | 177 | 243 | 25,286 | 0,13 % | 116,75 | 188,950 |
| 18592 | 176 | 244 | 25,143 | 0,09 % | 118,45 | 191,977 |
| 18132 | 201 | 219 | 28,714 | 0,20 % | 117,65 | 160,257 |
| 5548 | 184 | 236 | 26,348 | 0,30 % | 116,41 | 179,286 |
| 2956 | 175 | 245 | 25,120 | 0,26 % | 115,57 | 190,857 |

- 25 lecturas por contador. Video Encode 2,8757–4,2624 % (media 3,1484 %), 3D 0,1445–0,2113 % (media 0,1589 %), dedicada 43,82 MiB y compartida 11,69–11,72 MiB. Una sexta pasada en Windows PowerShell 5.1 también terminó correctamente, PID 3652, 190/420 y error PTS 0.
- `nvidia-smi` antes y después del lote de cinco, GPU global 99 % y 97 %, encoder global 20 % en ambas, enlace actual Gen 3 ×1 en ambas. Difiere del ×16 comunicado por Alberto. Son lecturas en momentos distintos, sin atribuirles causalidad ni cambiar configuración. Tampoco se verificó la carga global durante cada frame.
- El comando directo en la comprobación de permisos generó 194/420 con error PTS cero. Los descartes también aparecen fuera del script. Se valida el funcionamiento de la medición, queda pendiente el rendimiento sostenido en juego.

### Comprobación de memoria y verificador

- Desarrollo, `--encode-test 1080p60 15 2 150` y `target/phase2-150s.log`. 9000 entradas, 4045 salidas, 4955 descartes de cola, 150,0000 s, 26,967 FPS, error PTS 0. 75 claves, latencia media total 173,565 ms y MFT 36,777 ms. MP4 de 18 983 175 bytes. No se cargó íntegro en un vector. El temporal de PTS ocupa 32 360 bytes para esos frames y se eliminó al cerrar.
- Generación y encoder, 30 muestras. Privada 117,73 MiB a 5 s, 119,45 a 30 s, 119,82 a 60 s, 120,02 a 120 s y 120,03 al finalizar. Rango de 60 s a fin 119,79–120,03 MiB. Handles 590–597. CPU acumulada final 0,12 %, WS 71,76 MiB. Hijo verificador 182,77 MiB privados a 5,394 y 5,720 s, 608 handles. No se midió el máximo combinado de ambos procesos.
- Los histogramas ocupan 80 008 bytes de contadores en total. Prueba automatizada de 216 000 PTS (3600 s a 60 FPS) en 1 728 000 bytes **en disco**, escritura y lectura secuenciales y eliminación comprobadas. Es una prueba de metadatos. La estabilidad de 30 o 60 minutos de vídeo y el comportamiento del índice interno de MF con MP4 grandes quedan por medir.

### Cierre anticipado con captura real de ventana de prueba

`--encode-window 720p30 5 2 3600`, release final. `WM_CLOSE` enviado a los 75 s al HWND de diagnóstico comprobado por PID, misma salida que X. Fuente sintética WGC 626×353, 1942 entradas, 180 descartes de cadencia, 0 de cola y 0 obsoletos. Sin resets, errores de formato, retrocesos ni descartes WGC. Se drenó y verificó `clips/diagnostic-720p30-1798551217191866100.mp4`, salida 0. 1762 fotogramas decodificados, 74,4373 s, 23,671 FPS, 37 claves, desviación máxima PTS de 0,0332 ms. Latencia total media 21,662 ms, MFT 20,182 ms. RAM privada a 9,95 / 29,96 / 59,96 / 75 s, 93,35 / 93,46 / 93,60 / 93,68 MiB. CPU acumulada final 0,22 %, WS 76,70 MiB, 640 handles. Verificador independiente 140,11 MiB privados a 1,697 s. Registro local `target/phase2-stop.log`. No hubo interacción con aplicaciones personales.

## Fase 03 · Búfer circular y exportación sin recodificar · 29/12/2026

Pruebas reales en RTX 3060 (`--replay-test`, patrón GPU en tiempo real → MFT H.264 → `ReplayBuffer` 128 MiB → snapshot en vivo → exportador asíncrono sin recodificar → verificación completa por decodificación en proceso hijo):

| Prueba | Entrada / Salida | Buffer final (evicción) | Clip exportado (`truncado=false`) | Error PTS | CPU / Privada / WS / Handles | Tiempo export (+ decode) |
|---|---|---|---|---:|---|---:|
| `720p30 10M GOP=2s clip=5s run=8s` | `240` / `211` (`29` cola) | `158` pkts, `3` keys, `3,55 MiB`, `5,97 s` (`evict_gops=1`, `53` pkts) | `178` frames, `6,900 s`, `4 182 122 B` | `0` | `0,24 %` / `101,89` / `69,41 MiB` / `570` | `859 ms` |
| `1080p60 15M GOP=2s clip=4s run=7s` | `420` / `190` (`230` cola) | `133` pkts, `3` keys, `0,60 MiB`, `4,97 s` (`evict_gops=1`, `57` pkts) | `158` frames, `5,800 s`, `734 838 B` | `0` | `0,26 %` / `119,77` / `67,13 MiB` / `573` | `797 ms` |

*Nota:* en la prueba de 1080p60 continuaban activos los procesos de carga externa (de ahí los descartes de cola). La exportación se completó sin bloquear el hilo de codificación y los clips se publicaron únicamente tras decodificación completa hasta EOS. Pendiente medir `--replay-pick` en juego real y ≥30 min con búfer lleno.

## Fase 05 · Audio WASAPI + AAC-LC y sincronía A/V · 29/12/2026

- `--audio-test 4` en RTX 3060 (`720p30` 8 Mbps + AAC-LC `48 kHz` estéreo `192 kbps` 440/554 Hz en reloj QPC común, multiplexado intercalado sin recodificar):
  - Vídeo: `118/120` frames (`4,0000 s`), `Error máximo PTS = 0 × 100ns`, `2,46 MiB` en búfer.
  - Audio: `188` paquetes AAC → PCM (`4,0107 s`), pico `8656/32767`, `EOS=true`.
  - **Desfase A/V total: `10,67 ms`** (≈ medio bloque AAC de `21,33 ms`).
  - MP4 generado: `clips/clip-720p30-4s-1798553571158532400.mp4` (`2 676 883` bytes).
  - *Nota:* prueba sintética QPC; falta medir sincronía real en juego con `--audio` y `--mic`.

### Matriz de presets y replay · Fase 10 · 29/12/2026

Binario `release` (`1 071 104` bytes) en **RTX 3060**, driver `621.47`, **GPU 3D al 99 %**, VRAM `5714 MiB`, PCIe Gen 3 ×1. Todos con `EXIT=0`, `Error máximo PTS = 0 × 100ns` y `DTS inferidos = 0`.

| Prueba | Entrada → Salida | FPS real | Descartes | CPU | Privada / WS | Handles | e2e p50 / p95 / max |
|---|---:|---:|---:|---:|---:|---:|---:|
| `--encode-test 720p30 5 2 5` | 150 → **150** | **30,000** | **0** | **0,16 %** | `97,55 / 64,95 MiB` | `581` | `15,60 / 26,80 / 28,77 ms` |
| `--encode-test 720p60 8 2 5` | 300 → 211 | 41,41 | 89 | 0,34 % | `99,16 / 65,51 MiB` | `582` | `116,90 / 128,10 / 139,16 ms` |
| `--encode-test 1080p30 10 2 5` | 150 → **150** | **30,000** | **0** | **0,08 %** | `116,45 / 64,86 MiB` | `577` | `16,00 / 27,60 / 29,25 ms` |
| `--encode-test 1080p60 15 2 5` | 300 → 202 | 39,64 | 98 | 0,34 % | `118,48 / 65,73 MiB` | `582` | `119,50 / 129,10 / 147,32 ms` |
| `--replay-test 1080p60 15 2 5 8` | 285 exportados | 41,40 | — | 0,50 % | `212,61 / 153,63 MiB` | `690` | export `1,04 s` (`evict_gops=1`) |

UI en reposo/oculta en bandeja: `2,95 MiB` privados (`0` temporizadores). Biblioteca abierta (68 clips + miniatura real): `6,94 MiB` privados.

## Objetivos para pruebas posteriores

Los objetivos son provisionalmente <3% CPU y <3% pérdida de FPS durante captura hardware, y memoria de proceso <150 MiB en preset 1080p60/30 s; no son resultados ni promesas. La memoria depende directamente del bitrate y la duración.

## Protocolo reproducible
1. Registrar Windows build, CPU/RAM/GPU, driver, resolución, refresco, preset y juego/escena.
2. Usar build release; calentar juego y repetir misma escena al menos 3 veces, 120 s por pasada.
3. Baseline sin aplicación. Repetir con app en bandeja sin capturar, captura activa, guardado de clip y varias exportaciones. Mantener entorno comparable.
4. Medir FPS medio y 1% lows, frametime, CPU proceso/sistema, memoria privada/working set, GPU 3D y video encode, dropped frames, A/V sync, latencia hotkey→archivo/aviso, bytes escritos.
5. Probar 720p30, 1080p30, 1080p60 y duraciones 15/30/60; observar buffer lleno y crecimiento durante 30 min.
6. Repetir al menos NVIDIA, AMD e Intel si hay equipos; registrar fallback real y no comparar resultados de hardware diferente como si fueran iguales.

| Fecha | Equipo | Preset | Baseline FPS | Captura FPS | % diferencia | CPU | RAM privada | GPU 3D/encode | Drops | Guardado |
|---|---|---|---|---|---|---|---|---|---|---|
| Pendiente | — | — | — | — | — | — | — | — | — | — |

Pérdida relativa de FPS = (baseline - captura) / baseline × 100.
