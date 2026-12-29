# Arquitectura técnica

## Implementado y auditado en fase 01 · 29/12/2026

1. `apps/clipapp/src/main.rs` exige compilación x64/MSVC, valida build, arquitectura nativa y compatibilidad WGC. Sin argumentos no crea sesiones. Inicializa WinRT en STA, conecta `WakeOwner` (con `WakeGuard`) antes de crear `Source`, y coordina las pruebas. Si `source.closed()` ya es `true`, ignora errores concurrentes benignos al detener la sesión.
2. `desktop.rs` crea el HWND propietario y vincula `GraphicsCapturePicker` mediante `IInitializeWithWindow`. La selección asíncrona acepta cancelación (`S_OK`, `E_ABORT` y `HRESULT_FROM_WIN32(ERROR_CANCELLED)`), ignora carreras de `request.Cancel()` y despierta inmediatamente `GetMessageW` mediante `PICK_DONE` (`WM_APP+2`) y `SOURCE_CLOSED` (`WM_APP+3`) usando `WakeOwner` (`Mutex<Option<isize>>` limpiado en `Drop` antes de destruir el HWND). El modo de prueba usa `IGraphicsCaptureItemInterop` solo con su propio HWND. La ventana y la bandeja muestran actividad o pausa (con terminación NUL garantizada en `szTip`). El bucle espera en `GetMessageW` sin busy waiting. Solo el generador sintético cambia texto cada 33 ms.
3. `capture.rs` conserva la suscripción a `Closed` durante las pausas y guarda un `WakeSlot` para despertar al hilo MTA inmediatamente al cerrarse la fuente. Un hilo MTA por sesión espera de forma no bloqueante (`250 ms` en `recv_timeout`) si `item.Size()` es `0×0` (minimizada), crea D3D11 hardware con `D3D11_CREATE_DEVICE_BGRA_SUPPORT`, adapta `IDXGIDevice` a `IDirect3DDevice` y crea un pool WGC libre de afinidad con dos superficies BGRA8. El callback `FrameArrived` solo registra el QPC de llegada mediante `compare_exchange` en un `AtomicI64` y envía un token ZST `()` a `sync_channel(1)` (sin sobrescribir marcas previas ni encolar texturas). El consumidor consume el `AtomicI64` con `swap(0)`, revisa `GetDeviceRemovedReason` tras 1 s sin avisos o ante cualquier error, y retira hasta dos frames por aviso.
4. Por frame válido se comprueba `ContentSize`, se obtiene `SystemRelativeTime` (QPC de composición/VBlank del DWM, que puede adelantarse hasta 1 periodo de refresco), `Surface` y `ID3D11Texture2D`, y se valida `D3D11_TEXTURE2D_DESC` en pila (`DXGI_FORMAT_B8G8R8A8_UNORM` y dimensiones `>= ContentSize`). No hay preview, `Map`, staging, copia a RAM ni asignaciones Rust en el heap por frame. Se sueltan `texture`, `access` y `surface` antes de `frame.Close()`. Un tamaño nulo se descarta; un cambio positivo descarta el frame de transición y ejecuta `Recreate` tras devolverlo. Ante pérdida de dispositivo (`DXGI_ERROR_DEVICE_REMOVED/RESET/HUNG/DRIVER_INTERNAL_ERROR`) se cierran recursos y se reintenta hasta 3 veces (backoff 200/500/1000 ms) para la misma fuente. Al pausar o salir se cierra en orden `session.Close()` → `RemoveFrameArrived()` → `pool.Close()` → `device.Close()`, esperando el hilo.
5. `metrics.rs` lee contadores del proceso en el hilo STA: CPU acumulada e instantánea, memoria privada (`PrivateUsage`), `WorkingSetSize` y `GetProcessHandleCount`. El productor publica una copia `Copy` de `Stats` con `try_lock` (sin bloquear captura) e incluye `tex_size`, `fmt_err`, `resets`, `spur`, rango `QPC-PTS` y `dPTS`. No se formatea texto dentro del ciclo de captura. Ver [[06 Benchmarks]].

### Frontera de integración para Fase 02 (encoder hardware)

- Punto exacto: dentro de `inspect()` en `apps/clipapp/src/capture.rs`, justo antes de `drop(texture)`, donde están vivos `texture: ID3D11Texture2D` (validado como `BGRA8` y `>= content_size`), `content: SizeInt32`, `pts: i64` (epoch QPC en unidades de 100 ns) y el `ID3D11Device` propietario.
- Requisito obligatorio antes de compartir `ID3D11DeviceContext` con `ID3D11VideoProcessor` / copias GPU / MFT D3D11-aware: activar `ID3D11Multithread::SetMultithreadProtected(true)` (en Fase 01 no se usa el contexto inmediato).
- Timestamps: conservar `SystemRelativeTime` rebajado al origen de sesión (no sustituirlo por `QueryPerformanceCounter()` de lectura, que añadiría jitter); solo proteger contra regresiones reales (`pts < last_pts`).
- Ninguna operación de codificación o escritura debe ejecutarse dentro del callback `FrameArrived`.

No se han medido copias internas de WGC, asignaciones del controlador ni corrección visual de píxeles. La salida SDR no valida HDR. No se cambia de adaptador automáticamente ni existe fallback CPU. No se ha forzado un TDR real de GPU para ejercitar en vivo la rama de recuperación (solo verificada por revisión y tests unitarios de clasificación HRESULT).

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
