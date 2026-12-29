# ADR-004 — Codificación H.264 por hardware

Decisión para la fase 02 · 29/12/2026 · Auditada y optimizada por Antigravity sobre `fabe387`.

## Elección

Media Foundation mediante `windows` 0.101.0 ya bloqueado. Se habilitan MediaFoundation, Com_StructuredStorage, Ole y Variant para COM, controles ICodecAPI y VARIANT. Sin dependencias Cargo ni paquetes externos adicionales. Se mantienen los términos MIT OR Apache-2.0 y el mantenimiento de los bindings de Microsoft. El ejecutable release pasó de 324 608 bytes (Fase 01) a 607 232 (`fabe387`) y **`615 424` bytes** tras la optimización directa a NV12. La prueba externa opcional utiliza Windows PowerShell y WinForms del equipo.

**¿Por qué NO migrar a NVENC SDK directo?** El experimento aislado con `D3D11_QUERY_TIMESTAMP` y `MODE C (PreConvNV12)` demostró que NVENC vía Media Foundation alcanza **`60,2 FPS` (`p50 = 1,38 ms`)** incluso con la GPU saturada al `99 %` por `RustClient.exe` y enlace PCIe Gen 3 ×1. La caída provenía exclusivamente de esperar en la cola 3D de WDDM antes de la conversión `BGRA → NV12`. Migrar a NVENC SDK añadiría dependencia de proveedor, complejidad ABI y mantenimiento sin resolver la contención de la cola 3D.

Se usa `MFTEnumEx` exclusivamente con `MFT_ENUM_FLAG_HARDWARE` y H.264. La selección prueba el primer candidato que acepta el contrato asíncrono, D3D11, manager, NV12, controles y tipo H.264. Se informa de los rechazos. Se evita delegar la selección de encoder al sink writer. El sistema observado solo expuso NVIDIA H.264 Encoder MFT. No se incorpora FFmpeg, software alternativo ni SDK de proveedor. El contrato Backend separa la entrada D3D11 de la implementación de MF. AMD, Intel, equipos híbridos y backends nativos siguen sin probar.

## Costes y comportamiento

- **Conversión directa GPU `BGRA → NV12` (sin copia BGRA intermedia):** `VideoProcessorBlt` (`D3D11_VIDEO_USAGE_OPTIMAL_SPEED`, `VideoProcessorSetStreamSourceRect` y fondo negro opaco para letterboxing) escribe directamente en superficies NV12 del `MFVideoSampleAllocatorEx` (`4–8` muestras) y ejecuta `Flush()` antes de `Frame.Close()`. Las vistas de entrada se crean y liberan por frame para no retener superficies WGC. Frente al diseño anterior de 3 texturas BGRA, reduce **VRAM dedicada −30,6 %**, **GPU 3D −69,9 %** y **RAM privada −15,3 %** a 1080p.
- **Propiedad de hilos sin `unsafe impl Send`:** `Nv12Slot { id, texture }` solo mueve el `ID3D11Texture2D` (`Send`); todos los objetos `IMFSample`, `IMFDXGIDeviceManager` y `IMFVideoSampleAllocatorEx` residen exclusivamente en el hilo `mf-h264`.
- H.264 Main SDR (`L4.2` 1080p60 / `L3.1` 720p30), 15 Mbps solicitados por defecto, GOP nominal de 2 s. Se comprueba el bitrate negociado. Además del GOP por número de frames se solicita clave al vencer el plazo de presentación, para fuentes variables.
- NVIDIA rechazó el ajuste explícito de B=0 con `0x80070057` incluso tras negociar tipos de entrada y salida. Se registra la advertencia y se exige igualdad entre PTS de entrada, PTS de salida y DTS si existe (`ctts` ausente en los MP4 inspeccionados). Ante reordenación se falla. Si falta DTS se infiere de PTS y se incrementa un contador visible. La configuración SPS/PPS pertenece a cada segmento, no se mezcla entre reinicios.
- **Nota para Fase 03:** `IMFSinkWriter` no emite caja `colr` (`nclx` BT.709) con los atributos actuales; conviene añadir `MF_MT_VIDEO_PRIMARIES`, `MF_MT_TRANSFER_FUNCTION` y `MF_MT_VIDEO_NOMINAL_RANGE` para garantizar interpretación SDR BT.709 idéntica en navegadores y reproductores externos.
- No se modificaron prioridades GPU ni ajustes del sistema. Elevar `SetGPUThreadPriority` no mejoró el rendimiento bajo saturación (`MODE E` 27,2 FPS vs `MODE B` 26,7 FPS).

## Revisión sobre a530556 · diagnóstico largo

Se activa la feature `Win32_Storage_FileSystem` del mismo paquete windows para usar el identificador tipado `FILE_FLAG_DELETE_ON_CLOSE` sin añadir crates ni usar constantes numéricas de la ABI. Binario release de 617 472 bytes (+2048 respecto a a530556). El temporal de PTS se crea en exclusiva y se transmite como handle al verificador. La eliminación al último cierre también cubre salidas por error. Frente a conservar un vector por grabación, cuesta ocho bytes de disco por frame y mantiene fijo el búfer de aplicación. Se conservan comparaciones PTS muestra a muestra. Los percentiles pasan a histogramas con resolución de 0,1 ms para evitar ordenar o almacenar una lista por sesión. Medias y máximos se calculan directamente.

El proceso de medida fija `WorkingDirectory` con la raíz de `$PSScriptRoot`. La ubicación de PowerShell puede diferir del directorio del proceso .NET. Se leen stdout y stderr simultáneamente conservando avisos y códigos de salida. Referencias de Microsoft sobre [ubicaciones](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.core/about/about_locations), [WorkingDirectory](https://learn.microsoft.com/en-us/dotnet/api/system.diagnostics.processstartinfo.workingdirectory) y [cierre del archivo temporal](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-createfilew).

## Referencias de Microsoft
[Enumeración hardware](https://learn.microsoft.com/en-us/windows/win32/api/mfapi/nf-mfapi-mftenumex) · [Eventos y drenaje](https://learn.microsoft.com/en-us/windows/win32/medfound/asynchronous-mfts) · [D3D11 en MF](https://learn.microsoft.com/en-us/windows/win32/medfound/mf-sa-d3d11-aware) · [Pool de muestras](https://learn.microsoft.com/en-us/windows/win32/api/mfidl/nf-mfidl-imfvideosampleallocatorex-initializesampleallocatorex) · [Forzar clave](https://learn.microsoft.com/en-us/windows/win32/medfound/codecapi-avencvideoforcekeyframe) · [MP4 y SPS/PPS](https://learn.microsoft.com/en-us/windows/win32/medfound/mpeg-4-file-sink).
