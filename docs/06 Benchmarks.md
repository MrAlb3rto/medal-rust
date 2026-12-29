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
