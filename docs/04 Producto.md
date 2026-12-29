# Producto y experiencia

## Requisitos
- Solo Windows 11. Local por defecto, sin registro, nube, telemetría o servicios web.
- Clips recientes configurables: 15, 30, 60 segundos y valor personalizado (límite definido por memoria/bitrate).
- Captura de ventana o monitor elegido. Detección automática de juegos posterior y opcional.
- Atajo global configurable; propuesta inicial Ctrl+Alt+F8 (se puede cambiar).
- Calidad y almacenamiento configurables; preset inicial de prueba 1080p60 H.264, 10 Mbps, 30 s. Resolución/FPS inferiores para hardware débil.
- Audio del proceso/juego si es compatible; micrófono opcional desactivado inicialmente.
- Aviso visual sin quitar el foco ni interceptar teclas; miniatura real del clip y sonido breve al confirmar guardado.
- Guardado en MP4, ruta local elegible. No enviar clips a terceros.

## Interfaz mínima original
Ventana compacta, clara y agradable, estilo nativo oscuro/claro según sistema.
- Estado de captura (activa, pausada, sin fuente, error).
- Fuente: ventana/monitor; duración; FPS; resolución; calidad/bitrate.
- Atajo editable con mensaje si hay conflicto.
- Audio: juego/sistema, micrófono opcional.
- Carpeta de clips y botón Abrir carpeta.
- Sonido y aviso: activar/desactivar; duración/posición de aviso.
- Acción Guardar/Aplicar y Ocultar a bandeja. Menú bandeja: Configuración, Pausar/Reanudar, Abrir clips, Salir.

La ventana oculta no debe repintar continuamente ni cerrar la captura. Salir detiene y libera recursos.

## Flujo de guardado
1. El usuario pulsa el atajo.
2. Se fija un límite temporal de clip y se toma una vista segura del buffer.
3. Un trabajador asíncrono escribe a archivo temporal y finaliza el MP4.
4. Se completa el guardado y se publica el archivo; si falla, no mostrar éxito.
5. Se reproduce aviso sonoro opcional y aparece durante ~3 s una tarjeta con preview auténtico, título/duración y confirmación.

El preview se obtiene de un frame que pertenezca al clip, no de una imagen genérica ni del escritorio ajeno. Generarlo fuera de captura, en tamaño reducido, bajo demanda (no cada fotograma). Aviso por defecto abajo a la derecha, configurable; no roba foco. Si el overlay no es visible en pantalla completa exclusiva, utilizar sonido y/o notificación del sistema diferenciada; no inyectar en el juego.

## No MVP
Editor complejo, sincronización en nube, clips sociales, IA, grabación de FPS ilimitados, streaming, soporte Linux/macOS, soporte móvil.
