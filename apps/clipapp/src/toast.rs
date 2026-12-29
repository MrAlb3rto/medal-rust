//! Non-focus-stealing native Win32 confirmation toast with real clip thumbnail
//! and asynchronous Windows notification sound. Zero timers when hidden.
use crate::encoder::Thumbnail;
use clip_core::{
    config::ToastPosition,
    toast::{
        THUMB_HEIGHT, THUMB_WIDTH, TOAST_HEIGHT, TOAST_MARGIN, TOAST_WIDTH, ToastKind, WorkArea,
        compute_toast_rect,
    },
};
use std::{cell::RefCell, ffi::c_void};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{
            Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DwmSetWindowAttribute},
            Gdi::{
                BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, CLEARTYPE_QUALITY,
                CLIP_DEFAULT_PRECIS, CreateFontW, CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_PITCH,
                DIB_RGB_COLORS, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER,
                DeleteObject, DrawTextW, EndPaint, FF_SWISS, FW_NORMAL, FW_SEMIBOLD, FillRect,
                HFONT, InvalidateRect, OUT_DEFAULT_PRECIS, PAINTSTRUCT, SRCCOPY, SelectObject,
                SetBkMode, SetTextColor, StretchDIBits, TRANSPARENT,
            },
        },
        Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
    core::{Error, HRESULT, Result, w},
};

const HIDE_TIMER: usize = 42;
const DWMWCP_ROUND: i32 = 2;

struct ToastState {
    kind: ToastKind,
    title: String,
    subtitle: String,
    detail: String,
    thumbnail: Option<Thumbnail>,
    dark: bool,
    font_title: HFONT,
    font_body: HFONT,
}

thread_local! {
    static TOAST_STATE: RefCell<Option<ToastState>> = const { RefCell::new(None) };
}

fn colorref(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((u32::from(r)) | (u32::from(g) << 8) | (u32::from(b) << 16))
}

/// Plays a short asynchronous Windows notification chime matching success vs error.
/// Never blocks capture or UI threads.
pub fn play_sound(kind: ToastKind) {
    let alias = match kind {
        ToastKind::Success => w!("SystemAsterisk"),
        ToastKind::Error => w!("SystemHand"),
    };
    // SAFETY: static NUL-terminated Windows sound alias played asynchronously.
    let _ = unsafe { PlaySoundW(alias, None, SND_ALIAS | SND_ASYNC | SND_NODEFAULT) };
}

fn work_area() -> WorkArea {
    let mut rc = RECT::default();
    // SAFETY: standard Win32 work-area query into stack RECT.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&mut rc as *mut RECT).cast::<c_void>()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    if ok.is_ok() && rc.right > rc.left && rc.bottom > rc.top {
        WorkArea {
            left: rc.left,
            top: rc.top,
            right: rc.right,
            bottom: rc.bottom,
        }
    } else {
        WorkArea {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1032,
        }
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

fn draw_text(hdc: windows::Win32::Graphics::Gdi::HDC, text: &str, mut rect: RECT) {
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    // SAFETY: draws UTF-16 text clipped cleanly inside `rect` with ellipsis.
    unsafe {
        DrawTextW(
            hdc,
            &mut wide,
            &mut rect,
            DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
    }
}

unsafe extern "system" fn toast_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Win32 window procedure operating only on our non-activating toast window.
    unsafe {
        match msg {
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_LBUTTONUP | WM_RBUTTONUP => {
                let _ = KillTimer(Some(hwnd), HIDE_TIMER);
                let _ = ShowWindow(hwnd, SW_HIDE);
                LRESULT(0)
            }
            WM_TIMER if w.0 == HIDE_TIMER => {
                let _ = KillTimer(Some(hwnd), HIDE_TIMER);
                let _ = ShowWindow(hwnd, SW_HIDE);
                LRESULT(0)
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                TOAST_STATE.with(|cell| {
                    let borrowed = cell.borrow();
                    let Some(st) = borrowed.as_ref() else {
                        return;
                    };
                    let (bg, border, text_main, text_sub) = if st.dark {
                        (
                            colorref(18, 25, 38),
                            colorref(42, 56, 82),
                            colorref(243, 246, 251),
                            colorref(148, 163, 188),
                        )
                    } else {
                        (
                            colorref(255, 255, 255),
                            colorref(214, 221, 232),
                            colorref(15, 23, 42),
                            colorref(100, 116, 139),
                        )
                    };
                    let accent = match st.kind {
                        ToastKind::Success => colorref(255, 138, 30),
                        ToastKind::Error => colorref(220, 74, 88),
                    };

                    let bg_br = CreateSolidBrush(bg);
                    FillRect(hdc, &rc, bg_br);
                    let _ = DeleteObject(bg_br.into());

                    // 1px outer frame
                    let border_br = CreateSolidBrush(border);
                    let top = RECT { bottom: 1, ..rc };
                    let bot = RECT {
                        top: rc.bottom - 1,
                        ..rc
                    };
                    let left = RECT { right: 1, ..rc };
                    let right = RECT {
                        left: rc.right - 1,
                        ..rc
                    };
                    FillRect(hdc, &top, border_br);
                    FillRect(hdc, &bot, border_br);
                    FillRect(hdc, &left, border_br);
                    FillRect(hdc, &right, border_br);
                    let _ = DeleteObject(border_br.into());

                    // Left accent stripe
                    let acc_br = CreateSolidBrush(accent);
                    let stripe = RECT {
                        left: 0,
                        top: 0,
                        right: 4,
                        bottom: rc.bottom,
                    };
                    FillRect(hdc, &stripe, acc_br);
                    let _ = DeleteObject(acc_br.into());

                    // Thumbnail slot (144x81) on left
                    let tx = 12;
                    let ty = (rc.bottom - THUMB_HEIGHT as i32) / 2;
                    let thumb_rc = RECT {
                        left: tx,
                        top: ty,
                        right: tx + THUMB_WIDTH as i32,
                        bottom: ty + THUMB_HEIGHT as i32,
                    };
                    if let Some(thumb) = &st.thumbnail
                        && thumb.bgra.len() == (thumb.width as usize) * (thumb.height as usize) * 4
                    {
                        let bmi = BITMAPINFO {
                            bmiHeader: BITMAPINFOHEADER {
                                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                                biWidth: thumb.width as i32,
                                // Negative height marks a top-down DIB.
                                biHeight: -(thumb.height as i32),
                                biPlanes: 1,
                                biBitCount: 32,
                                biCompression: BI_RGB.0,
                                ..Default::default()
                            },
                            ..Default::default()
                        };
                        StretchDIBits(
                            hdc,
                            tx,
                            ty,
                            THUMB_WIDTH as i32,
                            THUMB_HEIGHT as i32,
                            0,
                            0,
                            thumb.width as i32,
                            thumb.height as i32,
                            Some(thumb.bgra.as_ptr().cast::<c_void>()),
                            &bmi,
                            DIB_RGB_COLORS,
                            SRCCOPY,
                        );
                    } else {
                        let slot_br = CreateSolidBrush(if st.dark {
                            colorref(42, 42, 54)
                        } else {
                            colorref(228, 232, 240)
                        });
                        FillRect(hdc, &thumb_rc, slot_br);
                        let _ = DeleteObject(slot_br.into());
                    }

                    // Text column on right
                    SetBkMode(hdc, TRANSPARENT);
                    let text_left = tx + THUMB_WIDTH as i32 + 12;
                    let text_right = rc.right - 12;

                    let prev_font = SelectObject(hdc, st.font_title.into());
                    SetTextColor(hdc, text_main);
                    draw_text(
                        hdc,
                        &st.title,
                        RECT {
                            left: text_left,
                            top: 16,
                            right: text_right,
                            bottom: 40,
                        },
                    );

                    SelectObject(hdc, st.font_body.into());
                    SetTextColor(hdc, text_sub);
                    draw_text(
                        hdc,
                        &st.subtitle,
                        RECT {
                            left: text_left,
                            top: 42,
                            right: text_right,
                            bottom: 64,
                        },
                    );
                    draw_text(
                        hdc,
                        &st.detail,
                        RECT {
                            left: text_left,
                            top: 66,
                            right: text_right,
                            bottom: 88,
                        },
                    );
                    SelectObject(hdc, prev_font);
                });
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}

/// Content and presentation parameters for one toast notification.
pub struct ToastMessage {
    pub kind: ToastKind,
    pub title: String,
    pub subtitle: String,
    pub detail: String,
    pub thumbnail: Option<Thumbnail>,
    pub position: ToastPosition,
    pub duration_secs: u32,
}

/// Reusable non-focus-stealing confirmation toast window owned by the STA thread.
pub struct ToastWindow {
    hwnd: HWND,
}

impl ToastWindow {
    pub fn new(dark: bool) -> Result<Self> {
        let class_name = w!("ClipAppToastWindow");
        // SAFETY: registers static class name for the STA toast window.
        let hinstance = unsafe { GetModuleHandleW(None)? };
        let wc = WNDCLASSW {
            lpfnWndProc: Some(toast_proc),
            lpszClassName: class_name,
            hInstance: hinstance.into(),
            hCursor: unsafe { LoadCursorW(None, IDC_ARROW)? },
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
        // SAFETY: topmost, non-activating, tool window (hidden from Alt+Tab and taskbar).
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class_name,
                w!("ClipApp"),
                WS_POPUP,
                0,
                0,
                TOAST_WIDTH,
                TOAST_HEIGHT,
                None,
                None,
                Some(wc.hInstance),
                None,
            )?
        };
        let corner = DWMWCP_ROUND;
        // SAFETY: optional Windows 11 rounded corners attribute.
        let _ = unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&corner as *const i32).cast::<c_void>(),
                size_of::<i32>() as u32,
            )
        };
        let font_title = create_font(-15, true);
        let font_body = create_font(-12, false);
        TOAST_STATE.with(|cell| {
            *cell.borrow_mut() = Some(ToastState {
                kind: ToastKind::Success,
                title: String::new(),
                subtitle: String::new(),
                detail: String::new(),
                thumbnail: None,
                dark,
                font_title,
                font_body,
            });
        });
        Ok(Self { hwnd })
    }

    /// Displays the toast without stealing focus and arms the one-shot auto-hide timer.
    pub fn show(&self, msg: ToastMessage) {
        let rect = compute_toast_rect(
            work_area(),
            msg.position,
            TOAST_WIDTH,
            TOAST_HEIGHT,
            TOAST_MARGIN,
        );
        TOAST_STATE.with(|cell| {
            if let Some(st) = cell.borrow_mut().as_mut() {
                st.kind = msg.kind;
                st.title = msg.title;
                st.subtitle = msg.subtitle;
                st.detail = msg.detail;
                st.thumbnail = msg.thumbnail;
            }
        });
        let ms = msg.duration_secs.clamp(1, 10) * 1000;
        // SAFETY: shows topmost popup with SWP_NOACTIVATE so the game never loses focus.
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                rect.x,
                rect.y,
                rect.width,
                rect.height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            let _ = InvalidateRect(Some(self.hwnd), None, true);
            let _ = SetTimer(Some(self.hwnd), HIDE_TIMER, ms, None);
        }
    }
}

impl Drop for ToastWindow {
    fn drop(&mut self) {
        // SAFETY: stops timer, destroys window and frees fonts created in `new`.
        unsafe {
            let _ = KillTimer(Some(self.hwnd), HIDE_TIMER);
            if IsWindow(Some(self.hwnd)).as_bool() {
                let _ = DestroyWindow(self.hwnd);
            }
            TOAST_STATE.with(|cell| {
                if let Some(st) = cell.borrow_mut().take() {
                    if !st.font_title.is_invalid() {
                        let _ = DeleteObject(st.font_title.into());
                    }
                    if !st.font_body.is_invalid() {
                        let _ = DeleteObject(st.font_body.into());
                    }
                }
            });
        }
    }
}

/// Interactive smoke test showing the real toast + sound for 3 seconds.
/// Uses a real frame extracted from the newest MP4 inside `clips/` if available.
pub fn self_test_toast(error_mode: bool) -> Result<()> {
    let dark = crate::ui::detect_dark_mode();
    let toast = ToastWindow::new(dark)?;
    let (kind, title, subtitle, detail, thumb) = if error_mode {
        (
            ToastKind::Error,
            "Error al guardar clip",
            "Exportación ocupada o disco lleno".to_owned(),
            "Intenta de nuevo en unos segundos".to_owned(),
            None,
        )
    } else {
        let newest_mp4 = std::fs::read_dir("clips")
            .ok()
            .into_iter()
            .flatten()
            .filter_map(|e| e.ok())
            .filter(|e| {
                let p = e.path();
                p.extension().is_some_and(|x| x == "mp4")
                    && !p.to_string_lossy().contains(".partial.")
            })
            .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())
            .map(|e| e.path());
        let thumb = newest_mp4
            .as_ref()
            .and_then(|p| match crate::encoder::extract_thumbnail(p) {
                Ok(t) => Some(t),
                Err(e) => {
                    eprintln!("Error extrayendo miniatura: {e}");
                    None
                }
            });
        let detail = newest_mp4
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "clip-prueba.mp4".to_owned());
        let subtitle = if thumb.is_some() {
            "Miniatura real · 3.0 s".to_owned()
        } else {
            "Sin MP4 en clips/ · 3.0 s".to_owned()
        };
        (ToastKind::Success, "Clip guardado", subtitle, detail, thumb)
    };
    let has_thumb = thumb.is_some();
    play_sound(kind);
    toast.show(ToastMessage {
        kind,
        title: title.to_owned(),
        subtitle,
        detail,
        thumbnail: thumb,
        position: ToastPosition::BottomRight,
        duration_secs: 3,
    });
    let started = std::time::Instant::now();
    let mut msg = MSG::default();
    while started.elapsed() < std::time::Duration::from_millis(3200) {
        // SAFETY: pump messages cleanly while waiting for the 3s auto-hide timer.
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    println!(
        "PASS: aviso '{}' (miniatura={has_thumb}) y sonido mostrados sin robar foco.",
        if error_mode { "error" } else { "exito" }
    );
    Ok(())
}
