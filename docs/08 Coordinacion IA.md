# Coordinación entre Codex y Antigravity

Codex dirige integraciones y núcleo Windows. Antigravity (Helium o Astra Ultra, según tu disponibilidad) puede revisar arquitectura y desarrollar UI más adelante. Se elige modelo por resultados y pruebas; no se asumen mejoras de rendimiento por el nombre del modelo.

## Protocolo
- Ambos abren la misma raíz de ClipApp y leen AGENTS.md y docs/01 Estado.md.
- Antes de editar, acordar archivos y rama. Si trabajan a la vez, usar ramas/worktrees separados, NO la misma copia de archivos.
- El integrador revisa diff y ejecuta pruebas; no mezclar cambios no verificados.
- Después de tarea: actualizar Estado, Registro, fase, decisiones relevantes y evidencia. Si ambas ramas modifican docs/Estado o Registro, el integrador concilia al fusionarlas.
- Commit y push al repo privado tras hitos; conservar commit hash y próximo paso.
- Si cambias de ordenador, push antes de salir y pull en el otro. No copiar target/.

## Prompt para Codex — primera sesión después de instalar Rust
> Lee AGENTS.md y docs/01 Estado.md. Completa únicamente Fase 00. Verifica toolchain x64/MSVC, ejecuta fmt, test, clippy y cargo run. Registra los resultados reales en Obsidian. Si hay un error, diagnostícalo y no marques la fase como completada. No modifiques API de captura ni añadas dependencias. Después indica siguiente tarea y commit propuesto.

## Prompt para Antigravity — revisión sin cambios
> Lee AGENTS.md y docs/00 Inicio.md a docs/06 Benchmarks.md. Actúa como revisor técnico: inspecciona el diseño de UI, bandeja, preview y atajos, propón riesgos y mejoras sin editar archivos y sin intentar replicar Medal. Devuelve una lista priorizada y test cases. Espera asignación de una rama/módulo antes de implementar.

## Prompt futuro para Codex — Fase 01
> Solo cuando Fase 00 esté verificada: lee AGENTS.md, Estado, ADR-002 y Fase 01. Implementa un prototipo WGC/D3D11 para una ventana/monitor explícitamente elegido. Usa API documentada, manejo de tamaño y cierre, timestamps, liberación de recursos y prueba manual. No añadas encoder, UI final ni captura por inyección; documenta limitaciones y resultados reales.
