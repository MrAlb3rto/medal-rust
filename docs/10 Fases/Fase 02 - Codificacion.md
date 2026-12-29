# Fase 02 — Codificación por hardware

29/12/2026 · Auditada y optimizada (conversión directa GPU `BGRA → NV12`, `OPTIMAL_SPEED`, `Flush()`, `QUEUE_DEPTH = 4`). Alberto validó visualmente Spotify y 30 s de juego. Pendientes estabilidad de 30 min y comparativa del juego. Fase 03 sin iniciar.

## Entregables

- [x] Conservar auditoría 32d2a55, registrar las 10 validaciones de Alberto y analizar el log parcial.
- [x] Enumeración exclusiva de hardware, MFT NVIDIA real, negociación H.264 Main con administrador DXGI y superficies NV12. Sin fallback CPU.
- [x] Conversión directa GPU `BGRA → NV12` con `D3D11_VIDEO_USAGE_OPTIMAL_SPEED`, `Flush()`, fondo negro explícito y pool NV12 de 4–8 (eliminado búfer BGRA intermedio de 3 texturas).
- [x] Presets 720p30/60 y 1080p30/60, bitrate y claves configurables. Presentación WGC normalizada. Limitación explícita de orden PTS/DTS (`ctts` ausente).
- [x] MP4 de diagnóstico, inspector de cajas (`avcC`/`stss`/`stts`/`tkhd`/`mdhd`), verificador de decodificación completa en otro proceso, `--encode-window` y `--encode-external` PASS.
- [x] Diagnóstico aislado del cuello de botella (`D3D11_QUERY_TIMESTAMP` + `MODE A–E` + `PIPE F1–F4`) y comparativa antes/después en [[06 Benchmarks]].
- [x] Auditoría COM, `unsafe`, `Drop` order, percentiles `p50`/`p95` y validación de que NVENC vía MF no justifica migrar a NVENC SDK directo.
- [x] Resolución del directorio de trabajo para `measure-gpu.ps1`. 5/5 pasadas 1080p60 con contadores PDH y verificación MP4 en PS 7.7.0. Confirmación adicional en Windows PowerShell 5.1. Resultados y descartes en [[06 Benchmarks]].
- [x] Duración de hasta una hora, temporal PTS de lectura secuencial, histogramas acotados, informe periódico de recursos y cierre anticipado a los 75 s verificado. Ensayo sintético de 150 s. Sin certificar aún 30 min continuos.
- [x] Alberto confirma grabaciones de Spotify y juego, 420/420 a 1080p60 y 210/210 a 720p30 sintéticos. Ver [[06 Benchmarks]].

## Reproducción desde la raíz en PowerShell

```powershell
cargo build --release --locked
$exe = '.\target\release\clipapp.exe'
& $exe --encoders
foreach ($preset in '720p30','720p60','1080p30','1080p60') {
    & $exe --encode-fixture $preset 15 2 3
    & $exe --encode-test $preset 15 2 5
}
& $exe --encode-test 720p30 5 1 3
.\scripts\measure-gpu.ps1 -Preset 1080p60
& $exe --self-test
& $exe --encode-window
& $exe --encode-external
```

`--encode-fixture` genera sin reloj de pared y puede esperar. `--encode-test` intenta alimentar a la cadencia solicitada. `--encode-window` usa la fuente propia y `--encode-external` inicia una prueba WinForms con HWND verificado por PID. Los MP4 se guardan en `clips/`, excluido de Git. `--self-test` y `--pick` conservan la semántica de fase 01 sin grabación.

Para pruebas manuales de codificación con consentimiento, ejecutar `.\target\release\clipapp.exe --encode-pick 1080p60 15 2 10`. Elegir una fuente autorizada. Espacio o clic izquierdo pausa y cierra el archivo. Reanudar abre un segmento nuevo. Esc, X o clic derecho finalizan. El selector puede cancelarse. Si no se producen frames válidos, el diagnóstico falla explícitamente. La validación y el drenaje pueden retrasar la respuesta al cerrar.

## Diagnóstico largo y cierre anticipado · 29/12/2026

`--encode-pick`, `--encode-window` con opciones, `--encode-fixture` y `--encode-test` admiten 1–3600 s. Sin opciones `--encode-window` mantiene la prueba breve automática. Para repetir 30 minutos en tiempo real, compilar en release, abrir PowerShell en la raíz y ejecutar **una** de las dos variantes.

```powershell
$exe = '.\target\release\clipapp.exe'
# Fuente de prueba propia animada, sin selector
& $exe --encode-window 1080p60 15 2 1800 > .\target\soak-ventana.log 2> .\target\soak-ventana.err.log
$LASTEXITCODE
# O bien seleccionar la ventana autorizada del juego
& $exe --encode-pick 1080p60 15 2 1800 > .\target\soak-juego.log 2> .\target\soak-juego.err.log
$LASTEXITCODE
```

1. Reservar espacio de disco con margen. A 15 Mbps constantes serían unos 3,38 GB por 30 min, 6,75 GB por hora, además del contenedor. El bitrate real puede variar. Cambiar los nombres de log para conservar las repeticiones.
2. Mantener la fuente dinámica. No pausar para la medición continua. La fuente sintética WGC se anima aproximadamente cada 33 ms y no sirve para demostrar 60 FPS. Las estadísticas H264 son acumuladas por segmento, con latencias medias de entrada a salida y desde ProcessInput. Separar descartes de cadencia, cola, obsoletos y WGC.
3. Para cortar antes, tras recibir imágenes usar Esc con el diagnóstico enfocado, X de esa ventana o clic derecho en bandeja. Esperar `MP4 verificado` y salida 0. Evitar Ctrl+C, matar el proceso o cerrar la consola durante drenaje y verificación. Si no se capturó imagen válida, no hay MP4 que conservar. Pausar finaliza el segmento y reanudar inicia otro con duración independiente.
4. Revisar los dos logs, tiempo cubierto, frames, FPS, PTS, CPU, memoria privada, WS, handles y latencias al minuto 1, 5, 10, 20 y 30. Comparar tendencia tras calentamiento. Verificar los picos del hijo por separado. Registrar memoria dedicada y motores 3D/Video Encode por PID con los contadores de rendimiento de Windows. `measure-gpu.ps1` lanza su propio ensayo corto, no mide el proceso de juego existente.
5. Contrastar el recuento final con la decodificación hasta EOS. Revisar formato, errores, resets y PTS (tolerancia del verificador 1 ms), y reproducir principio, centro y final. Conservar evidencia de cualquier interrupción y la duración efectivamente alcanzada.

## Comparativa de FPS jugando

Con el mismo juego, repetición o recorrido, misma resolución, ajustes, límite de FPS y carga externa, calentar y medir tres rondas de 120 s. Alternar el orden de A/B/C por ronda. A, juego solo. B, `--pick`. C, `--encode-pick 1080p60 15 2 180`. Usar en B y C la misma ventana y ubicar los 120 s completamente dentro de la sesión, antes del drenaje. No introducir hooks ni modificar ajustes de Windows.

Usar los tiempos de presentación del **juego** de su benchmark o una traza de rendimiento autorizada. Calcular FPS medios como 1000 dividido por la media de frametimes en ms, y 1 % low como 1000 dividido por la media del 1 % de tiempos más lentos. Registrar método, p95/p99, mediana de las tres pasadas y pérdida relativa `100 × (A − B) / A` y `100 × (A − C) / A`. No deducirlos de los FPS del MP4. Si el benchmark no da frametimes ni 1 % lows, dejar ese dato pendiente.

## Lista para la auditoría

- [x] Revisar propiedad COM, ciclos de eventos, errores al detener/drenar y compatibilidad de controles opcionales (`Drop` order `_activation` primero, sin `unsafe impl Send`, `B=0` sigue rechazado tras negociación). Simulación de MFT ausente/incompatible aún pendiente.
- [ ] Repetir `--encode-pick` con ambos monitores y juego real. Comparar sin aplicación, WGC solo y WGC + H.264 con la misma escena. Tres pasadas de 120 s y estabilidad de codificación durante 30 min. Medir frametime, 1 % lows, temperatura, RAM privada, VRAM, handles y pérdida interna observable.
- [x] Alberto confirma PCIe 3.0 ×16 y 420/420 en 1080p60 sintético. Discrepancia con NVIDIA-SMI documentada en [[06 Benchmarks]].
- [ ] Confirmar recuperación ante pérdida real de GPU si ocurre, probar 20 ciclos y fuentes minimizadas. No forzar un TDR sobre este escritorio.
- [ ] Verificar visualmente barras, aspecto y colores SDR en otro reproductor (añadir caja `colr` BT.709 en Fase 03) y probar equipos AMD, Intel o híbridos. HDR y B-frames con reordenación no admitidos en esta fase.

Consultar [[05 Arquitectura]] y [[09 Decisiones/ADR-004 Encoder H264]]. Sin audio, historial circular, hotkeys globales, interfaz final ni biblioteca.
