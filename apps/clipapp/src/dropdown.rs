//! Modern, rounded, dark/light-aware popup dropdown for Win32 controls.
//! Replaces ugly square system comboboxes and the bulky capture picker dialog.
use std::{cell::RefCell, ffi::c_void};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{
            Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DwmSetWindowAttribute},
            Gdi::{
                BeginPaint, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontW, CreatePen,
                CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_PITCH, DT_END_ELLIPSIS, DT_LEFT,
                DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW, EndPaint,
                FF_SWISS, FW_NORMAL, FW_SEMIBOLD, FillRect, HFONT, InvalidateRect,
                OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, RoundRect, SelectObject, SetBkMode,
                SetTextColor, TRANSPARENT,
            },
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
    core::{Error, HRESULT, w},
};

const ROW_H: i32 = 30;
const PAD_V: i32 = 6;
const MAX_VISIBLE_ROWS: usize = 9;
const DWMWCP_ROUND: i32 = 2;

#[derive(Clone)]
pub struct DropdownItem {
    pub label: String,
    pub badge: Option<String>,
    pub selected: bool,
}

#[derive(Clone, Copy)]
pub struct DropdownColors {
    pub bg: COLORREF,
    pub border: COLORREF,
    pub hover: COLORREF,
    pub accent: COLORREF,
    pub text: COLORREF,
    pub muted: COLORREF,
}

struct PopupState {
    items: Vec<DropdownItem>,
    colors: DropdownColors,
    hover: Option<usize>,
    scroll: usize,
    chosen: Option<usize>,
    done: bool,
    font_body: HFONT,
    font_small: HFONT,
}

thread_local! {
    static POPUP: RefCell<Option<PopupState>> = const { RefCell::new(None) };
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

fn hit_row(y: i32, scroll: usize, count: usize) -> Option<usize> {
    if y < PAD_V {
        return None;
    }
    let rel = (y - PAD_V) / ROW_H;
    let idx = scroll.saturating_add(rel as usize);
    if idx < count && (rel as usize) < MAX_VISIBLE_ROWS {
        Some(idx)
    } else {
        None
    }
}

unsafe extern "system" fn popup_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: handles input/painting for our transient rounded popup menu.
    unsafe {
        match msg {
            WM_ACTIVATE if (w.0 & 0xFFFF) == 0 => {
                POPUP.with(|c| {
                    if let Some(st) = c.borrow_mut().as_mut() {
                        st.done = true;
                    }
                });
                LRESULT(0)
            }
            WM_KEYDOWN if w.0 as u32 == 0x1B => {
                POPUP.with(|c| {
                    if let Some(st) = c.borrow_mut().as_mut() {
                        st.done = true;
                    }
                });
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                let delta = ((w.0 >> 16) as i16) as i32;
                let changed = POPUP.with(|c| {
                    let mut b = c.borrow_mut();
                    let st = b.as_mut()?;
                    let max_scroll = st.items.len().saturating_sub(MAX_VISIBLE_ROWS);
                    if max_scroll == 0 {
                        return None;
                    }
                    let prev = st.scroll;
                    if delta < 0 {
                        st.scroll = (st.scroll + 1).min(max_scroll);
                    } else if delta > 0 {
                        st.scroll = st.scroll.saturating_sub(1);
                    }
                    (st.scroll != prev).then_some(())
                });
                if changed.is_some() {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let y = ((l.0 >> 16) & 0xFFFF) as i16 as i32;
                let changed = POPUP.with(|c| {
                    let mut b = c.borrow_mut();
                    let st = b.as_mut()?;
                    let next = hit_row(y, st.scroll, st.items.len());
                    if next != st.hover {
                        st.hover = next;
                        Some(())
                    } else {
                        None
                    }
                });
                if changed.is_some() {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let y = ((l.0 >> 16) & 0xFFFF) as i16 as i32;
                POPUP.with(|c| {
                    if let Some(st) = c.borrow_mut().as_mut() {
                        st.chosen = hit_row(y, st.scroll, st.items.len());
                        st.done = true;
                    }
                });
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                POPUP.with(|c| {
                    let b = c.borrow();
                    let Some(st) = b.as_ref() else {
                        return;
                    };
                    let col = st.colors;
                    let bg_br = CreateSolidBrush(col.bg);
                    FillRect(hdc, &rc, bg_br);
                    let _ = DeleteObject(bg_br.into());

                    // Rounded outer frame
                    let pen = CreatePen(PS_SOLID, 1, col.border);
                    let fill = CreateSolidBrush(col.bg);
                    let old_p = SelectObject(hdc, pen.into());
                    let old_b = SelectObject(hdc, fill.into());
                    let _ = RoundRect(hdc, 0, 0, rc.right, rc.bottom, 12, 12);
                    SelectObject(hdc, old_p);
                    SelectObject(hdc, old_b);
                    let _ = DeleteObject(pen.into());
                    let _ = DeleteObject(fill.into());

                    SetBkMode(hdc, TRANSPARENT);
                    let visible = st.items.len().min(MAX_VISIBLE_ROWS);
                    for v in 0..visible {
                        let idx = st.scroll + v;
                        let item = &st.items[idx];
                        let top = PAD_V + (v as i32) * ROW_H;
                        let is_hover = st.hover == Some(idx);

                        if is_hover || item.selected {
                            let row_fill = if is_hover { col.hover } else { col.bg };
                            let row_pen = CreatePen(PS_SOLID, 1, row_fill);
                            let row_br = CreateSolidBrush(row_fill);
                            let op = SelectObject(hdc, row_pen.into());
                            let ob = SelectObject(hdc, row_br.into());
                            let _ = RoundRect(hdc, 6, top + 2, rc.right - 6, top + ROW_H - 2, 8, 8);
                            SelectObject(hdc, op);
                            SelectObject(hdc, ob);
                            let _ = DeleteObject(row_pen.into());
                            let _ = DeleteObject(row_br.into());
                        }

                        if item.selected {
                            let bar = RECT {
                                left: 8,
                                top: top + 8,
                                right: 11,
                                bottom: top + ROW_H - 8,
                            };
                            let ab = CreateSolidBrush(col.accent);
                            FillRect(hdc, &bar, ab);
                            let _ = DeleteObject(ab.into());
                        }

                        let badge_w = if item.badge.is_some() { 82 } else { 0 };
                        let old_f = SelectObject(hdc, st.font_body.into());
                        SetTextColor(hdc, col.text);
                        let mut label: Vec<u16> = item.label.encode_utf16().collect();
                        let mut tr = RECT {
                            left: if item.selected { 18 } else { 14 },
                            top,
                            right: rc.right - 14 - badge_w,
                            bottom: top + ROW_H,
                        };
                        DrawTextW(
                            hdc,
                            &mut label,
                            &mut tr,
                            DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
                        );

                        if let Some(badge) = &item.badge {
                            SelectObject(hdc, st.font_small.into());
                            SetTextColor(hdc, col.muted);
                            let mut bw: Vec<u16> = badge.encode_utf16().collect();
                            let mut br = RECT {
                                left: rc.right - 10 - badge_w,
                                top,
                                right: rc.right - 12,
                                bottom: top + ROW_H,
                            };
                            DrawTextW(
                                hdc,
                                &mut bw,
                                &mut br,
                                DT_LEFT
                                    | DT_SINGLELINE
                                    | DT_VCENTER
                                    | DT_END_ELLIPSIS
                                    | DT_NOPREFIX,
                            );
                        }
                        SelectObject(hdc, old_f);
                    }
                });
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}

/// Shows a sleek rounded popup anchored directly under `anchor` and returns the
/// chosen item index (or `None` if dismissed).
pub fn show_dropdown(
    owner: HWND,
    anchor: HWND,
    items: Vec<DropdownItem>,
    colors: DropdownColors,
    min_width: i32,
) -> Option<usize> {
    if items.is_empty() {
        return None;
    }
    let mut arc = RECT::default();
    // SAFETY: reads screen rectangle of the anchor button.
    let _ = unsafe { GetWindowRect(anchor, &mut arc) };
    let w = (arc.right - arc.left).max(min_width);
    let visible = items.len().min(MAX_VISIBLE_ROWS) as i32;
    let h = PAD_V * 2 + visible * ROW_H;

    let mut work = RECT::default();
    let _ = unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&mut work as *mut RECT).cast::<c_void>()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    let mut x = arc.left;
    let mut y = arc.bottom + 4;
    if work.bottom > work.top && y + h > work.bottom {
        y = (arc.top - h - 4).max(work.top);
    }
    if work.right > work.left && x + w > work.right {
        x = (work.right - w - 4).max(work.left);
    }

    let class_name = w!("ClipAppRoundedDropdown");
    let hinstance = match unsafe { GetModuleHandleW(None) } {
        Ok(h) => h,
        Err(_) => return None,
    };
    let wc = WNDCLASSW {
        lpfnWndProc: Some(popup_proc),
        lpszClassName: class_name,
        hInstance: hinstance.into(),
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() },
        ..Default::default()
    };
    unsafe {
        if RegisterClassW(&wc) == 0 {
            let err = Error::from_thread();
            if err.code() != HRESULT::from_components(1, 7, ERROR_CLASS_ALREADY_EXISTS.0) {
                return None;
            }
        }
    }

    let font_body = create_font(-13, false);
    let font_small = create_font(-11, false);
    POPUP.with(|c| {
        *c.borrow_mut() = Some(PopupState {
            items,
            colors,
            hover: None,
            scroll: 0,
            chosen: None,
            done: false,
            font_body,
            font_small,
        });
    });

    // SAFETY: creates transient topmost popup window owned by `owner`.
    let hwnd = match unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class_name,
            w!(""),
            WS_POPUP,
            x,
            y,
            w,
            h,
            Some(owner),
            None,
            Some(wc.hInstance),
            None,
        )
    } {
        Ok(h) => h,
        Err(_) => {
            POPUP.with(|c| {
                if let Some(st) = c.borrow_mut().take() {
                    unsafe {
                        let _ = DeleteObject(st.font_body.into());
                        let _ = DeleteObject(st.font_small.into());
                    }
                }
            });
            return None;
        }
    };
    let corner = DWMWCP_ROUND;
    // SAFETY: Windows 11 rounded popup window corners.
    let _ = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&corner as *const i32).cast::<c_void>(),
            size_of::<i32>() as u32,
        )
    };
    // SAFETY: show popup and activate it so click-outside triggers WM_ACTIVATE(WA_INACTIVE).
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
    }

    let mut msg = MSG::default();
    loop {
        let done = POPUP.with(|c| c.borrow().as_ref().is_none_or(|s| s.done));
        if done {
            break;
        }
        // SAFETY: pumps STA messages cleanly until the user picks an item or clicks outside.
        let got = unsafe { GetMessageW(&mut msg, None, 0, 0).0 };
        if got <= 0 {
            break;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    let result = POPUP.with(|c| {
        if let Some(st) = c.borrow_mut().take() {
            unsafe {
                let _ = DeleteObject(st.font_body.into());
                let _ = DeleteObject(st.font_small.into());
            }
            st.chosen
        } else {
            None
        }
    });
    // SAFETY: destroy transient popup window cleanly.
    unsafe {
        if IsWindow(Some(hwnd)).as_bool() {
            let _ = DestroyWindow(hwnd);
        }
    }
    result
}
