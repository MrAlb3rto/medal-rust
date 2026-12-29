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

## 29/12/2026 — Sesión 4 · Antigravity · main · Auditoría y validación técnica Fase 01

- Objetivo: auditar, corregir y validar la Fase 01 sobre el commit `ae18adc77340244f5d362e5f71530ac0f26b8725` sin iniciar Fase 02 (encoder, audio ni búfer circular).
- Archivos modificados: `apps/clipapp/src/capture.rs`, `apps/clipapp/src/desktop.rs`, `apps/clipapp/src/metrics.rs`, `apps/clipapp/src/main.rs`, `scripts/measure-gpu.ps1` y documentación de Obsidian (`01 Estado`, `02 Roadmap`, `03 Registro`, `05 Arquitectura`, `06 Benchmarks`, `ADR-002`, `Fase 01 - Captura`). Sin nuevas dependencias ni nuevas features en `Cargo.toml`.
- Investigación del desfase `QPC - PTS`: `EnumDisplaySettings` confirmó dos monitores `1920×1080 @ 180 Hz` (`\\.\DISPLAY1` y `\\.\DISPLAY2`). `QueryPerformanceFrequency` = `10 000 000 Hz`. `DwmGetCompositionTimingInfo` (`Pack=1`, `cbSize=292`, `hr=0`) devolvió `rateRefresh=10000000/55555 (180,002 Hz)`, `qpcRefreshPeriod=55555 (5,5555 ms)` y `qpcVBlank/qpcCompose - QPC = +4,867 ms`. En ejecución real, todos los `dPTS_ms` mínimos/máximos fueron múltiplos exactos de `5,5555 ms` (`16,67`, `50,00`, `55,56`, `61,11`, `66,67 ms`) y los `QPC-PTS_ms` negativos cayeron dentro del look-ahead de 1 VBlank (`−4,80 ms` mín.). Conclusión: comportamiento normal del compositor DWM, no bug ni deriva de reloj.
- Correcciones aplicadas tras auditoría:
  1. `capture.rs`: wakeup binario `sync_channel<()>(1)` + `AtomicI64` (`wake_qpc`) con `compare_exchange` para impedir que avisos antiguos inflen `aviso_lectura_ms`; campo muerto `Shared::wake_qpc` eliminado.
  2. `capture.rs`: registro `WakeSlot` en `Source::closed()` para despertar al instante al hilo WGC (antes hasta 1 s de retraso en `recv_timeout`).
  3. `capture.rs`: espera no bloqueante (`MINIMIZED_POLL = 250 ms`) si `item.Size()` es `0×0` al reanudar con la fuente minimizada, en lugar de abortar el programa.
  4. `capture.rs`: validación de `ID3D11Texture2D::GetDesc` en pila (formato `DXGI_FORMAT_B8G8R8A8_UNORM` y dimensiones `>= content_size`) con `SAFETY:` explícito y `drop` antes de `frame.Close()`; validación defensiva `frequency > 0`.
  5. `capture.rs`: detección de pérdida de dispositivo (`DXGI_ERROR_DEVICE_REMOVED/RESET/HUNG/DRIVER_INTERNAL_ERROR`) también ante errores de `TryGetNextFrame`/`inspect`/`Close`/`Recreate`, y recuperación acotada (`MAX_DEVICE_RESETS = 3` con backoff 200/500/1000 ms). Cierre concurrente benigno tratado como `Ok(())`. Orden de cierre actualizado a `session.Close()` → `RemoveFrameArrived()` → `pool.Close()` → `device.Close()`.
  6. `capture.rs`: frontera explícita documentada para Fase 02 (`(&texture, content, pts)` y requisito de `ID3D11Multithread::SetMultithreadProtected(true)` al compartir `immediate context`).
  7. `desktop.rs`: `WakeOwner` (`Mutex<Option<isize>>` + `WakeGuard`) para despertar inmediatamente `GetMessageW` en `PICK_DONE` (`WM_APP+2`) y `SOURCE_CLOSED` (`WM_APP+3`); cancelación `E_ABORT` añadida; `let _ = request.Cancel()` para carrera benigna; terminación NUL garantizada en `szTip` (`.take(len - 1)`).
  8. `main.rs`: tolerar error concurrente de `engine.stop()` cuando `source.closed()` ya es `true`; validar `format_mismatches == 0` en `--self-test`.
  9. `metrics.rs`: añadido `GetProcessHandleCount`, FPS/CPU instantáneos, rango `QPC-PTS` (`[min..max]`), `dPTS_ms` (`media[min..max]`), `tex`, `fmt_err`, `resets` y `spur`.
  10. `scripts/measure-gpu.ps1`: corregida compatibilidad con Windows PowerShell 5.1 sustituyendo `[double]::IsFinite` por comprobación `IsNaN`/`IsInfinity`.
- Comandos y resultados reales:
  - Baseline `clipapp.exe --self-test` (pre-cambios): `PASS` (`EXIT=0`), `QPC-PTS_ms=-1,362` y `-1,276`, CPU `0,71 %`/`0,78 %`, privada `52,26`/`52,91 MiB`.
  - Baseline `measure-gpu.ps1` en PS 5.1: falló por `[double]::IsFinite` ausente en .NET Framework.
  - `cargo fmt --all` y `cargo fmt --all -- --check`: `OK`.
  - `cargo check --workspace --all-targets --locked --offline`: `OK` (`0,49 s`).
  - `cargo test --workspace --locked --offline`: `OK` (`1/1` en `clip-core`, `9/9` en `clipapp`, `0` fallos).
  - `cargo clippy --workspace --all-targets --locked --offline -- -D warnings`: `OK` (0 avisos).
  - `cargo build --release --locked --offline`: `OK` (`324 608` bytes, `+5 632` bytes sobre `318 976`).
  - `clipapp.exe` sin args: ayuda, `EXIT=0`. `--invalid`: error `0x80004005`, `EXIT=1`.
  - `powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\measure-gpu.ps1`: `PASS` (`EXIT=0`), dedicada `11,67 MiB` → `2,31 MiB` al pausar, compartida `0,86 MiB` → `0,00 MiB`, `handles=421` constantes, `fmt_err=0`, `spur=0`, `resets=0`, `retrocesos=0`, aviso→lectura `0,012–0,017 ms` media. (Una muestra de motor durante pausa marcó estado `3221228486` / `PDH_INVALID_DATA`, excluida correctamente por el script.)
  - 3 pasadas consecutivas de `--self-test`: todas `PASS` (`EXIT=0`), `handles=421` constantes, `fmt_err=0`, `spur=0`, `resets=0`, `retrocesos=0`. Ver tabla completa en [[06 Benchmarks]].
- Pruebas no realizadas (requieren interacción de Alberto o tiempo real): `--pick` (cancelación, ventana externa, monitores `DISPLAY1`/`DISPLAY2`), minimizar/restaurar/redimensionar/cerrar ventana externa, captura 1920×1080 ≥60 FPS dinámica, videojuego real y prueba de estabilidad de ≥30 minutos.
- Decisión: **No cerrar Fase 01 ni avanzar a Fase 02** hasta completar dichas pruebas manuales y autorización de Alberto.
- Commit local: pendiente de registrar en el commit inmediatamente posterior a esta actualización de docs. Sin push (no hay remoto configurado).

## 29/12/2026 — Sesión 5 · Codex · main · Fase 02

- Base `32d2a55a55be6e609d0a76e5a120142992b741e6`, árbol inicial limpio y referencia local origin/main coincidente. Revisados AGENTS, README, notas y cambios de Antigravity. Se conservaron las correcciones de reloj, wakeups y recuperación. Alberto confirmó las diez pruebas de [[10 Fases/Fase 01 - Captura]] y autorizó fase 02. Análisis de `soak-30min.log` en [[06 Benchmarks]], evidencia parcial de 390,72 s.
- Archivos de aplicación en `apps/clipapp`. Cargo.toml activa cuatro features del mismo crate windows. `src/encoder/{mod,gpu,transform,mp4}.rs` introduce MFT, conversión y verificación. `src/{capture,desktop,main,metrics}.rs` conecta la ruta opcional y las herramientas. Scripts `measure-gpu.ps1` y `window-fixture.ps1`. Sin cambios en Cargo.lock o clip-core.
- Actualizados README y vault, notas 00–03, 05–07, ADR-002, ADR-004 y fichas de fases 00–02. Ver [[09 Decisiones/ADR-004 Encoder H264]] para alternativas, dependencias y límites.
- `--encoders` falló dentro del aislamiento con 0x80070005. La ejecución autorizada de escritorio enumeró NVIDIA H.264 Encoder MFT (60F44560-5A20-4857-BFEF-D29773CB8040). Se aceptó el manager DXGI y se verificó actividad Video Encode por PID. ICodecAPI rechazó B=0 con 0x80070057. Se mantiene la comprobación estricta de tiempos. Control de velocidad, low latency y ajuste de GOP aceptados en el equipo probado.
- Incidencias de desarrollo. Presión de GPU y cola FIFO con gran latencia. Se pasó a conservar la imagen pendiente más reciente en vivo. En pruebas bajo carga ni Flush ni cambiar flags de compartición eliminaron las caídas, y se retiraron. El verificador separado inicialmente falló con 0x80070035 por la ruta extendida de Windows. Se corrigió usando ruta absoluta local. Los MP4 preliminares y el intento parcial se apartaron en `target/phase2-trials`, sin incluirlos en Git.
- Pruebas finales con `--self-test`, `--encode-window` y `--encode-external`, las tres PASS. `--encode-fixture` verificó los cuatro perfiles y `--encode-test` midió tiempo real con y sin descartes. `.\scripts\measure-gpu.ps1 -Preset 1080p60` produjo 420/420 en 7 s. Con otra carga se observaron 117/300 en 5 s. Se verificaron 13 MP4 de la compilación final mediante decodificación completa y comprobación de PTS. Ver [[06 Benchmarks]]. No se usó el selector sobre ventanas privadas ni se midió el rendimiento de juego con codificación.
- Calidad final correcta. `cargo fmt --all`, `cargo fmt --all -- --check`, `cargo check --workspace --all-targets --locked --offline`, `cargo test --workspace --locked --offline` (16/16, 1 del núcleo y 15 de la aplicación), `cargo clippy --workspace --all-targets --locked --offline -- -D warnings` y `cargo build --release --locked --offline`. Ayuda correcta. Bitrate 0 rechazado con salida 1. `git check-ignore` confirmó clips, target y log excluidos.
- Hito local `feat: encode D3D11 frames with hardware H.264 Media Foundation transforms`. Identificar con `git log -1 --format=%H --grep="feat: encode D3D11"`. Sin push. Siguiente paso, auditoría independiente según [[10 Fases/Fase 02 - Codificacion]]. Fase 03 sin iniciar.

## Formato de nuevos registros
Fecha · agente · rama · objetivo · archivos modificados · comandos y resultados reales · decisiones · problemas · próximo paso · commit/push verificable.
