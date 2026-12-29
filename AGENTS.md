# Instrucciones compartidas para agentes IA

## Contexto obligatorio

- Windows 11 exclusivamente; primer objetivo x64/MSVC. Rust estable.
- Grabadora local de repetición, con interfaz original mínima y consumo medido. No clonar Medal.
- Lee README.md, docs/00 Inicio.md, docs/01 Estado.md, docs/02 Roadmap.md y el documento de fase activa antes de editar.
- Codex: integración, núcleo, APIs Windows, pruebas y profiling. Antigravity: UI, UX, pruebas de interacción y documentación de su tarea. Intercambiables si Alberto asigna una tarea explícita.
- Un solo agente por módulo/archivo a la vez. No editar ramas ajenas ni reescribir historial. Antes de trabajar, revisar git status, registrar tarea/alcance en Estado y usar rama descriptiva si hay trabajo paralelo.

## Reglas técnicas

- Nada de Electron, nube, telemetría ni inyección de DLL en juegos por defecto.
- No añadir dependencias sin justificar el impacto, licencia, mantenimiento y alternativas. No introducir FFmpeg completo sin una necesidad medida.
- Mantener capture/encoder/muxer/audio/UI separados. No crear crates vacíos solo por anticipación.
- No mover fotogramas crudos a CPU/RAM si existe alternativa GPU; colas y buffer siempre acotados. Nunca llamar a una ruta zero-copy sin medición.
- Preferir APIs documentadas: WGC/D3D11, Media Foundation, WASAPI, Win32. Documentar fallbacks y limitaciones.
- Mantener unsafe encapsulado, con invariantes y comentarios SAFETY. No ocultar errors ni bloquear la ruta de captura con UI, escritura o preview.
- No prometer objetivos de CPU/RAM/FPS hasta medirlos. No desactivar protecciones, ni intentar eludir restricciones de captura.
- No activar micrófono o captura sin consentimiento explícito; estado visible en bandeja, pausa y salida.

## Definition of done

1. Ejecuta fmt, test y clippy del workspace, y pruebas manuales relevantes cuando haya Rust/equipo.
2. Documenta qué se hizo, pruebas (comandos y resultado real), fallos pendientes, limitaciones, decisiones y siguiente paso.
3. Actualiza docs/01 Estado.md, docs/03 Registro.md y, si aplica, la fase/ADR/benchmarks. No marques como completada una prueba no realizada.
4. Comprueba git diff y comparte propuesta de commit; Alberto guarda cambios en GitHub privado tras cada hito.
