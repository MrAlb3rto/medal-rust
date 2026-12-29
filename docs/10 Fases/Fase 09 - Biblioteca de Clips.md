# Fase 09 — Biblioteca de clips

29/12/2026 · Implementación, `release` y smoke tests completados (`50/50` tests, `--clips` con **68 clips · 757,6 MiB**, `--library` con **`6,94 MiB`** privados incluyendo miniatura real de un clip de 106 MiB). **Pendiente prueba interactiva manual de Alberto (doble clic, revelar en carpeta y borrado con confirmación).**

## Principios de seguridad y rendimiento

- **Bajo demanda:** la ventana de biblioteca no existe hasta que se abre y libera toda su memoria y GDI al cerrarse.
- **Sin precargar toda la carpeta:** solo decodifica **una miniatura real** (`144×81` BGRA) del clip seleccionado en ese momento. Escaneo acotado a `MAX_LIBRARY_ENTRIES = 500`.
- **Borrado seguro con guardia:** `delete_clip_guarded()` valida mediante `fs::canonicalize()` que el archivo esté directamente dentro de la carpeta configurada, sea archivo regular y sea un `.mp4` finalizado (rechaza `.partial.mp4`, `.tmp`, rutas externas o directorios). En UI exige `MessageBoxW` con botón predeterminado **`No`** (`MB_DEFBUTTON2`).
- **Editor fuera del MVP:** solo lista local, abrir archivo, revelar en carpeta y borrar con confirmación.

## Entregables implementados

- [x] `crates/clip-core/src/library.rs` (puro Rust, cero deps): `ClipEntry`, `is_published_mp4()`, `sort_newest_first()`, `format_bytes()`, `format_entry_row()`, `format_library_summary()` y 3 tests.
- [x] `apps/clipapp/src/library.rs`: `list_clips()`, `open_clip()`, `reveal_clip()` (`explorer.exe /select,"..."`), `delete_clip_guarded()`, `print_clips()` (`--clips`) y test de seguridad de borrado.
- [x] `apps/clipapp/src/library_ui.rs`: ventana Win32 original (`596×408`, Segoe UI, claro/oscuro DWM), lista más reciente primero, vista previa real bajo demanda, doble clic para abrir, revelar en carpeta, actualizar, borrar con confirmación (`No` por defecto) y refresco automático si está abierta al guardarse un clip.
- [x] `apps/clipapp/src/ui.rs` y `main.rs`: botón **Biblioteca**, entrada **Biblioteca de clips** en bandeja, `--library` y `--clips`.
- [x] Cero dependencias externas y cero features nuevas en `Cargo.toml`.

## Resultados reales verificados

- `cargo fmt --all -- --check`: OK.
- `cargo check --workspace --all-targets --locked --offline`: OK.
- `cargo test --workspace --locked --offline`: **50/50 OK** (`28` en `clip-core`, `22` en `clipapp`).
- `cargo clippy --workspace --all-targets --locked --offline -- -D warnings`: OK (0 avisos).
- `cargo build --release --locked --offline`: OK (**`1 056 768` bytes**).
- `.\target\release\clipapp.exe --clips`: `EXIT=0`, **68 clips · 757,6 MiB** ordenados del más reciente al más antiguo (sin `.partial.mp4` ni `.tmp`).
- Smoke test `.\target\release\clipapp.exe --library`:
  - Abierta con 68 clips y miniatura real del clip más reciente (`106,0 MiB`): `Title="ClipApp · Biblioteca de clips"`, **`PrivateMiB=6,94`**, `WorkingSetMiB=27,58`, `Handles=403`.
  - Tras `CloseMainWindow()`: `CloseReturned=true`, **`HasExited=true`**.

## Cómo probar manualmente

```powershell
# Listar clips en consola
.\target\release\clipapp.exe --clips

# Abrir biblioteca directamente
.\target\release\clipapp.exe --library

# O desde la app completa (botón "Biblioteca" o clic derecho en bandeja -> "Biblioteca de clips")
.\target\release\clipapp.exe --ui
```

## Pendiente antes de cerrar Fase 09

- [ ] Probar manualmente abrir clip (doble clic / botón), revelar en carpeta y cancelar/confirmar borrado.
