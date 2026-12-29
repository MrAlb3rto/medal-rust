# Fase 04 — Atajo global (Primer MVP técnico)

29/12/2026 · Implementación y autoprueba de registro/conflicto/liberación completadas. **Pendiente prueba interactiva dentro de un videojuego real (`Ctrl+Alt+F8` o `--hotkey`).**

## Entregables implementados

- [x] Modelo y parser plataforma-independiente en `crates/clip-core/src/hotkey.rs` (`Hotkey`, `Modifiers`, `DEFAULT_HOTKEY = "Ctrl+Alt+F8"`). Soporta `Ctrl`/`Alt`/`Shift`/`Win` + `F1–F24`, `A–Z`, `0–9` y teclas nombradas (`Home`, `End`, `Insert`, `Delete`, `PageUp`, `PageDown`, `Pause`, `PrintScreen`, `ScrollLock`, `Space`). Rechaza duplicados, vacíos, solo modificadores o teclas desconocidas.
- [x] Flag **`MOD_NOREPEAT` (`0x4000`)** activado siempre en Win32 `RegisterHotKey` para evitar duplicados al mantener la tecla pulsada, más protección adicional por cooldown (`250 ms`) en `main.rs`.
- [x] Guard RAII `GlobalHotkey` en `apps/clipapp/src/desktop.rs`: traduce `ERROR_HOTKEY_ALREADY_REGISTERED` (`0x80070581`) a un mensaje claro en español y ejecuta `UnregisterHotKey` en `Drop` antes de destruir el `HWND`.
- [x] Integración en `--replay-pick` con `--hotkey <COMBINACION>` opcional y medición de latencia `atajo → snapshot encolado` en milisegundos.
- [x] Modo `--hotkey-test [COMBINACION]` que valida registro real, detección de conflicto duplicado y liberación limpia.
- [x] Solo una feature añadida al crate `windows` existente (`Win32_UI_Input_KeyboardAndMouse`). Cero dependencias externas nuevas.
- [x] `fmt`, `check`, **`30/30` tests** (`10` en `clip-core`, `20` en `clipapp`), `clippy -- -D warnings` y `release` (`759 808` bytes).

## Cómo probar el Primer MVP técnico (vídeo + atajo global)

```powershell
# Por defecto registra Ctrl+Alt+F8 globalmente
.\target\release\clipapp.exe --replay-pick 1080p60 15 2 30

# O elegir otro atajo personalizado
.\target\release\clipapp.exe --replay-pick 1080p60 15 2 30 --hotkey Alt+F9
```

1. Selecciona la ventana del juego y vuelve al juego (sin necesidad de enfocar ClipApp).
2. Mantén pulsado **`Ctrl+Alt+F8`** ~2 segundos → debe guardar **un solo clip** (sin duplicados por mantener la tecla).
3. Comprueba en consola la línea `Atajo 'Ctrl+Alt+F8' -> snapshot encolado en X.XXX ms`.
4. Prueba que `clips\clip-*.mp4` se reproduce correctamente.
5. Para probar conflicto real, abre una segunda instancia de `--replay-pick` con el mismo atajo → debe rechazarlo con mensaje claro y código 1.

## Pendiente antes de cerrar Fase 04

- [ ] Confirmar en persona `Ctrl+Alt+F8` (y un atajo personalizado) **desde dentro de un videojuego** manteniendo la tecla pulsada.
- [ ] Reevaluar si se requiere soporte de pantalla completa exclusiva o conflictos con overlays externos.
