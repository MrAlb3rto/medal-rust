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

## 29/12/2026 — Sesión 6 · Antigravity · main · Auditoría y optimización Fase 02

- Base `fabe3877fba74d67e68c465f1643a35a0e8fab12`. Remoto `origin` apunta a `https://github.com/MrAlb3rto/medal-rust.git` (`ahead 1`); `gh` CLI no instalado, por lo que no se pudo verificar en servidor si es privado y **no se hace push**.
- Investigación del cuello de botella (`60 → 23,4 FPS`) sin cerrar procesos ni cambiar ajustes del sistema:
  - `nvidia-smi` + `Get-Counter`: `RustClient.exe` (PID 12620) consumía `99 %` SM / `76–99 %` 3D; `serein.exe` (PID 18900) consumía `13,19 %` Video Encode (`19–23 %` en `nvidia-smi` durante los lotes posteriores). Enlace observado: **PCIe Gen 3 ×1** (máx. ×16), P0, `1935/7501/1695 MHz`, `131–135 W`, `62,5 °C`. HAGS no configurado en registro (`HwSchMode` ausente); plan *Alto rendimiento*.
  - Experimento aislado con `D3D11_QUERY_TIMESTAMP` (n=20): `CopySubresourceRegion = 0,029/0,030 ms`, `VideoProcessorBlt = 0,007/0,007 ms`, **espera en cola 3D WDDM = `31,703/33,829 ms`**.
  - `MODE C (PreConvNV12 + MF)` con la GPU saturada al 99 %: **`120/120 (60,2 FPS)`, `ProcessInput→Out` avg `1,94 ms`, p50 `1,38 ms`, p95 `4,38 ms`**. Descartados NVENC, Media Foundation y PCIe Gen 3 ×1 como causa.
  - `PIPE F4 (d=3, OPTIMAL_SPEED + Flush)`: `176/180 (59,0 FPS)`, `drop=2`, `e2e=25,6 ms`, `mft=15,6 ms` frente a `F1 (d=1, normal)` `80/180 (26,7 FPS)`, `drop=99`, `e2e=58,5 ms`.
- Cambios aplicados (sin nuevas dependencias ni features en `Cargo.toml`, sin `unsafe impl Send`):
  1. `apps/clipapp/src/encoder/gpu.rs`: `convert_direct(src, dst)` elimina el pool intermedio de 3 texturas BGRA y no retiene ninguna referencia COM a superficies WGC. Activa `D3D11_VIDEO_USAGE_OPTIMAL_SPEED`, `VideoProcessorSetStreamSourceRect` y fondo negro explícito `VideoProcessorSetOutputBackgroundColor` para barras SDR.
  2. `apps/clipapp/src/encoder/mod.rs`: `QUEUE_DEPTH = 4`, paso por `Nv12Slot { id, texture }` (`ID3D11Texture2D` es `Send`, mientras `IMFSample`/`IMFDXGIDeviceManager`/`IMFVideoSampleAllocatorEx` permanecen en `mf-h264`), `context.Flush()` inmediato tras `VideoProcessorBlt` y telemetría `blit_flush`.
  3. `apps/clipapp/src/encoder/transform.rs`: `api: ICodecAPI` cacheado en `Hardware`, `refill_slots()` mantiene hasta 4 leases NV12 pre-asignados respetando el tracking de `MFVideoSampleAllocatorEx`, intento de `B=0` movido tras `SetOutputType`/`SetInputType` (el driver NVIDIA sigue devolviendo `0x80070057`, se mantiene validación estricta `PTS=DTS`), política `should_drop_oldest_live` que solo evicta al llenarse `QUEUE_DEPTH` sin descartar `PTS=0`.
  4. `apps/clipapp/src/encoder/mp4.rs`: percentiles `p50`/`p95` añadidos para `latencia_ms` y `ProcessInput→salida_ms`.
- Validación de contenedores MP4 (inspector de cajas): `diagnostic-1080p60-1798549723661778200.mp4` (`avc1` `1920×1080`, `avcC` Main L4.2 `SPS=25B/PPS=4B`, sin `ctts`, `stss=[1,121]`, `stts=1`, `3,0000 s`), `diagnostic-1080p60-1798549746244665200.mp4` (`--encode-window`, `stss=[1,56]`, `2,5777 s`, `stts=70`), `diagnostic-720p30-1798549750653708700.mp4` (`--encode-external`, `1280×720`, Main L3.1 `SPS=23B/PPS=4B`, sin `ctts`, `stss=[1,45,91]`, `4,4165 s`). Observación: `IMFSinkWriter` no emite caja `colr` (`nclx` BT.709); anotado para añadir en Fase 03/pulido.
- Pruebas ejecutadas (todas **PASS**): `cargo fmt --all`, `cargo check --workspace --all-targets --locked --offline`, `cargo test --workspace --locked --offline` (`16/16`), `cargo clippy --workspace --all-targets --locked --offline -- -D warnings`, `cargo build --release --locked --offline` (`615 424` bytes), `measure-gpu.ps1 -Preset 1080p60`, `--encode-test` ×4 presets + `720p30 5 1 3`, `--encode-fixture` ×4 presets, `--self-test`, `--encode-window` y `--encode-external`. Resultados comparativos antes/después en [[06 Benchmarks]].
- Pruebas no realizadas: comparativa de FPS/1 % lows con juego real sin/con captura/con encoder, estabilidad de codificación ≥30 min, pasada `1080p60` con GPU despejada e inspección visual de color en reproductor independiente.
- Decisión: **No cerrar Fase 02 ni avanzar a Fase 03** sin las pruebas pendientes anteriores y confirmación de Alberto.
- Commit local: registrado en `main` tras esta actualización documental (`git log -1 --oneline`). Sin push por visibilidad no verificada de `origin`.

## 29/12/2026 — Sesión 7 · Codex + Antigravity · main · Corrección de script GPU y diagnósticos largos (3600 s)

- Base `a530556` (ya en `origin/main`). Codex implementó la corrección de `measure-gpu.ps1`, errores descriptivos de E/S/MF, diagnósticos de 1–3600 s con streaming de PTS en temporal `FILE_FLAG_DELETE_ON_CLOSE`, histogramas fijos de 80 008 bytes y cierre anticipado seguro. Antigravity tomó el relevo tras agotarse los créditos de Codex para auditar el diff, verificar `fmt`/`check`/`test`/`clippy`/`release`, comprobar `measure-gpu.ps1` en Windows PowerShell 5.1 con directorio protegido, completar este registro y cerrar el commit local.
- Causa raíz de `HRESULT(0x80004005)` / os error 5 en `measure-gpu.ps1`: `[System.Diagnostics.ProcessStartInfo]` no fijaba `WorkingDirectory`, por lo que al diferir `[Environment]::CurrentDirectory` (p. ej. `C:\Program Files`) de `$PWD`, `std::fs::create_dir_all("clips")` intentaba crear `C:\Program Files\clips` tras inicializar MFT y leer SPS/PPS. Corregido fijando `$start.WorkingDirectory = $root`, redirigiendo stderr y añadiendo operación, ruta y HRESULT Win32 (`0x80070005`) en `mp4.rs`.
- Archivos modificados: `README.md`, `apps/clipapp/Cargo.toml` (`Win32_Storage_FileSystem`), `apps/clipapp/src/{capture,desktop,main,metrics}.rs`, `apps/clipapp/src/encoder/{mod,mp4,transform}.rs`, `scripts/measure-gpu.ps1`, y documentación del vault (`00 Inicio`, `01 Estado`, `02 Roadmap`, `03 Registro`, `05 Arquitectura`, `06 Benchmarks`, `07 Entorno Windows`, `ADR-004`, `Fase 00`, `Fase 02`). Sin nuevas dependencias Cargo ni cambios de sistema.
- Resultados manuales confirmados por Alberto: RTX 3060 en PCIe 3.0 ×16, grabación de Spotify correcta, 30 s de videojuego real visualmente correctos, `1080p60` sintético `420/420` (CPU `0,50 %`, privada `116,02 MiB`, latencia media `3,244 ms`, 0 descartes/errores PTS) y `720p30` sintético `210/210` (CPU `0,07 %`, privada `96,64 MiB`, latencia media `1,781 ms`, 0 descartes/errores PTS).
- Evidencia de sesión (Codex + verificación de cierre de Antigravity):
  - `measure-gpu.ps1 -Preset 1080p60`: 5/5 PASS en PowerShell 7.7.0 con directorio .NET protegido (`C:\Program Files`) + verificación adicional PASS en Windows PowerShell 5.1 por Antigravity (`dedicated 43,82 MiB`, `shared 11,72 MiB`, 5 muestras PDH válidas de `videoencode ~3,0 %`).
  - Prueba sintética `150 s` (`target/phase2-150s.log`): `9000` entradas, `4045` salidas, `150,0000 s`, error PTS `0`, RAM privada plana `119,79–120,03 MiB` del minuto 1 al final.
  - Cierre anticipado real (`--encode-window 720p30 5 2 3600`, `WM_CLOSE` a los `75 s`): `1762` frames decodificados, `74,4373 s`, error PTS máx. `0,0332 ms`, privada `93,35–93,68 MiB`, `handles=640`, salida `0`.
  - Suite verificada por Antigravity: `cargo fmt --all -- --check`, `cargo check --workspace --all-targets --locked --offline`, `cargo test --workspace --locked --offline` (`21/21`), `cargo clippy --workspace --all-targets --locked --offline -- -D warnings`, `cargo build --release --locked --offline` (`617 472` bytes).
- Pendiente para cerrar Fase 02: prueba de estabilidad de codificación ≥30 min y comparativa de FPS/1 % lows con videojuego real (A/B/C según [[10 Fases/Fase 02 - Codificacion]]). Sin push desde Antigravity por no disponer de `gh` CLI/token para re-verificar en vivo la visibilidad privada de `origin` (Codex reportó haberla verificado previamente por API).

## 29/12/2026 — Sesión 8 · Antigravity · main · Fase 03 Búfer circular y exportación MP4 sin recodificar

- Autorización: Alberto indicó que probó 2 min de grabación real sin incidencias y pidió iniciar Fase 03 (los criterios de 30 min y comparativa de FPS quedan pendientes, no marcados como cerrados). Base `cd9db39`.
- Archivos creados/modificados:
  - `crates/clip-core/src/replay.rs` (nuevo) y `crates/clip-core/src/lib.rs`: `ReplayBuffer`, `ReplayConfig`, `StreamConfig`, `Packet`, `Snapshot`, `ReplayStats` en Rust puro sin dependencias externas.
  - `apps/clipapp/src/encoder/replay.rs` (nuevo): `ReplayHandle`, `ReplaySink` (cero E/S de disco durante captura) y `ReplayExporter` asíncrono (`mp4-export`, cola `MAX_PENDING_EXPORTS = 2`, `IMFSinkWriter` con `MF_READWRITE_DISABLE_CONVERTERS = 1`, temporal `FILE_FLAG_DELETE_ON_CLOSE`, verificación en proceso hijo y rename atómico).
  - `apps/clipapp/src/encoder/{mod,mp4,transform}.rs`, `apps/clipapp/src/{capture,desktop,main}.rs`: integración de `--replay-test` y `--replay-pick` (`S`/`F8` enfocado para guardar, `Espacio` pausa y limpia segmento, `Esc`/`X`/bandeja espera exportaciones y sale). Sin nuevas dependencias Cargo.
  - Docs actualizados: `00 Inicio`, `01 Estado`, `02 Roadmap`, `03 Registro`, `06 Benchmarks` y nueva ficha `10 Fases/Fase 03 - Replay Buffer.md`.
- Resultados reales:
  - `cargo fmt --all -- --check`: OK.
  - `cargo check --workspace --all-targets --locked --offline`: OK.
  - `cargo test --workspace --locked --offline`: **27/27 OK** (`7` en `clip-core`, `20` en `clipapp`).
  - `cargo clippy --workspace --all-targets --locked --offline -- -D warnings`: OK (0 avisos).
  - `cargo build --release --locked --offline`: OK (`742 400` bytes).
  - `--replay-test 720p30 10 2 5 8`: `EXIT=0`, `evict_gops=1 evict_pkts=53`, snapshot en vivo `178` frames / `6,900 s` (`truncado=false`), decodificado completo con error PTS `0`, `CPU=0,24 %`, privada `101,89 MiB`, `handles=570`, `export=859 ms`.
  - `--replay-test 1080p60 15 2 4 7`: `EXIT=0`, `evict_gops=1 evict_pkts=57`, snapshot en vivo `158` frames / `5,800 s` (`truncado=false`), decodificado completo con error PTS `0`, `CPU=0,26 %`, privada `119,77 MiB`, `handles=573`, `export=797 ms`.
  - Regresiones `--self-test` y `--encode-test 720p30 5 1 3`: ambos `EXIT=0`.
- Pendiente: `--replay-pick` interactivo en juego real, reproducción externa, prueba de 30 min con búfer lleno y Fase 04 (hotkeys globales).

## 29/12/2026 — Sesión 9 · Antigravity · main · Fase 04 Atajo global (Primer MVP técnico)

- Alberto confirmó que `--replay-pick` generó clips correctamente usando `S` y `F8`. Base `7cbe1b9`.
- Archivos creados/modificados:
  - `crates/clip-core/src/hotkey.rs` (nuevo) y `crates/clip-core/src/lib.rs`: `Hotkey`, `Modifiers`, `DEFAULT_HOTKEY = "Ctrl+Alt+F8"`, `MOD_NOREPEAT = 0x4000`, parser estricto y `Display`.
  - `apps/clipapp/Cargo.toml`: habilitada feature `Win32_UI_Input_KeyboardAndMouse` del mismo crate `windows` (0 dependencias externas nuevas).
  - `apps/clipapp/src/desktop.rs`: `GlobalHotkey` RAII (`RegisterHotKey`/`UnregisterHotKey`), traducción de `0x80070581` (`ERROR_HOTKEY_ALREADY_REGISTERED`), `Event::Hotkey(i32)` y `self_test_hotkey`.
  - `apps/clipapp/src/main.rs`: flag `--hotkey <COMBINACION>` en `--replay-pick`, cooldown `250 ms`, medición `atajo → snapshot encolado` en ms y comando `--hotkey-test`.
  - Docs actualizados: `00 Inicio`, `01 Estado`, `02 Roadmap`, `03 Registro` y nueva ficha `10 Fases/Fase 04 - Atajo Global.md`.
- Resultados reales:
  - `cargo fmt --all -- --check`: OK.
  - `cargo check --workspace --all-targets --locked --offline`: OK.
  - `cargo test --workspace --locked --offline`: **30/30 OK** (`10` en `clip-core`, `20` en `clipapp`).
  - `cargo clippy --workspace --all-targets --locked --offline -- -D warnings`: OK (0 avisos).
  - `cargo build --release --locked --offline`: OK (`759 808` bytes).
  - `--hotkey-test` (`Ctrl+Alt+F8`) y `--hotkey-test Alt+F9`: **PASS**, conflicto `0x80070581` detectado y liberado al salir. `--hotkey-test Ctrl+BadKey`: rechazado con `EXIT=1`.
- Pendiente: validación interactiva de `Ctrl+Alt+F8` y pulsación mantenida dentro de un videojuego real, estabilidad ≥30 min y comparativa FPS.

## 29/12/2026 — Sesión 10 · Antigravity · main · Fase 05 Audio (WASAPI + AAC-LC)

- Alberto confirmó que el atajo global de Fase 04 funciona dentro del juego. Base `3a07f72`.
- Archivos creados/modificados:
  - `crates/clip-core/src/audio.rs` (nuevo) y `crates/clip-core/src/lib.rs`: `AudioRingBuffer` (`16 MiB`), `snapshot_aligned()`, mezcla estéreo `f32`, `f32_to_i16_stereo()` y `resample_to_stereo_f32()`.
  - `apps/clipapp/Cargo.toml`: habilitada feature `Win32_Media_Audio` del mismo crate `windows` (0 dependencias externas nuevas).
  - `apps/clipapp/src/audio/aac.rs` y `apps/clipapp/src/audio/mod.rs` (nuevos): encoder nativo Windows **AAC Encoder MFT** (`48 kHz` estéreo `192 kbps` LC), captura WASAPI shared-mode (`--audio` loopback, `--mic` apagado por defecto con consentimiento explícito), `--audio-devices` y `encode_sine_into()`.
  - `apps/clipapp/src/encoder/{mod,replay}.rs` y `apps/clipapp/src/main.rs`: `origin_qpc` compartido entre vídeo y audio, multiplexado intercalado sin recodificar (`MF_READWRITE_DISABLE_CONVERTERS = 1`), `--audio-test [1-30]` y telemetría `Audio buf:`.
  - Docs actualizados: `00 Inicio`, `01 Estado`, `02 Roadmap`, `03 Registro`, `06 Benchmarks` y nueva ficha `10 Fases/Fase 05 - Audio.md`.
- Resultados reales:
  - `cargo fmt --all -- --check`: OK.
  - `cargo check --workspace --all-targets --locked --offline`: OK.
  - `cargo test --workspace --locked --offline`: **33/33 OK** (`13` en `clip-core`, `20` en `clipapp`).
  - `cargo clippy --workspace --all-targets --locked --offline -- -D warnings`: OK (0 avisos).
  - `cargo build --release --locked --offline`: OK (`827 904` bytes).
  - `--audio-devices`: `EXIT=0` (`8` salidas loopback, `3` micrófonos).
  - `--audio-test 4`: `EXIT=0`, `118` frames H.264 `720p30` (`4,0000 s`, error PTS `0`) + `188` bloques AAC-LC (`4,0107 s`, pico `8656/32767`, `EOS=true`), **desfase A/V `10,67 ms`**.
- Pendiente: prueba real en juego con `--audio` y `--audio --mic`, loopback por proceso (aislar de Discord/Spotify), nombres amigables en UI (Fase 07), estabilidad ≥30 min y comparativa FPS.

## 29/12/2026 — Sesión 11 · Antigravity · main · Fase 06 Gestión de sesión

- Alberto confirmó que Fase 05 funciona en juego real (audio del juego y micrófono). Base `b6c82a8`.
- Archivos creados/modificados:
  - `crates/clip-core/src/session.rs` (nuevo) y `crates/clip-core/src/lib.rs`: `SessionState`, `SessionEvent`, `transition()`, `MAX_DEVICE_RESETS`, `recovery_backoff_ms()`, `should_retry_recovery()`, `WindowCandidate`, `MatchOutcome`, `resolve_candidates()` y `is_capturable_window_filter()`.
  - `apps/clipapp/src/session.rs` (nuevo): `list_windows()` (máx. 256 ventanas, solo nombre base `.exe`), `print_windows()` (`--windows`), `create_item_for_window()` y `resolve_source()` (exige selector manual ante ambigüedad o 0 coincidencias).
  - `apps/clipapp/src/capture.rs`: política de recuperación compartida desde `clip-core` y campo `Stats::recovering`.
  - `apps/clipapp/src/desktop.rs`: `WindowMode` (`Inspect`/`Encode`/`Replay`), tecla `N` (`Event::ChangeSource`) y `Tray::set_state(SessionState)`.
  - `apps/clipapp/src/main.rs`: `CliFlags`, `--windows`, `--match <texto>`, permanencia en `SourceClosed` en `--replay-pick`, cambio de fuente en vivo conservando estado si se cancela y telemetría silenciosa cuando no hay fuente activa.
  - Docs actualizados: `00 Inicio`, `01 Estado`, `02 Roadmap`, `03 Registro` y nueva ficha `10 Fases/Fase 06 - Gestion de Sesion.md`.
- Cero dependencias externas y cero features nuevas en `Cargo.toml`.
- Resultados reales:
  - `cargo fmt --all -- --check`: OK.
  - `cargo check --workspace --all-targets --locked --offline`: OK.
  - `cargo test --workspace --locked --offline`: **37/37 OK** (`17` en `clip-core`, `20` en `clipapp`).
  - `cargo clippy --workspace --all-targets --locked --offline -- -D warnings`: OK (0 avisos).
  - `cargo build --release --locked --offline`: OK (`875 008` bytes).
  - `--windows`: `EXIT=0` (10 ventanas capturables filtradas y ordenadas).
  - `--hotkey-test`: `EXIT=0`, **PASS**.
  - `--self-test`: `EXIT=0`, **PASS** (`122` frames antes de pausa, `78` tras reanudar, `0` `fmt_err`, `0` `resets`, `449` handles).
- Pendiente: validación manual de `--match` (único/ambiguo), tecla `N` (cancelar/cambiar) y cierre de fuente en `--replay-pick`, además de recuperación TDR física, estabilidad ≥30 min y comparativa FPS.

## 29/12/2026 — Sesión 12 · Antigravity · main · Fase 07 Bandeja y configuración

- Alberto confirmó que Fase 06 funciona correctamente. `main` sincronizado con `origin/main` en `b8e111b`.
- Archivos creados/modificados:
  - `crates/clip-core/src/config.rs` (nuevo) y `crates/clip-core/src/lib.rs`: `VideoPreset`, `ToastPosition`, `AppConfig`, validación, parser/serializador TOML sin dependencias y 4 tests.
  - `apps/clipapp/src/config.rs` (nuevo): carga/guardado atómico en `%APPDATA%\ClipApp\config.toml`, `open_folder()` (`ShellExecuteW`), `to_encoder_config()` y `--config-test`.
  - `apps/clipapp/src/encoder/replay.rs`: `ReplayExporter::save_to()` para escribir en la carpeta configurada.
  - `apps/clipapp/src/desktop.rs`: `SOURCE_CLOSED_MSG`, `WakeOwner::from_hwnd()` y `GlobalHotkey::register_hwnd()`.
  - `apps/clipapp/src/ui.rs` (nuevo): ventana nativa Win32 original (`510×600`, Segoe UI, claro/oscuro DWM), menú contextual en bandeja, swap atómico de hotkey (`1 ↔ 2`), ocultar al cerrar y salir de verdad.
  - `apps/clipapp/src/main.rs`: `--ui`, `--tray`, `--config-test`.
  - `apps/clipapp/Cargo.toml`: añadidas `Win32_Graphics_Dwm` y `Win32_System_Registry` al mismo crate `windows` (0 dependencias externas nuevas).
  - Docs actualizados: `00 Inicio`, `01 Estado`, `02 Roadmap`, `03 Registro`, `Fase 06` y nueva ficha `10 Fases/Fase 07 - Bandeja y Configuracion.md`.
- Resultados reales:
  - `cargo fmt --all -- --check`, `cargo check --workspace --all-targets --locked --offline`, `cargo clippy --workspace --all-targets --locked --offline -- -D warnings`: OK (0 avisos).
  - `cargo test --workspace --locked --offline`: **41/41 OK** (`21` en `clip-core`, `20` en `clipapp`).
  - `cargo build --release --locked --offline`: OK (**`959 488` bytes**).
  - `--config-test`: `EXIT=0`, **PASS**. `--hotkey-test`: `EXIT=0`, **PASS**.
  - Smoke `--ui`: abierta en reposo `PrivateMiB=2,98`, `WorkingSetMiB=19,86`, `Handles=304`, `CPU=0,141 s`; tras `CloseMainWindow()`: `HasExited=false`, `WindowHandle=0`, `PrivateMiB=2,95`, `Handles=304`, `CPU=0,141 s`.
- Pendiente: prueba visual/interactiva de `--ui` y `--tray` por Alberto antes de pasar a Fase 08.

## 29/12/2026 — Sesión 13 · Antigravity · main · Fase 08 Confirmación y preview

- Alberto probó `--ui` (le gustó) y reportó que faltaban el aviso visual y el sonido al guardar clip (alcance exacto de Fase 08). Base `0a3797d`.
- Archivos creados/modificados:
  - `crates/clip-core/src/toast.rs` (nuevo) y `crates/clip-core/src/lib.rs`: `ToastKind`, `WorkArea`, `ToastRect`, `compute_toast_rect()`, `fit_thumbnail()`, `format_clip_meta()` y 4 tests.
  - `apps/clipapp/src/encoder/thumb.rs` (nuevo), `encoder/mod.rs` y `encoder/replay.rs`: extracción de 1 fotograma real (`144×81` BGRA) tras publicar el MP4 con `MFCreateSourceReaderFromURL`, `ExportSummary.thumbnail` y `ReplayExporter::start_with_wake()`.
  - `apps/clipapp/src/desktop.rs`: `EXPORT_DONE_MSG` y `WakeOwner::notify_export_done()`.
  - `apps/clipapp/src/toast.rs` (nuevo): `ToastWindow` (`WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`), esquinas redondeadas DWM, `PlaySoundW` (`SystemAsterisk` / `SystemHand`) y `--toast-test [ok|error]`.
  - `apps/clipapp/src/ui.rs` y `apps/clipapp/src/main.rs`: respuesta instantánea en `ExportDone`, avisos/sonidos diferenciados para éxito/error y `--toast-test`.
  - Docs actualizados: `00 Inicio`, `01 Estado`, `02 Roadmap`, `03 Registro`, `Fase 07` y nueva ficha `10 Fases/Fase 08 - Confirmacion y Preview.md`.
- Cero dependencias externas y cero features nuevas en `Cargo.toml`.
- Resultados reales:
  - `cargo fmt --all -- --check`, `cargo check --workspace --all-targets --locked --offline`, `cargo clippy --workspace --all-targets --locked --offline -- -D warnings`: OK (0 avisos).
  - `cargo test --workspace --locked --offline`: **46/46 OK** (`25` en `clip-core`, `21` en `clipapp`).
  - `cargo build --locked --offline` (`debug`): OK (`1 903 104` bytes).
  - `cargo build --release --locked --offline`: `os error 5` al reemplazar `target\release\clipapp.exe` (abierto por el usuario en PID `13356`; no cerrado).
  - `.\target\debug\clipapp.exe --toast-test ok`: `EXIT=0`, `miniatura=true`.
  - `.\target\debug\clipapp.exe --toast-test error`: `EXIT=0`, `miniatura=false`.
- Pendiente: cerrar PID `13356`, recompilar `release` y validar en partida real.

## 29/12/2026 — Sesión 14 · Antigravity · main · Fase 09 Biblioteca de clips

- Alberto confirmó que Fase 08 funciona muy bien. `main` sincronizado con `origin/main` en `11632a2`.
- Archivos creados/modificados:
  - `crates/clip-core/src/library.rs` (nuevo) y `crates/clip-core/src/lib.rs`: `ClipEntry`, `is_published_mp4()`, `sort_newest_first()`, `format_bytes()`, `format_entry_row()`, `format_library_summary()` y 3 tests.
  - `apps/clipapp/src/library.rs` (nuevo): `list_clips()` (máx. 500), `open_clip()`, `reveal_clip()`, `delete_clip_guarded()`, `print_clips()` y 1 test de seguridad.
  - `apps/clipapp/src/library_ui.rs` (nuevo): ventana Win32 bajo demanda (`596×408`, claro/oscuro DWM, miniatura real solo del clip seleccionado, confirmación `No` por defecto, refresco automático al guardar).
  - `apps/clipapp/src/ui.rs` y `apps/clipapp/src/main.rs`: botón **Biblioteca**, menú en bandeja, `--library` y `--clips`.
  - Docs actualizados: `00 Inicio`, `01 Estado`, `02 Roadmap`, `03 Registro`, `Fase 08` y nueva ficha `10 Fases/Fase 09 - Biblioteca de Clips.md`.
- Cero dependencias externas y cero features nuevas en `Cargo.toml`.
- Resultados reales:
  - `cargo fmt --all -- --check`, `cargo check --workspace --all-targets --locked --offline`, `cargo clippy --workspace --all-targets --locked --offline -- -D warnings`: OK (0 avisos).
  - `cargo test --workspace --locked --offline`: **50/50 OK** (`28` en `clip-core`, `22` en `clipapp`).
  - `cargo build --release --locked --offline`: OK (**`1 056 768` bytes**).
  - `--clips`: `EXIT=0`, **68 clips · 757,6 MiB**.
  - Smoke `--library`: `PrivateMiB=6,94`, `WorkingSetMiB=27,58`, `Handles=403`, cierre limpio `HasExited=true`.
- Pendiente: validación manual interactiva antes de pasar a Fase 10 (Rendimiento y compatibilidad).

## 29/12/2026 — Sesión 15 · Antigravity · main · Fixes biblioteca/carpeta + Benchmarks Fase 10

- Alberto validó la galería y pidió: (1) elegir carpeta de clips con selector nativo y (2) corregir el crash al clicar clips sin portada. Autorizó pasar a Fase 10. Base `2aeb6d7`.
- Causa raíz del crash: `reload_list()` y `on_selection_changed()` mantenían `LIB_STATE.borrow_mut()` mientras llamaban a `SetWindowTextW`, `SendMessageW` y `MFCreateSourceReaderFromURL` (que pueden despachar mensajes STA reentrantes que llaman a `LIB_STATE.borrow()`).
- Archivos modificados/creados:
  - `apps/clipapp/src/library_ui.rs`: desacoplado `RefCell` de todas las llamadas Win32/MF, `catch_unwind` al decodificar portada y etiqueta `"Sin portada"`.
  - `apps/clipapp/src/encoder/thumb.rs`: test `downscale_rejects_short_or_zero_stride_buffers`.
  - `apps/clipapp/src/config.rs` y `apps/clipapp/src/ui.rs`: `pick_folder()` (`IFileOpenDialog` + `FOS_PICKFOLDERS`) y botón **`Examinar...`** con guardado atómico y refresco de biblioteca.
  - Docs actualizados: `00 Inicio`, `01 Estado`, `02 Roadmap`, `03 Registro`, `06 Benchmarks`, y nueva ficha `10 Fases/Fase 10 - Rendimiento y Compatibilidad.md`.
- Resultados reales (`fmt`, `check`, **`51/51` tests**, `clippy -- -D warnings`, `release` **`1 071 104` bytes**):
  - RTX 3060 (driver `621.47`, GPU 99 %, PCIe 3.0 ×1): `720p30` `150/150` (`0` drops, `0,16 %` CPU, `p50 15,60 ms`), `720p60` `211/300` (`89` drops, `0,34 %` CPU, `p50 116,90 ms`), `1080p30` `150/150` (`0` drops, `0,08 %` CPU, `p50 16,00 ms`), `1080p60` `202/300` (`98` drops, `0,34 %` CPU, `p50 119,50 ms`), `--replay-test 1080p60 15 2 5 8` (`285` frames exportados en `1,04 s`, `0,50 %` CPU, `PTS err 0`).
- Pendiente: soak ≥30 min en juego real, comparativa A/B/C FPS/1 % lows, GPUs AMD/Intel y confirmación para Fase 11 (Distribución).

## 29/12/2026 — Sesión 16 · Antigravity · main · Fase 11 Distribución (v0.1.0)

- Alberto validó los fixes de biblioteca/carpeta y autorizó Fase 11. `main` sincronizado con `origin/main` en `9d492c0`.
- Archivos creados/modificados:
  - `LICENSE` (MIT, 2026), `.gitignore` (`dist/`), `README.md` (guía completa `v0.1.0`).
  - `scripts/package-release.ps1`, `scripts/install-local.ps1` y `scripts/uninstall-local.ps1` (por usuario sin admin, guardia de proceso por ruta destino, `SHA256SUMS.txt`, preserva clips/config por defecto).
  - Docs actualizados: `00 Inicio`, `01 Estado`, `02 Roadmap`, `03 Registro` y nueva ficha `10 Fases/Fase 11 - Distribucion.md`.
- Resultados reales:
  - `.\scripts\package-release.ps1`: `dist\ClipApp-0.1.0-win11-x64.zip` (**`457 489` bytes**, SHA-256 `fd9233ab31589ff4b67e7fdd1fd6acd8a8da710f1c3b60c491cae2c9cb181d1a`).
  - Ciclo aislado en `%TEMP%`: extracción → `install-local.ps1` → `SHA256_MATCH=True` (`29a9216a394b410c8bb78b1f65a25657b76f308cc8db2946849771869486aa20`) → `clipapp.exe --config-test` (`EXIT=0`) → `uninstall-local.ps1` (`INSTALLED_EXISTS_AFTER_UNINSTALL=False`).
- Pendiente para publicación pública: firma digital Authenticode y validaciones ampliadas de Fase 10 (soak 30 min, FPS A/B/C, AMD/Intel, TDR físico).

## 29/12/2026 — Sesión 17 · Antigravity · main · UI unificada sin terminal e instancia única

- Alberto pidió una interfaz más agradable, sin abrir ventana de terminal, en una sola ventana con pestañas y ocultado a bandeja al pulsar **X**. Base `322d424`.
- Archivos creados/modificados/eliminados:
  - `apps/clipapp/Cargo.toml`: features estándar `Win32_System_Console` y `Win32_Security` (0 dependencias externas nuevas).
  - `apps/clipapp/src/main.rs`: `#![cfg_attr(not(test), windows_subsystem = "windows")]`, `AttachConsole(ATTACH_PARENT_PROCESS)` solo con flags CLI, y lanzamiento directo de la UI sin argumentos.
  - `apps/clipapp/src/ui.rs`: ventana única moderna (`600×626`, centrada) con pestañas **`Ajustes`** | **`Biblioteca`**, tarjetas redondeadas (`RoundRect`), botones planos (`BS_OWNERDRAW`), punto de estado, instancia única (`CreateMutexW`), y `WM_CLOSE` → `SW_HIDE`.
  - `apps/clipapp/src/library_ui.rs`: eliminado (integrado dentro de `ui.rs`).
  - `apps/clipapp/src/encoder/mod.rs`: reexportado `extract_thumbnail_sized()`.
  - `scripts/install-local.ps1`, `README.md`, `00 Inicio`, `01 Estado` y `03 Registro`.
- Resultados reales:
  - `fmt`, `check`, **`51/51` tests**, `clippy -- -D warnings`, `release` (**`1 058 816` bytes**, **`PE_SUBSYSTEM=2`** GUI).
  - Runtime: abierta `2,80 MiB` privados / `279` handles / `0,109 s` CPU; tras `CloseMainWindow()`: `HasExited=false`, `WindowHandle=0`, `2,80 MiB`, `0,109 s` CPU; segunda instancia: `SecondExited=true`, `FirstRestored=true`.
- Pendiente: validación visual por Alberto de la nueva ventana unificada y `git push`.

## 29/12/2026 — Sesión 18 · Antigravity · main · Desplegable redondeado de fuentes y controles sin bordes cuadrados

- Alberto envió captura y pidió: (1) sustituir el selector grande de Windows por un desplegable propio redondeado y (2) redondear todos los bordes cuadrados (`COMBOBOX`, `EDIT`, `LISTBOX` y miniatura). Base `35789c5`.
- Archivos creados/modificados:
  - `apps/clipapp/src/session.rs`: añadidos `MonitorCandidate`, `list_monitors()`, `create_item_for_monitor()` y `pub fn create_item_for_window()`.
  - `apps/clipapp/src/dropdown.rs` (nuevo): popup redondeado claro/oscuro con *hover*, scroll por rueda, badges y cierre automático al perder foco / `Esc`.
  - `apps/clipapp/src/main.rs`: `mod dropdown;`.
  - `apps/clipapp/src/ui.rs`: desplegable propio en **`Elegir fuente ▾`** (pantallas + ventanas + fallback clásico opcional), `Preset` y `Posición` convertidos a pills redondeadas owner-drawn, quitado `WS_EX_CLIENTEDGE` en los 6 `EDIT` y `LISTBOX` con contenedores `RoundRect`, y miniatura recortada con `CreateRoundRectRgn`.
- Cero dependencias externas y cero features nuevas en `Cargo.toml`.
- Resultados reales: `fmt`, `check`, **`51/51` tests**, `clippy -- -D warnings`, `cargo build` (debug): OK. `cargo build --release`: `os error 5` por `clipapp.exe` abierto en sesión del usuario (no cerrado).
- Pendiente: cerrar ClipApp desde bandeja → **Salir**, compilar `release` y validar visualmente.

## 29/12/2026 — Sesión 19 · Antigravity · main · Logo incrustado en .exe y rediseño visual profesional

- Alberto aportó el nuevo logo (`1024×1024` ARGB transparente) y pidió añadirlo al `.exe` y darle una estética más profesional. Base `f65bb21`.
- Archivos creados/modificados:
  - `apps/clipapp/assets/clipapp.ico` (7 tamaños `16..256`), `clipapp.png` (`256×256`), `logo_36.bgra` (`36×36`), `clipapp.rc` (icono ID `1` + `VERSIONINFO`).
  - `apps/clipapp/build.rs`: compila el recurso Win32 con `rc.exe` del Windows SDK y lo enlaza en `clipapp.exe` (0 dependencias externas).
  - `apps/clipapp/src/ui.rs`: paleta medianoche/ámbar a juego con el logo (`#0E131D`/`#161E2E`/`#FF8A1E`), logo real `36×36` en cabecera + badge `0.1.0`, icono real en barra de tareas y bandeja (`load_app_icon()` con `std::ptr::without_provenance(1)`), 4 **toggle switches pill** en lugar de checkboxes cuadrados y pestañas en cápsula elevada.
  - `apps/clipapp/src/toast.rs`: misma paleta medianoche/ámbar.
- Resultados reales: `fmt`, `check`, **`51/51` tests**, `clippy -- -D warnings`, `release` (`PE_SUBSYSTEM=2`), icono y `VERSIONINFO` verificados en el binario, ZIP regenerado.

## 29/12/2026 — Sesión 20 · Antigravity · main · Barra integrada, selector visual con previews y fuente redondeada

- Alberto pidió: (1) integrar la barra de título con logo y botones en una sola pieza, (2) añadir previews reales bonitos de cada ventana al elegir fuente y (3) cambiar a una fuente más redondeada y gordita. Base `a664d7d`.
- Archivos creados/modificados:
  - `apps/clipapp/src/session.rs`: añadido `rect: (i32, i32, i32, i32)` a `MonitorCandidate`.
  - `apps/clipapp/src/source_picker.rs` (nuevo): galería modal redondeada de 2 columnas (`576×478`) con miniaturas reales `238×122` (`StretchBlt` `HALFTONE` para monitores, `PrintWindow` `PW_RENDERFULLCONTENT` con fallback para ventanas), *hover* ámbar, scroll y opción clásica.
  - `apps/clipapp/src/main.rs`: `mod source_picker;`.
  - `apps/clipapp/src/ui.rs`: ventana sin marco `WS_POPUP | WS_MINIMIZEBOX | WS_SYSMENU` (`584×588`) con `DWMWA_BORDER_COLOR`, cabecera unificada con **`—`** / **`×`** y arrastre `WM_NCHITTEST -> HTCAPTION`; `Elegir fuente ▾` abre `source_picker`.
  - `ui.rs`, `dropdown.rs`, `source_picker.rs`, `toast.rs`: tipografía **`Segoe UI Variable Display`** pesos `500/600/700`.
- Cero dependencias externas y cero features nuevas. `fmt`, `check`, **`51/51` tests**, `clippy -- -D warnings`, `release` (`PE_SUBSYSTEM=2`) y ZIP regenerados.

## 30/12/2026 — Sesión 21 · Antigravity · main · Captura sin borde Windows 11 y Pantalla 1 por defecto

- Alberto pidió: (1) quitar el borde rojo/coloreado que aparece al grabar una pantalla y (2) establecer por defecto siempre la **Pantalla 1** para clipear. Base `478ce4c`.
- Archivos modificados:
  - `apps/clipapp/Cargo.toml`: añadida feature estándar `Security_Authorization_AppCapabilityAccess` de `windows` (0 dependencias externas nuevas).
  - `apps/clipapp/src/capture.rs`: `try_disable_capture_border(&session)` solicita `GraphicsCaptureAccess::RequestAccessAsync(GraphicsCaptureAccessKind::Borderless)` y llama a `session.SetIsBorderRequired(false)` antes de `StartCapture()` cuando Windows lo permite.
  - `apps/clipapp/src/ui.rs`: al arrancar en `InitialTab::Settings`, selecciona e inicia automáticamente el monitor principal (`Pantalla 1`) con micrófono apagado por defecto y estado visible.
- Resultados reales: `fmt`, `check`, **`51/51` tests**, `clippy -- -D warnings`, `release` y ZIP regenerados.

## Formato de nuevos registros
Fecha · agente · rama · objetivo · archivos modificados · comandos y resultados reales · decisiones · problemas · próximo paso · commit/push verificable.
