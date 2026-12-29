//! Platform-independent global hotkey model, parser, and Win32 flag mapping.

use std::fmt;

/// Win32 `RegisterHotKey` modifier flags.
pub const MOD_ALT: u32 = 0x0001;
pub const MOD_CONTROL: u32 = 0x0002;
pub const MOD_SHIFT: u32 = 0x0004;
pub const MOD_WIN: u32 = 0x0008;
/// Suppresses repeated `WM_HOTKEY` messages while holding the key down.
pub const MOD_NOREPEAT: u32 = 0x4000;

/// Default global save-clip shortcut proposed in product requirements.
pub const DEFAULT_HOTKEY: &str = "Ctrl+Alt+F8";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
}

impl Modifiers {
    pub fn is_empty(self) -> bool {
        !self.ctrl && !self.alt && !self.shift && !self.win
    }

    /// Converts modifiers into Win32 `RegisterHotKey` flags, always enabling `MOD_NOREPEAT`.
    pub fn win32_flags(self) -> u32 {
        let mut flags = MOD_NOREPEAT;
        if self.alt {
            flags |= MOD_ALT;
        }
        if self.ctrl {
            flags |= MOD_CONTROL;
        }
        if self.shift {
            flags |= MOD_SHIFT;
        }
        if self.win {
            flags |= MOD_WIN;
        }
        flags
    }
}

/// Configurable global hotkey (modifiers + Win32 virtual-key code).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotkey {
    pub modifiers: Modifiers,
    pub vk: u32,
}

impl Default for Hotkey {
    fn default() -> Self {
        Self::parse(DEFAULT_HOTKEY).expect("default hotkey must be valid")
    }
}

impl Hotkey {
    /// Parses a `+`-separated hotkey string such as `"Ctrl+Alt+F8"` or `"Shift+F10"`.
    pub fn parse(input: &str) -> Result<Self, String> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err("El atajo no puede estar vacío".to_owned());
        }
        let mut modifiers = Modifiers::default();
        let mut key: Option<u32> = None;

        for raw in trimmed.split('+') {
            let token = raw.trim();
            if token.is_empty() {
                return Err(format!("Atajo no válido: '{input}'"));
            }
            match token.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => {
                    if modifiers.ctrl {
                        return Err(format!("Modificador Ctrl duplicado en '{input}'"));
                    }
                    modifiers.ctrl = true;
                }
                "alt" => {
                    if modifiers.alt {
                        return Err(format!("Modificador Alt duplicado en '{input}'"));
                    }
                    modifiers.alt = true;
                }
                "shift" => {
                    if modifiers.shift {
                        return Err(format!("Modificador Shift duplicado en '{input}'"));
                    }
                    modifiers.shift = true;
                }
                "win" | "super" | "meta" => {
                    if modifiers.win {
                        return Err(format!("Modificador Win duplicado en '{input}'"));
                    }
                    modifiers.win = true;
                }
                other => {
                    if key.is_some() {
                        return Err(format!(
                            "El atajo '{input}' contiene más de una tecla principal"
                        ));
                    }
                    key = Some(parse_vk(other).ok_or_else(|| {
                        format!("Tecla no reconocida '{token}' en el atajo '{input}'")
                    })?);
                }
            }
        }

        let vk = key.ok_or_else(|| format!("Falta una tecla principal en el atajo '{input}'"))?;
        Ok(Self { modifiers, vk })
    }
}

impl fmt::Display for Hotkey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.modifiers.ctrl {
            write!(f, "Ctrl+")?;
        }
        if self.modifiers.alt {
            write!(f, "Alt+")?;
        }
        if self.modifiers.shift {
            write!(f, "Shift+")?;
        }
        if self.modifiers.win {
            write!(f, "Win+")?;
        }
        write!(f, "{}", format_vk(self.vk))
    }
}

fn parse_vk(token: &str) -> Option<u32> {
    if let Some(rest) = token.strip_prefix('f')
        && let Ok(n) = rest.parse::<u32>()
        && (1..=24).contains(&n)
    {
        return Some(0x70 + (n - 1));
    }
    if token.len() == 1 {
        let b = token.as_bytes()[0];
        if b.is_ascii_lowercase() {
            return Some(u32::from(b.to_ascii_uppercase()));
        }
        if b.is_ascii_digit() {
            return Some(u32::from(b));
        }
    }
    match token {
        "home" => Some(0x24),
        "end" => Some(0x23),
        "insert" | "ins" => Some(0x2D),
        "delete" | "del" => Some(0x2E),
        "pageup" | "pgup" => Some(0x21),
        "pagedown" | "pgdn" => Some(0x22),
        "pause" => Some(0x13),
        "printscreen" | "prtsc" => Some(0x2C),
        "scrolllock" => Some(0x91),
        "space" => Some(0x20),
        _ => None,
    }
}

fn format_vk(vk: u32) -> String {
    match vk {
        0x70..=0x87 => format!("F{}", vk - 0x70 + 1),
        0x41..=0x5A | 0x30..=0x39 => (vk as u8 as char).to_string(),
        0x24 => "Home".to_owned(),
        0x23 => "End".to_owned(),
        0x2D => "Insert".to_owned(),
        0x2E => "Delete".to_owned(),
        0x21 => "PageUp".to_owned(),
        0x22 => "PageDown".to_owned(),
        0x13 => "Pause".to_owned(),
        0x2C => "PrintScreen".to_owned(),
        0x91 => "ScrollLock".to_owned(),
        0x20 => "Space".to_owned(),
        other => format!("0x{other:02X}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_hotkey_is_ctrl_alt_f8_with_norepeat() {
        let hk = Hotkey::default();
        assert_eq!(hk.to_string(), "Ctrl+Alt+F8");
        assert_eq!(hk.vk, 0x77);
        assert_eq!(
            hk.modifiers.win32_flags(),
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT
        );
    }

    #[test]
    fn parses_case_insensitive_and_named_keys() {
        let hk = Hotkey::parse("control + shift + f10").unwrap();
        assert_eq!(hk.to_string(), "Ctrl+Shift+F10");
        assert_eq!(hk.vk, 0x79);

        let hk2 = Hotkey::parse("Alt+s").unwrap();
        assert_eq!(hk2.to_string(), "Alt+S");
        assert_eq!(hk2.vk, u32::from(b'S'));

        let hk3 = Hotkey::parse("win+Insert").unwrap();
        assert_eq!(hk3.to_string(), "Win+Insert");
        assert_eq!(hk3.vk, 0x2D);

        let hk4 = Hotkey::parse("F9").unwrap();
        assert!(hk4.modifiers.is_empty());
        assert_eq!(hk4.modifiers.win32_flags(), MOD_NOREPEAT);
        assert_eq!(hk4.to_string(), "F9");
    }

    #[test]
    fn rejects_invalid_hotkeys() {
        for bad in [
            "",
            "   ",
            "Ctrl+Alt",
            "Ctrl+Ctrl+F8",
            "Ctrl+F8+F9",
            "Ctrl++F8",
            "Ctrl+UnknownKey",
            "F0",
            "F25",
        ] {
            assert!(Hotkey::parse(bad).is_err(), "expected error for {bad:?}");
        }
    }
}
