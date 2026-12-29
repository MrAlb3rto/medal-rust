# ClipApp (nombre provisional)

Aplicación de clips de videojuegos, local, ligera y exclusiva de Windows 11. El proyecto es propio y su interfaz debe ser original.

**Estado al 29/12/2026** · Fase 01 en validación. El diagnóstico recibe texturas D3D11 mediante Windows Graphics Capture (WGC). No guarda imágenes ni vídeo y no usa audio. Sin argumentos solo muestra ayuda.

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

## Obsidian y colaboración

Abre `docs` como vault y entra en [[00 Inicio]] desde Obsidian. En el repositorio consulta [Estado](docs/01%20Estado.md), [pruebas manuales](docs/10%20Fases/Fase%2001%20-%20Captura.md) y [mediciones](docs/06%20Benchmarks.md). Antes de cambiar código lee `AGENTS.md`. Solo Git local, pendiente de verificar el destino privado con Alberto.
