//! Original, lightweight native Win32 settings window and system tray host.
//! Zero GPU context, zero background rendering loop, zero timers when idle.
use crate::{
    audio::{AudioCapture, AudioHandle, AudioOptions},
    capture::{Capture, Source},
    config,
    desktop::{EXPORT_DONE_MSG, GlobalHotkey, SOURCE_CLOSED_MSG, WakeOwner},
    encoder::{self, ReplayExporter, ReplayHandle},
    toast::{ToastMessage, ToastWindow, play_sound},
};
use clip_core::{
    config::{AppConfig, ToastPosition, VideoPreset},
    hotkey::Hotkey,
    session::{SessionEvent, SessionState, TransitionOutcome, transition},
    toast::{ToastKind, format_clip_meta},
};
use std::{
    cell::RefCell,
    collections::VecDeque,
    ffi::c_void,
    sync::mpsc,
    time::{Duration, Instant},
};
use windows::{
    Graphics::Capture::{GraphicsCaptureItem, GraphicsCapturePicker},
    Win32::{
        Foundation::*,
        Graphics::{
            Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute},
            Gdi::{
                CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontW, CreateSolidBrush,
                DEFAULT_CHARSET, DEFAULT_PITCH, DeleteObject, FF_SWISS, FW_NORMAL, FW_SEMIBOLD,
                HBRUSH, HDC, HFONT, OUT_DEFAULT_PRECIS, SetBkColor, SetBkMode, SetTextColor,
                TRANSPARENT, UpdateWindow,
            },
        },
        System::{
            LibraryLoader::GetModuleHandleW,
            Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
        },
        UI::{
            Shell::{
                IInitializeWithWindow, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE,
                NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW,
            },
            WindowsAndMessaging::*,
        },
    },
    core::{Error, HRESULT, HSTRING, Interface, PCWSTR, Result, w},
};

const TRAY_MSG: u32 = WM_APP + 20;
const PICK_DONE_MSG: u32 = WM_APP + 21;
const STATUS_TIMER: usize = 10;
const HOTKEY_ID: i32 = 1;
const HOTKEY_ALT_ID: i32 = 2;
const HOTKEY_COOLDOWN: Duration = Duration::from_millis(250);

// Control IDs
const ID_COMBO_PRESET: u16 = 101;
const ID_EDIT_DURATION: u16 = 102;
const ID_EDIT_BITRATE: u16 = 103;
const ID_EDIT_GOP: u16 = 104;
const ID_EDIT_HOTKEY: u16 = 105;
const ID_CHK_SYS_AUDIO: u16 = 106;
const ID_CHK_MIC: u16 = 107;
const ID_EDIT_CLIPS_DIR: u16 = 108;
const ID_BTN_BROWSE_DIR: u16 = 115;
const ID_BTN_OPEN_DIR: u16 = 109;
const ID_BTN_LIBRARY: u16 = 114;
const ID_CHK_SOUND: u16 = 110;
const ID_CHK_TOAST: u16 = 111;
const ID_EDIT_TOAST_SEC: u16 = 112;
const ID_COMBO_TOAST_POS: u16 = 113;

const ID_BTN_PICK: u16 = 201;
const ID_BTN_TOGGLE: u16 = 202;
const ID_BTN_SAVE: u16 = 203;
const ID_BTN_HIDE: u16 = 204;

// Tray menu IDs
const MENU_SHOW: usize = 301;
const MENU_PICK: usize = 302;
const MENU_TOGGLE: usize = 303;
const MENU_SAVE_CLIP: usize = 304;
const MENU_OPEN_DIR: usize = 305;
const MENU_LIBRARY: usize = 307;
const MENU_EXIT: usize = 306;

// Win32 combo/button messages
const CB_ADDSTRING: u32 = 0x0143;
const CB_SETCURSEL: u32 = 0x014E;
const CB_GETCURSEL: u32 = 0x0147;
const BM_GETCHECK: u32 = 0x00F0;
const BM_SETCHECK: u32 = 0x00F1;
const BST_CHECKED: usize = 1;
const BST_UNCHECKED: usize = 0;

#[derive(Debug, Clone, Copy)]
enum UiEvent {
    ShowWindow,
    HideWindow,
    PickSource,
    TogglePause,
    SaveClip,
    SaveConfig,
    BrowseClipsDir,
    OpenClipsDir,
    OpenLibrary,
    TrayMenu,
    SourceClosed,
    ExportDone,
    StatusTick,
    ExitApp,
}

#[derive(Clone, Copy)]
struct Theme {
    dark: bool,
    bg: COLORREF,
    panel: COLORREF,
    text: COLORREF,
    muted: COLORREF,
    bg_brush: HBRUSH,
    panel_brush: HBRUSH,
}

thread_local! {
    static EVENTS: RefCell<VecDeque<UiEvent>> = const { RefCell::new(VecDeque::new()) };
    static THEME: RefCell<Option<Theme>> = const { RefCell::new(None) };
}

fn push_event(ev: UiEvent) {
    EVENTS.with(|q| q.borrow_mut().push_back(ev));
}

pub(crate) fn detect_dark_mode() -> bool {
    let mut value: u32 = 1;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: reads standard Windows personalization DWORD; falls back to light mode on error.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut value as *mut u32).cast::<c_void>()),
            Some(&mut size),
        )
    };
    status.is_ok() && value == 0
}

fn colorref(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((u32::from(r)) | (u32::from(g) << 8) | (u32::from(b) << 16))
}

fn build_theme() -> Theme {
    let dark = detect_dark_mode();
    let (bg, panel, text, muted) = if dark {
        (
            colorref(24, 24, 30),
            colorref(34, 34, 42),
            colorref(240, 240, 245),
            colorref(168, 172, 184),
        )
    } else {
        (
            colorref(244, 246, 250),
            colorref(255, 255, 255),
            colorref(24, 26, 32),
            colorref(96, 102, 115),
        )
    };
    // SAFETY: GDI solid brushes are freed cleanly on teardown.
    let (bg_brush, panel_brush) = unsafe { (CreateSolidBrush(bg), CreateSolidBrush(panel)) };
    Theme {
        dark,
        bg,
        panel,
        text,
        muted,
        bg_brush,
        panel_brush,
    }
}

struct FontGuard(HFONT);
impl Drop for FontGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: owns the HFONT created by CreateFontW.
            let _ = unsafe { DeleteObject(self.0.into()) };
        }
    }
}

struct ThemeGuard;
impl Drop for ThemeGuard {
    fn drop(&mut self) {
        THEME.with(|cell| {
            if let Some(t) = cell.borrow_mut().take() {
                // SAFETY: deletes GDI brushes created in build_theme.
                unsafe {
                    if !t.bg_brush.is_invalid() {
                        let _ = DeleteObject(t.bg_brush.into());
                    }
                    if !t.panel_brush.is_invalid() {
                        let _ = DeleteObject(t.panel_brush.into());
                    }
                }
            }
        });
    }
}

fn create_font(height: i32, bold: bool) -> HFONT {
    let weight = if bold { FW_SEMIBOLD.0 } else { FW_NORMAL.0 } as i32;
    // SAFETY: static face name, standard Segoe UI metrics.
    unsafe {
        CreateFontW(
            height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            DEFAULT_PITCH.0 as u32 | FF_SWISS.0 as u32,
            w!("Segoe UI"),
        )
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Win32 window procedure operating only on our own STA-owned window and controls.
    unsafe {
        match msg {
            WM_CLOSE => {
                // Closing the settings window hides it to the tray; capture keeps running.
                push_event(UiEvent::HideWindow);
                LRESULT(0)
            }
            WM_HOTKEY if w.0 as i32 == HOTKEY_ID || w.0 as i32 == HOTKEY_ALT_ID => {
                push_event(UiEvent::SaveClip);
                LRESULT(0)
            }
            SOURCE_CLOSED_MSG => {
                push_event(UiEvent::SourceClosed);
                LRESULT(0)
            }
            EXPORT_DONE_MSG => {
                push_event(UiEvent::ExportDone);
                LRESULT(0)
            }
            WM_TIMER if w.0 == STATUS_TIMER => {
                push_event(UiEvent::StatusTick);
                LRESULT(0)
            }
            TRAY_MSG => {
                let mouse = l.0 as u32;
                match mouse {
                    WM_LBUTTONUP | WM_LBUTTONDBLCLK => push_event(UiEvent::ShowWindow),
                    WM_RBUTTONUP | WM_CONTEXTMENU => push_event(UiEvent::TrayMenu),
                    _ => (),
                }
                LRESULT(0)
            }
            WM_COMMAND => {
                let id = (w.0 & 0xFFFF) as u16;
                let code = ((w.0 >> 16) & 0xFFFF) as u16;
                if code == BN_CLICKED as u16 {
                    match id {
                        ID_BTN_PICK => push_event(UiEvent::PickSource),
                        ID_BTN_TOGGLE => push_event(UiEvent::TogglePause),
                        ID_BTN_SAVE => push_event(UiEvent::SaveConfig),
                        ID_BTN_HIDE => push_event(UiEvent::HideWindow),
                        ID_BTN_BROWSE_DIR => push_event(UiEvent::BrowseClipsDir),
                        ID_BTN_OPEN_DIR => push_event(UiEvent::OpenClipsDir),
                        ID_BTN_LIBRARY => push_event(UiEvent::OpenLibrary),
                        _ => (),
                    }
                }
                LRESULT(0)
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
                let hdc = HDC(w.0 as *mut c_void);
                let handled = THEME.with(|cell| {
                    if let Some(t) = *cell.borrow() {
                        SetTextColor(hdc, t.text);
                        SetBkColor(hdc, t.bg);
                        SetBkMode(hdc, TRANSPARENT);
                        return Some(LRESULT(t.bg_brush.0 as isize));
                    }
                    None
                });
                handled.unwrap_or_else(|| DefWindowProcW(hwnd, msg, w, l))
            }
            WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
                let hdc = HDC(w.0 as *mut c_void);
                let handled = THEME.with(|cell| {
                    if let Some(t) = *cell.borrow() {
                        SetTextColor(hdc, t.text);
                        SetBkColor(hdc, t.panel);
                        return Some(LRESULT(t.panel_brush.0 as isize));
                    }
                    None
                });
                handled.unwrap_or_else(|| DefWindowProcW(hwnd, msg, w, l))
            }
            WM_ERASEBKGND => {
                let hdc = HDC(w.0 as *mut c_void);
                let mut rect = RECT::default();
                let _ = GetClientRect(hwnd, &mut rect);
                let erased = THEME.with(|cell| {
                    if let Some(t) = *cell.borrow() {
                        windows::Win32::Graphics::Gdi::FillRect(hdc, &rect, t.bg_brush);
                        return true;
                    }
                    false
                });
                if erased {
                    LRESULT(1)
                } else {
                    DefWindowProcW(hwnd, msg, w, l)
                }
            }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}

struct Controls {
    hwnd: HWND,
    lbl_status: HWND,
    lbl_feedback: HWND,
    combo_preset: HWND,
    edit_duration: HWND,
    edit_bitrate: HWND,
    edit_gop: HWND,
    edit_hotkey: HWND,
    chk_sys_audio: HWND,
    chk_mic: HWND,
    edit_clips_dir: HWND,
    chk_sound: HWND,
    chk_toast: HWND,
    edit_toast_sec: HWND,
    combo_toast_pos: HWND,
    btn_toggle: HWND,
}

impl Controls {
    fn set_text(hwnd: HWND, text: &str) {
        let wide = HSTRING::from(text);
        // SAFETY: `hwnd` is a live child/top-level control owned by this STA.
        let _ = unsafe { SetWindowTextW(hwnd, &wide) };
    }

    fn get_text(hwnd: HWND) -> String {
        // SAFETY: read bounded text buffer from our own EDIT control.
        let len = unsafe { GetWindowTextLengthW(hwnd) };
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len as usize).min(512) + 1];
        let written = unsafe { GetWindowTextW(hwnd, &mut buf) } as usize;
        String::from_utf16_lossy(&buf[..written])
    }

    fn is_checked(hwnd: HWND) -> bool {
        // SAFETY: built-in Win32 checkbox control message.
        unsafe {
            SendMessageW(hwnd, BM_GETCHECK, Some(WPARAM(0)), Some(LPARAM(0))).0
                == BST_CHECKED as isize
        }
    }

    fn set_checked(hwnd: HWND, checked: bool) {
        let v = if checked { BST_CHECKED } else { BST_UNCHECKED };
        // SAFETY: built-in Win32 checkbox control message.
        let _ = unsafe { SendMessageW(hwnd, BM_SETCHECK, Some(WPARAM(v)), Some(LPARAM(0))) };
    }

    fn combo_index(hwnd: HWND) -> usize {
        // SAFETY: built-in Win32 combobox control message.
        let idx = unsafe { SendMessageW(hwnd, CB_GETCURSEL, Some(WPARAM(0)), Some(LPARAM(0))).0 };
        idx.max(0) as usize
    }

    fn set_combo_index(hwnd: HWND, idx: usize) {
        // SAFETY: built-in Win32 combobox control message.
        let _ = unsafe { SendMessageW(hwnd, CB_SETCURSEL, Some(WPARAM(idx)), Some(LPARAM(0))) };
    }

    fn load_from(&self, cfg: &AppConfig) {
        Self::set_combo_index(self.combo_preset, cfg.preset.index());
        Self::set_text(self.edit_duration, &cfg.clip_seconds.to_string());
        Self::set_text(self.edit_bitrate, &cfg.bitrate_mbps.to_string());
        Self::set_text(self.edit_gop, &cfg.gop_seconds.to_string());
        Self::set_text(self.edit_hotkey, &cfg.hotkey.to_string());
        Self::set_checked(self.chk_sys_audio, cfg.system_audio);
        Self::set_checked(self.chk_mic, cfg.microphone);
        Self::set_text(self.edit_clips_dir, &cfg.clips_dir);
        Self::set_checked(self.chk_sound, cfg.sound_enabled);
        Self::set_checked(self.chk_toast, cfg.toast_enabled);
        Self::set_text(self.edit_toast_sec, &cfg.toast_seconds.to_string());
        Self::set_combo_index(self.combo_toast_pos, cfg.toast_position.index());
    }

    fn read_config(&self) -> Result<AppConfig> {
        let parse_num = |hwnd: HWND, label: &str| -> Result<u32> {
            Self::get_text(hwnd)
                .trim()
                .parse::<u32>()
                .map_err(|_| crate::fail(&format!("{label}: introduce un número entero positivo")))
        };
        let preset = VideoPreset::from_index(Self::combo_index(self.combo_preset))
            .ok_or_else(|| crate::fail("Preset no válido"))?;
        let toast_position = ToastPosition::from_index(Self::combo_index(self.combo_toast_pos))
            .ok_or_else(|| crate::fail("Posición de aviso no válida"))?;
        let hotkey =
            Hotkey::parse(&Self::get_text(self.edit_hotkey)).map_err(|m| crate::fail(&m))?;
        let cfg = AppConfig {
            preset,
            bitrate_mbps: parse_num(self.edit_bitrate, "Bitrate")?,
            gop_seconds: parse_num(self.edit_gop, "Intervalo GOP")?,
            clip_seconds: parse_num(self.edit_duration, "Duración de clip")?,
            hotkey,
            system_audio: Self::is_checked(self.chk_sys_audio),
            microphone: Self::is_checked(self.chk_mic),
            clips_dir: Self::get_text(self.edit_clips_dir).trim().to_owned(),
            sound_enabled: Self::is_checked(self.chk_sound),
            toast_enabled: Self::is_checked(self.chk_toast),
            toast_seconds: parse_num(self.edit_toast_sec, "Duración de aviso")?,
            toast_position,
        };
        cfg.validate().map_err(|m| crate::fail(&m))?;
        Ok(cfg)
    }

    fn feedback(&self, msg: &str) {
        Self::set_text(self.lbl_feedback, msg);
    }
}

#[allow(clippy::too_many_arguments)]
fn make_child(
    parent: HWND,
    class: PCWSTR,
    text: &str,
    style: WINDOW_STYLE,
    ex_style: WINDOW_EX_STYLE,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: u16,
    font: HFONT,
) -> Result<HWND> {
    let label = HSTRING::from(text);
    // SAFETY: creates a child control owned by `parent` on this STA thread.
    let child = unsafe {
        CreateWindowExW(
            ex_style,
            class,
            &label,
            WS_CHILD | WS_VISIBLE | style,
            x,
            y,
            w,
            h,
            Some(parent),
            if id == 0 {
                None
            } else {
                Some(HMENU(usize::from(id) as *mut c_void))
            },
            None,
            None,
        )?
    };
    // SAFETY: sets font owned for the entire window lifetime.
    unsafe {
        let _ = SendMessageW(
            child,
            WM_SETFONT,
            Some(WPARAM(font.0 as usize)),
            Some(LPARAM(1)),
        );
    }
    Ok(child)
}

fn add_combo_items(hwnd: HWND, items: &[&str]) {
    for item in items {
        let wide = HSTRING::from(*item);
        // SAFETY: built-in Win32 combobox add string message with live NUL-terminated buffer.
        unsafe {
            let _ = SendMessageW(
                hwnd,
                CB_ADDSTRING,
                Some(WPARAM(0)),
                Some(LPARAM(wide.as_ptr() as isize)),
            );
        }
    }
}

fn create_ui_window(start_hidden: bool) -> Result<(Controls, FontGuard, FontGuard, ThemeGuard)> {
    let theme = build_theme();
    THEME.with(|cell| *cell.borrow_mut() = Some(theme));
    let theme_guard = ThemeGuard;

    let class_name = w!("ClipAppSettingsWindow");
    // SAFETY: registers static class name with our STA window proc.
    let hinstance = unsafe { GetModuleHandleW(None)? };
    let wc = WNDCLASSW {
        lpfnWndProc: Some(wnd_proc),
        lpszClassName: class_name,
        hInstance: hinstance.into(),
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW)? },
        hbrBackground: theme.bg_brush,
        ..Default::default()
    };
    unsafe {
        let atom = RegisterClassW(&wc);
        if atom == 0 {
            let err = Error::from_thread();
            if err.code() != HRESULT::from_components(1, 7, ERROR_CLASS_ALREADY_EXISTS.0) {
                return Err(err);
            }
        }
    }

    let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
    let hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            class_name,
            w!("ClipApp · Configuración"),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            510,
            632,
            None,
            None,
            Some(wc.hInstance),
            None,
        )?
    };
    if theme.dark {
        let dark_val: i32 = 1;
        // SAFETY: optional DWM attribute for native Windows 11 dark title bar.
        let _ = unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&dark_val as *const i32).cast::<c_void>(),
                size_of::<i32>() as u32,
            )
        };
    }

    let font_title = FontGuard(create_font(-20, true));
    let font_body = FontGuard(create_font(-13, false));
    let ft = font_title.0;
    let fb = font_body.0;

    // Header
    make_child(
        hwnd,
        w!("STATIC"),
        "ClipApp",
        WINDOW_STYLE(0),
        WINDOW_EX_STYLE(0),
        20,
        14,
        180,
        28,
        0,
        ft,
    )?;
    let lbl_status = make_child(
        hwnd,
        w!("STATIC"),
        "Sin fuente · Micrófono apagado",
        WINDOW_STYLE(0),
        WINDOW_EX_STYLE(0),
        20,
        44,
        450,
        20,
        0,
        fb,
    )?;

    // Section: Captura y calidad
    make_child(
        hwnd,
        w!("BUTTON"),
        "Captura y calidad",
        WINDOW_STYLE(BS_GROUPBOX as u32),
        WINDOW_EX_STYLE(0),
        18,
        74,
        458,
        118,
        0,
        fb,
    )?;
    make_child(
        hwnd,
        w!("STATIC"),
        "Preset:",
        WINDOW_STYLE(0),
        WINDOW_EX_STYLE(0),
        34,
        102,
        70,
        20,
        0,
        fb,
    )?;
    let combo_preset = make_child(
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32 | WS_VSCROLL.0),
        WINDOW_EX_STYLE(0),
        112,
        98,
        120,
        140,
        ID_COMBO_PRESET,
        fb,
    )?;
    add_combo_items(combo_preset, &["720p30", "720p60", "1080p30", "1080p60"]);

    make_child(
        hwnd,
        w!("STATIC"),
        "Duración (s):",
        WINDOW_STYLE(0),
        WINDOW_EX_STYLE(0),
        258,
        102,
        90,
        20,
        0,
        fb,
    )?;
    let edit_duration = make_child(
        hwnd,
        w!("EDIT"),
        "30",
        WINDOW_STYLE(ES_AUTOHSCROLL as u32 | WS_TABSTOP.0),
        WS_EX_CLIENTEDGE,
        360,
        98,
        96,
        24,
        ID_EDIT_DURATION,
        fb,
    )?;

    make_child(
        hwnd,
        w!("STATIC"),
        "Bitrate (Mbps):",
        WINDOW_STYLE(0),
        WINDOW_EX_STYLE(0),
        34,
        144,
        96,
        20,
        0,
        fb,
    )?;
    let edit_bitrate = make_child(
        hwnd,
        w!("EDIT"),
        "15",
        WINDOW_STYLE(ES_AUTOHSCROLL as u32 | WS_TABSTOP.0),
        WS_EX_CLIENTEDGE,
        138,
        140,
        94,
        24,
        ID_EDIT_BITRATE,
        fb,
    )?;

    make_child(
        hwnd,
        w!("STATIC"),
        "GOP (s):",
        WINDOW_STYLE(0),
        WINDOW_EX_STYLE(0),
        258,
        144,
        80,
        20,
        0,
        fb,
    )?;
    let edit_gop = make_child(
        hwnd,
        w!("EDIT"),
        "2",
        WINDOW_STYLE(ES_AUTOHSCROLL as u32 | WS_TABSTOP.0),
        WS_EX_CLIENTEDGE,
        360,
        140,
        96,
        24,
        ID_EDIT_GOP,
        fb,
    )?;

    // Section: Atajo global
    make_child(
        hwnd,
        w!("BUTTON"),
        "Atajo global",
        WINDOW_STYLE(BS_GROUPBOX as u32),
        WINDOW_EX_STYLE(0),
        18,
        202,
        458,
        66,
        0,
        fb,
    )?;
    make_child(
        hwnd,
        w!("STATIC"),
        "Combinación:",
        WINDOW_STYLE(0),
        WINDOW_EX_STYLE(0),
        34,
        230,
        94,
        20,
        0,
        fb,
    )?;
    let edit_hotkey = make_child(
        hwnd,
        w!("EDIT"),
        "Ctrl+Alt+F8",
        WINDOW_STYLE(ES_AUTOHSCROLL as u32 | WS_TABSTOP.0),
        WS_EX_CLIENTEDGE,
        138,
        226,
        180,
        24,
        ID_EDIT_HOTKEY,
        fb,
    )?;
    make_child(
        hwnd,
        w!("STATIC"),
        "MOD_NOREPEAT",
        WINDOW_STYLE(0),
        WINDOW_EX_STYLE(0),
        332,
        230,
        120,
        20,
        0,
        fb,
    )?;

    // Section: Audio
    make_child(
        hwnd,
        w!("BUTTON"),
        "Audio (opt-in explícito)",
        WINDOW_STYLE(BS_GROUPBOX as u32),
        WINDOW_EX_STYLE(0),
        18,
        278,
        458,
        78,
        0,
        fb,
    )?;
    let chk_sys_audio = make_child(
        hwnd,
        w!("BUTTON"),
        "Capturar audio del juego / sistema (WASAPI loopback)",
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        34,
        302,
        410,
        22,
        ID_CHK_SYS_AUDIO,
        fb,
    )?;
    let chk_mic = make_child(
        hwnd,
        w!("BUTTON"),
        "Capturar micrófono (apagado por defecto)",
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        34,
        326,
        410,
        22,
        ID_CHK_MIC,
        fb,
    )?;

    // Section: Clips y avisos
    make_child(
        hwnd,
        w!("BUTTON"),
        "Carpeta de clips y avisos",
        WINDOW_STYLE(BS_GROUPBOX as u32),
        WINDOW_EX_STYLE(0),
        18,
        366,
        458,
        148,
        0,
        fb,
    )?;
    make_child(
        hwnd,
        w!("STATIC"),
        "Carpeta:",
        WINDOW_STYLE(0),
        WINDOW_EX_STYLE(0),
        34,
        394,
        62,
        20,
        0,
        fb,
    )?;
    let edit_clips_dir = make_child(
        hwnd,
        w!("EDIT"),
        "clips",
        WINDOW_STYLE(ES_AUTOHSCROLL as u32 | WS_TABSTOP.0),
        WS_EX_CLIENTEDGE,
        102,
        390,
        252,
        24,
        ID_EDIT_CLIPS_DIR,
        fb,
    )?;
    make_child(
        hwnd,
        w!("BUTTON"),
        "Examinar...",
        WINDOW_STYLE(BS_PUSHBUTTON as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        362,
        389,
        96,
        26,
        ID_BTN_BROWSE_DIR,
        fb,
    )?;
    make_child(
        hwnd,
        w!("BUTTON"),
        "Biblioteca de clips",
        WINDOW_STYLE(BS_PUSHBUTTON as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        34,
        422,
        138,
        26,
        ID_BTN_LIBRARY,
        fb,
    )?;
    make_child(
        hwnd,
        w!("BUTTON"),
        "Abrir carpeta",
        WINDOW_STYLE(BS_PUSHBUTTON as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        180,
        422,
        118,
        26,
        ID_BTN_OPEN_DIR,
        fb,
    )?;
    let chk_sound = make_child(
        hwnd,
        w!("BUTTON"),
        "Sonido al guardar",
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        34,
        454,
        150,
        22,
        ID_CHK_SOUND,
        fb,
    )?;
    let chk_toast = make_child(
        hwnd,
        w!("BUTTON"),
        "Aviso visual con miniatura",
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        200,
        454,
        230,
        22,
        ID_CHK_TOAST,
        fb,
    )?;
    make_child(
        hwnd,
        w!("STATIC"),
        "Duración (s):",
        WINDOW_STYLE(0),
        WINDOW_EX_STYLE(0),
        34,
        484,
        82,
        20,
        0,
        fb,
    )?;
    let edit_toast_sec = make_child(
        hwnd,
        w!("EDIT"),
        "3",
        WINDOW_STYLE(ES_AUTOHSCROLL as u32 | WS_TABSTOP.0),
        WS_EX_CLIENTEDGE,
        122,
        480,
        54,
        24,
        ID_EDIT_TOAST_SEC,
        fb,
    )?;
    make_child(
        hwnd,
        w!("STATIC"),
        "Posición:",
        WINDOW_STYLE(0),
        WINDOW_EX_STYLE(0),
        200,
        484,
        64,
        20,
        0,
        fb,
    )?;
    let combo_toast_pos = make_child(
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32 | WS_VSCROLL.0),
        WINDOW_EX_STYLE(0),
        270,
        480,
        186,
        140,
        ID_COMBO_TOAST_POS,
        fb,
    )?;
    add_combo_items(
        combo_toast_pos,
        &[
            ToastPosition::BottomRight.label_es(),
            ToastPosition::BottomLeft.label_es(),
            ToastPosition::TopRight.label_es(),
            ToastPosition::TopLeft.label_es(),
        ],
    );

    // Feedback line
    let lbl_feedback = make_child(
        hwnd,
        w!("STATIC"),
        "Listo. Sin captura activa hasta que elijas una fuente.",
        WINDOW_STYLE(0),
        WINDOW_EX_STYLE(0),
        20,
        524,
        456,
        20,
        0,
        fb,
    )?;

    // Action buttons
    make_child(
        hwnd,
        w!("BUTTON"),
        "Elegir fuente",
        WINDOW_STYLE(BS_PUSHBUTTON as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        18,
        552,
        108,
        30,
        ID_BTN_PICK,
        fb,
    )?;
    let btn_toggle = make_child(
        hwnd,
        w!("BUTTON"),
        "Pausar",
        WINDOW_STYLE(BS_PUSHBUTTON as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        134,
        552,
        96,
        30,
        ID_BTN_TOGGLE,
        fb,
    )?;
    make_child(
        hwnd,
        w!("BUTTON"),
        "Guardar config",
        WINDOW_STYLE(BS_DEFPUSHBUTTON as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        238,
        552,
        114,
        30,
        ID_BTN_SAVE,
        fb,
    )?;
    make_child(
        hwnd,
        w!("BUTTON"),
        "A bandeja",
        WINDOW_STYLE(BS_PUSHBUTTON as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        360,
        552,
        116,
        30,
        ID_BTN_HIDE,
        fb,
    )?;

    // Drop muted brush note cleanly; muted color reserved for future owner-draw controls.
    let _ = theme.muted;

    if !start_hidden {
        // SAFETY: shows our own top-level window without activating render loops.
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = UpdateWindow(hwnd);
        }
    }

    Ok((
        Controls {
            hwnd,
            lbl_status,
            lbl_feedback,
            combo_preset,
            edit_duration,
            edit_bitrate,
            edit_gop,
            edit_hotkey,
            chk_sys_audio,
            chk_mic,
            edit_clips_dir,
            chk_sound,
            chk_toast,
            edit_toast_sec,
            combo_toast_pos,
            btn_toggle,
        },
        font_title,
        font_body,
        theme_guard,
    ))
}

struct AppTray(NOTIFYICONDATAW);

impl AppTray {
    fn new(hwnd: HWND) -> Result<Self> {
        let mut tray = Self(NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uCallbackMessage: TRAY_MSG,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            ..Default::default()
        });
        tray.update(SessionState::NoSource, false, true)?;
        Ok(tray)
    }

    fn update(&mut self, state: SessionState, mic_on: bool, initial: bool) -> Result<()> {
        let mic_tag = if mic_on { " · Mic ACTIVO" } else { "" };
        let (tip, icon): (String, PCWSTR) = match state {
            SessionState::NoSource => (format!("ClipApp · Sin fuente{mic_tag}"), IDI_APPLICATION),
            SessionState::Active => (format!("ClipApp · Activa{mic_tag}"), IDI_APPLICATION),
            SessionState::Paused => (format!("ClipApp · Pausada{mic_tag}"), IDI_WARNING),
            SessionState::SourceClosed => ("ClipApp · Fuente cerrada".to_owned(), IDI_WARNING),
            SessionState::Recovering {
                attempt,
                max_attempts,
            } => (
                format!("ClipApp · Recuperando ({attempt}/{max_attempts})"),
                IDI_WARNING,
            ),
            SessionState::Error => ("ClipApp · Error".to_owned(), IDI_ERROR),
        };
        self.0.szTip.fill(0);
        let max_units = self.0.szTip.len().saturating_sub(1);
        for (slot, unit) in self
            .0
            .szTip
            .iter_mut()
            .take(max_units)
            .zip(tip.encode_utf16())
        {
            *slot = unit;
        }
        // SAFETY: updates our own registered notification icon.
        unsafe {
            self.0.hIcon = LoadIconW(None, icon)?;
            let op = if initial { NIM_ADD } else { NIM_MODIFY };
            if !Shell_NotifyIconW(op, &self.0).as_bool() {
                return Err(crate::fail("Bandeja de Windows no disponible"));
            }
        }
        Ok(())
    }

    fn show_menu(&self, hwnd: HWND, state: SessionState, has_source: bool) {
        // SAFETY: builds, displays and immediately destroys a transient Win32 popup menu.
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };
            let _ = AppendMenuW(menu, MF_STRING, MENU_SHOW, w!("Configuración"));
            let pick_label = if has_source {
                w!("Cambiar fuente...")
            } else {
                w!("Elegir fuente...")
            };
            let _ = AppendMenuW(menu, MF_STRING, MENU_PICK, pick_label);

            let toggle_flags = if has_source {
                MF_STRING
            } else {
                MF_STRING | MF_GRAYED
            };
            let toggle_label = if state == SessionState::Paused {
                w!("Reanudar captura")
            } else {
                w!("Pausar captura")
            };
            let _ = AppendMenuW(menu, toggle_flags, MENU_TOGGLE, toggle_label);

            let save_flags = if state == SessionState::Active {
                MF_STRING
            } else {
                MF_STRING | MF_GRAYED
            };
            let _ = AppendMenuW(menu, save_flags, MENU_SAVE_CLIP, w!("Guardar clip ahora"));
            let _ = AppendMenuW(menu, MF_STRING, MENU_LIBRARY, w!("Biblioteca de clips"));
            let _ = AppendMenuW(menu, MF_STRING, MENU_OPEN_DIR, w!("Abrir carpeta de clips"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(menu, MF_STRING, MENU_EXIT, w!("Salir"));

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(hwnd);
            let selected = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                pt.x,
                pt.y,
                Some(0),
                hwnd,
                None,
            );
            let _ = DestroyMenu(menu);
            let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            match selected.0 as usize {
                MENU_SHOW => push_event(UiEvent::ShowWindow),
                MENU_PICK => push_event(UiEvent::PickSource),
                MENU_TOGGLE => push_event(UiEvent::TogglePause),
                MENU_SAVE_CLIP => push_event(UiEvent::SaveClip),
                MENU_LIBRARY => push_event(UiEvent::OpenLibrary),
                MENU_OPEN_DIR => push_event(UiEvent::OpenClipsDir),
                MENU_EXIT => push_event(UiEvent::ExitApp),
                _ => (),
            }
        }
    }
}

impl Drop for AppTray {
    fn drop(&mut self) {
        // SAFETY: deletes only our own tray icon.
        let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &self.0) };
    }
}

fn pick_item(hwnd: HWND) -> Result<Option<GraphicsCaptureItem>> {
    let picker = GraphicsCapturePicker::new()?;
    let init: IInitializeWithWindow = picker.cast()?;
    // SAFETY: `hwnd` is a live top-level window on this STA thread.
    unsafe { init.Initialize(hwnd)? };
    let request = picker.PickSingleItemAsync()?;
    let (tx, rx) = mpsc::sync_channel(1);
    let wake_hwnd = hwnd.0 as isize;
    request.when(move |result| {
        let _ = tx.try_send(result);
        // SAFETY: `hwnd` stays alive until the modal picker returns.
        let _ = unsafe {
            PostMessageW(
                Some(HWND(wake_hwnd as *mut c_void)),
                PICK_DONE_MSG,
                WPARAM(0),
                LPARAM(0),
            )
        };
    })?;
    let mut msg = MSG::default();
    loop {
        match rx.try_recv() {
            Ok(Ok(item)) => return Ok(Some(item)),
            Ok(Err(e))
                if e.code() == S_OK
                    || e.code() == E_ABORT
                    || e.code() == HRESULT::from_components(1, 7, ERROR_CANCELLED.0) =>
            {
                return Ok(None);
            }
            Ok(Err(e)) => return Err(e),
            Err(mpsc::TryRecvError::Disconnected) => {
                return Err(crate::fail("Selector desconectado"));
            }
            Err(mpsc::TryRecvError::Empty) => (),
        }
        // SAFETY: pump the STA cleanly without busy waiting until picker completes.
        unsafe {
            let ret = GetMessageW(&mut msg, None, 0, 0).0;
            if ret <= 0 {
                let _ = request.Cancel();
                return Ok(None);
            }
            if msg.message == PICK_DONE_MSG {
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn set_status_timer(hwnd: HWND, active: bool) {
    // SAFETY: manages timer only while a session is actively running.
    unsafe {
        if active {
            let _ = SetTimer(Some(hwnd), STATUS_TIMER, 1000, None);
        } else {
            let _ = KillTimer(Some(hwnd), STATUS_TIMER);
        }
    }
}

fn update_status_ui(controls: &Controls, state: SessionState, cfg: &AppConfig, tray: &mut AppTray) {
    let mic = if cfg.microphone && state.is_active() {
        "Micrófono ACTIVO"
    } else if cfg.microphone {
        "Micrófono habilitado (en espera)"
    } else {
        "Micrófono apagado"
    };
    let line = format!(
        "{} · {} · {} Mbps · {} s · {mic}",
        state.label(),
        cfg.preset.as_str(),
        cfg.bitrate_mbps,
        cfg.clip_seconds
    );
    Controls::set_text(controls.lbl_status, &line);
    let toggle_label = if state == SessionState::Paused {
        "Reanudar"
    } else {
        "Pausar"
    };
    Controls::set_text(controls.btn_toggle, toggle_label);
    let _ = tray.update(state, cfg.microphone && state.is_active(), false);
}

struct LiveSession {
    source: Source,
    capture: Option<Capture>,
    replay: ReplayHandle,
    audio_handle: Option<AudioHandle>,
    active_audio: Option<AudioCapture>,
    audio_opts: AudioOptions,
    enc_cfg: encoder::Config,
}

impl LiveSession {
    fn start(item: GraphicsCaptureItem, wake: WakeOwner, cfg: &AppConfig) -> Result<Self> {
        let enc_cfg = config::to_encoder_config(cfg)?;
        let replay = ReplayHandle::default_budget(cfg.clip_seconds, enc_cfg.fps())?;
        let audio_opts = AudioOptions {
            system_loopback: cfg.system_audio,
            microphone: cfg.microphone,
        };
        let audio_handle = audio_opts.any().then(|| AudioHandle::new(cfg.clip_seconds));
        let active_audio = audio_handle
            .as_ref()
            .map(|ah| AudioCapture::start(audio_opts, ah.clone()))
            .transpose()?;
        let source = Source::new(item, wake)?;
        let capture = Capture::start(&source, Some(enc_cfg), Some(replay.clone()))?;
        Ok(Self {
            source,
            capture: Some(capture),
            replay,
            audio_handle,
            active_audio,
            audio_opts,
            enc_cfg,
        })
    }

    fn pause(&mut self) {
        if let Some(a) = self.active_audio.take() {
            let _ = a.stop();
        }
        if let Some(cap) = self.capture.take() {
            let _ = cap.stop();
        }
        self.replay.reset();
        if let Some(ah) = &self.audio_handle {
            ah.reset();
        }
    }

    fn resume(&mut self) -> Result<()> {
        if let Some(ah) = &self.audio_handle {
            self.active_audio = Some(AudioCapture::start(self.audio_opts, ah.clone())?);
        }
        self.capture = Some(Capture::start(
            &self.source,
            Some(self.enc_cfg),
            Some(self.replay.clone()),
        )?);
        Ok(())
    }

    fn stop(mut self) {
        self.pause();
    }
}

/// Runs the native tray + settings window application until the user explicitly chooses "Salir".
pub fn run(start_hidden: bool) -> Result<()> {
    let config_path = config::default_config_path();
    let (mut cfg, existed) = match config::load(&config_path) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{e}. Cargando valores por defecto.");
            (AppConfig::default(), false)
        }
    };

    let (controls, _font_title, _font_body, _theme_guard) = create_ui_window(start_hidden)?;
    controls.load_from(&cfg);
    if existed {
        controls.feedback(&format!("Config cargada desde {}", config_path.display()));
    } else {
        controls.feedback("Config por defecto. Elige una fuente para comenzar.");
    }

    let mut tray = AppTray::new(controls.hwnd)?;
    let toast = ToastWindow::new(detect_dark_mode())?;
    let (wake, _wake_guard) = {
        let w = WakeOwner::from_hwnd(controls.hwnd);
        (w.clone(), w)
    };
    let mut next_hk_id = HOTKEY_ALT_ID;
    let mut hotkey = match GlobalHotkey::register_hwnd(controls.hwnd, HOTKEY_ID, cfg.hotkey) {
        Ok(hk) => Some(hk),
        Err(e) => {
            controls.feedback(&format!("Atajo: {e}"));
            None
        }
    };

    let exporter = ReplayExporter::start_with_wake(Some(wake.clone()))?;
    let mut session_state = SessionState::NoSource;
    let mut live: Option<LiveSession> = None;
    let mut last_save: Option<Instant> = None;

    let handle_exports = |results: Vec<Result<encoder::ExportSummary>>,
                          cfg: &AppConfig,
                          controls: &Controls,
                          toast: &ToastWindow| {
        for r in results {
            match r {
                Ok(s) => {
                    let meta = format_clip_meta(s.duration_secs, s.bytes, s.audio_packets);
                    let file_name = s
                        .path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| s.path.display().to_string());
                    controls.feedback(&format!("Clip guardado: {file_name} ({meta})"));
                    if cfg.sound_enabled {
                        play_sound(ToastKind::Success);
                    }
                    if cfg.toast_enabled {
                        toast.show(ToastMessage {
                            kind: ToastKind::Success,
                            title: "Clip guardado".to_owned(),
                            subtitle: meta,
                            detail: file_name,
                            thumbnail: s.thumbnail,
                            position: cfg.toast_position,
                            duration_secs: cfg.toast_seconds,
                        });
                    }
                    crate::library_ui::refresh_if_open(config::resolve_clips_dir(&cfg.clips_dir));
                }
                Err(e) => {
                    let err_text = e.to_string();
                    controls.feedback(&format!("Error al guardar clip: {err_text}"));
                    if cfg.sound_enabled {
                        play_sound(ToastKind::Error);
                    }
                    if cfg.toast_enabled {
                        toast.show(ToastMessage {
                            kind: ToastKind::Error,
                            title: "Error al guardar clip".to_owned(),
                            subtitle: err_text,
                            detail: "No se publicó ningún archivo parcial".to_owned(),
                            thumbnail: None,
                            position: cfg.toast_position,
                            duration_secs: cfg.toast_seconds,
                        });
                    }
                }
            }
        }
    };

    update_status_ui(&controls, session_state, &cfg, &mut tray);
    let mut msg = MSG::default();

    loop {
        // SAFETY: block cleanly in GetMessageW with zero busy waiting.
        let got = unsafe { GetMessageW(&mut msg, None, 0, 0).0 };
        if got <= 0 {
            break;
        }
        // SAFETY: process keyboard shortcuts and dispatch window messages.
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        handle_exports(exporter.poll_results(), &cfg, &controls, &toast);

        while let Some(ev) = EVENTS.with(|q| q.borrow_mut().pop_front()) {
            match ev {
                UiEvent::ShowWindow => {
                    // SAFETY: brings our own settings window to foreground.
                    unsafe {
                        let _ = ShowWindow(controls.hwnd, SW_SHOW);
                        let _ = SetForegroundWindow(controls.hwnd);
                    }
                }
                UiEvent::HideWindow => {
                    // SAFETY: hides settings window without stopping capture or tray.
                    unsafe {
                        let _ = ShowWindow(controls.hwnd, SW_HIDE);
                    }
                }
                UiEvent::TrayMenu => {
                    tray.show_menu(controls.hwnd, session_state, live.is_some());
                }
                UiEvent::BrowseClipsDir => {
                    let current = config::resolve_clips_dir(&cfg.clips_dir);
                    match config::pick_folder(controls.hwnd, Some(&current)) {
                        Ok(Some(chosen)) => {
                            let path_text = chosen.to_string_lossy().into_owned();
                            Controls::set_text(controls.edit_clips_dir, &path_text);
                            let mut next = cfg.clone();
                            next.clips_dir = path_text;
                            if let Err(e) = config::save_atomic(&config_path, &next) {
                                controls.feedback(&format!("{e}"));
                            } else {
                                cfg = next;
                                crate::library_ui::refresh_if_open(chosen);
                                controls.feedback(&format!(
                                    "Carpeta de clips guardada: {}",
                                    cfg.clips_dir
                                ));
                            }
                        }
                        Ok(None) => (),
                        Err(e) => controls.feedback(&format!("No se pudo elegir carpeta: {e}")),
                    }
                }
                UiEvent::OpenClipsDir => {
                    let dir = config::resolve_clips_dir(&cfg.clips_dir);
                    if let Err(e) = config::open_folder(&dir) {
                        controls.feedback(&format!("{e}"));
                    }
                }
                UiEvent::OpenLibrary => {
                    let dir = config::resolve_clips_dir(&cfg.clips_dir);
                    if let Err(e) = crate::library_ui::open_or_focus(dir, false) {
                        controls.feedback(&format!("{e}"));
                    }
                }
                UiEvent::PickSource => {
                    let picked = match pick_item(controls.hwnd) {
                        Ok(item) => item,
                        Err(e) => {
                            controls.feedback(&format!("Error en selector: {e}"));
                            None
                        }
                    };
                    let Some(item) = picked else {
                        controls.feedback("Selección cancelada.");
                        continue;
                    };
                    if let Some(old) = live.take() {
                        old.stop();
                    }
                    match LiveSession::start(item, wake.clone(), &cfg) {
                        Ok(sess) => {
                            live = Some(sess);
                            if let TransitionOutcome::Changed(next) =
                                transition(session_state, SessionEvent::SourceSelected)
                            {
                                session_state = next;
                            } else {
                                session_state = SessionState::Active;
                            }
                            set_status_timer(controls.hwnd, true);
                            update_status_ui(&controls, session_state, &cfg, &mut tray);
                            controls.feedback(&format!(
                                "Captura activa. Atajo '{}' listo para guardar clips.",
                                cfg.hotkey
                            ));
                        }
                        Err(e) => {
                            session_state = SessionState::Error;
                            set_status_timer(controls.hwnd, false);
                            update_status_ui(&controls, session_state, &cfg, &mut tray);
                            controls.feedback(&format!("No se pudo iniciar captura: {e}"));
                        }
                    }
                }
                UiEvent::TogglePause => {
                    let Some(sess) = live.as_mut() else {
                        controls.feedback("Elige primero una fuente para capturar.");
                        continue;
                    };
                    if session_state == SessionState::Paused {
                        match sess.resume() {
                            Ok(()) => {
                                session_state = SessionState::Active;
                                set_status_timer(controls.hwnd, true);
                                controls.feedback("Captura reanudada.");
                            }
                            Err(e) => {
                                session_state = SessionState::Error;
                                set_status_timer(controls.hwnd, false);
                                controls.feedback(&format!("Error al reanudar: {e}"));
                            }
                        }
                    } else {
                        sess.pause();
                        session_state = SessionState::Paused;
                        set_status_timer(controls.hwnd, false);
                        controls.feedback("Pausada. Sesión liberada.");
                    }
                    update_status_ui(&controls, session_state, &cfg, &mut tray);
                }
                UiEvent::SaveClip => {
                    if last_save.is_some_and(|t| t.elapsed() < HOTKEY_COOLDOWN) {
                        continue;
                    }
                    let Some(sess) = live.as_ref() else {
                        controls.feedback("Sin fuente activa para guardar clip.");
                        continue;
                    };
                    last_save = Some(Instant::now());
                    match sess.replay.snapshot(cfg.clip_seconds) {
                        Some(snap) => {
                            let audio_snap = match (&sess.audio_handle, sess.replay.origin_qpc()) {
                                (Some(ah), Some(vqpc)) => ah.snapshot_aligned(
                                    vqpc.saturating_add(snap.origin_pts),
                                    snap.actual_duration_ticks,
                                ),
                                _ => None,
                            };
                            let dir = config::resolve_clips_dir(&cfg.clips_dir);
                            match exporter.save_to(snap, audio_snap, cfg.clip_seconds, Some(dir)) {
                                Ok(()) => controls.feedback("Guardando clip en segundo plano..."),
                                Err(e) => {
                                    let msg = e.to_string();
                                    controls.feedback(&msg);
                                    if cfg.sound_enabled {
                                        play_sound(ToastKind::Error);
                                    }
                                    if cfg.toast_enabled {
                                        toast.show(ToastMessage {
                                            kind: ToastKind::Error,
                                            title: "No se pudo guardar".to_owned(),
                                            subtitle: msg,
                                            detail: "Espera a que finalice el clip anterior"
                                                .to_owned(),
                                            thumbnail: None,
                                            position: cfg.toast_position,
                                            duration_secs: cfg.toast_seconds,
                                        });
                                    }
                                }
                            }
                        }
                        None => controls.feedback("Búfer aún sin keyframe."),
                    }
                }
                UiEvent::SaveConfig => {
                    let next_cfg = match controls.read_config() {
                        Ok(c) => c,
                        Err(e) => {
                            controls.feedback(&format!("{e}"));
                            continue;
                        }
                    };
                    // Validate/register the new hotkey under an alternate ID before dropping the old one.
                    if next_cfg.hotkey != cfg.hotkey || hotkey.is_none() {
                        match GlobalHotkey::register_hwnd(
                            controls.hwnd,
                            next_hk_id,
                            next_cfg.hotkey,
                        ) {
                            Ok(new_hk) => {
                                hotkey = Some(new_hk);
                                next_hk_id = if next_hk_id == HOTKEY_ID {
                                    HOTKEY_ALT_ID
                                } else {
                                    HOTKEY_ID
                                };
                            }
                            Err(e) => {
                                controls.feedback(&format!("{e}"));
                                continue;
                            }
                        }
                    }
                    if let Err(e) = config::save_atomic(&config_path, &next_cfg) {
                        controls.feedback(&format!("{e}"));
                        continue;
                    }
                    let restart_needed = cfg.capture_pipeline_changed(&next_cfg);
                    cfg = next_cfg;
                    if restart_needed && live.is_some() {
                        if let Some(old) = live.take() {
                            old.stop();
                        }
                        session_state = SessionState::NoSource;
                        set_status_timer(controls.hwnd, false);
                        controls.feedback(
                            "Config guardada. Cambios de captura/audio requieren elegir fuente de nuevo.",
                        );
                    } else {
                        controls.feedback(&format!("Config guardada en {}", config_path.display()));
                    }
                    update_status_ui(&controls, session_state, &cfg, &mut tray);
                }
                UiEvent::ExportDone => {
                    handle_exports(exporter.poll_results(), &cfg, &controls, &toast);
                }
                UiEvent::SourceClosed => {
                    if let Some(old) = live.take() {
                        old.stop();
                    }
                    if let TransitionOutcome::Changed(next) =
                        transition(session_state, SessionEvent::Closed)
                    {
                        session_state = next;
                    } else {
                        session_state = SessionState::SourceClosed;
                    }
                    set_status_timer(controls.hwnd, false);
                    update_status_ui(&controls, session_state, &cfg, &mut tray);
                    controls.feedback("La ventana capturada se cerró. Elige otra fuente.");
                }
                UiEvent::StatusTick => {
                    if let Some(sess) = live.as_ref() {
                        if sess.source.closed() {
                            push_event(UiEvent::SourceClosed);
                            continue;
                        }
                        if let Some(cap) = sess.capture.as_ref() {
                            let st = cap.stats();
                            if st.recovering {
                                session_state = SessionState::Recovering {
                                    attempt: st.device_resets as u32,
                                    max_attempts: clip_core::session::MAX_DEVICE_RESETS,
                                };
                                update_status_ui(&controls, session_state, &cfg, &mut tray);
                            } else if matches!(session_state, SessionState::Recovering { .. }) {
                                session_state = SessionState::Active;
                                update_status_ui(&controls, session_state, &cfg, &mut tray);
                            }
                        }
                    }
                }
                UiEvent::ExitApp => {
                    set_status_timer(controls.hwnd, false);
                    wake.clear();
                    crate::library_ui::close_if_open();
                    if let Some(old) = live.take() {
                        old.stop();
                    }
                    drop(hotkey.take());
                    let _ = exporter.finish();
                    drop(tray);
                    // SAFETY: destroys our own window and exits cleanly.
                    unsafe {
                        let _ = DestroyWindow(controls.hwnd);
                        PostQuitMessage(0);
                    }
                    return Ok(());
                }
            }
        }
    }

    set_status_timer(controls.hwnd, false);
    if let Some(old) = live.take() {
        old.stop();
    }
    drop(hotkey.take());
    let _ = exporter.finish();
    Ok(())
}
