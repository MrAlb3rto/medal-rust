//! Visual, rounded 2-column capture source picker with live window/monitor previews.
//! Captures thumbnails strictly on demand while open; frees everything on close.
use crate::{
    dropdown::DropdownColors,
    session::{self, MonitorCandidate},
};
use clip_core::session::WindowCandidate;
use std::{cell::RefCell, ffi::c_void};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{
            Dwm::{DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DwmSetWindowAttribute},
            Gdi::{
                BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, CLEARTYPE_QUALITY,
                CLIP_DEFAULT_PRECIS, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW,
                CreatePen, CreateRoundRectRgn, CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_PITCH,
                DIB_RGB_COLORS, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE,
                DT_VCENTER, DeleteDC, DeleteObject, DrawTextW, EndPaint, FF_SWISS, FW_BOLD,
                FW_MEDIUM, FW_SEMIBOLD, FillRect, GetDC, GetDIBits, HALFTONE, HDC, HFONT,
                InvalidateRect, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, ReleaseDC, RoundRect,
                SRCCOPY, SelectClipRgn, SelectObject, SetBkMode, SetStretchBltMode, SetTextColor,
                StretchBlt, StretchDIBits, TRANSPARENT,
            },
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
    core::{BOOL, Error, HRESULT, w},
};

#[link(name = "user32")]
unsafe extern "system" {
    fn PrintWindow(hwnd: HWND, hdc_blt: HDC, flags: u32) -> BOOL;
}

const PW_RENDERFULLCONTENT: u32 = 0x0000_0002;
const DWMWCP_ROUND: i32 = 2;

const PICKER_W: i32 = 576;
const PICKER_H: i32 = 478;
const HDR_H: i32 = 52;
const FTR_H: i32 = 54;
const CARD_W: i32 = 258;
const CARD_H: i32 = 178;
const THUMB_W: i32 = 238;
const THUMB_H: i32 = 122;
const GAP: i32 = 14;
const PAD_X: i32 = 22;

const BTN_CLOSE_RECT: RECT = RECT {
    left: PICKER_W - 44,
    top: 12,
    right: PICKER_W - 14,
    bottom: 40,
};
const BTN_CLASSIC_RECT: RECT = RECT {
    left: 22,
    top: PICKER_H - 42,
    right: 236,
    bottom: PICKER_H - 12,
};
const BTN_CANCEL_RECT: RECT = RECT {
    left: PICKER_W - 118,
    top: PICKER_H - 42,
    right: PICKER_W - 22,
    bottom: PICKER_H - 12,
};

#[derive(Debug, Clone)]
pub enum SourceChoice {
    Monitor(u64),
    Window(u64),
    SystemPicker,
}

struct PreviewCard {
    choice: SourceChoice,
    title: String,
    badge: String,
    thumb: Option<Vec<u8>>, // THUMB_W * THUMB_H * 4 top-down BGRA
    minimized: bool,
    is_monitor: bool,
}

struct PickerState {
    cards: Vec<PreviewCard>,
    colors: DropdownColors,
    bg_header: COLORREF,
    card_bg: COLORREF,
    scroll_px: i32,
    max_scroll: i32,
    hover_card: Option<usize>,
    hover_close: bool,
    hover_classic: bool,
    hover_cancel: bool,
    chosen: Option<SourceChoice>,
    done: bool,
    font_title: HFONT,
    font_bold: HFONT,
    font_body: HFONT,
    font_small: HFONT,
}

thread_local! {
    static PICKER: RefCell<Option<PickerState>> = const { RefCell::new(None) };
}

fn create_font(height: i32, weight: i32) -> HFONT {
    // SAFETY: Windows 11 rounded-friendly variable font (falls back cleanly to Segoe UI).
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

fn read_scaled_bgra(
    src_dc: HDC,
    src_x: i32,
    src_y: i32,
    src_w: i32,
    src_h: i32,
) -> Option<Vec<u8>> {
    if src_w <= 0 || src_h <= 0 {
        return None;
    }
    // SAFETY: scales `src_dc` into a transient compatible bitmap, reads top-down BGRA,
    // and frees every GDI handle before returning.
    unsafe {
        let mem_dc = CreateCompatibleDC(Some(src_dc));
        if mem_dc.is_invalid() {
            return None;
        }
        let bmp = CreateCompatibleBitmap(src_dc, THUMB_W, THUMB_H);
        if bmp.is_invalid() {
            let _ = DeleteDC(mem_dc);
            return None;
        }
        let old = SelectObject(mem_dc, bmp.into());
        SetStretchBltMode(mem_dc, HALFTONE);
        let ok = StretchBlt(
            mem_dc,
            0,
            0,
            THUMB_W,
            THUMB_H,
            Some(src_dc),
            src_x,
            src_y,
            src_w,
            src_h,
            SRCCOPY,
        )
        .as_bool();
        let mut bgra = vec![0u8; (THUMB_W as usize) * (THUMB_H as usize) * 4];
        let copied = if ok {
            let mut bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: THUMB_W,
                    biHeight: -THUMB_H, // top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            GetDIBits(
                mem_dc,
                bmp,
                0,
                THUMB_H as u32,
                Some(bgra.as_mut_ptr().cast::<c_void>()),
                &mut bmi,
                DIB_RGB_COLORS,
            ) > 0
        } else {
            false
        };
        SelectObject(mem_dc, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem_dc);
        if !copied {
            return None;
        }
        // Reject completely black/empty captures so we show a clean badge instead.
        let non_black = bgra
            .as_chunks::<4>()
            .0
            .iter()
            .step_by(23)
            .any(|px| px[0] > 6 || px[1] > 6 || px[2] > 6);
        non_black.then_some(bgra)
    }
}

fn capture_monitor_thumb(mon: &MonitorCandidate) -> Option<Vec<u8>> {
    let (left, top, w, h) = mon.rect;
    // SAFETY: grabs transient screen DC for the monitor rect and releases it immediately.
    unsafe {
        let screen = GetDC(None);
        if screen.is_invalid() {
            return None;
        }
        let thumb = read_scaled_bgra(screen, left, top, w, h);
        ReleaseDC(None, screen);
        thumb
    }
}

fn capture_window_thumb(win: &WindowCandidate) -> Option<Vec<u8>> {
    if win.is_minimized {
        return None;
    }
    let hwnd = HWND(win.id as usize as *mut c_void);
    // SAFETY: captures a single snapshot of an enumerated live window using PrintWindow
    // (works for hardware-accelerated windows too), freeing all GDI handles cleanly.
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() {
            return None;
        }
        let mut rc = RECT::default();
        if GetWindowRect(hwnd, &mut rc).is_err() {
            return None;
        }
        let w = rc.right - rc.left;
        let h = rc.bottom - rc.top;
        if w <= 16 || h <= 16 {
            return None;
        }
        let screen = GetDC(None);
        if screen.is_invalid() {
            return None;
        }
        let src_dc = CreateCompatibleDC(Some(screen));
        let full_bmp = CreateCompatibleBitmap(screen, w, h);
        let mut thumb = None;
        if !src_dc.is_invalid() && !full_bmp.is_invalid() {
            let old = SelectObject(src_dc, full_bmp.into());
            let printed = PrintWindow(hwnd, src_dc, PW_RENDERFULLCONTENT).as_bool();
            if printed {
                thumb = read_scaled_bgra(src_dc, 0, 0, w, h);
            }
            SelectObject(src_dc, old);
        }
        if !full_bmp.is_invalid() {
            let _ = DeleteObject(full_bmp.into());
        }
        if !src_dc.is_invalid() {
            let _ = DeleteDC(src_dc);
        }
        if thumb.is_none() {
            // Fallback to screen region snapshot (helpful for exclusive/DXGI swapchains).
            thumb = read_scaled_bgra(screen, rc.left, rc.top, w, h);
        }
        ReleaseDC(None, screen);
        thumb
    }
}

fn card_rect(idx: usize, scroll_px: i32) -> RECT {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    let left = PAD_X + col * (CARD_W + GAP);
    let top = HDR_H + 12 + row * (CARD_H + GAP) - scroll_px;
    RECT {
        left,
        top,
        right: left + CARD_W,
        bottom: top + CARD_H,
    }
}

fn pt_in(rc: RECT, x: i32, y: i32) -> bool {
    x >= rc.left && x <= rc.right && y >= rc.top && y <= rc.bottom
}

fn draw_round_rect(hdc: HDC, rc: RECT, r: i32, fill: COLORREF, border: COLORREF, width: i32) {
    // SAFETY: draws a rounded rectangle using transient pen and brush.
    unsafe {
        let br = CreateSolidBrush(fill);
        let pen = CreatePen(PS_SOLID, width, border);
        let ob = SelectObject(hdc, br.into());
        let op = SelectObject(hdc, pen.into());
        let _ = RoundRect(hdc, rc.left, rc.top, rc.right, rc.bottom, r, r);
        SelectObject(hdc, ob);
        SelectObject(hdc, op);
        let _ = DeleteObject(br.into());
        let _ = DeleteObject(pen.into());
    }
}

fn draw_text(hdc: HDC, text: &str, mut rc: RECT, color: COLORREF, font: HFONT, flags: u32) {
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    // SAFETY: draws UTF-16 text clipped inside `rc`.
    unsafe {
        let of = SelectObject(hdc, font.into());
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, color);
        DrawTextW(
            hdc,
            &mut wide,
            &mut rc,
            windows::Win32::Graphics::Gdi::DRAW_TEXT_FORMAT(flags),
        );
        SelectObject(hdc, of);
    }
}

unsafe extern "system" fn picker_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: handles input/painting for our transient visual source picker popup.
    unsafe {
        match msg {
            WM_ACTIVATE if (w.0 & 0xFFFF) == 0 => {
                PICKER.with(|c| {
                    if let Some(st) = c.borrow_mut().as_mut() {
                        st.done = true;
                    }
                });
                LRESULT(0)
            }
            WM_KEYDOWN if w.0 as u32 == 0x1B => {
                PICKER.with(|c| {
                    if let Some(st) = c.borrow_mut().as_mut() {
                        st.done = true;
                    }
                });
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                let delta = ((w.0 >> 16) as i16) as i32;
                let changed = PICKER.with(|c| {
                    let mut b = c.borrow_mut();
                    let st = b.as_mut()?;
                    if st.max_scroll == 0 {
                        return None;
                    }
                    let prev = st.scroll_px;
                    let step = 48;
                    if delta < 0 {
                        st.scroll_px = (st.scroll_px + step).min(st.max_scroll);
                    } else if delta > 0 {
                        st.scroll_px = (st.scroll_px - step).max(0);
                    }
                    (st.scroll_px != prev).then_some(())
                });
                if changed.is_some() {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let x = (l.0 & 0xFFFF) as i16 as i32;
                let y = ((l.0 >> 16) & 0xFFFF) as i16 as i32;
                let changed = PICKER.with(|c| {
                    let mut b = c.borrow_mut();
                    let st = b.as_mut()?;
                    let hc = pt_in(BTN_CLOSE_RECT, x, y);
                    let hcl = pt_in(BTN_CLASSIC_RECT, x, y);
                    let hcan = pt_in(BTN_CANCEL_RECT, x, y);
                    let hcard = if (HDR_H..=PICKER_H - FTR_H).contains(&y) {
                        (0..st.cards.len()).find(|&i| pt_in(card_rect(i, st.scroll_px), x, y))
                    } else {
                        None
                    };
                    if hc != st.hover_close
                        || hcl != st.hover_classic
                        || hcan != st.hover_cancel
                        || hcard != st.hover_card
                    {
                        st.hover_close = hc;
                        st.hover_classic = hcl;
                        st.hover_cancel = hcan;
                        st.hover_card = hcard;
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
                let x = (l.0 & 0xFFFF) as i16 as i32;
                let y = ((l.0 >> 16) & 0xFFFF) as i16 as i32;
                PICKER.with(|c| {
                    let mut b = c.borrow_mut();
                    let Some(st) = b.as_mut() else {
                        return;
                    };
                    if pt_in(BTN_CLOSE_RECT, x, y) || pt_in(BTN_CANCEL_RECT, x, y) {
                        st.done = true;
                        return;
                    }
                    if pt_in(BTN_CLASSIC_RECT, x, y) {
                        st.chosen = Some(SourceChoice::SystemPicker);
                        st.done = true;
                        return;
                    }
                    if (HDR_H..=PICKER_H - FTR_H).contains(&y)
                        && let Some(idx) =
                            (0..st.cards.len()).find(|&i| pt_in(card_rect(i, st.scroll_px), x, y))
                    {
                        st.chosen = Some(st.cards[idx].choice.clone());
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
                PICKER.with(|c| {
                    let b = c.borrow();
                    let Some(st) = b.as_ref() else {
                        return;
                    };
                    let col = st.colors;
                    let bg_br = CreateSolidBrush(col.bg);
                    FillRect(hdc, &rc, bg_br);
                    let _ = DeleteObject(bg_br.into());

                    // Header bar
                    let hdr = RECT {
                        left: 0,
                        top: 0,
                        right: rc.right,
                        bottom: HDR_H,
                    };
                    let hbr = CreateSolidBrush(st.bg_header);
                    FillRect(hdc, &hdr, hbr);
                    let _ = DeleteObject(hbr.into());
                    let sep = RECT {
                        left: 0,
                        top: HDR_H - 1,
                        right: rc.right,
                        bottom: HDR_H,
                    };
                    let sbr = CreateSolidBrush(col.border);
                    FillRect(hdc, &sep, sbr);
                    let _ = DeleteObject(sbr.into());

                    draw_text(
                        hdc,
                        "Elegir fuente de captura",
                        RECT {
                            left: 22,
                            top: 8,
                            right: 360,
                            bottom: 34,
                        },
                        col.text,
                        st.font_title,
                        (DT_LEFT | DT_VCENTER | DT_SINGLELINE).0,
                    );
                    let sub = format!(
                        "{} fuentes disponibles · rueda para desplazar",
                        st.cards.len()
                    );
                    draw_text(
                        hdc,
                        &sub,
                        RECT {
                            left: 22,
                            top: 30,
                            right: 420,
                            bottom: 48,
                        },
                        col.muted,
                        st.font_small,
                        (DT_LEFT | DT_VCENTER | DT_SINGLELINE).0,
                    );

                    // Close X button
                    let x_bg = if st.hover_close {
                        COLORREF(0x004A38D8)
                    } else {
                        st.bg_header
                    };
                    draw_round_rect(hdc, BTN_CLOSE_RECT, 8, x_bg, x_bg, 1);
                    draw_text(
                        hdc,
                        "×",
                        BTN_CLOSE_RECT,
                        if st.hover_close {
                            COLORREF(0x00FFFFFF)
                        } else {
                            col.muted
                        },
                        st.font_title,
                        (DT_CENTER | DT_VCENTER | DT_SINGLELINE).0,
                    );

                    // Clip scrollable grid area
                    let grid_rgn = CreateRoundRectRgn(0, HDR_H, rc.right, PICKER_H - FTR_H, 0, 0);
                    SelectClipRgn(hdc, Some(grid_rgn));
                    for (idx, card) in st.cards.iter().enumerate() {
                        let cr = card_rect(idx, st.scroll_px);
                        if cr.bottom < HDR_H || cr.top > PICKER_H - FTR_H {
                            continue;
                        }
                        let is_hover = st.hover_card == Some(idx);
                        let border = if is_hover { col.accent } else { col.border };
                        let fill = if is_hover { col.hover } else { st.card_bg };
                        draw_round_rect(hdc, cr, 14, fill, border, if is_hover { 2 } else { 1 });

                        // Preview box inside card
                        let tr = RECT {
                            left: cr.left + 10,
                            top: cr.top + 10,
                            right: cr.left + 10 + THUMB_W,
                            bottom: cr.top + 10 + THUMB_H,
                        };
                        draw_round_rect(hdc, tr, 10, col.bg, col.border, 1);
                        if let Some(bgra) = &card.thumb {
                            let thumb_rgn = CreateRoundRectRgn(
                                tr.left,
                                tr.top,
                                tr.right + 1,
                                tr.bottom + 1,
                                10,
                                10,
                            );
                            SelectClipRgn(hdc, Some(thumb_rgn));
                            let bmi = BITMAPINFO {
                                bmiHeader: BITMAPINFOHEADER {
                                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                                    biWidth: THUMB_W,
                                    biHeight: -THUMB_H,
                                    biPlanes: 1,
                                    biBitCount: 32,
                                    biCompression: BI_RGB.0,
                                    ..Default::default()
                                },
                                ..Default::default()
                            };
                            StretchDIBits(
                                hdc,
                                tr.left,
                                tr.top,
                                THUMB_W,
                                THUMB_H,
                                0,
                                0,
                                THUMB_W,
                                THUMB_H,
                                Some(bgra.as_ptr().cast::<c_void>()),
                                &bmi,
                                DIB_RGB_COLORS,
                                SRCCOPY,
                            );
                            SelectClipRgn(hdc, Some(grid_rgn));
                            let _ = DeleteObject(thumb_rgn.into());
                        } else {
                            let hint = if card.minimized {
                                "Ventana minimizada"
                            } else if card.is_monitor {
                                "Pantalla"
                            } else {
                                "Vista protegida"
                            };
                            draw_text(
                                hdc,
                                hint,
                                tr,
                                col.muted,
                                st.font_body,
                                (DT_CENTER | DT_VCENTER | DT_SINGLELINE).0,
                            );
                        }

                        // Card title + badge
                        draw_text(
                            hdc,
                            &card.title,
                            RECT {
                                left: cr.left + 12,
                                top: tr.bottom + 6,
                                right: cr.right - 92,
                                bottom: cr.bottom - 10,
                            },
                            col.text,
                            st.font_bold,
                            (DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX)
                                .0,
                        );
                        draw_text(
                            hdc,
                            &card.badge,
                            RECT {
                                left: cr.right - 90,
                                top: tr.bottom + 6,
                                right: cr.right - 12,
                                bottom: cr.bottom - 10,
                            },
                            if card.is_monitor {
                                col.accent
                            } else {
                                col.muted
                            },
                            st.font_small,
                            (DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX)
                                .0,
                        );
                    }
                    SelectClipRgn(hdc, None);
                    let _ = DeleteObject(grid_rgn.into());

                    // Footer bar
                    let ftr = RECT {
                        left: 0,
                        top: PICKER_H - FTR_H,
                        right: rc.right,
                        bottom: rc.bottom,
                    };
                    let fbr = CreateSolidBrush(st.bg_header);
                    FillRect(hdc, &ftr, fbr);
                    let _ = DeleteObject(fbr.into());
                    let fsep = RECT {
                        left: 0,
                        top: PICKER_H - FTR_H,
                        right: rc.right,
                        bottom: PICKER_H - FTR_H + 1,
                    };
                    let fsbr = CreateSolidBrush(col.border);
                    FillRect(hdc, &fsep, fsbr);
                    let _ = DeleteObject(fsbr.into());

                    draw_round_rect(
                        hdc,
                        BTN_CLASSIC_RECT,
                        10,
                        if st.hover_classic { col.hover } else { col.bg },
                        col.border,
                        1,
                    );
                    draw_text(
                        hdc,
                        "Selector clásico de Windows...",
                        BTN_CLASSIC_RECT,
                        col.muted,
                        st.font_body,
                        (DT_CENTER | DT_VCENTER | DT_SINGLELINE).0,
                    );

                    draw_round_rect(
                        hdc,
                        BTN_CANCEL_RECT,
                        10,
                        if st.hover_cancel {
                            col.hover
                        } else {
                            st.card_bg
                        },
                        col.border,
                        1,
                    );
                    draw_text(
                        hdc,
                        "Cancelar",
                        BTN_CANCEL_RECT,
                        col.text,
                        st.font_bold,
                        (DT_CENTER | DT_VCENTER | DT_SINGLELINE).0,
                    );
                });
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}

/// Shows the visual 2-column source picker with live thumbnails centered over `owner`.
pub fn show_source_picker(
    owner: HWND,
    colors: DropdownColors,
    bg_header: COLORREF,
    card_bg: COLORREF,
) -> Option<SourceChoice> {
    let mut cards = Vec::new();
    for mon in session::list_monitors() {
        let thumb = capture_monitor_thumb(&mon);
        cards.push(PreviewCard {
            choice: SourceChoice::Monitor(mon.id),
            title: mon.label,
            badge: "Pantalla".to_owned(),
            thumb,
            minimized: false,
            is_monitor: true,
        });
    }
    if let Ok(windows) = session::list_windows() {
        for win in windows {
            let thumb = capture_window_thumb(&win);
            cards.push(PreviewCard {
                choice: SourceChoice::Window(win.id),
                title: win.title,
                badge: win.exe_name.unwrap_or_else(|| "Ventana".to_owned()),
                thumb,
                minimized: win.is_minimized,
                is_monitor: false,
            });
        }
    }

    let rows = cards.len().div_ceil(2) as i32;
    let content_h = 24 + rows * CARD_H + (rows - 1).max(0) * GAP;
    let visible_h = PICKER_H - HDR_H - FTR_H;
    let max_scroll = (content_h - visible_h).max(0);

    // Center over owner window
    let mut orc = RECT::default();
    let _ = unsafe { GetWindowRect(owner, &mut orc) };
    let mut x = orc.left + ((orc.right - orc.left) - PICKER_W) / 2;
    let mut y = orc.top + ((orc.bottom - orc.top) - PICKER_H) / 2;
    let mut work = RECT::default();
    let _ = unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&mut work as *mut RECT).cast::<c_void>()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    if work.right > work.left && work.bottom > work.top {
        x = x.clamp(work.left + 8, (work.right - PICKER_W - 8).max(work.left));
        y = y.clamp(work.top + 8, (work.bottom - PICKER_H - 8).max(work.top));
    }

    let class_name = w!("ClipAppSourcePicker");
    let hinstance = unsafe { GetModuleHandleW(None).ok()? };
    let wc = WNDCLASSW {
        lpfnWndProc: Some(picker_proc),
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

    let font_title = create_font(-17, FW_BOLD.0 as i32);
    let font_bold = create_font(-13, FW_SEMIBOLD.0 as i32);
    let font_body = create_font(-13, FW_MEDIUM.0 as i32);
    let font_small = create_font(-11, FW_MEDIUM.0 as i32);

    PICKER.with(|c| {
        *c.borrow_mut() = Some(PickerState {
            cards,
            colors,
            bg_header,
            card_bg,
            scroll_px: 0,
            max_scroll,
            hover_card: None,
            hover_close: false,
            hover_classic: false,
            hover_cancel: false,
            chosen: None,
            done: false,
            font_title,
            font_bold,
            font_body,
            font_small,
        });
    });

    // SAFETY: creates rounded frameless popup modal owned by `owner`.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class_name,
            w!("Elegir fuente"),
            WS_POPUP,
            x,
            y,
            PICKER_W,
            PICKER_H,
            Some(owner),
            None,
            Some(wc.hInstance),
            None,
        )
        .ok()?
    };
    let corner = DWMWCP_ROUND;
    let border_col = colors.border;
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&corner as *const i32).cast::<c_void>(),
            size_of::<i32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            (&border_col as *const COLORREF).cast::<c_void>(),
            size_of::<COLORREF>() as u32,
        );
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
    }

    let mut msg = MSG::default();
    loop {
        let done = PICKER.with(|c| c.borrow().as_ref().is_none_or(|s| s.done));
        if done {
            break;
        }
        let got = unsafe { GetMessageW(&mut msg, None, 0, 0).0 };
        if got <= 0 {
            break;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    let result = PICKER.with(|c| {
        if let Some(st) = c.borrow_mut().take() {
            unsafe {
                for f in [st.font_title, st.font_bold, st.font_body, st.font_small] {
                    if !f.is_invalid() {
                        let _ = DeleteObject(f.into());
                    }
                }
            }
            st.chosen
        } else {
            None
        }
    });
    unsafe {
        if IsWindow(Some(hwnd)).as_bool() {
            let _ = DestroyWindow(hwnd);
        }
    }
    result
}
