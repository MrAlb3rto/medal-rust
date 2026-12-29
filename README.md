# ClipApp (nombre provisional)

Aplicación de clips de videojuegos, local, ligera y exclusiva de Windows 11. El proyecto es propio y su interfaz debe ser original.

**Fase 02 · 29/12/2026** · Diagnóstico WGC y H.264 hardware en Windows 11 x64. La ejecución sin argumentos solo muestra ayuda. Solo los modos `--encode-*` escriben MP4 locales sin audio. El encoder exige Media Foundation y hardware compatible con D3D11.

## Compilar y probar

Windows 11 x64, Rust estable MSVC, herramientas C++ y Windows SDK. En PowerShell desde esta carpeta, si Rust no figura en PATH usa `$env:Path = "$HOME\.cargo\bin;$env:Path"`.

```powershell
cargo check --workspace --all-targets --locked
cargo fmt --all -- --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo build --release --locked
.\target\release\clipapp.exe
```

## Diagnóstico local

- `.\target\release\clipapp.exe --self-test` crea y captura exclusivamente una ventana de prueba propia. Comprueba texturas, tiempos, cambio de tamaño, pausa, reinicio y cierre. Espera el mensaje `PASS` y código 0. Deja las ventanas abiertas durante la prueba.
- `.\target\release\clipapp.exe --pick` abre el selector del sistema. Elige una ventana o monitor para autorizar su captura, o cancela. Para cambiar de fuente, sal y vuelve a ejecutar el comando.
- Con el diagnóstico enfocado, Espacio pausa o reanuda y Esc sale. En la bandeja usa clic izquierdo para pausar o reanudar y derecho para salir. La pausa libera la sesión. Al reanudar se reinician los contadores.
- La consola informa por sesión de FPS recibidos, descartes propios, tamaño, latencia entre aviso y lectura, CPU y memoria. `.\scripts\measure-gpu.ps1` repite la autoprueba y consulta contadores de GPU de ese proceso.

## Codificación de prueba

```powershell
.\target\release\clipapp.exe --encoders
.\target\release\clipapp.exe --encode-test 1080p60 15 2 7
.\target\release\clipapp.exe --encode-fixture 720p30 5 1 3
.\target\release\clipapp.exe --encode-window
.\target\release\clipapp.exe --encode-external
.\target\release\clipapp.exe --encode-pick 1080p60 15 2 6
.\scripts\measure-gpu.ps1 -Preset 1080p60
```

- `--encode-test` produce un patrón D3D11 en tiempo real. `--encode-fixture` genera el mismo patrón sin imponer ritmo de pared, esperando al encoder. Ambos prescinden de la captura de pantalla.
- `--encode-window` sin argumentos captura una ventana sintética propia con cambio de tamaño, pausa y reinicio. Con opciones, por ejemplo `--encode-window 720p30 5 2 120`, mantiene la fuente propia hasta el tiempo solicitado o el cierre manual. `--encode-external` inicia una prueba WinForms aislada con Windows PowerShell, comprueba el PID y captura únicamente su ventana.
- `--encode-pick` guarda la fuente elegida mediante el selector de Windows. Pausar finaliza el segmento y reanudar inicia otro. El archivo puede durar menos si la fuente no actualiza la imagen.
- Argumentos posicionales para test, fixture y pick de codificación, en orden: preset (`720p30`, `720p60`, `1080p30` o `1080p60`), Mbps (1–100), intervalo de claves en segundos (1–10), duración en segundos (1–3600). Valores iniciales `1080p60 15 2 6`. El driver puede rechazar combinaciones.
- Resultados en `clips/`. Solo se retira `.partial` tras finalizar y decodificar el MP4 completo. Si falla la validación, se informa del error. El nombre indica el preset solicitado. Consultar FPS reales y descartes en stdout.

Para terminar antes en `--encode-pick` o en la ventana temporizada, pulsa Esc con el diagnóstico enfocado, cierra su ventana o haz clic derecho en el icono de bandeja. Espera el mensaje `MP4 verificado` antes de cerrar la consola. Ctrl+C o terminar el proceso puede dejar un archivo parcial. Reserva espacio para el MP4 y el temporal de tiempos. Consulta el [protocolo de estabilidad y FPS](docs/10%20Fases/Fase%2002%20-%20Codificacion.md).

## Obsidian y colaboración

Abre `docs` como vault y entra en [[00 Inicio]] desde Obsidian. En el repositorio consulta [Estado](docs/01%20Estado.md), [pruebas manuales](docs/10%20Fases/Fase%2001%20-%20Captura.md) y [mediciones](docs/06%20Benchmarks.md). Antes de cambiar código lee `AGENTS.md`. El remoto origin está configurado. Verificar privacidad antes de sincronizar.
