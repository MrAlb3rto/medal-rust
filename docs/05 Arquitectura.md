# Arquitectura técnica

## Implementado en fase 01 · 29/12/2026

1. `apps/clipapp/src/main.rs` exige compilación x64/MSVC, valida build, arquitectura nativa y compatibilidad WGC. Sin argumentos no crea sesiones. Inicializa WinRT en STA y coordina las pruebas.
2. `desktop.rs` crea el HWND propietario y vincula `GraphicsCapturePicker` mediante `IInitializeWithWindow`. La selección asíncrona permite cancelar. El modo de prueba usa `IGraphicsCaptureItemInterop` solo con su propio HWND. La ventana y la bandeja muestran actividad o pausa. El bucle espera en `GetMessageW`. Solo el generador sintético cambia texto cada 33 ms.
3. `capture.rs` conserva la suscripción a `Closed` durante las pausas. Un hilo MTA por sesión crea D3D11 hardware con BGRA, adapta IDXGIDevice a IDirect3DDevice y crea un pool WGC libre de afinidad con dos superficies BGRA8. El callback `FrameArrived` solo intenta depositar un instante en `sync_channel(1)`. Si está lleno, queda el aviso anterior. El consumidor espera bloqueado, revisa el dispositivo tras un segundo sin avisos y retira hasta dos frames por aviso.
4. Por frame válido se obtiene el PTS, la superficie y la referencia tipada `ID3D11Texture2D`. No hay preview, Map, staging, copia a RAM ni asignación explícita de un búfer Rust por frame. Se sueltan las referencias antes de `Close`. Un tamaño nulo se descarta, un cambio positivo descarta el frame de transición y ejecuta `Recreate` tras devolverlo. Al pausar o salir se señala parada, se despierta al consumidor, se retira el callback y se cierran sesión, pool y dispositivo. El controlador espera la finalización del hilo. Reanudar crea recursos nuevos para el mismo elemento.
5. `metrics.rs` lee contadores del proceso en el hilo del diagnóstico. El productor publica una copia pequeña de los acumulados con `try_lock`. Si el lector está ocupado se salta la publicación intermedia y se garantiza una copia final al terminar. No se formatea texto dentro del ciclo de captura. Ver [[06 Benchmarks]].

No se han medido copias internas de WGC, asignaciones del controlador ni corrección visual de píxeles. La salida SDR no valida HDR. No se cambia de adaptador ni se restablece el dispositivo automáticamente. Un fallo de D3D11 o WGC finaliza el diagnóstico con error y requiere volver a elegir la fuente.

## Pipeline previsto (por validar en fases 01–03)

WGC (ventana/monitor) → superficies D3D11 → conversión GPU a formato de encoder (p. ej. NV12) → Media Foundation H.264 hardware MFT → packets comprimidos con PTS/DTS/keyframe → buffer circular limitado (tiempo y bytes) → worker de muxing MP4 → publicación local.

WASAPI capture/loopback → timestamp → audio AAC (a validar) → buffer temporal alineado → muxing.

Hotkey Win32 → comando de snapshot → worker de exportación → evento éxito/error → aviso, preview y sonido.

## Límites
- El hilo de captura no espera a escritor de disco o UI. Colas acotadas con política de backpressure y contadores de drops.
- Mantener frames en GPU cuando sea viable; distinguir conversión/copia GPU de transferencias a CPU.
- El encoder hardware y compatibilidad D3D11 se comprueban en ejecución; enumerar MFT y no asumir que existe o acepta texturas.
- Guardar bloques comprimidos. Conservar GOP decodificable y parámetros del codec; usar keyframe anterior al inicio solicitado cuando sea necesario. Mostrar duración real si difiere; objetivo inicial de GOP ~1 s sujeto a validación.
- Snapshot a coste acotado: compartir referencias a paquetes inmutables, limitar exportaciones simultáneas. Rebobinar timestamps y alinear audio en el muxer; escribir y cerrar antes de confirmar.
- Detectar pérdida de dispositivo, cambio de tamaño, cierre y cambio de fuente; no mezclar streams incompatibles en un mismo clip.
- No activar fallback CPU automáticamente en equipos lentos: ofrecer preset más bajo o modo compatible/medido.

## Presupuesto orientativo, no medición
60 s × 10 Mbps / 8 = 75 MB decimales (solo vídeo comprimido medio).
Audio, picos VBR, GOP adicional, snapshots y contenedores aumentan el consumo. Propuesta inicial: 128 MiB de presupuesto de paquetes para ese preset, límites por tiempo y bytes y aviso si hay menos historial disponible. No almacenar cuadros crudos durante toda la ventana. Si la duración deseada excede el presupuesto, valorar reducir bitrate o spool opcional en disco.

## Arquitectura inicial del repositorio
- apps/clipapp: composición y lifecycle de Windows.
- crates/clip-core: tipos compartidos, reglas y pruebas unitarias.
- Separar capture/encoder/replay/mux/audio/windows-shell/ui en módulos o crates cuando se implementen; mantener interfaces pequeñas.
- Config persistente: TOML/estructura validada, valores por defecto, escritura atómica.
- Diagnóstico local: logging limitado, no telemetría. No registrar información personal de fuentes.

## Referencias oficiales
- WGC CreateForWindow: https://learn.microsoft.com/windows/win32/api/windows.graphics.capture.interop/nf-windows-graphics-capture-interop-igraphicscaptureiteminterop-createforwindow
- D3D11-aware MFT: https://learn.microsoft.com/windows/win32/medfound/mf-sa-d3d11-aware
- WASAPI por aplicación: https://learn.microsoft.com/en-us/samples/microsoft/windows-classic-samples/applicationloopbackaudio-sample/
