# Fase 02 — Codificación por hardware

29/12/2026 · Auditada y optimizada (conversión directa GPU `BGRA → NV12`, `OPTIMAL_SPEED`, `Flush()`, `QUEUE_DEPTH = 4`). **Pendientes juego real, 30 min y `1080p60` sin carga 3D externa antes de cerrar.** Fase 03 sin iniciar.

## Entregables

- [x] Conservar auditoría 32d2a55, registrar las 10 validaciones de Alberto y analizar el log parcial.
- [x] Enumeración exclusiva de hardware, MFT NVIDIA real, negociación H.264 Main con administrador DXGI y superficies NV12. Sin fallback CPU.
- [x] Conversión directa GPU `BGRA → NV12` con `D3D11_VIDEO_USAGE_OPTIMAL_SPEED`, `Flush()`, fondo negro explícito y pool NV12 de 4–8 (eliminado búfer BGRA intermedio de 3 texturas).
- [x] Presets 720p30/60 y 1080p30/60, bitrate y claves configurables. Presentación WGC normalizada. Limitación explícita de orden PTS/DTS (`ctts` ausente).
- [x] MP4 de diagnóstico, inspector de cajas (`avcC`/`stss`/`stts`/`tkhd`/`mdhd`), verificador de decodificación completa en otro proceso, `--encode-window` y `--encode-external` PASS.
- [x] Diagnóstico aislado del cuello de botella (`D3D11_QUERY_TIMESTAMP` + `MODE A–E` + `PIPE F1–F4`) y comparativa antes/después en [[06 Benchmarks]].
- [x] Auditoría COM, `unsafe`, `Drop` order, percentiles `p50`/`p95` y validación de que NVENC vía MF no justifica migrar a NVENC SDK directo.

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

## Lista para la auditoría

- [x] Revisar propiedad COM, ciclos de eventos, errores al detener/drenar y compatibilidad de controles opcionales (`Drop` order `_activation` primero, sin `unsafe impl Send`, `B=0` sigue rechazado tras negociación). Simulación de MFT ausente/incompatible aún pendiente.
- [ ] Repetir `--encode-pick` con ambos monitores y juego real. Comparar sin aplicación, WGC solo y WGC + H.264 con la misma escena. Tres pasadas de 120 s y estabilidad de codificación durante 30 min. Medir frametime, 1 % lows, temperatura, RAM privada, VRAM, handles y pérdida interna observable.
- [ ] Repetir `1080p60` sin procesos externos saturando la GPU (`RustClient.exe`/`serein.exe`) y revisar el enlace PCIe observado en Gen 3 ×1. Confirmar recuperación ante pérdida real de GPU si ocurre, probar 20 ciclos y fuentes minimizadas. No forzar un TDR sobre este escritorio.
- [ ] Verificar visualmente barras, aspecto y colores SDR en otro reproductor (añadir caja `colr` BT.709 en Fase 03) y probar equipos AMD, Intel o híbridos. HDR y B-frames con reordenación no admitidos en esta fase.

Consultar [[05 Arquitectura]] y [[09 Decisiones/ADR-004 Encoder H264]]. Sin audio, historial circular, hotkeys globales, interfaz final ni biblioteca.
