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
- [[09 Decisiones/ADR-004 Encoder H264]]
- [[10 Fases/Fase 02 - Codificacion]]
- [[10 Fases/Fase 03 - Replay Buffer]]
- [[10 Fases/Fase 04 - Atajo Global]]
- [[10 Fases/Fase 05 - Audio]]
- [[10 Fases/Fase 06 - Gestion de Sesion]]
- [[10 Fases/Fase 07 - Bandeja y Configuracion]]
- [[10 Fases/Fase 08 - Confirmacion y Preview]]
- [[10 Fases/Fase 09 - Biblioteca de Clips]]
- [[10 Fases/Fase 10 - Rendimiento y Compatibilidad]]
- [[11 Plantillas/Plantilla de sesion]]

## Siguiente acción
Probar **Examinar...** (selector de carpeta) y clicar clips sin portada en la biblioteca; revisar [[10 Fases/Fase 10 - Rendimiento y Compatibilidad]] antes de pasar a Fase 11 (Distribución).
