//! Platform-independent application configuration, validation and minimal
//! dependency-free TOML serialization/parsing.
use crate::{DEFAULT_REPLAY_SECONDS, hotkey::Hotkey, replay::MAX_REPLAY_SECONDS};

pub const MIN_BITRATE_MBPS: u32 = 1;
pub const MAX_BITRATE_MBPS: u32 = 100;
pub const MIN_GOP_SECONDS: u32 = 1;
pub const MAX_GOP_SECONDS: u32 = 10;
pub const MIN_TOAST_SECONDS: u32 = 1;
pub const MAX_TOAST_SECONDS: u32 = 10;

/// Supported video encoding presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VideoPreset {
    P720_30,
    P720_60,
    P1080_30,
    #[default]
    P1080_60,
}

impl VideoPreset {
    pub const ALL: [Self; 4] = [Self::P720_30, Self::P720_60, Self::P1080_30, Self::P1080_60];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::P720_30 => "720p30",
            Self::P720_60 => "720p60",
            Self::P1080_30 => "1080p30",
            Self::P1080_60 => "1080p60",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "720p30" => Ok(Self::P720_30),
            "720p60" => Ok(Self::P720_60),
            "1080p30" => Ok(Self::P1080_30),
            "1080p60" => Ok(Self::P1080_60),
            other => Err(format!(
                "Preset inválido '{other}'. Usa: 720p30, 720p60, 1080p30 o 1080p60"
            )),
        }
    }

    pub fn index(self) -> usize {
        match self {
            Self::P720_30 => 0,
            Self::P720_60 => 1,
            Self::P1080_30 => 2,
            Self::P1080_60 => 3,
        }
    }

    pub fn from_index(index: usize) -> Option<Self> {
        Self::ALL.get(index).copied()
    }
}

/// Preferred corner for the non-focus-stealing confirmation toast (Phase 08).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToastPosition {
    #[default]
    BottomRight,
    BottomLeft,
    TopRight,
    TopLeft,
}

impl ToastPosition {
    pub const ALL: [Self; 4] = [
        Self::BottomRight,
        Self::BottomLeft,
        Self::TopRight,
        Self::TopLeft,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::BottomRight => "bottom-right",
            Self::BottomLeft => "bottom-left",
            Self::TopRight => "top-right",
            Self::TopLeft => "top-left",
        }
    }

    pub fn label_es(self) -> &'static str {
        match self {
            Self::BottomRight => "Abajo derecha",
            Self::BottomLeft => "Abajo izquierda",
            Self::TopRight => "Arriba derecha",
            Self::TopLeft => "Arriba izquierda",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "bottom-right" => Ok(Self::BottomRight),
            "bottom-left" => Ok(Self::BottomLeft),
            "top-right" => Ok(Self::TopRight),
            "top-left" => Ok(Self::TopLeft),
            other => Err(format!(
                "Posición de aviso inválida '{other}'. Usa bottom-right, bottom-left, top-right o top-left"
            )),
        }
    }

    pub fn index(self) -> usize {
        match self {
            Self::BottomRight => 0,
            Self::BottomLeft => 1,
            Self::TopRight => 2,
            Self::TopLeft => 3,
        }
    }

    pub fn from_index(index: usize) -> Option<Self> {
        Self::ALL.get(index).copied()
    }
}

/// Persisted user configuration. Microphone and system capture always default to off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppConfig {
    pub preset: VideoPreset,
    pub bitrate_mbps: u32,
    pub gop_seconds: u32,
    pub clip_seconds: u32,
    pub hotkey: Hotkey,
    pub system_audio: bool,
    pub microphone: bool,
    pub clips_dir: String,
    pub sound_enabled: bool,
    pub toast_enabled: bool,
    pub toast_seconds: u32,
    pub toast_position: ToastPosition,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            preset: VideoPreset::default(),
            bitrate_mbps: 15,
            gop_seconds: 2,
            clip_seconds: DEFAULT_REPLAY_SECONDS,
            hotkey: Hotkey::default(),
            system_audio: false,
            microphone: false,
            clips_dir: "clips".to_owned(),
            sound_enabled: true,
            toast_enabled: true,
            toast_seconds: 3,
            toast_position: ToastPosition::default(),
        }
    }
}

impl AppConfig {
    /// Checks all numeric ranges and required fields.
    pub fn validate(&self) -> Result<(), String> {
        if !(MIN_BITRATE_MBPS..=MAX_BITRATE_MBPS).contains(&self.bitrate_mbps) {
            return Err(format!(
                "Bitrate fuera de rango ({MIN_BITRATE_MBPS}-{MAX_BITRATE_MBPS} Mbps)"
            ));
        }
        if !(MIN_GOP_SECONDS..=MAX_GOP_SECONDS).contains(&self.gop_seconds) {
            return Err(format!(
                "Intervalo GOP fuera de rango ({MIN_GOP_SECONDS}-{MAX_GOP_SECONDS} s)"
            ));
        }
        if !(1..=MAX_REPLAY_SECONDS).contains(&self.clip_seconds) {
            return Err(format!(
                "Duración de clip fuera de rango (1-{MAX_REPLAY_SECONDS} s)"
            ));
        }
        if self.clips_dir.trim().is_empty() {
            return Err("La carpeta de clips no puede estar vacía".to_owned());
        }
        if !(MIN_TOAST_SECONDS..=MAX_TOAST_SECONDS).contains(&self.toast_seconds) {
            return Err(format!(
                "Duración de aviso fuera de rango ({MIN_TOAST_SECONDS}-{MAX_TOAST_SECONDS} s)"
            ));
        }
        Ok(())
    }

    /// Returns whether changing from `self` to `other` requires restarting an active capture pipeline.
    pub fn capture_pipeline_changed(&self, other: &Self) -> bool {
        self.preset != other.preset
            || self.bitrate_mbps != other.bitrate_mbps
            || self.gop_seconds != other.gop_seconds
            || self.clip_seconds != other.clip_seconds
            || self.system_audio != other.system_audio
            || self.microphone != other.microphone
    }

    /// Serializes to a clean, human-editable TOML subset.
    pub fn to_toml(&self) -> String {
        format!(
            "# Configuración local de ClipApp (sin telemetría)\n\
             preset = \"{}\"\n\
             bitrate_mbps = {}\n\
             gop_seconds = {}\n\
             clip_seconds = {}\n\
             hotkey = \"{}\"\n\
             system_audio = {}\n\
             microphone = {}\n\
             clips_dir = \"{}\"\n\
             sound_enabled = {}\n\
             toast_enabled = {}\n\
             toast_seconds = {}\n\
             toast_position = \"{}\"\n",
            self.preset.as_str(),
            self.bitrate_mbps,
            self.gop_seconds,
            self.clip_seconds,
            escape_toml(&self.hotkey.to_string()),
            self.system_audio,
            self.microphone,
            escape_toml(&self.clips_dir),
            self.sound_enabled,
            self.toast_enabled,
            self.toast_seconds,
            self.toast_position.as_str(),
        )
    }

    /// Parses and validates a configuration written by `to_toml` (or edited by hand).
    pub fn parse_toml(input: &str) -> Result<Self, String> {
        let mut cfg = Self::default();
        for (idx, raw_line) in input.lines().enumerate() {
            let line_no = idx + 1;
            let trimmed = strip_comment(raw_line).trim();
            if trimmed.is_empty() {
                continue;
            }
            let Some((key_raw, val_raw)) = trimmed.split_once('=') else {
                return Err(format!("Línea {line_no}: formato inválido (falta '=')"));
            };
            let key = key_raw.trim();
            let val = val_raw.trim();
            match key {
                "preset" => cfg.preset = VideoPreset::parse(&parse_str(val, line_no)?)?,
                "bitrate_mbps" => cfg.bitrate_mbps = parse_u32(val, line_no)?,
                "gop_seconds" => cfg.gop_seconds = parse_u32(val, line_no)?,
                "clip_seconds" => cfg.clip_seconds = parse_u32(val, line_no)?,
                "hotkey" => cfg.hotkey = Hotkey::parse(&parse_str(val, line_no)?)?,
                "system_audio" => cfg.system_audio = parse_bool(val, line_no)?,
                "microphone" => cfg.microphone = parse_bool(val, line_no)?,
                "clips_dir" => cfg.clips_dir = parse_str(val, line_no)?,
                "sound_enabled" => cfg.sound_enabled = parse_bool(val, line_no)?,
                "toast_enabled" => cfg.toast_enabled = parse_bool(val, line_no)?,
                "toast_seconds" => cfg.toast_seconds = parse_u32(val, line_no)?,
                "toast_position" => {
                    cfg.toast_position = ToastPosition::parse(&parse_str(val, line_no)?)?;
                }
                other => return Err(format!("Línea {line_no}: clave desconocida '{other}'")),
            }
        }
        cfg.validate()?;
        Ok(cfg)
    }
}

fn escape_toml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\r' | '\n' => (),
            _ => out.push(ch),
        }
    }
    out
}

fn strip_comment(line: &str) -> &str {
    let mut in_quotes = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_quotes => escaped = true,
            '"' => in_quotes = !in_quotes,
            '#' if !in_quotes => return &line[..idx],
            _ => (),
        }
    }
    line
}

fn parse_str(raw: &str, line_no: usize) -> Result<String, String> {
    if !raw.starts_with('"') || !raw.ends_with('"') || raw.len() < 2 {
        return Err(format!(
            "Línea {line_no}: se esperaba una cadena entre comillas"
        ));
    }
    let inner = &raw[1..raw.len() - 1];
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('\\') => out.push('\\'),
                Some('"') => out.push('"'),
                Some(other) => {
                    return Err(format!(
                        "Línea {line_no}: secuencia de escape no válida '\\{other}'"
                    ));
                }
                None => return Err(format!("Línea {line_no}: escape incompleto")),
            }
        } else {
            out.push(ch);
        }
    }
    Ok(out)
}

fn parse_u32(raw: &str, line_no: usize) -> Result<u32, String> {
    raw.parse::<u32>()
        .map_err(|_| format!("Línea {line_no}: se esperaba un entero positivo"))
}

fn parse_bool(raw: &str, line_no: usize) -> Result<bool, String> {
    match raw {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(format!("Línea {line_no}: se esperaba true o false")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_disable_microphone_and_system_audio() {
        let cfg = AppConfig::default();
        assert!(!cfg.microphone);
        assert!(!cfg.system_audio);
        assert_eq!(cfg.preset, VideoPreset::P1080_60);
        assert_eq!(cfg.clip_seconds, 30);
        assert_eq!(cfg.hotkey.to_string(), "Ctrl+Alt+F8");
        assert!(cfg.validate().is_ok());
    }

    #[test]
    fn toml_roundtrip_preserves_windows_paths_and_comments() {
        let cfg = AppConfig {
            preset: VideoPreset::P720_60,
            bitrate_mbps: 12,
            gop_seconds: 1,
            clip_seconds: 60,
            hotkey: Hotkey::parse("Alt+F9").unwrap(),
            system_audio: true,
            microphone: true,
            clips_dir: r"D:\Videos\ClipApp #1\clips".to_owned(),
            sound_enabled: false,
            toast_enabled: true,
            toast_seconds: 5,
            toast_position: ToastPosition::TopLeft,
        };
        let text = format!("{}\n# comentario final\n", cfg.to_toml());
        let parsed = AppConfig::parse_toml(&text).unwrap();
        assert_eq!(parsed, cfg);
    }

    #[test]
    fn parser_rejects_invalid_values_and_unknown_keys() {
        assert!(AppConfig::parse_toml("bitrate_mbps = 500\n").is_err());
        assert!(AppConfig::parse_toml("gop_seconds = 0\n").is_err());
        assert!(AppConfig::parse_toml("clip_seconds = 9999\n").is_err());
        assert!(AppConfig::parse_toml("toast_seconds = 20\n").is_err());
        assert!(AppConfig::parse_toml("clips_dir = \"   \"\n").is_err());
        assert!(AppConfig::parse_toml("hotkey = \"BadKey\"\n").is_err());
        assert!(AppConfig::parse_toml("unknown_key = true\n").is_err());
        assert!(AppConfig::parse_toml("sin_igual\n").is_err());
    }

    #[test]
    fn pipeline_change_detection_ignores_toast_and_folder_only() {
        let a = AppConfig::default();
        let mut b = a.clone();
        b.sound_enabled = false;
        b.toast_position = ToastPosition::TopRight;
        b.clips_dir = "otros_clips".to_owned();
        b.hotkey = Hotkey::parse("Ctrl+Shift+F9").unwrap();
        assert!(!a.capture_pipeline_changed(&b));

        let mut c = a.clone();
        c.microphone = true;
        assert!(a.capture_pipeline_changed(&c));

        let mut d = a.clone();
        d.bitrate_mbps = 25;
        assert!(a.capture_pipeline_changed(&d));
    }
}
