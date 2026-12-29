# Arquitectura técnica

## Implementado y auditado en fase 01 · 29/12/2026

1. `apps/clipapp/src/main.rs` exige compilación x64/MSVC, valida build, arquitectura nativa y compatibilidad WGC. Sin argumentos no crea sesiones. Inicializa WinRT en STA, conecta `WakeOwner` (con `WakeGuard`) antes de crear `Source`, y coordina las pruebas. Si `source.closed()` ya es `true`, ignora errores concurrentes benignos al detener la sesión.
2. `desktop.rs` crea el HWND propietario y vincula `GraphicsCapturePicker` mediante `IInitializeWithWindow`. La selección asíncrona acepta cancelación (`S_OK`, `E_ABORT` y `HRESULT_FROM_WIN32(ERROR_CANCELLED)`), ignora carreras de `request.Cancel()` y despierta inmediatamente `GetMessageW` mediante `PICK_DONE` (`WM_APP+2`) y `SOURCE_CLOSED` (`WM_APP+3`) usando `WakeOwner` (`Mutex<Option<isize>>` limpiado en `Drop` antes de destruir el HWND). El modo de prueba usa `IGraphicsCaptureItemInterop` solo con su propio HWND. La ventana y la bandeja muestran actividad o pausa (con terminación NUL garantizada en `szTip`). El bucle espera en `GetMessageW` sin busy waiting. Solo el generador sintético cambia texto cada 33 ms.
3. `capture.rs` conserva la suscripción a `Closed` durante las pausas y guarda un `WakeSlot` para despertar al hilo MTA inmediatamente al cerrarse la fuente. Un hilo MTA por sesión espera de forma no bloqueante (`250 ms` en `recv_timeout`) si `item.Size()` es `0×0` (minimizada), crea D3D11 hardware con `D3D11_CREATE_DEVICE_BGRA_SUPPORT`, adapta `IDXGIDevice` a `IDirect3DDevice` y crea un pool WGC libre de afinidad con dos superficies BGRA8. El callback `FrameArrived` solo registra el QPC de llegada mediante `compare_exchange` en un `AtomicI64` y envía un token ZST `()` a `sync_channel(1)` (sin sobrescribir marcas previas ni encolar texturas). El consumidor consume el `AtomicI64` con `swap(0)`, revisa `GetDeviceRemovedReason` tras 1 s sin avisos o ante cualquier error, y retira hasta dos frames por aviso.
4. Por frame válido se comprueba `ContentSize`, se obtiene `SystemRelativeTime` (QPC de composición/VBlank del DWM, que puede adelantarse hasta 1 periodo de refresco), `Surface` y `ID3D11Texture2D`, y se valida `D3D11_TEXTURE2D_DESC` en pila (`DXGI_FORMAT_B8G8R8A8_UNORM` y dimensiones `>= ContentSize`). No hay preview, `Map`, staging, copia a RAM ni asignaciones Rust en el heap por frame. Se sueltan `texture`, `access` y `surface` antes de `frame.Close()`. Un tamaño nulo se descarta; un cambio positivo descarta el frame de transición y ejecuta `Recreate` tras devolverlo. Ante pérdida de dispositivo (`DXGI_ERROR_DEVICE_REMOVED/RESET/HUNG/DRIVER_INTERNAL_ERROR`) se cierran recursos y se reintenta hasta 3 veces (backoff 200/500/1000 ms) para la misma fuente. Al pausar o salir se cierra en orden `session.Close()` → `RemoveFrameArrived()` → `pool.Close()` → `device.Close()`, esperando el hilo.
5. `metrics.rs` lee contadores del proceso en el hilo STA: CPU acumulada e instantánea, memoria privada (`PrivateUsage`), `WorkingSetSize` y `GetProcessHandleCount`. El productor publica una copia `Copy` de `Stats` con `try_lock` (sin bloquear captura) e incluye `tex_size`, `fmt_err`, `resets`, `spur`, rango `QPC-PTS` y `dPTS`. No se formatea texto dentro del ciclo de captura. Ver [[06 Benchmarks]].

### Frontera de integración heredada de fase 01

- Punto exacto: dentro de `inspect()` en `apps/clipapp/src/capture.rs`, justo antes de `drop(texture)`, donde están vivos `texture: ID3D11Texture2D` (validado como `BGRA8` y `>= content_size`), `content: SizeInt32`, `pts: i64` (epoch QPC en unidades de 100 ns) y el `ID3D11Device` propietario.
- Requisito obligatorio antes de compartir `ID3D11DeviceContext` con `ID3D11VideoProcessor` / copias GPU / MFT D3D11-aware: activar `ID3D11Multithread::SetMultithreadProtected(true)` (en Fase 01 no se usa el contexto inmediato).
- Timestamps: conservar `SystemRelativeTime` rebajado al origen de sesión (no sustituirlo por `QueryPerformanceCounter()` de lectura, que añadiría jitter); solo proteger contra regresiones reales (`pts < last_pts`).
- Ninguna operación de codificación o escritura debe ejecutarse dentro del callback `FrameArrived`.

No se han medido copias internas de WGC, asignaciones del controlador ni corrección visual de píxeles. La salida SDR no valida HDR. No se cambia de adaptador automáticamente ni existe fallback CPU. No se ha forzado un TDR real de GPU para ejercitar en vivo la rama de recuperación (solo verificada por revisión y tests unitarios de clasificación HRESULT).

## Fase 02 · Implementación auditada y optimizada · 29/12/2026

`WGC → VideoProcessorBlt directo BGRA→NV12 + Flush → cola acotada NV12 (4) → MFT hardware H.264 → MP4 de prueba → verificación`

1. `capture.rs` mantiene el callback y la recuperación auditados. En `inspect`, solo con configuración de encoder y descriptor válido, se solicita un `Nv12Slot { id, texture }` libre mediante `try_recv` (sin bloquear nunca WGC) y se convierte el área útil directamente a NV12 en un único paso GPU. Se eliminó el búfer intermedio de 3 texturas BGRA (ahorro de `~19,3 MiB` VRAM dedicada, `~21 MiB` RAM privada y `59 %` de tráfico VRAM por frame a 1080p). No se llama a MF ni se escribe disco dentro de un frame WGC.
2. `encoder/mod.rs` gestiona configuración, reloj, conversión directa y ciclo de vida del hilo MTA. `ID3D11Texture2D` cruza el canal de forma segura sin `unsafe impl Send`; todos los objetos `IMFSample`, `IMFDXGIDeviceManager` y `IMFVideoSampleAllocatorEx` permanecen en el hilo `mf-h264`. Tras `VideoProcessorBlt` se ejecuta `context.Flush()` inmediatamente para permitir que WDDM agrupe varias conversiones en un mismo time-slice 3D antes de `Frame.Close()`.
3. `encoder/gpu.rs` activa y comprueba `ID3D11Multithread::SetMultithreadProtected(true)`. El procesador usa `D3D11_VIDEO_USAGE_OPTIMAL_SPEED`, recorte explícito `VideoProcessorSetStreamSourceRect`, salida `DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709` con aspecto conservado, destino par y fondo negro opaco (`VideoProcessorSetOutputBackgroundColor`). Las vistas de entrada (`ID3D11VideoProcessorInputView`) se crean y liberan por frame para no retener ninguna referencia COM sobre superficies WGC tras `Frame.Close()`. Las vistas de salida se cachean (máx. 8) sobre el pool NV12 (`4–8` muestras).
4. `encoder/transform.rs` mantiene `Hardware` con `ICodecAPI` cacheado y `refill_slots()` para mantener hasta `QUEUE_DEPTH = 4` leases NV12 pre-asignados sin romper el seguimiento de `MFVideoSampleAllocatorEx`. En vivo se conservan `PTS = 0` y los frames en cola; solo al llenarse `QUEUE_DEPTH` se evicta el más antiguo no-cero (`descartes_obsoletos`). El orden de `Drop` cierra `_activation` (`ShutdownObject`) en primer lugar mientras los demás objetos COM siguen vivos.
5. `encoder/mp4.rs` verifica orden FIFO, `PTS = DTS`, claves IDR, cabecera SPS/PPS y añade percentiles `p50`/`p95` para latencia total y `ProcessInput→salida`. Los MP4 inspeccionados contienen `avcC` Main Profile (L4.2 1080p60 / L3.1 720p30), `stss` exacto en GOP de 2 s y **carecen de caja `colr`/`ctts`** (aptos para búfer circular sin recodificación en Fase 03).
6. Pausa y cierre detienen WGC y esperan drenaje, finalización y verificación en proceso hijo. Ante un error DXGI recuperable se mantiene la estrategia de hasta 3 reinicios con recursos y segmento nuevos.

### Diagnósticos largos · revisión de a530556

- Duración por segmento de 1 a 3600 s. El hilo MF anuncia que está listo después de preparar las primeras superficies NV12. Los límites son cuatro leases en tránsito, seis mensajes compartidos entre imágenes, evento y fin, 32 entradas MFT pendientes y una muestra comprimida previa para calcular duración. Las colas no dependen de la duración.
- El hilo MF publica contadores mediante `try_lock` y WGC los incluye en su instantánea. La consola informa por segundo en WGC y cada cinco segundos durante la generación sintética. Las medias y máximos son acumulados. Los percentiles usan dos histogramas fijos de 10 001 contadores u32 (paso de 0,1 ms, último intervalo ≥1000 ms).
- MP4 y referencias de presentación se escriben en disco. Un `BufWriter` de 8192 bytes guarda un i64 por PTS en `clips/*.partial.pts.tmp`. Tras `Finalize`, el padre vacía el búfer, rebobina, comprueba los bytes y pasa el archivo como stdin del hijo. Windows lo elimina al cerrar el último handle. La verificación consume una referencia por muestra DXGI y comprueba fin exacto en ambos flujos. No se conserva el vídeo completo ni una tabla de tiempos en memoria de Rust. El índice interno del contenedor y las asignaciones de MF o del controlador quedan fuera de ese límite.
- Salida por tiempo, Esc, X o bandeja en captura interactiva. La publicación espera drenaje, verificación y renombrado. Una pausa divide el diagnóstico en segmentos y restablece el reloj. El cierre puede tardar mientras se decodifica el archivo.

Ver [[09 Decisiones/ADR-004 Encoder H264]]. La aplicación no solicita `Map` ni copias de píxeles a CPU. Quedan fuera de esta afirmación las operaciones internas de Windows y del driver.

## Pipeline previsto después del diagnóstico

WGC (ventana/monitor) → superficies D3D11 → conversión GPU a formato de encoder (p. ej. NV12) → Media Foundation H.264 hardware MFT → packets comprimidos con PTS/DTS/keyframe → buffer circular limitado (tiempo y bytes) → worker de muxing MP4 → publicación local.

WASAPI capture/loopback → timestamp → audio AAC (a validar) → buffer temporal alineado → muxing.

Hotkey Win32 → comando de snapshot → worker de exportación → evento éxito/error → aviso, preview y sonido.

## Límites
- El hilo de captura no espera a escritor de disco o UI. Colas acotadas con política de backpressure y contadores de drops.
- Mantener frames en GPU cuando sea viable; distinguir conversión/copia GPU de transferencias a CPU.
- El encoder hardware y compatibilidad D3D11 se comprueban en ejecución; enumerar MFT y no asumir que existe o acepta texturas.
- Guardar bloques comprimidos. Conservar GOP decodificable y parámetros del codec; usar keyframe anterior al inicio solicitado cuando sea necesario. Mostrar duración real si difiere; intervalo inicial de GOP 2 s configurable.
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
