//! Atomic local TOML persistence and Explorer folder opening for Windows 11.
use clip_core::config::AppConfig;
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};
use windows::{
    Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    core::{HSTRING, Result, w},
};

/// Returns `%APPDATA%\ClipApp\config.toml` (or local `config.toml` if unset).
pub fn default_config_path() -> PathBuf {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        PathBuf::from(appdata).join("ClipApp").join("config.toml")
    } else {
        PathBuf::from("config.toml")
    }
}

/// Resolves the configured clips directory (relative paths resolve against current dir).
pub fn resolve_clips_dir(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        PathBuf::from("clips")
    } else {
        PathBuf::from(trimmed)
    }
}

/// Loads config from `path`, returning `(default, false)` when the file does not exist yet.
pub fn load(path: &Path) -> Result<(AppConfig, bool)> {
    match fs::read_to_string(path) {
        Ok(content) => {
            let cfg = AppConfig::parse_toml(&content).map_err(|msg| {
                crate::fail(&format!(
                    "Configuración inválida ({}): {msg}",
                    path.display()
                ))
            })?;
            Ok((cfg, true))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok((AppConfig::default(), false)),
        Err(e) => Err(crate::fail(&format!(
            "No se pudo leer configuración '{}': {e}",
            path.display()
        ))),
    }
}

/// Validates and writes `cfg` atomically using a sibling `.tmp` file + `sync_all` + rename.
pub fn save_atomic(path: &Path, cfg: &AppConfig) -> Result<()> {
    cfg.validate().map_err(|m| crate::fail(&m))?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| {
            crate::fail(&format!(
                "No se pudo crear directorio '{}': {e}",
                parent.display()
            ))
        })?;
    }
    let tmp = path.with_extension("toml.tmp");
    let data = cfg.to_toml();
    let write_res = (|| -> std::io::Result<()> {
        let mut file = File::create(&tmp)?;
        file.write_all(data.as_bytes())?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(crate::fail(&format!(
            "No se pudo escribir '{}': {e}",
            tmp.display()
        )));
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(crate::fail(&format!(
            "No se pudo reemplazar '{}': {e}",
            path.display()
        )));
    }
    Ok(())
}

/// Creates `path` if missing and opens it in Windows Explorer.
pub fn open_folder(path: &Path) -> Result<()> {
    fs::create_dir_all(path).map_err(|e| {
        crate::fail(&format!(
            "No se pudo crear la carpeta '{}': {e}",
            path.display()
        ))
    })?;
    let target = HSTRING::from(path.as_os_str());
    // SAFETY: `ShellExecuteW` receives valid NUL-terminated operation and folder path strings.
    let result = unsafe { ShellExecuteW(None, w!("open"), &target, None, None, SW_SHOWNORMAL) };
    if (result.0 as isize) <= 32 {
        return Err(crate::fail(&format!(
            "No se pudo abrir la carpeta '{}' en el Explorador",
            path.display()
        )));
    }
    Ok(())
}

/// Converts persisted `AppConfig` into the encoder `Config` used by `Capture`.
pub fn to_encoder_config(cfg: &AppConfig) -> Result<crate::encoder::Config> {
    let args = [
        cfg.preset.as_str().into(),
        cfg.bitrate_mbps.to_string().into(),
        cfg.gop_seconds.to_string().into(),
        "3600".into(),
    ];
    crate::encoder::Config::parse(&args)
}

/// Verifies load default, atomic write, overwrite, reload and cleanup in `%TEMP%`.
pub fn self_test_config() -> Result<()> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| crate::fail("Reloj inválido"))?
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("clipapp-config-test-{stamp}"));
    let path = dir.join("config.toml");

    let cleanup = || {
        let _ = fs::remove_dir_all(&dir);
    };

    let res = (|| -> Result<()> {
        let (def, existed) = load(&path)?;
        if existed || def != AppConfig::default() {
            return Err(crate::fail(
                "La carga inicial no devolvió valores por defecto",
            ));
        }
        let custom = AppConfig {
            preset: clip_core::config::VideoPreset::P720_60,
            bitrate_mbps: 12,
            gop_seconds: 1,
            clip_seconds: 45,
            hotkey: clip_core::hotkey::Hotkey::parse("Ctrl+Shift+F9")
                .map_err(|m| crate::fail(&m))?,
            system_audio: true,
            microphone: false,
            clips_dir: r"clips\pruebas".to_owned(),
            sound_enabled: false,
            toast_enabled: true,
            toast_seconds: 4,
            toast_position: clip_core::config::ToastPosition::TopRight,
        };
        save_atomic(&path, &custom)?;
        if path.with_extension("toml.tmp").exists() {
            return Err(crate::fail("Quedó un archivo temporal tras save_atomic"));
        }
        let (loaded, existed_after) = load(&path)?;
        if !existed_after || loaded != custom {
            return Err(crate::fail(
                "La configuración recargada no coincide con la guardada",
            ));
        }
        // Atomic overwrite test.
        let mut updated = custom;
        updated.clip_seconds = 60;
        save_atomic(&path, &updated)?;
        let (reloaded, _) = load(&path)?;
        if reloaded != updated {
            return Err(crate::fail("La sobrescritura atómica falló"));
        }
        println!(
            "PASS: config por defecto, escritura atómica, sobrescritura y recarga verificadas."
        );
        Ok(())
    })();

    cleanup();
    res
}
