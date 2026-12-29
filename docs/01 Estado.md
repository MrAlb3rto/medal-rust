# Estado actual

Actualizado: 29/12/2026

**Fase activa** · [[10 Fases/Fase 01 - Captura]] en validación. Fase 02 sin iniciar.

## Hecho
- [x] Verificación local de [[10 Fases/Fase 00 - Entorno]] en el directorio definitivo. Equipo, MSVC, SDK, Rust estable y exclusiones documentados.
- [x] Diagnóstico local con selector WGC, D3D11 por hardware, dos superficies reutilizables, pausa y salida.
- [x] Auditoría técnica completa de Fase 01 (todos los bloques `unsafe`, COM/D3D11, handles, races, colas, asignaciones, pérdida de dispositivo y preparación para encoder).
- [x] Investigado y demostrado el origen del desfase `QPC - PTS` negativo (look-ahead de VBlank del compositor DWM a 180 Hz; `dPTS` múltiplos exactos de 5,5555 ms).
- [x] Corregidos wakeup inmediato en `Closed` y `pick()`, cancelación `E_ABORT`/`Cancel()`, inicio con fuente minimizada, timestamps de wakeup sin stale tokens, validación `ID3D11Texture2D::GetDesc`, cierre concurrente benigno, terminación NUL del tooltip, recuperación acotada ante pérdida de dispositivo (hasta 3 reintentos) y compatibilidad PowerShell 5.1 en `measure-gpu.ps1`.
- [x] Añadidos conteo de handles (`GetProcessHandleCount`), FPS/CPU instantáneos, rango `QPC - PTS` y `dPTS` en `metrics.rs`.
- [x] Autoprueba real (`--self-test` ×4 y `measure-gpu.ps1`) con `PASS`, `handles=421` estables, `fmt_err=0`, `spur=0`, `resets=0` y liberación de VRAM verificada al pausar.
- [x] Check, fmt, 10/10 pruebas, Clippy estricto (`-D warnings`) y compilación release (`324 608` bytes). Ver [[03 Registro]] y [[06 Benchmarks]].

## Pendiente antes de cerrar Fase 01 / iniciar Fase 02
- [ ] Validar en persona `--pick` (cancelación, ventana externa, monitores `DISPLAY1`/`DISPLAY2`), minimizar/restaurar/redimensionar/cerrar ventanas y controles según [[10 Fases/Fase 01 - Captura]].
- [ ] Captura real a 1920×1080 con contenido dinámico ≥60 FPS y videojuego compatible (ventana y sin bordes).
- [ ] Prueba de estabilidad de ≥30 minutos (CPU, RAM, VRAM, handles, FPS recibidos y descartados). Sin afirmar objetivos de rendimiento ni ausencia total de fugas hasta medirlo.
- [ ] Verificar destino privado con Alberto y sincronizar para cerrar el criterio de Git de la fase 00. No hay remoto ni push.

## Coordinación
Alberto, Codex y Antigravity · rama `main`. Sesión de auditoría del 29/12/2026 (Antigravity, sobre commit `ae18adc77340244f5d362e5f71530ac0f26b8725`): auditoría, correcciones de estabilidad/diagnóstico, demostración del desfase PTS, verificación automática y documentación. Sin edición paralela. Sin encoder, audio, búfer circular ni UI definitiva. No avanzar a Fase 02 sin completar las validaciones pendientes y autorización de Alberto.
