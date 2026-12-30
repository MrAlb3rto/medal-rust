//! Unified, modern native Win32 single-window app with two embedded tabs
//! (`Ajustes` | `Biblioteca`) and system tray host.
//! Zero Electron, zero WebView2, zero GPU context, zero timers when idle.
use crate::{
    audio::{AudioCapture, AudioHandle, AudioOptions},
    capture::{Capture, Source},
    config,
    desktop::{EXPORT_DONE_MSG, GlobalHotkey, SOURCE_CLOSED_MSG, WakeOwner},
    dropdown::{DropdownColors, DropdownItem, show_dropdown},
    encoder::{self, ReplayExporter, ReplayHandle, Thumbnail},
    library::{self, LocalClip},
    session,
    toast::{ToastMessage, ToastWindow, play_sound},
};
use clip_core::{
    config::{AppConfig, ToastPosition, VideoPreset},
    hotkey::Hotkey,
    library::{format_bytes, format_entry_row, format_library_summary},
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
            Dwm::{
                DWMWA_BORDER_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
                DwmSetWindowAttribute,
            },
            Gdi::{
                BITMAPINFO, BITMAPINFOHEADER, BeginPaint, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
                CreateFontW, CreatePen, CreateRoundRectRgn, CreateSolidBrush, DEFAULT_CHARSET,
                DEFAULT_PITCH, DIB_RGB_COLORS, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX,
                DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, DeleteObject, DrawTextW, Ellipse,
                EndPaint, FF_SWISS, FillRect, HBRUSH, HDC, HFONT, InvalidateRect,
                OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, RoundRect, SRCCOPY, ScreenToClient,
                SelectClipRgn, SelectObject, SetBkColor, SetBkMode, SetTextColor, StretchDIBits,
                TRANSPARENT, UpdateWindow,
            },
        },
        System::{
            LibraryLoader::GetModuleHandleW,
            Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
            Threading::CreateMutexW,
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
const SHOW_WINDOW_MSG: u32 = WM_APP + 25;
const STATUS_TIMER: usize = 10;
const HOTKEY_ID: i32 = 1;
const HOTKEY_ALT_ID: i32 = 2;
const HOTKEY_COOLDOWN: Duration = Duration::from_millis(250);
const DWMWCP_ROUND: i32 = 2;

const WIN_W: i32 = 584;
const WIN_H: i32 = 588;

const PREVIEW_X: i32 = 364;
const PREVIEW_Y: i32 = 134;
const PREVIEW_W: i32 = 188;
const PREVIEW_H: i32 = 106;

// Navigation tab + integrated window chrome buttons
const ID_TAB_SETTINGS: u16 = 50;
const ID_TAB_LIBRARY: u16 = 51;
const ID_BTN_MIN: u16 = 52;
const ID_BTN_CLOSE: u16 = 53;

// Settings tab control IDs
const ID_COMBO_PRESET: u16 = 101;
const ID_EDIT_DURATION: u16 = 102;
const ID_EDIT_BITRATE: u16 = 103;
const ID_EDIT_GOP: u16 = 104;
const ID_EDIT_HOTKEY: u16 = 105;
const ID_CHK_SYS_AUDIO: u16 = 106;
const ID_CHK_MIC: u16 = 107;
const ID_EDIT_CLIPS_DIR: u16 = 108;
const ID_BTN_BROWSE_DIR: u16 = 109;
const ID_BTN_OPEN_DIR: u16 = 110;
const ID_CHK_SOUND: u16 = 111;
const ID_CHK_TOAST: u16 = 112;
const ID_EDIT_TOAST_SEC: u16 = 113;
const ID_COMBO_TOAST_POS: u16 = 114;

const ID_BTN_PICK: u16 = 201;
const ID_BTN_TOGGLE: u16 = 202;
const ID_BTN_SAVE: u16 = 203;
const ID_BTN_HIDE: u16 = 204;

// Library tab control IDs
const ID_LIB_LIST: u16 = 401;
const ID_LIB_OPEN: u16 = 402;
const ID_LIB_FOLDER: u16 = 403;
const ID_LIB_REFRESH: u16 = 404;
const ID_LIB_DELETE: u16 = 405;

// Tray menu IDs
const MENU_SHOW_SETTINGS: usize = 301;
const MENU_SHOW_LIBRARY: usize = 302;
const MENU_PICK: usize = 303;
const MENU_TOGGLE: usize = 304;
const MENU_SAVE_CLIP: usize = 305;
const MENU_OPEN_DIR: usize = 306;
const MENU_EXIT: usize = 307;

// Built-in Win32 control messages
const LB_ADDSTRING: u32 = 0x0180;
const LB_RESETCONTENT: u32 = 0x0184;
const LB_SETCURSEL: u32 = 0x0186;
const LB_GETCURSEL: u32 = 0x0188;
const LBN_SELCHANGE: u16 = 1;
const LBN_DBLCLK: u16 = 2;
const ODS_SELECTED: u32 = 0x0001;
const ODS_DISABLED: u32 = 0x0004;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InitialTab {
    Settings,
    Library,
}

#[derive(Debug, Clone, Copy)]
enum UiEvent {
    ShowTab(InitialTab),
    HideWindow,
    PickSource,
    PickPreset,
    PickToastPos,
    TogglePause,
    SaveClip,
    SaveConfig,
    BrowseClipsDir,
    OpenClipsDir,
    TrayMenu,
    SourceClosed,
    ExportDone,
    StatusTick,
    LibSelChange,
    LibOpenSelected,
    LibOpenFolder,
    LibRefresh,
    LibDeleteSelected,
    ExitApp,
}

#[derive(Clone, Copy)]
struct Theme {
    dark: bool,
    bg: COLORREF,
    header: COLORREF,
    card: COLORREF,
    border: COLORREF,
    input: COLORREF,
    accent: COLORREF,
    accent_pressed: COLORREF,
    danger: COLORREF,
    danger_pressed: COLORREF,
    text: COLORREF,
    muted: COLORREF,
    btn_secondary: COLORREF,
    btn_secondary_pressed: COLORREF,
    bg_brush: HBRUSH,
    card_brush: HBRUSH,
    input_brush: HBRUSH,
}

#[derive(Clone, Copy)]
struct PaintSnapshot {
    tab: InitialTab,
    state: SessionState,
    preview_present: bool,
}

const LOGO_36_BGRA: &[u8] = include_bytes!("../assets/logo_36.bgra");

struct PaintData {
    theme: Theme,
    snap: PaintSnapshot,
    toggles: [bool; 4], // [sys_audio, mic, sound, toast]
    header_logo: Vec<u8>,
    font_title: HFONT,
    font_body: HFONT,
    font_bold: HFONT,
    font_small: HFONT,
    preview: Option<Thumbnail>,
}

fn composite_logo_on(bg: COLORREF) -> Vec<u8> {
    let bg_r = (bg.0 & 0xFF) as f32;
    let bg_g = ((bg.0 >> 8) & 0xFF) as f32;
    let bg_b = ((bg.0 >> 16) & 0xFF) as f32;
    let mut out = vec![0u8; LOGO_36_BGRA.len()];
    for (dst, src) in out
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(LOGO_36_BGRA.as_chunks::<4>().0.iter())
    {
        let a = f32::from(src[3]) / 255.0;
        let inv = 1.0 - a;
        dst[0] = (f32::from(src[0]) * a + bg_b * inv).round() as u8;
        dst[1] = (f32::from(src[1]) * a + bg_g * inv).round() as u8;
        dst[2] = (f32::from(src[2]) * a + bg_r * inv).round() as u8;
        dst[3] = 255;
    }
    out
}

fn toggle_slot(id: u16) -> Option<usize> {
    match id {
        ID_CHK_SYS_AUDIO => Some(0),
        ID_CHK_MIC => Some(1),
        ID_CHK_SOUND => Some(2),
        ID_CHK_TOAST => Some(3),
        _ => None,
    }
}

thread_local! {
    static EVENTS: RefCell<VecDeque<UiEvent>> = const { RefCell::new(VecDeque::new()) };
    static PAINT: RefCell<Option<PaintData>> = const { RefCell::new(None) };
}

fn push_event(ev: UiEvent) {
    EVENTS.with(|q| q.borrow_mut().push_back(ev));
}

pub(crate) fn detect_dark_mode() -> bool {
    let mut value: u32 = 1;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: reads standard Windows personalization DWORD; defaults to light on error.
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
    let (
        bg,
        header,
        card,
        border,
        input,
        accent,
        accent_pressed,
        danger,
        danger_pressed,
        text,
        muted,
        btn_secondary,
        btn_secondary_pressed,
    ) = if dark {
        (
            colorref(14, 19, 29),   // deep midnight navy matching brand logo
            colorref(18, 25, 38),   // elevated header bar
            colorref(22, 30, 46),   // card surface
            colorref(38, 51, 76),   // crisp subtle border
            colorref(15, 21, 33),   // recessed input well
            colorref(255, 138, 30), // warm amber-orange brand accent
            colorref(224, 110, 10), // pressed amber
            colorref(220, 74, 88),  // danger coral
            colorref(185, 55, 68),  // danger pressed
            colorref(243, 246, 251),
            colorref(142, 157, 183),
            colorref(30, 40, 60),
            colorref(40, 53, 79),
        )
    } else {
        (
            colorref(243, 245, 249),
            colorref(255, 255, 255),
            colorref(255, 255, 255),
            colorref(216, 223, 234),
            colorref(246, 248, 252),
            colorref(234, 88, 12), // crisp burnt orange for light mode
            colorref(194, 65, 12),
            colorref(220, 38, 38),
            colorref(185, 28, 28),
            colorref(15, 23, 42),
            colorref(100, 116, 139),
            colorref(235, 240, 247),
            colorref(221, 228, 239),
        )
    };
    // SAFETY: brushes are deleted cleanly in PaintGuard::drop.
    let (bg_brush, card_brush, input_brush) = unsafe {
        (
            CreateSolidBrush(bg),
            CreateSolidBrush(card),
            CreateSolidBrush(input),
        )
    };
    Theme {
        dark,
        bg,
        header,
        card,
        border,
        input,
        accent,
        accent_pressed,
        danger,
        danger_pressed,
        text,
        muted,
        btn_secondary,
        btn_secondary_pressed,
        bg_brush,
        card_brush,
        input_brush,
    }
}

struct PaintGuard;
impl Drop for PaintGuard {
    fn drop(&mut self) {
        PAINT.with(|cell| {
            if let Some(p) = cell.borrow_mut().take() {
                // SAFETY: releases all GDI resources created by create_ui_window.
                unsafe {
                    for b in [p.theme.bg_brush, p.theme.card_brush, p.theme.input_brush] {
                        if !b.is_invalid() {
                            let _ = DeleteObject(b.into());
                        }
                    }
                    for f in [p.font_title, p.font_body, p.font_bold, p.font_small] {
                        if !f.is_invalid() {
                            let _ = DeleteObject(f.into());
                        }
                    }
                }
            }
        });
    }
}

struct SingleInstance(HANDLE);
impl SingleInstance {
    fn acquire_or_focus() -> Option<Self> {
        // SAFETY: creates a named per-session mutex; if already held, wakes the existing window.
        let handle = unsafe { CreateMutexW(None, false, w!("Local\\ClipAppSingleInstance")).ok()? };
        let already = unsafe { GetLastError() == ERROR_ALREADY_EXISTS };
        if already {
            unsafe {
                if let Ok(existing) = FindWindowW(w!("ClipAppSettingsWindow"), None)
                    && !existing.0.is_null()
                {
                    let _ = PostMessageW(Some(existing), SHOW_WINDOW_MSG, WPARAM(0), LPARAM(0));
                    let _ = SetForegroundWindow(existing);
                }
                let _ = CloseHandle(handle);
            }
            return None;
        }
        Some(Self(handle))
    }
}
impl Drop for SingleInstance {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: owns mutex handle returned by CreateMutexW.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

fn create_font(height: i32, bold: bool) -> HFONT {
    // Rounder, plumper Windows 11 variable font (falls back cleanly to Segoe UI).
    let weight = if bold { 700 } else { 500 };
    // SAFETY: static face name, standard Segoe UI Variable metrics.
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
            w!("Segoe UI Variable Display"),
        )
    }
}

fn draw_round_card(hdc: HDC, x: i32, y: i32, w: i32, h: i32, fill: COLORREF, border: COLORREF) {
    // SAFETY: creates transient pen/brush, draws rounded card, restores and deletes them.
    unsafe {
        let br = CreateSolidBrush(fill);
        let pen = CreatePen(PS_SOLID, 1, border);
        let old_br = SelectObject(hdc, br.into());
        let old_pen = SelectObject(hdc, pen.into());
        let _ = RoundRect(hdc, x, y, x + w, y + h, 14, 14);
        SelectObject(hdc, old_br);
        SelectObject(hdc, old_pen);
        let _ = DeleteObject(br.into());
        let _ = DeleteObject(pen.into());
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_label(hdc: HDC, text: &str, x: i32, y: i32, w: i32, h: i32, color: COLORREF, font: HFONT) {
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    let mut rc = RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    };
    // SAFETY: draws UTF-16 label inside `rc`.
    unsafe {
        let old_font = SelectObject(hdc, font.into());
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, color);
        DrawTextW(
            hdc,
            &mut wide,
            &mut rc,
            DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
        SelectObject(hdc, old_font);
    }
}

fn status_color(state: SessionState) -> COLORREF {
    match state {
        SessionState::Active => colorref(46, 204, 113),
        SessionState::Paused | SessionState::Recovering { .. } => colorref(245, 166, 35),
        SessionState::Error => colorref(231, 76, 60),
        SessionState::NoSource | SessionState::SourceClosed => colorref(128, 136, 152),
    }
}

#[repr(C)]
struct DrawItem {
    ctl_type: u32,
    ctl_id: u32,
    item_id: u32,
    item_action: u32,
    item_state: u32,
    hwnd_item: HWND,
    hdc: HDC,
    rc_item: RECT,
    item_data: usize,
}

fn paint_owner_button(di: &DrawItem, p: &PaintData) {
    let id = di.ctl_id as u16;
    let pressed = (di.item_state & ODS_SELECTED) != 0;
    let disabled = (di.item_state & ODS_DISABLED) != 0;
    let t = p.theme;

    let label = Controls::get_text(di.hwnd_item);

    // Modern pill toggle switch (replaces ugly square Win32 checkbox).
    if let Some(slot) = toggle_slot(id) {
        let on = p.toggles[slot];
        // SAFETY: paints rounded toggle switch inside WM_DRAWITEM HDC.
        unsafe {
            let bg_br = CreateSolidBrush(t.card);
            FillRect(di.hdc, &di.rc_item, bg_br);
            let _ = DeleteObject(bg_br.into());

            let track_w = 38;
            let track_h = 20;
            let ty = di.rc_item.top + ((di.rc_item.bottom - di.rc_item.top) - track_h) / 2;
            let tx = di.rc_item.left;
            let track_color = if on {
                t.accent
            } else if t.dark {
                colorref(42, 54, 78)
            } else {
                colorref(203, 213, 225)
            };
            let track_br = CreateSolidBrush(track_color);
            let track_pen = CreatePen(PS_SOLID, 1, track_color);
            let old_b = SelectObject(di.hdc, track_br.into());
            let old_p = SelectObject(di.hdc, track_pen.into());
            let _ = RoundRect(di.hdc, tx, ty, tx + track_w, ty + track_h, track_h, track_h);
            SelectObject(di.hdc, old_b);
            SelectObject(di.hdc, old_p);
            let _ = DeleteObject(track_br.into());
            let _ = DeleteObject(track_pen.into());

            let knob_d = 14;
            let kx = if on {
                tx + track_w - knob_d - 3
            } else {
                tx + 3
            };
            let ky = ty + (track_h - knob_d) / 2;
            let knob_color = colorref(255, 255, 255);
            let kb = CreateSolidBrush(knob_color);
            let kp = CreatePen(PS_SOLID, 1, knob_color);
            let old_b = SelectObject(di.hdc, kb.into());
            let old_p = SelectObject(di.hdc, kp.into());
            let _ = Ellipse(di.hdc, kx, ky, kx + knob_d, ky + knob_d);
            SelectObject(di.hdc, old_b);
            SelectObject(di.hdc, old_p);
            let _ = DeleteObject(kb.into());
            let _ = DeleteObject(kp.into());

            let old_f = SelectObject(di.hdc, p.font_body.into());
            SetBkMode(di.hdc, TRANSPARENT);
            SetTextColor(di.hdc, if on { t.text } else { t.muted });
            let mut wide: Vec<u16> = label.encode_utf16().collect();
            let mut tr = RECT {
                left: tx + track_w + 10,
                top: di.rc_item.top,
                right: di.rc_item.right,
                bottom: di.rc_item.bottom,
            };
            DrawTextW(
                di.hdc,
                &mut wide,
                &mut tr,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
            );
            SelectObject(di.hdc, old_f);
        }
        return;
    }

    let is_combo = matches!(id, ID_COMBO_PRESET | ID_COMBO_TOAST_POS);
    let accent_fg = if t.dark {
        colorref(12, 16, 24)
    } else {
        colorref(255, 255, 255)
    };
    let (mut fill, border, text_color, is_tab, tab_active) = match id {
        ID_TAB_SETTINGS => (
            t.header,
            t.header,
            if p.snap.tab == InitialTab::Settings {
                t.text
            } else {
                t.muted
            },
            true,
            p.snap.tab == InitialTab::Settings,
        ),
        ID_TAB_LIBRARY => (
            t.header,
            t.header,
            if p.snap.tab == InitialTab::Library {
                t.text
            } else {
                t.muted
            },
            true,
            p.snap.tab == InitialTab::Library,
        ),
        ID_BTN_MIN => (
            if pressed {
                t.btn_secondary_pressed
            } else {
                t.header
            },
            if pressed { t.border } else { t.header },
            t.muted,
            false,
            false,
        ),
        ID_BTN_CLOSE => (
            if pressed { t.danger } else { t.header },
            if pressed { t.danger } else { t.header },
            if pressed {
                colorref(255, 255, 255)
            } else {
                t.muted
            },
            false,
            false,
        ),
        ID_COMBO_PRESET | ID_COMBO_TOAST_POS => (
            if pressed { t.btn_secondary } else { t.input },
            t.border,
            t.text,
            false,
            false,
        ),
        ID_BTN_PICK | ID_BTN_SAVE | ID_LIB_OPEN => (
            if pressed { t.accent_pressed } else { t.accent },
            if pressed { t.accent_pressed } else { t.accent },
            accent_fg,
            false,
            false,
        ),
        ID_LIB_DELETE => (
            if pressed { t.danger_pressed } else { t.danger },
            if pressed { t.danger_pressed } else { t.danger },
            colorref(255, 255, 255),
            false,
            false,
        ),
        _ => (
            if pressed {
                t.btn_secondary_pressed
            } else {
                t.btn_secondary
            },
            t.border,
            t.text,
            false,
            false,
        ),
    };
    if disabled {
        fill = t.card;
    }

    // SAFETY: draws custom flat button inside the HDC provided by WM_DRAWITEM.
    unsafe {
        if is_tab {
            let bg_br = CreateSolidBrush(t.header);
            FillRect(di.hdc, &di.rc_item, bg_br);
            let _ = DeleteObject(bg_br.into());
            if tab_active {
                draw_round_card(
                    di.hdc,
                    di.rc_item.left + 2,
                    di.rc_item.top + 4,
                    di.rc_item.right - di.rc_item.left - 4,
                    di.rc_item.bottom - di.rc_item.top - 8,
                    t.btn_secondary,
                    t.border,
                );
                let bar = RECT {
                    left: di.rc_item.left + 24,
                    top: di.rc_item.bottom - 7,
                    right: di.rc_item.right - 24,
                    bottom: di.rc_item.bottom - 5,
                };
                let acc_br = CreateSolidBrush(t.accent);
                FillRect(di.hdc, &bar, acc_br);
                let _ = DeleteObject(acc_br.into());
            }
        } else {
            let bg_br = CreateSolidBrush(if matches!(id, ID_BTN_MIN | ID_BTN_CLOSE) {
                t.header
            } else if matches!(
                id,
                ID_COMBO_PRESET
                    | ID_COMBO_TOAST_POS
                    | ID_BTN_BROWSE_DIR
                    | ID_BTN_OPEN_DIR
                    | ID_LIB_OPEN
                    | ID_LIB_FOLDER
                    | ID_LIB_REFRESH
                    | ID_LIB_DELETE
            ) {
                t.card
            } else {
                t.bg
            });
            FillRect(di.hdc, &di.rc_item, bg_br);
            let _ = DeleteObject(bg_br.into());

            draw_round_card(
                di.hdc,
                di.rc_item.left,
                di.rc_item.top,
                di.rc_item.right - di.rc_item.left,
                di.rc_item.bottom - di.rc_item.top,
                fill,
                border,
            );
        }

        let font = if (is_tab && tab_active)
            || matches!(id, ID_BTN_PICK | ID_BTN_SAVE | ID_LIB_OPEN | ID_LIB_DELETE)
        {
            p.font_bold
        } else {
            p.font_body
        };
        let old_font = SelectObject(di.hdc, font.into());
        SetBkMode(di.hdc, TRANSPARENT);
        SetTextColor(di.hdc, if disabled { t.muted } else { text_color });
        let mut wide: Vec<u16> = label.encode_utf16().collect();
        let mut tr = di.rc_item;
        if is_combo {
            tr.left += 10;
            tr.right -= 24;
            DrawTextW(
                di.hdc,
                &mut wide,
                &mut tr,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
            );
            let mut arrow: Vec<u16> = "▾".encode_utf16().collect();
            let mut ar = RECT {
                left: di.rc_item.right - 22,
                top: di.rc_item.top,
                right: di.rc_item.right - 8,
                bottom: di.rc_item.bottom,
            };
            SetTextColor(di.hdc, t.muted);
            DrawTextW(
                di.hdc,
                &mut arrow,
                &mut ar,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
        } else {
            DrawTextW(
                di.hdc,
                &mut wide,
                &mut tr,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
        }
        SelectObject(di.hdc, old_font);
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Win32 window procedure operating only on our single STA-owned window.
    unsafe {
        match msg {
            WM_CLOSE => {
                // Closing (X) hides cleanly to the system tray; capture keeps running.
                push_event(UiEvent::HideWindow);
                LRESULT(0)
            }
            WM_NCHITTEST => {
                // Allow dragging the integrated frameless window from anywhere on the header bar.
                let hit = DefWindowProcW(hwnd, msg, w, l);
                if hit.0 == HTCLIENT as isize {
                    let x = (l.0 & 0xFFFF) as i16 as i32;
                    let y = ((l.0 >> 16) & 0xFFFF) as i16 as i32;
                    let mut pt = POINT { x, y };
                    let _ = ScreenToClient(hwnd, &mut pt);
                    if pt.y < 70 && pt.x < 340 {
                        return LRESULT(HTCAPTION as isize);
                    }
                }
                hit
            }
            SHOW_WINDOW_MSG => {
                push_event(UiEvent::ShowTab(InitialTab::Settings));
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
                match l.0 as u32 {
                    WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
                        push_event(UiEvent::ShowTab(InitialTab::Settings));
                    }
                    WM_RBUTTONUP | WM_CONTEXTMENU => push_event(UiEvent::TrayMenu),
                    _ => (),
                }
                LRESULT(0)
            }
            WM_COMMAND => {
                let id = (w.0 & 0xFFFF) as u16;
                let code = ((w.0 >> 16) & 0xFFFF) as u16;
                match (id, code) {
                    (ID_LIB_LIST, LBN_SELCHANGE) => push_event(UiEvent::LibSelChange),
                    (ID_LIB_LIST, LBN_DBLCLK) => push_event(UiEvent::LibOpenSelected),
                    (_, c) if c == BN_CLICKED as u16 => match id {
                        ID_TAB_SETTINGS => push_event(UiEvent::ShowTab(InitialTab::Settings)),
                        ID_TAB_LIBRARY => push_event(UiEvent::ShowTab(InitialTab::Library)),
                        ID_BTN_MIN => {
                            let _ = ShowWindow(hwnd, SW_MINIMIZE);
                        }
                        ID_BTN_CLOSE => push_event(UiEvent::HideWindow),
                        ID_COMBO_PRESET => push_event(UiEvent::PickPreset),
                        ID_COMBO_TOAST_POS => push_event(UiEvent::PickToastPos),
                        ID_BTN_PICK => push_event(UiEvent::PickSource),
                        ID_BTN_TOGGLE => push_event(UiEvent::TogglePause),
                        ID_BTN_SAVE => push_event(UiEvent::SaveConfig),
                        ID_BTN_HIDE => push_event(UiEvent::HideWindow),
                        ID_BTN_BROWSE_DIR => push_event(UiEvent::BrowseClipsDir),
                        ID_BTN_OPEN_DIR => push_event(UiEvent::OpenClipsDir),
                        ID_LIB_OPEN => push_event(UiEvent::LibOpenSelected),
                        ID_LIB_FOLDER => push_event(UiEvent::LibOpenFolder),
                        ID_LIB_REFRESH => push_event(UiEvent::LibRefresh),
                        ID_LIB_DELETE => push_event(UiEvent::LibDeleteSelected),
                        _ if toggle_slot(id).is_some() => {
                            if let Some(slot) = toggle_slot(id) {
                                PAINT.with(|cell| {
                                    if let Some(p) = cell.borrow_mut().as_mut() {
                                        p.toggles[slot] = !p.toggles[slot];
                                    }
                                });
                                let ctl = GetDlgItem(Some(hwnd), i32::from(id));
                                if let Ok(h) = ctl {
                                    let _ = InvalidateRect(Some(h), None, false);
                                }
                            }
                        }
                        _ => (),
                    },
                    _ => (),
                }
                LRESULT(0)
            }
            WM_DRAWITEM => {
                if l.0 != 0 {
                    let di = &*(l.0 as *const DrawItem);
                    PAINT.with(|cell| {
                        let b = cell.borrow();
                        if let Some(p) = b.as_ref() {
                            paint_owner_button(di, p);
                        }
                    });
                }
                LRESULT(1)
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
                let hdc = HDC(w.0 as *mut c_void);
                let ctl = HWND(l.0 as *mut c_void);
                let ctl_id = GetDlgCtrlID(ctl) as u16;
                let handled = PAINT.with(|cell| {
                    let b = cell.borrow();
                    let p = b.as_ref()?;
                    let (fg, bg, br) = if ctl_id == 0 && GetParent(ctl) == Ok(hwnd) {
                        // Top header labels sit on `header`, feedback on `bg`, rest on `card`.
                        let mut rc = RECT::default();
                        let _ = GetWindowRect(ctl, &mut rc);
                        let mut pt = POINT {
                            x: rc.left,
                            y: rc.top,
                        };
                        let _ = ScreenToClient(hwnd, &mut pt);
                        if pt.y < 72 {
                            (p.theme.muted, p.theme.header, p.theme.bg_brush)
                        } else if pt.y >= 505 && pt.y <= 534 {
                            (p.theme.muted, p.theme.bg, p.theme.bg_brush)
                        } else {
                            (p.theme.text, p.theme.card, p.theme.card_brush)
                        }
                    } else {
                        (p.theme.text, p.theme.card, p.theme.card_brush)
                    };
                    SetTextColor(hdc, fg);
                    SetBkColor(hdc, bg);
                    SetBkMode(hdc, TRANSPARENT);
                    Some(LRESULT(br.0 as isize))
                });
                handled.unwrap_or_else(|| DefWindowProcW(hwnd, msg, w, l))
            }
            WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
                let hdc = HDC(w.0 as *mut c_void);
                let handled = PAINT.with(|cell| {
                    let b = cell.borrow();
                    let p = b.as_ref()?;
                    SetTextColor(hdc, p.theme.text);
                    SetBkColor(hdc, p.theme.input);
                    Some(LRESULT(p.theme.input_brush.0 as isize))
                });
                handled.unwrap_or_else(|| DefWindowProcW(hwnd, msg, w, l))
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                PAINT.with(|cell| {
                    let b = cell.borrow();
                    let Some(p) = b.as_ref() else {
                        return;
                    };
                    let t = p.theme;
                    // Window backdrop
                    FillRect(hdc, &rc, t.bg_brush);

                    // Header bar
                    let hdr = RECT {
                        left: 0,
                        top: 0,
                        right: rc.right,
                        bottom: 72,
                    };
                    let hdr_br = CreateSolidBrush(t.header);
                    FillRect(hdc, &hdr, hdr_br);
                    let _ = DeleteObject(hdr_br.into());
                    let sep = RECT {
                        left: 0,
                        top: 71,
                        right: rc.right,
                        bottom: 72,
                    };
                    let sep_br = CreateSolidBrush(t.border);
                    FillRect(hdc, &sep, sep_br);
                    let _ = DeleteObject(sep_br.into());

                    // Header logo sprite (36x36) + wordmark + live status dot
                    if p.header_logo.len() == 36 * 36 * 4 {
                        let bmi = BITMAPINFO {
                            bmiHeader: BITMAPINFOHEADER {
                                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                                biWidth: 36,
                                biHeight: -36,
                                biPlanes: 1,
                                biBitCount: 32,
                                biCompression: windows::Win32::Graphics::Gdi::BI_RGB.0,
                                ..Default::default()
                            },
                            ..Default::default()
                        };
                        StretchDIBits(
                            hdc,
                            20,
                            18,
                            36,
                            36,
                            0,
                            0,
                            36,
                            36,
                            Some(p.header_logo.as_ptr().cast::<c_void>()),
                            &bmi,
                            DIB_RGB_COLORS,
                            SRCCOPY,
                        );
                    }
                    draw_label(hdc, "ClipApp", 66, 12, 130, 30, t.text, p.font_title);
                    // Subtle version pill
                    draw_round_card(hdc, 152, 18, 44, 18, t.btn_secondary, t.border);
                    draw_label(hdc, "0.1.0", 160, 18, 32, 18, t.muted, p.font_small);
                    let dot_color = status_color(p.snap.state);
                    let dot_br = CreateSolidBrush(dot_color);
                    let dot_pen = CreatePen(PS_SOLID, 1, dot_color);
                    let old_br = SelectObject(hdc, dot_br.into());
                    let old_pen = SelectObject(hdc, dot_pen.into());
                    let _ = Ellipse(hdc, 68, 49, 76, 57);
                    SelectObject(hdc, old_br);
                    SelectObject(hdc, old_pen);
                    let _ = DeleteObject(dot_br.into());
                    let _ = DeleteObject(dot_pen.into());

                    if p.snap.tab == InitialTab::Settings {
                        // 4 elevated rounded cards
                        draw_round_card(hdc, 20, 86, 544, 114, t.card, t.border);
                        draw_label(
                            hdc,
                            "CAPTURA Y CALIDAD",
                            36,
                            96,
                            240,
                            18,
                            t.muted,
                            p.font_small,
                        );

                        draw_round_card(hdc, 20, 212, 544, 68, t.card, t.border);
                        draw_label(hdc, "ATAJO GLOBAL", 36, 221, 200, 18, t.muted, p.font_small);

                        draw_round_card(hdc, 20, 292, 544, 80, t.card, t.border);
                        draw_label(
                            hdc,
                            "AUDIO (CONSENTIMIENTO EXPLÍCITO)",
                            36,
                            301,
                            300,
                            18,
                            t.muted,
                            p.font_small,
                        );

                        draw_round_card(hdc, 20, 384, 544, 118, t.card, t.border);
                        draw_label(
                            hdc,
                            "CARPETA DE CLIPS Y AVISOS",
                            36,
                            393,
                            300,
                            18,
                            t.muted,
                            p.font_small,
                        );

                        // Rounded input wells behind every borderless EDIT control (zero square edges).
                        for (wx, wy, ww, wh) in [
                            (412, 117, 134, 28), // Duración
                            (134, 154, 130, 28), // Bitrate
                            (412, 154, 134, 28), // GOP
                            (134, 241, 196, 28), // Combinación
                            (100, 413, 270, 28), // Carpeta
                            (158, 469, 52, 28),  // Duración aviso
                        ] {
                            draw_round_card(hdc, wx, wy, ww, wh, t.input, t.border);
                        }
                    } else {
                        // Library tab: left list card + right preview/actions card
                        draw_round_card(hdc, 20, 86, 320, 480, t.card, t.border);
                        draw_label(hdc, "CLIPS LOCALES", 36, 96, 140, 18, t.muted, p.font_small);
                        draw_round_card(hdc, 30, 120, 300, 434, t.input, t.border);

                        draw_round_card(hdc, 352, 86, 212, 480, t.card, t.border);
                        draw_label(hdc, "VISTA PREVIA", 368, 96, 140, 18, t.muted, p.font_small);

                        // Rounded preview frame + clipped thumbnail
                        draw_round_card(
                            hdc, PREVIEW_X, PREVIEW_Y, PREVIEW_W, PREVIEW_H, t.input, t.border,
                        );
                        let pr = RECT {
                            left: PREVIEW_X,
                            top: PREVIEW_Y,
                            right: PREVIEW_X + PREVIEW_W,
                            bottom: PREVIEW_Y + PREVIEW_H,
                        };
                        if let Some(thumb) = &p.preview
                            && thumb.bgra.len()
                                == (thumb.width as usize) * (thumb.height as usize) * 4
                        {
                            let rgn = CreateRoundRectRgn(
                                PREVIEW_X,
                                PREVIEW_Y,
                                PREVIEW_X + PREVIEW_W + 1,
                                PREVIEW_Y + PREVIEW_H + 1,
                                12,
                                12,
                            );
                            SelectClipRgn(hdc, Some(rgn));
                            let bmi = BITMAPINFO {
                                bmiHeader: BITMAPINFOHEADER {
                                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                                    biWidth: thumb.width as i32,
                                    biHeight: -(thumb.height as i32),
                                    biPlanes: 1,
                                    biBitCount: 32,
                                    biCompression: windows::Win32::Graphics::Gdi::BI_RGB.0,
                                    ..Default::default()
                                },
                                ..Default::default()
                            };
                            StretchDIBits(
                                hdc,
                                PREVIEW_X,
                                PREVIEW_Y,
                                PREVIEW_W,
                                PREVIEW_H,
                                0,
                                0,
                                thumb.width as i32,
                                thumb.height as i32,
                                Some(thumb.bgra.as_ptr().cast::<c_void>()),
                                &bmi,
                                DIB_RGB_COLORS,
                                SRCCOPY,
                            );
                            SelectClipRgn(hdc, None);
                            let _ = DeleteObject(rgn.into());
                        } else {
                            let mut label: Vec<u16> = "Sin portada".encode_utf16().collect();
                            let mut tr = pr;
                            let old_font = SelectObject(hdc, p.font_body.into());
                            SetBkMode(hdc, TRANSPARENT);
                            SetTextColor(hdc, t.muted);
                            DrawTextW(
                                hdc,
                                &mut label,
                                &mut tr,
                                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                            );
                            SelectObject(hdc, old_font);
                        }
                    }
                });
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}

struct Controls {
    hwnd: HWND,
    lbl_status: HWND,
    lbl_feedback: HWND,
    tab_settings: HWND,
    tab_library: HWND,
    settings_group: Vec<HWND>,
    library_group: Vec<HWND>,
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
    lib_summary: HWND,
    lib_list: HWND,
    lib_name: HWND,
    lib_size: HWND,
}

impl Controls {
    fn set_text(hwnd: HWND, text: &str) {
        let wide = HSTRING::from(text);
        // SAFETY: updates text of a live child control owned by this STA.
        let _ = unsafe { SetWindowTextW(hwnd, &wide) };
    }

    fn get_text(hwnd: HWND) -> String {
        // SAFETY: reads bounded text buffer from our own child control.
        let len = unsafe { GetWindowTextLengthW(hwnd) };
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len as usize).min(512) + 1];
        let written = unsafe { GetWindowTextW(hwnd, &mut buf) } as usize;
        String::from_utf16_lossy(&buf[..written])
    }

    fn is_checked(hwnd: HWND) -> bool {
        let id = unsafe { GetDlgCtrlID(hwnd) } as u16;
        if let Some(slot) = toggle_slot(id) {
            return PAINT.with(|cell| cell.borrow().as_ref().is_some_and(|p| p.toggles[slot]));
        }
        false
    }

    fn set_checked(hwnd: HWND, checked: bool) {
        let id = unsafe { GetDlgCtrlID(hwnd) } as u16;
        if let Some(slot) = toggle_slot(id) {
            PAINT.with(|cell| {
                if let Some(p) = cell.borrow_mut().as_mut() {
                    p.toggles[slot] = checked;
                }
            });
            // SAFETY: repaints pill toggle switch cleanly.
            let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
        }
    }

    fn list_selected(&self) -> Option<usize> {
        // SAFETY: standard Win32 listbox selection query.
        let idx = unsafe {
            SendMessageW(
                self.lib_list,
                LB_GETCURSEL,
                Some(WPARAM(0)),
                Some(LPARAM(0)),
            )
            .0
        };
        if idx < 0 { None } else { Some(idx as usize) }
    }

    fn apply_tab(&self, tab: InitialTab) {
        let show_settings = tab == InitialTab::Settings;
        let s_cmd = if show_settings { SW_SHOW } else { SW_HIDE };
        let l_cmd = if show_settings { SW_HIDE } else { SW_SHOW };
        // SAFETY: toggles child visibility inside the single top-level window.
        unsafe {
            for &h in &self.settings_group {
                let _ = ShowWindow(h, s_cmd);
            }
            for &h in &self.library_group {
                let _ = ShowWindow(h, l_cmd);
            }
            let _ = InvalidateRect(Some(self.tab_settings), None, true);
            let _ = InvalidateRect(Some(self.tab_library), None, true);
            let _ = InvalidateRect(Some(self.hwnd), None, true);
        }
        PAINT.with(|cell| {
            if let Some(p) = cell.borrow_mut().as_mut() {
                p.snap.tab = tab;
            }
        });
    }

    fn load_from(&self, cfg: &AppConfig) {
        Self::set_text(self.combo_preset, cfg.preset.as_str());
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
        Self::set_text(self.combo_toast_pos, cfg.toast_position.label_es());
        // SAFETY: force owner-drawn rounded pills to repaint new labels.
        unsafe {
            let _ = InvalidateRect(Some(self.combo_preset), None, true);
            let _ = InvalidateRect(Some(self.combo_toast_pos), None, true);
        }
    }

    fn read_config(
        &self,
        selected_preset: VideoPreset,
        selected_pos: ToastPosition,
    ) -> Result<AppConfig> {
        let parse_num = |hwnd: HWND, label: &str| -> Result<u32> {
            Self::get_text(hwnd)
                .trim()
                .parse::<u32>()
                .map_err(|_| crate::fail(&format!("{label}: introduce un número entero positivo")))
        };
        let hotkey =
            Hotkey::parse(&Self::get_text(self.edit_hotkey)).map_err(|m| crate::fail(&m))?;
        let cfg = AppConfig {
            preset: selected_preset,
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
            toast_position: selected_pos,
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
    // SAFETY: assigns font owned until PaintGuard drops.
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

fn center_position(w: i32, h: i32) -> (i32, i32) {
    let mut rc = RECT::default();
    // SAFETY: queries primary monitor work area to center the window nicely.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&mut rc as *mut RECT).cast::<c_void>()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    if ok.is_ok() && rc.right > rc.left && rc.bottom > rc.top {
        (
            rc.left + ((rc.right - rc.left) - w) / 2,
            rc.top + ((rc.bottom - rc.top) - h) / 2,
        )
    } else {
        (CW_USEDEFAULT, CW_USEDEFAULT)
    }
}

fn load_app_icon() -> Option<HICON> {
    // Win32 MAKEINTRESOURCEW(1): integer resource ID 1 embedded by build.rs (`clipapp.rc`).
    let res_id = PCWSTR(std::ptr::without_provenance(1));
    // SAFETY: loads our own embedded icon resource from the executable module.
    unsafe {
        let hinst = GetModuleHandleW(None).ok()?;
        LoadIconW(Some(hinst.into()), res_id).ok()
    }
}

fn create_ui_window(start_hidden: bool, initial_tab: InitialTab) -> Result<(Controls, PaintGuard)> {
    let theme = build_theme();
    let font_title = create_font(-22, true);
    let font_body = create_font(-13, false);
    let font_bold = create_font(-13, true);
    let font_small = create_font(-11, true);
    PAINT.with(|cell| {
        *cell.borrow_mut() = Some(PaintData {
            theme,
            snap: PaintSnapshot {
                tab: initial_tab,
                state: SessionState::NoSource,
                preview_present: false,
            },
            toggles: [false; 4],
            header_logo: composite_logo_on(theme.header),
            font_title,
            font_body,
            font_bold,
            font_small,
            preview: None,
        });
    });
    let paint_guard = PaintGuard;

    let class_name = w!("ClipAppSettingsWindow");
    let hinstance = unsafe { GetModuleHandleW(None)? };
    let app_icon = load_app_icon()
        .ok_or(())
        .or_else(|()| unsafe { LoadIconW(None, IDI_APPLICATION) })?;
    let wc = WNDCLASSW {
        lpfnWndProc: Some(wnd_proc),
        lpszClassName: class_name,
        hInstance: hinstance.into(),
        hIcon: app_icon,
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW)? },
        hbrBackground: theme.bg_brush,
        ..Default::default()
    };
    unsafe {
        if RegisterClassW(&wc) == 0 {
            let err = Error::from_thread();
            if err.code() != HRESULT::from_components(1, 7, ERROR_CLASS_ALREADY_EXISTS.0) {
                return Err(err);
            }
        }
    }

    let (px, py) = center_position(WIN_W, WIN_H);
    // Frameless unified window: logo, tabs, minimize and close live on ONE integrated bar.
    let style = WS_POPUP | WS_MINIMIZEBOX | WS_SYSMENU;
    let hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            class_name,
            w!("ClipApp"),
            style,
            px,
            py,
            WIN_W,
            WIN_H,
            None,
            None,
            Some(wc.hInstance),
            None,
        )?
    };
    if theme.dark {
        let dark_val: i32 = 1;
        let _ = unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&dark_val as *const i32).cast::<c_void>(),
                size_of::<i32>() as u32,
            )
        };
    }
    let corner = DWMWCP_ROUND;
    let border_col = theme.border;
    let _ = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&corner as *const i32).cast::<c_void>(),
            size_of::<i32>() as u32,
        )
    };
    let _ = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            (&border_col as *const COLORREF).cast::<c_void>(),
            size_of::<COLORREF>() as u32,
        )
    };

    // Unified header bar: logo + status + tabs + minimize/close controls
    let lbl_status = make_child(
        hwnd,
        w!("STATIC"),
        "Sin fuente · Micrófono apagado",
        WINDOW_STYLE(0),
        WINDOW_EX_STYLE(0),
        82,
        43,
        256,
        20,
        0,
        font_body,
    )?;
    let tab_settings = make_child(
        hwnd,
        w!("BUTTON"),
        "Ajustes",
        WINDOW_STYLE(BS_OWNERDRAW as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        340,
        15,
        80,
        42,
        ID_TAB_SETTINGS,
        font_body,
    )?;
    let tab_library = make_child(
        hwnd,
        w!("BUTTON"),
        "Biblioteca",
        WINDOW_STYLE(BS_OWNERDRAW as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        424,
        15,
        88,
        42,
        ID_TAB_LIBRARY,
        font_body,
    )?;
    let _btn_min = make_child(
        hwnd,
        w!("BUTTON"),
        "—",
        WINDOW_STYLE(BS_OWNERDRAW as u32),
        WINDOW_EX_STYLE(0),
        518,
        20,
        26,
        28,
        ID_BTN_MIN,
        font_body,
    )?;
    let _btn_close = make_child(
        hwnd,
        w!("BUTTON"),
        "×",
        WINDOW_STYLE(BS_OWNERDRAW as u32),
        WINDOW_EX_STYLE(0),
        547,
        20,
        26,
        28,
        ID_BTN_CLOSE,
        font_title,
    )?;

    // ─── Tab 0: Ajustes ───────────────────────────────────────────────────────
    let mut sg = Vec::new();
    let l_preset = make_child(
        hwnd,
        w!("STATIC"),
        "Preset",
        WINDOW_STYLE(0),
        WINDOW_EX_STYLE(0),
        36,
        122,
        70,
        20,
        0,
        font_body,
    )?;
    let combo_preset = make_child(
        hwnd,
        w!("BUTTON"),
        "1080p60",
        WINDOW_STYLE(BS_OWNERDRAW as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        122,
        117,
        142,
        28,
        ID_COMBO_PRESET,
        font_body,
    )?;

    let l_dur = make_child(
        hwnd,
        w!("STATIC"),
        "Duración (s)",
        WINDOW_STYLE(0),
        WINDOW_EX_STYLE(0),
        304,
        122,
        92,
        20,
        0,
        font_body,
    )?;
    let edit_duration = make_child(
        hwnd,
        w!("EDIT"),
        "30",
        WINDOW_STYLE(ES_AUTOHSCROLL as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        420,
        121,
        118,
        20,
        ID_EDIT_DURATION,
        font_body,
    )?;

    let l_br = make_child(
        hwnd,
        w!("STATIC"),
        "Bitrate (Mbps)",
        WINDOW_STYLE(0),
        WINDOW_EX_STYLE(0),
        36,
        159,
        92,
        20,
        0,
        font_body,
    )?;
    let edit_bitrate = make_child(
        hwnd,
        w!("EDIT"),
        "15",
        WINDOW_STYLE(ES_AUTOHSCROLL as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        142,
        158,
        114,
        20,
        ID_EDIT_BITRATE,
        font_body,
    )?;

    let l_gop = make_child(
        hwnd,
        w!("STATIC"),
        "GOP (s)",
        WINDOW_STYLE(0),
        WINDOW_EX_STYLE(0),
        304,
        159,
        82,
        20,
        0,
        font_body,
    )?;
    let edit_gop = make_child(
        hwnd,
        w!("EDIT"),
        "2",
        WINDOW_STYLE(ES_AUTOHSCROLL as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        420,
        158,
        118,
        20,
        ID_EDIT_GOP,
        font_body,
    )?;

    let l_hk = make_child(
        hwnd,
        w!("STATIC"),
        "Combinación",
        WINDOW_STYLE(0),
        WINDOW_EX_STYLE(0),
        36,
        246,
        90,
        20,
        0,
        font_body,
    )?;
    let edit_hotkey = make_child(
        hwnd,
        w!("EDIT"),
        "Ctrl+Alt+F8",
        WINDOW_STYLE(ES_AUTOHSCROLL as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        142,
        245,
        180,
        20,
        ID_EDIT_HOTKEY,
        font_body,
    )?;
    let l_hk_note = make_child(
        hwnd,
        w!("STATIC"),
        "Sin repetición al mantener",
        WINDOW_STYLE(0),
        WINDOW_EX_STYLE(0),
        346,
        246,
        200,
        20,
        0,
        font_body,
    )?;

    let chk_sys_audio = make_child(
        hwnd,
        w!("BUTTON"),
        "Capturar audio del juego / sistema (WASAPI loopback)",
        WINDOW_STYLE(BS_OWNERDRAW as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        36,
        320,
        500,
        22,
        ID_CHK_SYS_AUDIO,
        font_body,
    )?;
    let chk_mic = make_child(
        hwnd,
        w!("BUTTON"),
        "Capturar micrófono (apagado por defecto)",
        WINDOW_STYLE(BS_OWNERDRAW as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        36,
        345,
        500,
        22,
        ID_CHK_MIC,
        font_body,
    )?;

    let l_dir = make_child(
        hwnd,
        w!("STATIC"),
        "Carpeta",
        WINDOW_STYLE(0),
        WINDOW_EX_STYLE(0),
        36,
        418,
        58,
        20,
        0,
        font_body,
    )?;
    let edit_clips_dir = make_child(
        hwnd,
        w!("EDIT"),
        "clips",
        WINDOW_STYLE(ES_AUTOHSCROLL as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        108,
        417,
        254,
        20,
        ID_EDIT_CLIPS_DIR,
        font_body,
    )?;
    let btn_browse = make_child(
        hwnd,
        w!("BUTTON"),
        "Examinar...",
        WINDOW_STYLE(BS_OWNERDRAW as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        378,
        414,
        88,
        26,
        ID_BTN_BROWSE_DIR,
        font_body,
    )?;
    let btn_open_dir = make_child(
        hwnd,
        w!("BUTTON"),
        "Abrir",
        WINDOW_STYLE(BS_OWNERDRAW as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        472,
        414,
        74,
        26,
        ID_BTN_OPEN_DIR,
        font_body,
    )?;

    let chk_sound = make_child(
        hwnd,
        w!("BUTTON"),
        "Sonido al guardar",
        WINDOW_STYLE(BS_OWNERDRAW as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        36,
        445,
        180,
        22,
        ID_CHK_SOUND,
        font_body,
    )?;
    let chk_toast = make_child(
        hwnd,
        w!("BUTTON"),
        "Aviso visual con miniatura",
        WINDOW_STYLE(BS_OWNERDRAW as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        228,
        445,
        280,
        22,
        ID_CHK_TOAST,
        font_body,
    )?;

    let l_tsec = make_child(
        hwnd,
        w!("STATIC"),
        "Duración aviso (s)",
        WINDOW_STYLE(0),
        WINDOW_EX_STYLE(0),
        36,
        474,
        118,
        20,
        0,
        font_body,
    )?;
    let edit_toast_sec = make_child(
        hwnd,
        w!("EDIT"),
        "3",
        WINDOW_STYLE(ES_AUTOHSCROLL as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        166,
        473,
        36,
        20,
        ID_EDIT_TOAST_SEC,
        font_body,
    )?;
    let l_tpos = make_child(
        hwnd,
        w!("STATIC"),
        "Posición",
        WINDOW_STYLE(0),
        WINDOW_EX_STYLE(0),
        240,
        474,
        62,
        20,
        0,
        font_body,
    )?;
    let combo_toast_pos = make_child(
        hwnd,
        w!("BUTTON"),
        ToastPosition::BottomRight.label_es(),
        WINDOW_STYLE(BS_OWNERDRAW as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        310,
        469,
        236,
        28,
        ID_COMBO_TOAST_POS,
        font_body,
    )?;

    let lbl_feedback = make_child(
        hwnd,
        w!("STATIC"),
        "Listo. Sin captura activa hasta que elijas una fuente.",
        WINDOW_STYLE(0),
        WINDOW_EX_STYLE(0),
        24,
        509,
        536,
        20,
        0,
        font_body,
    )?;

    let btn_pick = make_child(
        hwnd,
        w!("BUTTON"),
        "Elegir fuente ▾",
        WINDOW_STYLE(BS_OWNERDRAW as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        20,
        536,
        136,
        34,
        ID_BTN_PICK,
        font_body,
    )?;
    let btn_toggle = make_child(
        hwnd,
        w!("BUTTON"),
        "Pausar",
        WINDOW_STYLE(BS_OWNERDRAW as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        166,
        536,
        118,
        34,
        ID_BTN_TOGGLE,
        font_body,
    )?;
    let btn_save = make_child(
        hwnd,
        w!("BUTTON"),
        "Guardar config",
        WINDOW_STYLE(BS_OWNERDRAW as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        294,
        536,
        144,
        34,
        ID_BTN_SAVE,
        font_body,
    )?;
    let btn_hide = make_child(
        hwnd,
        w!("BUTTON"),
        "A bandeja",
        WINDOW_STYLE(BS_OWNERDRAW as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        448,
        536,
        116,
        34,
        ID_BTN_HIDE,
        font_body,
    )?;

    sg.extend([
        l_preset,
        combo_preset,
        l_dur,
        edit_duration,
        l_br,
        edit_bitrate,
        l_gop,
        edit_gop,
        l_hk,
        edit_hotkey,
        l_hk_note,
        chk_sys_audio,
        chk_mic,
        l_dir,
        edit_clips_dir,
        btn_browse,
        btn_open_dir,
        chk_sound,
        chk_toast,
        l_tsec,
        edit_toast_sec,
        l_tpos,
        combo_toast_pos,
        lbl_feedback,
        btn_pick,
        btn_toggle,
        btn_save,
        btn_hide,
    ]);

    // ─── Tab 1: Biblioteca ────────────────────────────────────────────────────
    let lib_summary = make_child(
        hwnd,
        w!("STATIC"),
        "0 clips",
        WINDOW_STYLE(0),
        WINDOW_EX_STYLE(0),
        146,
        96,
        180,
        18,
        0,
        font_body,
    )?;
    let lib_list = make_child(
        hwnd,
        w!("LISTBOX"),
        "",
        WINDOW_STYLE((LBS_NOTIFY | LBS_NOINTEGRALHEIGHT) as u32 | WS_VSCROLL.0 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        36,
        126,
        288,
        422,
        ID_LIB_LIST,
        font_body,
    )?;
    let lib_name = make_child(
        hwnd,
        w!("STATIC"),
        "Sin clip seleccionado",
        WINDOW_STYLE(0x4000), // SS_ENDELLIPSIS
        WINDOW_EX_STYLE(0),
        366,
        252,
        184,
        38,
        0,
        font_body,
    )?;
    let lib_size = make_child(
        hwnd,
        w!("STATIC"),
        "",
        WINDOW_STYLE(0),
        WINDOW_EX_STYLE(0),
        366,
        292,
        184,
        20,
        0,
        font_small,
    )?;
    let lib_open = make_child(
        hwnd,
        w!("BUTTON"),
        "Abrir clip",
        WINDOW_STYLE(BS_OWNERDRAW as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        366,
        344,
        184,
        34,
        ID_LIB_OPEN,
        font_body,
    )?;
    let lib_folder = make_child(
        hwnd,
        w!("BUTTON"),
        "Mostrar en carpeta",
        WINDOW_STYLE(BS_OWNERDRAW as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        366,
        388,
        184,
        32,
        ID_LIB_FOLDER,
        font_body,
    )?;
    let lib_refresh = make_child(
        hwnd,
        w!("BUTTON"),
        "Actualizar lista",
        WINDOW_STYLE(BS_OWNERDRAW as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        366,
        430,
        184,
        32,
        ID_LIB_REFRESH,
        font_body,
    )?;
    let lib_delete = make_child(
        hwnd,
        w!("BUTTON"),
        "Borrar clip",
        WINDOW_STYLE(BS_OWNERDRAW as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        366,
        516,
        184,
        34,
        ID_LIB_DELETE,
        font_body,
    )?;

    let lg = vec![
        lib_summary,
        lib_list,
        lib_name,
        lib_size,
        lib_open,
        lib_folder,
        lib_refresh,
        lib_delete,
    ];

    let _ = DT_WORDBREAK;

    let controls = Controls {
        hwnd,
        lbl_status,
        lbl_feedback,
        tab_settings,
        tab_library,
        settings_group: sg,
        library_group: lg,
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
        lib_summary,
        lib_list,
        lib_name,
        lib_size,
    };
    controls.apply_tab(initial_tab);

    if !start_hidden {
        // SAFETY: shows our single top-level window without rendering loops.
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = UpdateWindow(hwnd);
        }
    }

    Ok((controls, paint_guard))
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
        // SAFETY: loads embedded brand icon (resource 1) for the system tray; falls back cleanly.
        unsafe {
            let app_icon = load_app_icon();
            self.0.hIcon = match (state, app_icon) {
                (SessionState::Error, _) => LoadIconW(None, icon)?,
                (_, Some(ic)) => ic,
                (_, None) => LoadIconW(None, icon)?,
            };
            let op = if initial { NIM_ADD } else { NIM_MODIFY };
            if !Shell_NotifyIconW(op, &self.0).as_bool() {
                return Err(crate::fail("Bandeja de Windows no disponible"));
            }
        }
        Ok(())
    }

    fn show_menu(&self, hwnd: HWND, state: SessionState, has_source: bool) {
        // SAFETY: transient Win32 popup menu destroyed immediately after TrackPopupMenu.
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };
            let _ = AppendMenuW(menu, MF_STRING, MENU_SHOW_SETTINGS, w!("Abrir ClipApp"));
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                MENU_SHOW_LIBRARY,
                w!("Biblioteca de clips"),
            );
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
                MENU_SHOW_SETTINGS => push_event(UiEvent::ShowTab(InitialTab::Settings)),
                MENU_SHOW_LIBRARY => push_event(UiEvent::ShowTab(InitialTab::Library)),
                MENU_PICK => push_event(UiEvent::PickSource),
                MENU_TOGGLE => push_event(UiEvent::TogglePause),
                MENU_SAVE_CLIP => push_event(UiEvent::SaveClip),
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
        // SAFETY: `hwnd` stays alive until modal picker returns.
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
        // SAFETY: pump the STA cleanly until the picker completes.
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
        "Mic ACTIVO"
    } else if cfg.microphone {
        "Mic en espera"
    } else {
        "Mic apagado"
    };
    let line = format!(
        "{} · {} · {} Mbps · {mic}",
        state.label(),
        cfg.preset.as_str(),
        cfg.bitrate_mbps,
    );
    Controls::set_text(controls.lbl_status, &line);
    Controls::set_text(
        controls.btn_toggle,
        if state == SessionState::Paused {
            "Reanudar"
        } else {
            "Pausar"
        },
    );
    PAINT.with(|cell| {
        if let Some(p) = cell.borrow_mut().as_mut() {
            p.snap.state = state;
        }
    });
    // Repaint status dot area only.
    let dot_rc = RECT {
        left: 64,
        top: 44,
        right: 82,
        bottom: 64,
    };
    // SAFETY: invalidates header dot and toggle button cleanly.
    unsafe {
        let _ = InvalidateRect(Some(controls.hwnd), Some(&dot_rc), false);
        let _ = InvalidateRect(Some(controls.btn_toggle), None, true);
    }
    let _ = tray.update(state, cfg.microphone && state.is_active(), false);
}

fn reload_library(controls: &Controls, clips: &mut Vec<LocalClip>, cfg: &AppConfig) {
    let dir = config::resolve_clips_dir(&cfg.clips_dir);
    *clips = library::list_clips(&dir).unwrap_or_default();
    let total_bytes: u64 = clips.iter().map(|c| c.entry.bytes).sum();
    Controls::set_text(
        controls.lib_summary,
        &format_library_summary(clips.len(), total_bytes),
    );
    let rows: Vec<HSTRING> = clips
        .iter()
        .map(|c| HSTRING::from(format_entry_row(&c.entry)))
        .collect();
    // SAFETY: populates our own Win32 LISTBOX with zero RefCell borrow held.
    unsafe {
        let _ = SendMessageW(
            controls.lib_list,
            LB_RESETCONTENT,
            Some(WPARAM(0)),
            Some(LPARAM(0)),
        );
        for row in &rows {
            let _ = SendMessageW(
                controls.lib_list,
                LB_ADDSTRING,
                Some(WPARAM(0)),
                Some(LPARAM(row.as_ptr() as isize)),
            );
        }
        if !rows.is_empty() {
            let _ = SendMessageW(
                controls.lib_list,
                LB_SETCURSEL,
                Some(WPARAM(0)),
                Some(LPARAM(0)),
            );
        }
    }
    update_library_preview(controls, clips);
}

fn update_library_preview(controls: &Controls, clips: &[LocalClip]) {
    let sel_idx = controls.list_selected();
    let sel_clip = sel_idx.and_then(|i| clips.get(i));
    let thumb = if let Some(clip) = sel_clip {
        Controls::set_text(controls.lib_name, &clip.entry.name);
        Controls::set_text(controls.lib_size, &format_bytes(clip.entry.bytes));
        // Guard against corrupt files or decoder panics; zero RefCell borrow held during MF.
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            encoder::extract_thumbnail_sized(&clip.path, PREVIEW_W as u32, PREVIEW_H as u32)
        }))
        .ok()
        .and_then(std::result::Result::ok)
    } else {
        Controls::set_text(controls.lib_name, "Sin clip seleccionado");
        Controls::set_text(controls.lib_size, "");
        None
    };
    PAINT.with(|cell| {
        if let Some(p) = cell.borrow_mut().as_mut() {
            p.snap.preview_present = thumb.is_some();
            p.preview = thumb;
        }
    });
    let rc = RECT {
        left: PREVIEW_X,
        top: PREVIEW_Y,
        right: PREVIEW_X + PREVIEW_W,
        bottom: PREVIEW_Y + PREVIEW_H,
    };
    // SAFETY: invalidates only the preview rectangle.
    let _ = unsafe { InvalidateRect(Some(controls.hwnd), Some(&rc), true) };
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

/// Runs the unified single-window tabbed ClipApp host until explicit `Salir` from tray.
pub fn run(start_hidden: bool, initial_tab: InitialTab) -> Result<()> {
    let Some(_instance) = SingleInstance::acquire_or_focus() else {
        return Ok(());
    };

    let config_path = config::default_config_path();
    let (mut cfg, existed) = match config::load(&config_path) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{e}. Cargando valores por defecto.");
            (AppConfig::default(), false)
        }
    };

    let (controls, _paint_guard) = create_ui_window(start_hidden, initial_tab)?;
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
    let mut current_tab = initial_tab;
    let mut clips: Vec<LocalClip> = Vec::new();
    let mut selected_preset = cfg.preset;
    let mut selected_toast_pos = cfg.toast_position;
    let dropdown_colors = PAINT
        .with(|cell| {
            cell.borrow().as_ref().map(|p| DropdownColors {
                bg: p.theme.card,
                border: p.theme.border,
                hover: p.theme.btn_secondary_pressed,
                accent: p.theme.accent,
                text: p.theme.text,
                muted: p.theme.muted,
            })
        })
        .unwrap_or(DropdownColors {
            bg: colorref(30, 34, 43),
            border: colorref(47, 53, 66),
            hover: colorref(52, 59, 74),
            accent: colorref(79, 125, 255),
            text: colorref(241, 243, 248),
            muted: colorref(155, 163, 180),
        });

    if initial_tab == InitialTab::Library {
        reload_library(&controls, &mut clips, &cfg);
    }

    let handle_exports = |results: Vec<Result<encoder::ExportSummary>>,
                          cfg: &AppConfig,
                          controls: &Controls,
                          toast: &ToastWindow,
                          clips: &mut Vec<LocalClip>,
                          current_tab: InitialTab| {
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
                    if current_tab == InitialTab::Library {
                        reload_library(controls, clips, cfg);
                    }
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

    if initial_tab == InitialTab::Settings
        && let Some(primary) = session::list_monitors().into_iter().next()
    {
        match session::create_item_for_monitor(primary.id) {
            Ok(item) => match LiveSession::start(item, wake.clone(), &cfg) {
                Ok(sess) => {
                    live = Some(sess);
                    session_state = SessionState::Active;
                    set_status_timer(controls.hwnd, true);
                    controls.feedback(&format!(
                        "Capturando {} · Atajo '{}' listo",
                        primary.label, cfg.hotkey
                    ));
                }
                Err(e) => {
                    session_state = SessionState::Error;
                    controls.feedback(&format!("No se pudo iniciar {}: {e}", primary.label));
                }
            },
            Err(e) => {
                controls.feedback(&format!("No se pudo abrir {}: {e}", primary.label));
            }
        }
    }

    update_status_ui(&controls, session_state, &cfg, &mut tray);
    let mut msg = MSG::default();

    loop {
        // SAFETY: blocks cleanly in GetMessageW with zero busy waiting.
        let got = unsafe { GetMessageW(&mut msg, None, 0, 0).0 };
        if got <= 0 {
            break;
        }
        // SAFETY: dispatches Win32 messages on this STA.
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        handle_exports(
            exporter.poll_results(),
            &cfg,
            &controls,
            &toast,
            &mut clips,
            current_tab,
        );

        while let Some(ev) = EVENTS.with(|q| q.borrow_mut().pop_front()) {
            match ev {
                UiEvent::ShowTab(tab) => {
                    current_tab = tab;
                    controls.apply_tab(tab);
                    if tab == InitialTab::Library {
                        reload_library(&controls, &mut clips, &cfg);
                    }
                    // SAFETY: brings our single window to foreground.
                    unsafe {
                        let _ = ShowWindow(controls.hwnd, SW_SHOW);
                        let _ = SetForegroundWindow(controls.hwnd);
                    }
                }
                UiEvent::HideWindow => {
                    // SAFETY: hides the single window without stopping capture or tray.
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
                                if current_tab == InitialTab::Library {
                                    reload_library(&controls, &mut clips, &cfg);
                                }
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
                UiEvent::LibSelChange => {
                    update_library_preview(&controls, &clips);
                }
                UiEvent::LibOpenSelected => {
                    if let Some(clip) = controls.list_selected().and_then(|i| clips.get(i))
                        && let Err(e) = library::open_clip(&clip.path)
                    {
                        controls.feedback(&format!("{e}"));
                    }
                }
                UiEvent::LibOpenFolder => {
                    let dir = config::resolve_clips_dir(&cfg.clips_dir);
                    let res = match controls.list_selected().and_then(|i| clips.get(i)) {
                        Some(clip) => library::reveal_clip(&clip.path, &dir),
                        None => config::open_folder(&dir),
                    };
                    if let Err(e) = res {
                        controls.feedback(&format!("{e}"));
                    }
                }
                UiEvent::LibRefresh => {
                    reload_library(&controls, &mut clips, &cfg);
                }
                UiEvent::LibDeleteSelected => {
                    let Some(clip) = controls.list_selected().and_then(|i| clips.get(i)).cloned()
                    else {
                        continue;
                    };
                    let dir = config::resolve_clips_dir(&cfg.clips_dir);
                    let text = HSTRING::from(format!(
                        "¿Seguro que quieres borrar permanentemente este clip?\n\n{}\n({})",
                        clip.entry.name,
                        format_bytes(clip.entry.bytes)
                    ));
                    // SAFETY: confirmation dialog defaulting to NO (`MB_DEFBUTTON2`).
                    let answer = unsafe {
                        MessageBoxW(
                            Some(controls.hwnd),
                            &text,
                            w!("Confirmar borrado"),
                            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
                        )
                    };
                    if answer == IDYES {
                        if let Err(e) = library::delete_clip_guarded(&clip.path, &dir) {
                            let err = HSTRING::from(e.to_string());
                            unsafe {
                                let _ = MessageBoxW(
                                    Some(controls.hwnd),
                                    &err,
                                    w!("ClipApp"),
                                    MB_OK | MB_ICONERROR,
                                );
                            }
                        } else {
                            reload_library(&controls, &mut clips, &cfg);
                        }
                    }
                }
                UiEvent::PickPreset => {
                    let items: Vec<DropdownItem> = VideoPreset::ALL
                        .iter()
                        .map(|preset| DropdownItem {
                            label: preset.as_str().to_owned(),
                            badge: None,
                            selected: *preset == selected_preset,
                        })
                        .collect();
                    if let Some(idx) = show_dropdown(
                        controls.hwnd,
                        controls.combo_preset,
                        items,
                        dropdown_colors,
                        142,
                    ) && let Some(p) = VideoPreset::from_index(idx)
                    {
                        selected_preset = p;
                        Controls::set_text(controls.combo_preset, p.as_str());
                        unsafe {
                            let _ = InvalidateRect(Some(controls.combo_preset), None, true);
                        }
                    }
                }
                UiEvent::PickToastPos => {
                    let items: Vec<DropdownItem> = ToastPosition::ALL
                        .iter()
                        .map(|pos| DropdownItem {
                            label: pos.label_es().to_owned(),
                            badge: None,
                            selected: *pos == selected_toast_pos,
                        })
                        .collect();
                    if let Some(idx) = show_dropdown(
                        controls.hwnd,
                        controls.combo_toast_pos,
                        items,
                        dropdown_colors,
                        236,
                    ) && let Some(pos) = ToastPosition::from_index(idx)
                    {
                        selected_toast_pos = pos;
                        Controls::set_text(controls.combo_toast_pos, pos.label_es());
                        unsafe {
                            let _ = InvalidateRect(Some(controls.combo_toast_pos), None, true);
                        }
                    }
                }
                UiEvent::PickSource => {
                    let (bg_header, card_bg) = PAINT
                        .with(|cell| {
                            cell.borrow()
                                .as_ref()
                                .map(|p| (p.theme.header, p.theme.card))
                        })
                        .unwrap_or((colorref(18, 25, 38), colorref(22, 30, 46)));
                    let Some(choice) = crate::source_picker::show_source_picker(
                        controls.hwnd,
                        dropdown_colors,
                        bg_header,
                        card_bg,
                    ) else {
                        continue;
                    };
                    let picked = match choice {
                        crate::source_picker::SourceChoice::Monitor(id) => {
                            session::create_item_for_monitor(id).map(Some)
                        }
                        crate::source_picker::SourceChoice::Window(id) => {
                            session::create_item_for_window(id).map(Some)
                        }
                        crate::source_picker::SourceChoice::SystemPicker => {
                            pick_item(controls.hwnd)
                        }
                    };
                    let picked = match picked {
                        Ok(item) => item,
                        Err(e) => {
                            controls.feedback(&format!("Error al abrir fuente: {e}"));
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
                            session_state =
                                match transition(session_state, SessionEvent::SourceSelected) {
                                    TransitionOutcome::Changed(next) => next,
                                    TransitionOutcome::Ignored(_) => SessionState::Active,
                                };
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
                    let next_cfg = match controls.read_config(selected_preset, selected_toast_pos) {
                        Ok(c) => c,
                        Err(e) => {
                            controls.feedback(&format!("{e}"));
                            continue;
                        }
                    };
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
                    handle_exports(
                        exporter.poll_results(),
                        &cfg,
                        &controls,
                        &toast,
                        &mut clips,
                        current_tab,
                    );
                }
                UiEvent::SourceClosed => {
                    if let Some(old) = live.take() {
                        old.stop();
                    }
                    session_state = match transition(session_state, SessionEvent::Closed) {
                        TransitionOutcome::Changed(next) => next,
                        TransitionOutcome::Ignored(_) => SessionState::SourceClosed,
                    };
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
                    if let Some(old) = live.take() {
                        old.stop();
                    }
                    drop(hotkey.take());
                    let _ = exporter.finish();
                    drop(tray);
                    // SAFETY: destroys our single window and exits cleanly.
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
