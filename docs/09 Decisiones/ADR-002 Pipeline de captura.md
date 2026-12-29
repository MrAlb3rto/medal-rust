# ADR-002 — Pipeline de vídeo

Estado al 29/12/2026 · WGC y D3D11 aceptados para el prototipo SDR. Validación de uso real pendiente. La propuesta de codificación sigue fuera de fase.

## Decisión e impacto
- Windows 11 x64/MSVC, dispositivo hardware del adaptador por defecto, BGRA8 y dos superficies WGC. Se prioriza memoria acotada y un consumidor sin UI. Sin lectura de píxeles desde CPU. No hay evidencia suficiente para afirmar zero-copy.
- Única dependencia directa externa de `clipapp`, `windows` 0.101.0 del [proyecto de Microsoft](https://github.com/microsoft/windows-rs). `Cargo.lock` fija 11 paquetes externos en total, todos MIT OR Apache-2.0 según `cargo metadata --locked --format-version 1`. Se desactivan features por defecto y se habilitan std y las familias WinRT/Win32 utilizadas. Aumenta la compilación inicial y el tamaño de las fuentes descargadas. El binario completo se mide en [[06 Benchmarks]]. Actualizar tras revisar cambios de proyección, recompilar y repetir las pruebas nativas.
- Los bindings tipados resuelven COM, eventos y WinRT. `windows-sys` o FFI manual exigirían implementar y revisar más ABI y gestión de referencias. No hace falta un framework gráfico, runtime asíncrono ni FFmpeg.
- `unsafe` queda en llamadas delimitadas con comentarios SAFETY sobre punteros, ventanas, apartamentos, vida de interfaces y tamaños de salida. No se declaran impls manuales Send/Sync. Sin inyección ni desactivación del borde del sistema.
- Se conserva el desfase firmado QPC menos PTS y se cronometra aparte la latencia local desde el callback. Un timestamp adelantado no invalida una textura. Ver [[06 Benchmarks]].
- Sin fallback automático. Si WGC o el dispositivo fallan, se informa del error. DXGI Desktop Duplication solo se reconsiderará para monitor ante una limitación medida. Media Foundation sigue sin implementar.

## Referencias
[Captura y vida de frames](https://learn.microsoft.com/en-us/windows/apps/develop/media-authoring-processing/screen-capture) · [Selector con HWND](https://learn.microsoft.com/en-us/windows/apps/develop/ui/display-ui-objects) · [Recreate](https://learn.microsoft.com/en-us/uwp/api/windows.graphics.capture.direct3d11captureframepool.recreate) · [Ejemplo Win32 y CreateFreeThreaded](https://github.com/robmikh/Win32CaptureSample) · [[05 Arquitectura]]
