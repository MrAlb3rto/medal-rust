# Estado actual

Actualizado: 29/12/2026

**Fase activa** · [[10 Fases/Fase 01 - Captura]] en validación. Fase 02 sin iniciar.

## Hecho
- [x] Verificación local de [[10 Fases/Fase 00 - Entorno]] en el directorio definitivo. Equipo, MSVC, SDK, Rust estable y exclusiones documentados.
- [x] Diagnóstico local con selector WGC, D3D11 por hardware, dos superficies reutilizables, pausa y salida.
- [x] Autoprueba real sobre una ventana propia. Se recibieron texturas y tiempos antes y después de redimensionar y reiniciar. Cierre detectado.
- [x] Check, fmt, 9/9 pruebas, Clippy estricto y compilación release. Ver [[03 Registro]] y [[06 Benchmarks]].

## Pendiente antes de seguir
- [ ] Validar en persona selección, cancelación, monitor, ventana externa, controles y juego compatible según [[10 Fases/Fase 01 - Captura]].
- [ ] Probar repetición, memoria y handles durante 30 min y recuperación ante fallos. Investigar desfase de PTS. Sin afirmar objetivos de rendimiento ni ausencia de fugas.
- [ ] Verificar destino privado con Alberto y sincronizar para cerrar el criterio de Git de la fase 00. No hay remoto ni push.

## Coordinación
Alberto y Codex · rama `main`. Alcance registrado al comienzo de la sesión del 29/12/2026, verificación local 00 y prototipo 01 con Cargo, exclusiones, diagnóstico, pruebas y vault. Sin edición paralela. La raíz partía sin commits ni remotos. Localizar el hito en [[03 Registro]]. Próxima tarea en fase 01, sin encoder, audio, replay ni UI definitiva.
