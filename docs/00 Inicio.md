---
tags: [clipapp, inicio]
---
# ClipApp

> Nombre provisional · Windows 11 · Rust · Local-first

Objetivo: guardar segundos recientes de un videojuego con el mínimo impacto medible. Al pulsar un atajo se guarda un MP4, se reproduce un sonido breve y aparece un aviso discreto con un fotograma del clip. La interfaz de configuración se oculta en bandeja y no debe mantener renderizado activo.

## Navegación
- [[01 Estado]] — punto de partida para cada sesión
- [[02 Roadmap]] — fases y criterios de aceptación
- [[03 Registro]] — historial y traspaso entre IAs
- [[04 Producto]] — alcance y experiencia de usuario
- [[05 Arquitectura]] — flujo técnico y presupuesto
- [[06 Benchmarks]] — pruebas comparables
- [[07 Entorno Windows]] — instalación y verificación
- [[08 Coordinacion IA]] — prompts y normas de colaboración
- [[09 Decisiones/ADR-001 Windows y Rust]]
- [[09 Decisiones/ADR-002 Pipeline de captura]]
- [[09 Decisiones/ADR-003 Interfaz y notificaciones]]
- [[10 Fases/Fase 00 - Entorno]]
- [[10 Fases/Fase 01 - Captura]]
- [[11 Plantillas/Plantilla de sesion]]

## Siguiente acción
Validar el selector de ventana y monitor, juego y estabilidad según [[10 Fases/Fase 01 - Captura]]. Mediciones de la ventana sintética en [[06 Benchmarks]]. Queda pendiente la sincronización privada de [[10 Fases/Fase 00 - Entorno]].
