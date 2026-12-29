# ClipApp (nombre provisional)

Grabadora local ligera de repeticiones para **Windows 11 x64**. Interfaz nativa Win32 original, sin Electron, sin WebView2, sin nube, sin telemetría y sin inyección de DLL en juegos.

**Versión `0.1.0` · Fases 00–11 · MIT License**

Ejecutar **`clipapp.exe`** directamente abre una **única ventana nativa sin terminal**, con dos pestañas integradas (**`Ajustes`** | **`Biblioteca`**), tarjetas redondeadas claro/oscuro, botones planos, instancia única y ocultado a la bandeja al pulsar **`X`**.

## Características principales

- **Captura GPU eficiente:** Windows Graphics Capture + D3D11 + conversión directa BGRA → NV12 con `VideoProcessorBlt` (`D3D11_VIDEO_USAGE_OPTIMAL_SPEED`) y `Flush()` para evitar bloqueos.
- **Codificación H.264 por hardware:** Media Foundation MFT D3D11 (`720p30`, `720p60`, `1080p30`, `1080p60`), `1–100 Mbps`, GOP `1–10 s`.
- **Búfer circular acotado en RAM (`128 MiB`):** alineado a GOP/keyframe con exportación MP4 asíncrona **sin recodificar vídeo ni audio** (`MF_READWRITE_DISABLE_CONVERTERS = 1`).
- **Atajo global configurable:** `MOD_NOREPEAT` y detección de conflictos (`0x80070581`). Por defecto `Ctrl+Alt+F8`.
- **Audio opt-in y sincronizado por QPC:** WASAPI loopback (juego/sistema) y micrófono **apagado por defecto** con consentimiento explícito, codificados a AAC-LC `48 kHz` estéreo `192 kbps`.
- **Gestión de sesión:** detección opcional con `--match <texto>` (si hay ambigüedad exige elegir en el selector de Windows), cambio de fuente en vivo (`N`), pausa/reanudación y recuperación automática ante pérdida DXGI (`200/500/1000 ms`, máx. 3 reintentos).
- **UI nativa y bandeja (`%APPDATA%\ClipApp\config.toml`):** tema claro/oscuro automático de Windows 11, escritura atómica de configuración, selector nativo de carpeta (`Examinar...`), ocultar a bandeja al cerrar (`X`), y **Salir** real desde el menú contextual.
- **Confirmación y preview:** aviso visual sin robar foco (`WS_EX_NOACTIVATE`) con **miniatura real** extraída del MP4 tras publicarlo y sonido asíncrono nativo; errores diferenciados.
- **Biblioteca local bajo demanda:** lista ordenada más reciente primero, vista previa real solo del clip seleccionado, `"Sin portada"` si no hay fotograma, abrir clip/carpeta y borrado con guardia y confirmación (`No` por defecto).

## Consumo medido (RTX 3060, GPU 3D al 99 %)

| Escenario | Resultado real |
|---|---|
| Binario `release` total (`IMAGE_SUBSYSTEM_WINDOWS_GUI`) | **`1 058 816` bytes (~1,01 MiB)** |
| Oculto en bandeja (reposo) | **`2,80 MiB` privados**, `279` handles, `0` temporizadores activos |
| Biblioteca abierta (68 clips + miniatura) | **`6,94 MiB` privados**, `403` handles |
| `--encode-test 1080p30 10 2 5` (GPU 99 %) | `150/150` (**0 drops**), `0,08 %` CPU, `116,45 MiB`, `p50 16,00 ms`, `PTS err 0` |
| `--encode-test 720p30 5 2 5` (GPU 99 %) | `150/150` (**0 drops**), `0,16 %` CPU, `97,55 MiB`, `p50 15,60 ms`, `PTS err 0` |
| `--encode-test 1080p60 15 2 5` (GPU 99 %) | `202/300` (`98` drops), `0,34 %` CPU, `118,48 MiB`, `p50 119,50 ms`, `PTS err 0` |
| `--audio-test 4` (vídeo + AAC-LC) | Desfase A/V **`10,67 ms`** (`EOS=true`, `PTS err 0`) |

> En equipos modestos o con la GPU al 99 %, `1080p30` o `720p30` mantienen el 100 % de los fotogramas sin descartes. La app nunca reduce la calidad seleccionada en silencio.

## Uso rápido

```powershell
# Abrir ClipApp (sin terminal; ventana única con pestañas Ajustes | Biblioteca)
.\target\release\clipapp.exe

# Arrancar directamente oculto en bandeja
.\target\release\clipapp.exe --tray

# Abrir directamente en la pestaña Biblioteca o listar por consola
.\target\release\clipapp.exe --library
.\target\release\clipapp.exe --clips
```

**Primeros pasos en la UI:**
1. Configura preset, duración (`15/30/60 s` o personalizado), atajo global y carpeta con **Examinar...**.
2. Marca audio del sistema y/o micrófono solo si quieres grabarlos (ambos vienen desactivados).
3. Pulsa **Guardar config** y luego **Elegir fuente**.
4. Puedes pulsar **X** o **A bandeja** para seguir jugando; tu atajo global seguirá guardando clips y mostrando el aviso con miniatura real.
5. Para cerrar de verdad, haz clic derecho en el icono de bandeja → **Salir**.

## Instalación, paquete portable y desinstalación (sin administrador)

```powershell
# Crear paquete ZIP portable + SHA256SUMS.txt en dist/
.\scripts\package-release.ps1

# Instalar por usuario en %LOCALAPPDATA%\ClipApp + acceso directo en Menú Inicio
.\scripts\install-local.ps1

# Desinstalar (conserva clips y configuración por defecto)
.\scripts\uninstall-local.ps1

# Desinstalar borrando también %APPDATA%\ClipApp\config.toml (nunca borra tus clips)
.\scripts\uninstall-local.ps1 -RemoveConfig
```

## Compilar y comprobar desde código fuente

Requisitos: Windows 11 x64, Rust estable MSVC (`x86_64-pc-windows-msvc`), herramientas C++ y Windows SDK.

```powershell
cargo fmt --all -- --check
cargo check --workspace --all-targets --locked --offline
cargo test --workspace --locked --offline
cargo clippy --workspace --all-targets --locked --offline -- -D warnings
cargo build --release --locked --offline
```

### Comandos CLI de diagnóstico

- `--windows` / `--audio-devices` / `--encoders` — inspección sin iniciar captura.
- `--config-test` / `--hotkey-test [COMBINACION]` / `--toast-test [ok|error]` — autopruebas rápidas.
- `--self-test` / `--encode-window` / `--encode-external` — pruebas WGC y ciclo de vida.
- `--encode-test` / `--encode-fixture` / `--encode-pick` — pruebas de codificación H.264 (`[preset] [Mbps] [GOP_s] [1-3600 s]`).
- `--replay-test` / `--replay-pick` — búfer circular en RAM (`--match <texto>`, `--hotkey <comb>`, `--audio`, `--mic`).
- `--audio-test [1-30]` — prueba A/V sintética con verificación de sincronía.
- `.\scripts\measure-gpu.ps1 -Preset 1080p60` — medición PDH de GPU/VRAM por PID.

## Limitaciones conocidas y trabajo pendiente

- Probado únicamente en **NVIDIA GeForce RTX 3060** (driver `621.47`, Windows 11 build `26300`). Falta validar en GPUs **AMD e Intel** y recuperación física ante TDR real.
- Pendientes pruebas prolongadas: estabilidad continua **≥30 min** jugando y comparativa controlada A/B/C de FPS medios y 1 % lows.
- Audio del sistema captura loopback global (valorar `PROCESS_LOOPBACK_PARAMS` por proceso y selector de dispositivo con nombres amigables en futuras versiones).
- El binario no está firmado digitalmente (SmartScreen puede mostrar aviso si se descarga de terceros).

## Licencia y documentación

Distribuido bajo licencia **MIT** ([LICENSE](LICENSE)). Notas técnicas, decisiones (ADR) y registros de progreso en `docs/` (vault de Obsidian, empieza por [[00 Inicio]]).
