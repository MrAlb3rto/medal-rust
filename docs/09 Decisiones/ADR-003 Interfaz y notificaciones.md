# ADR-003 — Interfaz y notificaciones

Estado: propuesta; medir antes de fijar framework.

Evaluar UI nativa Win32 frente a egui en modo on-demand. Prioridad: bandeja nativa Win32, ventana no residente/renderizando cuando oculta, accesibilidad básica y cambios de configuración sin bloquear el motor. Evitar WebView/Electron para MVP. No ligar el ciclo de vida de captura a la ventana de ajustes.

Aviso propio pequeño, no activable, con miniatura real y sonido configurables; alternativa notificación Windows si pantalla completa impide mostrarlo. No afirmar que debe aparecer por encima de cualquier juego. Confirmación solo después de archivo guardado con éxito.
