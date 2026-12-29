# Fase 01 — Prototipo de captura WGC

Estado al 29/12/2026 · Código auditado, corregido y verificado automáticamente. **No cerrar ni pasar a Fase 02** hasta completar las pruebas manuales pendientes.

- [x] API y decisiones en [[09 Decisiones/ADR-002 Pipeline de captura]].
- [x] Implementar selector del sistema para ventana o monitor (con cancelación `S_OK`/`E_ABORT`/`ERROR_CANCELLED` y wakeup inmediato) y ayuda sin captura.
- [x] Capturar una ventana propia en WGC, obtener texturas D3D11, validar descriptor `GetDesc` (`BGRA8` y `>= ContentSize`), tamaños y timestamps.
- [x] Investigar y demostrar el desfase `QPC - PTS` negativo (look-ahead de VBlank del compositor DWM a 180 Hz).
- [x] Verificar cambio de tamaño, pausa (con liberación de VRAM medida), reinicio y cierre automático de fuente activa.
- [x] Dos superficies y un aviso ZST pendiente como máximo (`spur=0`, `handles=421` constantes en 4 pasadas). Métricas locales antes/después en [[06 Benchmarks]].
- [x] Recuperación acotada ante pérdida de dispositivo implementada y espera no bloqueante si la fuente arranca minimizada (`0×0`).
- [x] Pruebas unitarias (10/10), `cargo fmt`, `cargo check`, `cargo clippy -- -D warnings`, `cargo build --release` y `measure-gpu.ps1` (corregido para PS 5.1). Ver [[03 Registro]].
- [ ] Probar `--pick` (cancelación, aplicación externa, monitores `DISPLAY1`/`DISPLAY2`) y minimizar/restaurar/redimensionar/cerrar ventana externa.
- [ ] Captura a `1920×1080` con contenido dinámico `≥60 FPS` y videojuego compatible (ventana y sin bordes).
- [ ] Confirmar estabilidad durante `≥30 minutos`, liberación repetida (20× pausa/reanudar) y, si ocurre, recuperación real ante pérdida de dispositivo.

## Cómo repetir la autoprueba

Desde la raíz, en una sesión interactiva de Windows 11, ejecutar `cargo build --release --locked` y `.\target\release\clipapp.exe --self-test`. Mantener abiertas las ventanas de diagnóstico. Se genera una fuente propia que cambia texto cada 33 ms. Debe haber al menos dos frames válidos por tamaño, cambio de tamaño detectado, nueva sesión con frames tras pausa y evento Closed tras destruir la fuente. Esperar `PASS` y código 0. El control de tiempo es de 16 s en el bucle de mensajes. No es un watchdog para un controlador que bloquee una llamada nativa.

## Matriz manual pendiente

1. Ejecutar `.\target\release\clipapp.exe --pick` y cancelar. Debe salir sin sesión ni vídeo. Repetir y elegir una ventana de prueba sin información privada. Confirmar borde del sistema, estado en bandeja, tamaños, PTS y frames al mover contenido.
2. Redimensionar rápidamente, minimizar, restaurar, cambiar DPI y mover entre pantallas. Comprobar que se retoman los frames con el nuevo tamaño. Una fuente estática o minimizada puede dejar de entregar frames. Cerrar la fuente, comprobar salida limpia y repetir cerrándola durante la pausa.
3. Probar Espacio, Esc con foco, clic izquierdo y derecho en bandeja y X. Confirmar liberación al pausar y reinicio de contadores al reanudar. Repetir 20 veces y revisar memoria privada, handles y memoria GPU al volver al reposo.
4. Elegir explícitamente un monitor autorizado. Probar cambio de resolución y desconexión segura si se dispone de segunda pantalla. Verificar cierre o error visible y poder iniciar otra sesión. No intentar capturar fuentes protegidas.
5. Con un juego compatible, repetir en ventana y sin bordes. Registrar tres pasadas de 120 s con y sin captura y una prueba de 30 minutos según [[06 Benchmarks]]. Comprobar FPS del juego y 1 % lows por separado. Registrar falta de soporte o fallos de dispositivo sin forzarlos sobre una sesión de trabajo.

Fuera de alcance de esta entrega quedan encoder, MP4, audio, interfaz definitiva, detección automática y búfer de repetición.
