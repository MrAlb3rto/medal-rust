# Entorno Windows 11

## Verificado el 29/12/2026
- Raíz efectiva de Git y Cargo en `C:\Users\alber\Documents\proyectos\medal-rust`. El vault es `docs`. La configuración personal de Obsidian está excluida.
- Windows 11 Pro x64, build 26300.10251. Ver [[06 Benchmarks]] para el equipo completo.
- Git 2.56.1.windows.2, rustc y Cargo 1.101.0, `stable-x86_64-pc-windows-msvc` activo y destino instalado. Visual Studio 18 Community, herramientas MSVC 14.52.37025 con `cl.exe` y `link.exe` x64, SDK 10.0.28000.0 con `windows.graphics.capture.interop.h` y `d3d11.lib`. Comprobados mediante rustup, vswhere, inspección de rutas, compilación y enlace.
- El PATH de la sesión no incluía Cargo. Se ajustó solo el proceso de PowerShell. La primera descarga de Windows requiere acceso a crates.io. Con caché funciona `--offline`.

## Preparación

Instalar [rustup](https://rust-lang.org/es/tools/install/) y, si falta el enlazador, Visual Studio Build Tools con desarrollo de escritorio C++ y Windows SDK. En PowerShell desde la raíz del proyecto ejecutar

```powershell
$env:Path = "$HOME\.cargo\bin;$env:Path"
.\scripts\check-env.ps1
rustup show
cargo check --workspace --all-targets --locked
cargo fmt --all -- --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo run --locked -p clipapp
cargo build --release --locked
```

Para instalar componentes ausentes usar `rustup component add rustfmt clippy`. La ejecución sin argumentos muestra ayuda. Pruebas que sí activan captura en [[10 Fases/Fase 01 - Captura]].

## Git privado

`git remote -v` no mostró entradas. Antes de sincronizar, Alberto debe verificar titular, URL, visibilidad privada y contenido del remoto. No incluir credenciales en URLs. Revisar `git status`, `git diff --cached --check` y los archivos preparados. El trabajo de esta sesión quedó local.
