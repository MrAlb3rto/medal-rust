# Roadmap

| Fase | Entrega | Criterio de aceptación | Estado |
|---|---|---|---|
| 00 | Entorno + vault + Git | build/fmt/test/clippy, arranque y repo privado sincronizado | Privacidad y permisos confirmados por API, main remoto en a530556 antes del hito |
| 01 | Captura WGC/D3D11 | Selección, frames, tiempos, ciclo de vida y estabilidad | Aceptación funcional del usuario 10/10. Recuperación física y medidas ampliadas pendientes |
| 02 | Encoder H.264 hardware | Detectar y probar MFT hardware; generar stream válido; fallback explícito | Funcional (2 min OK en juego real). 30 min y comparativa FPS pendientes |
| 03 | Replay buffer y MP4 | Guardar 15/30/60 s o duración personalizada con memoria acotada; exportar sin recodificar vídeo | Validado en uso real por Alberto (`S`/`F8`). Estabilidad 30 min pendiente |
| 04 | Atajo global | Capturar al pulsar hotkey configurable; no duplicar por mantener tecla; respuesta rápida | Validado en juego real por Alberto (`Ctrl+Alt+F8`). Primer MVP técnico completado |
| 05 | Audio | Audio de juego/proceso y micrófono opcional (apagado por defecto); sincronía audio/vídeo comprobada | Validado en juego real por Alberto (juego + micrófono). Loopback por proceso pendiente |
| 06 | Gestión de sesión | Elegir ventana, detección opcional, exigir selección si duda; pausa y recuperación | Validado por Alberto. Recuperación TDR física pendiente |
| 07 | Bandeja y configuración | Apariencia original; cerrar/ocultar a bandeja, restaurar, guardar config, salir de verdad | Validado por Alberto (`--ui` OK; notó ausencia de aviso/sonido de Fase 08) |
| 08 | Confirmación y preview | Aviso no intrusivo + miniatura real + sonido solo tras guardado; error diferenciado | Validado por Alberto en uso real (`release` compilado) |
| 09 | Biblioteca de clips | Lista local, abrir archivo/carpeta y borrar con confirmación; editor queda opcional | Validado por Alberto. Fix crash `RefCell` en clips sin portada y botón `Examinar...` añadidos |
| 10 | Rendimiento y compatibilidad | Benchmarks por preset y GPU; prueba larga, memoria estable, fallbacks medidos | Matriz 4 presets + replay medida en RTX 3060 (GPU 99 %). Soak 30 min, FPS A/B/C y AMD/Intel pendientes |
| 11 | Distribución | Instalador, documentación, licencia y desinstalación limpia | Implementado (`v0.1.0`: MIT, `README.md`, ZIP `457 489` B, install/uninstall sin admin verificados). Firma digital y validaciones largas pendientes para publicación pública |

**Primer MVP técnico:** fase 04 (vídeo + atajo).

**MVP usable:** fases 05–08 (audio, bandeja, UI, notificación).

**Publicación:** solo después de fase 10–11.

Cada fase tendrá un documento propio cuando comience, con tareas, evidencia, pruebas y criterio de cierre. No saltar fases dependientes.
