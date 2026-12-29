# Benchmarks y rendimiento

## Referencia local · 29/12/2026

Windows 11 Pro x64 26H2, compilación 26300.10251. AMD Ryzen 5 5600X (6 núcleos, 12 hilos), dos módulos con 32 GiB instalados en total. NVIDIA GeForce RTX 3060, 12 288 MiB de VRAM, controlador 621.47 (32.0.16.2147). CIM informó 1920 × 1080 y 179 Hz. Se consultaron CIM, registro de Windows y nvidia-smi. La ventana de prueba es menor que la pantalla.

### Autoprueba WGC con fuente propia

Build release de 318 976 bytes, Rust 1.101.0. Ejecutar `cargo build --release --locked` y `.\scripts\measure-gpu.ps1` en PowerShell 7 (probado en 7.7.0). Este script inicia `clipapp.exe --self-test` y muestrea contadores Windows del PID. Sin PowerShell 7 o sin contadores GPU se puede ejecutar solo el binario. El texto de la ventana cambia con temporizador de 33 ms. No se fuerza una tasa de entrega.

Última lectura activa de cada sesión en la pasada de las 13:07, hora local. Se incluyen creación del dispositivo, ventana de prueba, bandeja y consola. El reinicio excluye el intervalo de pausa.

| Sesión | Tiempo | Tamaño WGC | Frames válidos | FPS recibidos | Descartes propios | CPU proceso | Privada / WS (MiB) | Aviso a lectura media / máx. (ms) |
|---|---:|---|---:|---:|---:|---:|---:|---:|
| Inicial | 4,98 s | 626×353 → 786×443 | 119 | 23,87 | 1 | 0,60 % | 52,77 / 52,22 | 0,012 / 0,017 |
| Reanudada | 3,01 s | 786×443 | 76 | 25,27 | 0 | 0,65 % | 52,96 / 53,27 | 0,013 / 0,039 |

- Se obtuvo `PASS` tras pausa, reinicio y cierre. Sin retrocesos de PTS observados. El descarte fue la transición de tamaño. No se infieren pérdidas internas de WGC a partir de avisos agrupados ni de los Hz del monitor.
- FPS y CPU son acumulados desde el inicio de cada sesión. La CPU se calcula con tiempos kernel + usuario divididos por tiempo de pared y 12 procesadores lógicos. En la primera lectura a 0,96 s fue 2,84 %. Privada es PrivateUsage y WS es WorkingSetSize, lecturas puntuales que no se suman.
- Latencia local entre callback FrameArrived y primera extracción exitosa por aviso, 120 y 76 muestras. No mide la ruta pantalla a vídeo. El desfase medio QPC de lectura menos SystemRelativeTime fue −2,527 y −2,702 ms. Hubo 117 y 75 PTS adelantados. Conservar su signo evita sesgar la muestra. La causa del adelanto queda sin determinar.
- Get-Counter, tres muestras separadas por aproximadamente 1 s. Memoria GPU dedicada 9,86 / 11,67 / 11,67 MiB y compartida 0,86 MiB en las tres. Los motores atribuidos al PID marcaron 0,0000 %. La resolución y atribución por proceso impiden deducir coste total de GPU, compositor o copias internas.
- En otra pasada se invalidó una muestra de Get-Counter aunque el binario terminó con PASS. El script ahora avisa y excluye contadores inválidos, y falla si faltan lecturas válidas de motor o memoria. La última ejecución dio tres muestras sin avisos. Los nombres de contador pueden variar entre instalaciones.

Esta prueba corta acredita el funcionamiento del prototipo. Quedan sin medir impacto en juegos, FPS de referencia, captura a pantalla completa, HDR, asignaciones internas, fugas prolongadas y comportamiento en otros equipos.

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
