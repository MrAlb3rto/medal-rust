# Registro de progreso

## 29/12/2026 — Fase 00, sesión 1
- Decisión: exclusivamente Windows 11, x64/MSVC primero.
- Creado workspace mínimo sin dependencias externas y vault de Obsidian.
- Definidos pipeline, presupuesto, roadmap, UI, normas de coordinación y plan de pruebas.
- Comprobación local: Git disponible; Rust/Cargo no encontrados; no se ha compilado ni ejecutado el programa.
- Pendiente: toolchain, pruebas iniciales, GitHub privado y baseline del equipo.
- Siguiente: [[10 Fases/Fase 00 - Entorno]].

## 29/12/2026 — Fase 00, sesión 2
- Alberto instaló Rust. Verificado: rustc 1.101.0, cargo 1.101.0, stable-x86_64-pc-windows-msvc.
- Primera comprobación de formato detectó líneas vacías finales; corregidas con cargo fmt. La segunda comprobación pasó.
- `cargo test --workspace`: 1/1 test correcto. `cargo clippy --workspace --all-targets -- -D warnings`: correcto. `cargo run -p clipapp`: correcto, solo bootstrap sin grabación.
- Cargo.lock generado; target se mantiene fuera de Git.
- Alberto eligió la carpeta `C:\Users\alber\Documents\proyectos\medal-rust`. Existía y estaba vacía. La sesión actual no puede escribir allí; pendiente copia manual sin target y reapertura de proyecto en Codex/Obsidian.
- Baseline de hardware pendiente: CIM rechazó el acceso; registrar manualmente datos de CPU/RAM/GPU/driver cuando sea posible.
- GitHub remoto, commit y push pendientes.

## 29/12/2026 — Sesión 3 · Codex · main · Entorno y captura

- Alberto solicitó verificar el entorno local y realizar el prototipo 01 en la misma sesión. Se leyeron AGENTS, README y el vault. `git status -sb` mostró main sin commits y archivos iniciales sin seguimiento. `git remote -v` vacío. No hay otras ramas editadas, sincronización ni publicación.
- Raíz comprobada, `rustup show`, `rustc -Vv`, `cargo -V`, `git --version`, vswhere, linker, SDK, CIM, registro y nvidia-smi en [[07 Entorno Windows]] y [[06 Benchmarks]]. Se añadió Cargo al PATH del proceso. CIM y crates.io no funcionaron en aislamiento y se repitieron con acceso autorizado.
- Antes de editar código pasaron `cargo check --workspace --all-targets`, `cargo test --workspace` (1/1), `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` y `cargo run -p clipapp`.
- Cambios sobre el árbol inicial en `.gitignore`, `Cargo.lock`, `README.md`, `apps/clipapp/Cargo.toml`, `apps/clipapp/src/main.rs` y comentario de `crates/clip-core/src/lib.rs`. Nuevos `capture.rs`, `desktop.rs`, `metrics.rs` en la app y `scripts/measure-gpu.ps1`. Vault actualizado en Inicio, Estado, Roadmap, Registro, Arquitectura, Benchmarks, Entorno, ADR-002 y fichas 00/01. El primer commit incluye también el esqueleto preexistente. Se normalizaron líneas finales en los archivos iniciales, incluido AGENTS.md, sin cambiar sus instrucciones. Se preserva fuera de Git la configuración local de Obsidian.
- `git check-ignore -v` confirmó exclusión de target raíz y anidado, clips, MP4, temporales, .env.local, *.key, secrets.json y workspace de Obsidian. `cargo metadata --format-version 1 --locked --offline` confirmó versiones y licencias.
- Fallos corregidos durante el desarrollo. APIs de HRESULT/HSTRING distintas en windows 0.101 y un aviso de Clippy. Primera autoprueba agotó 16 s porque exigía QPC posterior al PTS incluso al reanudar. Se separó la latencia local del desfase firmado y se filtraron temporizadores por HWND. Una lectura de GPU inválida motivó tratar errores por muestra.
- Comprobación final correcta con `cargo check --workspace --locked --all-targets`, `cargo test --workspace --locked` (1 del núcleo y 8 de la app), `cargo fmt --all -- --check`, `cargo clippy --workspace --locked --all-targets -- -D warnings`, `cargo build --release --locked` y `cargo run --locked -p clipapp` (solo ayuda). Se comprobó el rechazo de `--invalid` con código 1.
- `.\target\release\clipapp.exe --self-test` y repeticiones mediante `.\scripts\measure-gpu.ps1` dieron PASS en la RTX 3060 tras las correcciones. Última medición, 119 y 76 frames válidos, un descarte por cambio de tamaño, CPU y memoria en [[06 Benchmarks]]. El selector interactivo y juego no se probaron. Ver matriz de [[10 Fases/Fase 01 - Captura]].
- Hito inicial local `feat: add Windows 11 WGC and D3D11 capture diagnostics`. Obtener su hash con `git log -1 --format=%H --grep="feat: add Windows 11 WGC"`. Sin push. Siguiente paso, completar validación manual antes de fase 02.

## Formato de nuevos registros
Fecha · agente · rama · objetivo · archivos modificados · comandos y resultados reales · decisiones · problemas · próximo paso · commit/push verificable.
