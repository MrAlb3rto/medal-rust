# ADR-004 — Codificación H.264 por hardware

Decisión para la fase 02 · 29/12/2026 · Pendiente de auditoría independiente.

## Elección

Media Foundation mediante `windows` 0.101.0 ya bloqueado. Se habilitan MediaFoundation, Com_StructuredStorage, Ole y Variant para COM, controles ICodecAPI y VARIANT. Sin dependencias Cargo ni paquetes externos adicionales. Se mantienen los términos MIT OR Apache-2.0 y el mantenimiento de los bindings de Microsoft. El ejecutable release pasó de 324 608 bytes en la auditoría anterior a 607 232. La prueba externa opcional utiliza Windows PowerShell y WinForms del equipo.

Se usa `MFTEnumEx` exclusivamente con `MFT_ENUM_FLAG_HARDWARE` y H.264. La selección prueba el primer candidato que acepta el contrato asíncrono, D3D11, manager, NV12, controles y tipo H.264. Se informa de los rechazos. Se evita delegar la selección de encoder al sink writer. El sistema observado solo expuso NVIDIA H.264 Encoder MFT. No se incorpora FFmpeg, software alternativo ni SDK de proveedor. El contrato Backend separa la entrada D3D11 de la implementación de MF. AMD, Intel, equipos híbridos y backends nativos siguen sin probar.

## Costes y comportamiento

- Una copia BGRA GPU por frame admitido permite cerrar el frame WGC sin esperar al encoder. La conversión y el escalado se hacen en el hilo del encoder. Hay sincronización interna en D3D11 y se desconoce el tráfico interno del controlador. No se afirma zero-copy.
- H.264 Main SDR, 15 Mbps solicitados por defecto, GOP nominal de 2 s. Se comprueba el bitrate negociado. El bitrate efectivo cambia según contenido y control del MFT. Además del GOP por número de frames se solicita clave al vencer el plazo de presentación, para fuentes variables.
- NVIDIA rechazó el ajuste explícito de B=0 con `0x80070057`. Se registra la advertencia y se exige igualdad entre PTS de entrada, PTS de salida y DTS si existe. Ante reordenación se falla. Si falta DTS se infiere de PTS y se incrementa un contador visible. La configuración SPS/PPS pertenece a cada segmento, no se mezcla entre reinicios.
- La herramienta genera clips breves únicamente para validar el codec. Separar la decodificación de control evita conservar su memoria en el proceso al reanudar. El coste del proceso verificador no está en la CPU de captura. El usuario puede experimentar espera al detener un segmento.
- Los resultados bajo saturación aconsejan estudiar la planificación GPU y las esperas del MFT antes de ampliar colas o introducir otro proveedor. No se modificaron prioridades de GPU ni ajustes del equipo.

## Referencias de Microsoft
[Enumeración hardware](https://learn.microsoft.com/en-us/windows/win32/api/mfapi/nf-mfapi-mftenumex) · [Eventos y drenaje](https://learn.microsoft.com/en-us/windows/win32/medfound/asynchronous-mfts) · [D3D11 en MF](https://learn.microsoft.com/en-us/windows/win32/medfound/mf-sa-d3d11-aware) · [Pool de muestras](https://learn.microsoft.com/en-us/windows/win32/api/mfidl/nf-mfidl-imfvideosampleallocatorex-initializesampleallocatorex) · [Forzar clave](https://learn.microsoft.com/en-us/windows/win32/medfound/codecapi-avencvideoforcekeyframe) · [MP4 y SPS/PPS](https://learn.microsoft.com/en-us/windows/win32/medfound/mpeg-4-file-sink).
