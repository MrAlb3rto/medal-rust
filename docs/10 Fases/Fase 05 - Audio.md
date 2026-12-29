# Fase 05 — Audio (WASAPI + AAC-LC)

29/12/2026 · Implementación, prueba end-to-end A/V (`--audio-test 4`, desfase **10,67 ms**) y **prueba real en juego validadas por Alberto** (se escucha el juego y el micrófono).

## Principios de consentimiento y arquitectura

- **Micrófono apagado por defecto** (requiere flag explícito `--mic`, mostrado claramente en consola como `MICRÓFONO ACTIVO`).
- **Audio del sistema (WASAPI loopback)** también opt-in explícito con `--audio` (no se abre ninguna captura si no se solicita).
- **Cero recodificación al exportar:** tanto H.264 como AAC-LC se almacenan ya comprimidos en búferes circulares acotados y se multiplexan intercalados en orden `PTS` con `MF_READWRITE_DISABLE_CONVERTERS = 1`.
- **Sincronía por reloj común QPC:** `pu64QPCPosition` (WASAPI) y `SystemRelativeTime` (WGC) comparten época QPC de 100 ns; al exportar se rebobinan ambas pistas respecto al origen del clip de vídeo.

## Entregables implementados

- [x] `crates/clip-core/src/audio.rs` (puro Rust, cero deps): `AudioRingBuffer` (`16 MiB` por defecto), `AudioPacket`, `AudioStreamConfig`, `AudioSnapshot`, `snapshot_aligned()`, `mix_stereo_f32()`, `f32_to_i16_stereo()` y `resample_to_stereo_f32()`.
- [x] `apps/clipapp/src/audio/aac.rs`: descubrimiento y activación del **AAC Encoder MFT** nativo de Windows (`48 kHz`, estéreo, `192 kbps`, AAC-LC L2 raw, extracción de `MF_MT_USER_DATA`).
- [x] `apps/clipapp/src/audio/mod.rs`: `list_devices()` (`--audio-devices`), `AudioCapture` en hilo MTA dedicado (`wasapi-audio`), WASAPI shared-mode loopback y micrófono opcional, relleno de silencio alineado a QPC para evitar deriva en pausas silenciosas, y `encode_sine_into()` para `--audio-test`.
- [x] `apps/clipapp/src/encoder/replay.rs`: `ReplayHandle::set_origin_qpc()`, multiplexado intercalado vídeo+audio en `IMFSinkWriter` (`MF_READWRITE_DISABLE_CONVERTERS = 1`).
- [x] `apps/clipapp/src/encoder/mod.rs`: `audio_av_test()` y `verify_audio_track()` (decodificación AAC → PCM verificando EOS, pico no nulo y desfase A/V < 100 ms).
- [x] `apps/clipapp/src/main.rs`: `--audio-devices`, `--audio-test [1-30]`, `--audio`, `--mic` y telemetría `Audio buf:` en consola.
- [x] Solo una feature añadida al crate `windows` existente (`Win32_Media_Audio`). Cero dependencias externas nuevas.
- [x] `fmt`, `check`, **`33/33` tests** (`13` en `clip-core`, `20` en `clipapp`), `clippy -- -D warnings`, `release` (`827 904` bytes).

## Resultados reales verificados

- `--audio-devices`: `EXIT=0`, **8 salidas (loopback)** y **3 micrófonos** enumerados sin abrir captura.
- `--audio-test 4`: **`EXIT=0`**
  - Vídeo: `118` frames H.264 `1280×720`, `4,0000 s`, `Error máximo PTS = 0 × 100ns`.
  - Audio: `188` bloques AAC-LC → PCM (`48 kHz` estéreo `192 kbps`), `4,0107 s`, pico `8656/32767`, `EOS=true`.
  - **Desfase A/V medido: `10,67 ms`** (≈ medio bloque AAC de `21,33 ms`).
  - Clip generado: `clips/clip-720p30-4s-1798553571158532400.mp4` (`2 676 883` bytes).

## Cómo probar manualmente con juego real

```powershell
# Juego + audio del sistema (micrófono apagado) + atajo global Ctrl+Alt+F8
.\target\release\clipapp.exe --replay-pick 1080p60 15 2 30 --audio

# Juego + audio del sistema + micrófono explícito
.\target\release\clipapp.exe --replay-pick 1080p60 15 2 30 --audio --mic
```

## Pendiente antes de cerrar Fase 05

- [x] Probar `--replay-pick ... --audio` y `--audio --mic` en juego real y comprobar sincronía auditiva (golpes/disparos/voz) en reproductor externo. (Confirmado por Alberto: se escucha el juego y su micrófono.)
- [ ] Valorar captura de audio **por proceso** (`PROCESS_LOOPBACK_PARAMS` de Windows 11) frente a loopback de sistema completo para aislar el juego de Discord/Spotify (limitación documentada).
- [ ] Nombres legibles de dispositivos en `--audio-devices` (actualmente muestra IDs WASAPI; se añadirá `Win32_UI_Shell_PropertiesSystem` al crear la UI de Fase 07).
