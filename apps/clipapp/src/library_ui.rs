//! On-demand native Win32 local clip library window.
//! Zero memory/thumbnails kept when closed; extracts preview only for the selected clip.
use crate::{
    encoder::{self, Thumbnail},
    library::{self, LocalClip},
};
use clip_core::{
    library::{format_bytes, format_entry_row, format_library_summary},
    toast::{THUMB_HEIGHT, THUMB_WIDTH},
};
use std::{cell::RefCell, ffi::c_void, path::PathBuf};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{
            Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute},
            Gdi::{
                BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, CLEARTYPE_QUALITY,
                CLIP_DEFAULT_PRECIS, CreateFontW, CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_PITCH,
                DIB_RGB_COLORS, DeleteObject, EndPaint, FF_SWISS, FW_NORMAL, FW_SEMIBOLD, FillRect,
                HBRUSH, HDC, HFONT, InvalidateRect, OUT_DEFAULT_PRECIS, PAINTSTRUCT, SRCCOPY,
                SetBkColor, SetBkMode, SetTextColor, StretchDIBits, TRANSPARENT,
            },
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
    core::{Error, HRESULT, HSTRING, PCWSTR, Result, w},
};

const ID_LIST: u16 = 401;
const ID_BTN_OPEN: u16 = 402;
const ID_BTN_FOLDER: u16 = 403;
const ID_BTN_REFRESH: u16 = 404;
const ID_BTN_DELETE: u16 = 405;
const ID_BTN_CLOSE: u16 = 406;

const LB_ADDSTRING: u32 = 0x0180;
const LB_RESETCONTENT: u32 = 0x0184;
const LB_GETCURSEL: u32 = 0x0188;
const LB_SETCURSEL: u32 = 0x0186;
const LBN_SELCHANGE: u16 = 1;
const LBN_DBLCLK: u16 = 2;

const PREVIEW_X: i32 = 414;
const PREVIEW_Y: i32 = 52;

struct LibState {
    hwnd: HWND,
    lbl_summary: HWND,
    lbl_name: HWND,
    lbl_size: HWND,
    list: HWND,
    dir: PathBuf,
    clips: Vec<LocalClip>,
    preview: Option<Thumbnail>,
    dark: bool,
    bg: COLORREF,
    panel: COLORREF,
    text: COLORREF,
    bg_brush: HBRUSH,
    panel_brush: HBRUSH,
    font_title: HFONT,
    font_body: HFONT,
    standalone: bool,
}

thread_local! {
    static LIB_STATE: RefCell<Option<LibState>> = const { RefCell::new(None) };
}

fn colorref(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((u32::from(r)) | (u32::from(g) << 8) | (u32::from(b) << 16))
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

fn set_text(hwnd: HWND, text: &str) {
    let wide = HSTRING::from(text);
    // SAFETY: updates text of a live child control owned by this STA.
    let _ = unsafe { SetWindowTextW(hwnd, &wide) };
}

fn selected_index(list: HWND) -> Option<usize> {
    // SAFETY: standard Win32 listbox selection query.
    let idx = unsafe { SendMessageW(list, LB_GETCURSEL, Some(WPARAM(0)), Some(LPARAM(0))).0 };
    if idx < 0 { None } else { Some(idx as usize) }
}

fn reload_list() {
    // Snapshot handles/dir before doing ANY Win32 SendMessage or filesystem work
    // so re-entrant WM_CTLCOLOR*/WM_PAINT callbacks can never hit RefCell borrow_mut.
    let Some((hwnd, list, lbl_summary, dir)) = LIB_STATE.with(|cell| {
        let b = cell.borrow();
        let st = b.as_ref()?;
        Some((st.hwnd, st.list, st.lbl_summary, st.dir.clone()))
    }) else {
        return;
    };
    let clips = library::list_clips(&dir).unwrap_or_default();
    let total_bytes: u64 = clips.iter().map(|c| c.entry.bytes).sum();
    let summary = format_library_summary(clips.len(), total_bytes);
    let rows: Vec<HSTRING> = clips
        .iter()
        .map(|c| HSTRING::from(format_entry_row(&c.entry)))
        .collect();

    LIB_STATE.with(|cell| {
        if let Some(st) = cell.borrow_mut().as_mut() {
            st.clips = clips;
            st.preview = None;
        }
    });

    set_text(lbl_summary, &summary);
    // SAFETY: resets and populates our own Win32 LISTBOX with no RefCell borrow held.
    unsafe {
        let _ = SendMessageW(list, LB_RESETCONTENT, Some(WPARAM(0)), Some(LPARAM(0)));
        for row in &rows {
            let _ = SendMessageW(
                list,
                LB_ADDSTRING,
                Some(WPARAM(0)),
                Some(LPARAM(row.as_ptr() as isize)),
            );
        }
        if !rows.is_empty() {
            let _ = SendMessageW(list, LB_SETCURSEL, Some(WPARAM(0)), Some(LPARAM(0)));
        }
    }
    update_preview_for_selection();
    // SAFETY: repaints preview slot cleanly with no RefCell borrow held.
    let _ = unsafe { InvalidateRect(Some(hwnd), None, true) };
}

fn update_preview_for_selection() {
    // Copy out metadata before calling SetWindowTextW or MF (both can pump STA messages).
    let Some((list, lbl_name, lbl_size, selected)) = LIB_STATE.with(|cell| {
        let b = cell.borrow();
        let st = b.as_ref()?;
        let idx = selected_index(st.list);
        let clip = idx.and_then(|i| st.clips.get(i)).cloned();
        Some((st.list, st.lbl_name, st.lbl_size, (idx, clip)))
    }) else {
        return;
    };
    let _ = list;
    let (sel_idx, sel_clip) = selected;
    let Some(clip) = sel_clip else {
        set_text(lbl_name, "Sin clip seleccionado");
        set_text(lbl_size, "");
        LIB_STATE.with(|cell| {
            if let Some(st) = cell.borrow_mut().as_mut() {
                st.preview = None;
            }
        });
        return;
    };
    set_text(lbl_name, &clip.entry.name);
    set_text(lbl_size, &format_bytes(clip.entry.bytes));
    // Guard against both MF errors and any unexpected panic inside decoder probing.
    let extracted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        encoder::extract_thumbnail(&clip.path)
    }))
    .ok()
    .and_then(std::result::Result::ok);
    // Only commit the thumbnail if the user hasn't already changed selection.
    LIB_STATE.with(|cell| {
        if let Some(st) = cell.borrow_mut().as_mut()
            && selected_index(st.list) == sel_idx
        {
            st.preview = extracted;
        }
    });
}

fn on_selection_changed() {
    update_preview_for_selection();
    let hwnd = LIB_STATE.with(|cell| cell.borrow().as_ref().map(|s| s.hwnd));
    if let Some(h) = hwnd {
        let rc = RECT {
            left: PREVIEW_X,
            top: PREVIEW_Y,
            right: PREVIEW_X + THUMB_WIDTH as i32,
            bottom: PREVIEW_Y + THUMB_HEIGHT as i32,
        };
        // SAFETY: invalidates only the preview rectangle with no RefCell borrow held.
        let _ = unsafe { InvalidateRect(Some(h), Some(&rc), true) };
    }
}

fn on_open_selected() {
    let path = LIB_STATE.with(|cell| {
        let borrow = cell.borrow();
        let st = borrow.as_ref()?;
        selected_index(st.list)
            .and_then(|i| st.clips.get(i))
            .map(|c| c.path.clone())
    });
    if let Some(p) = path
        && let Err(e) = library::open_clip(&p)
    {
        show_error(&e.to_string());
    }
}

fn on_open_folder() {
    let info = LIB_STATE.with(|cell| {
        let borrow = cell.borrow();
        let st = borrow.as_ref()?;
        let sel = selected_index(st.list)
            .and_then(|i| st.clips.get(i))
            .map(|c| c.path.clone());
        Some((st.dir.clone(), sel))
    });
    let Some((dir, sel)) = info else {
        return;
    };
    let result = match sel {
        Some(p) => library::reveal_clip(&p, &dir),
        None => crate::config::open_folder(&dir),
    };
    if let Err(e) = result {
        show_error(&e.to_string());
    }
}

fn on_delete_selected() {
    let info = LIB_STATE.with(|cell| {
        let borrow = cell.borrow();
        let st = borrow.as_ref()?;
        let clip = selected_index(st.list).and_then(|i| st.clips.get(i))?;
        Some((st.hwnd, st.dir.clone(), clip.clone()))
    });
    let Some((hwnd, dir, clip)) = info else {
        return;
    };
    let msg = HSTRING::from(format!(
        "¿Seguro que quieres borrar permanentemente este clip?\n\n{}\n({})",
        clip.entry.name,
        format_bytes(clip.entry.bytes)
    ));
    // SAFETY: explicit confirmation dialog defaulting to NO (`MB_DEFBUTTON2`).
    let answer = unsafe {
        MessageBoxW(
            Some(hwnd),
            &msg,
            w!("Confirmar borrado"),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
        )
    };
    if answer != IDYES {
        return;
    }
    if let Err(e) = library::delete_clip_guarded(&clip.path, &dir) {
        show_error(&e.to_string());
        return;
    }
    reload_list();
}

fn show_error(text: &str) {
    let hwnd = LIB_STATE.with(|cell| cell.borrow().as_ref().map(|s| s.hwnd));
    let wide = HSTRING::from(text);
    // SAFETY: displays modal error tied to the library window.
    unsafe {
        let _ = MessageBoxW(
            hwnd,
            &wide,
            w!("ClipApp · Biblioteca"),
            MB_OK | MB_ICONERROR,
        );
    }
}

fn destroy_state_resources() {
    LIB_STATE.with(|cell| {
        if let Some(st) = cell.borrow_mut().take() {
            // SAFETY: deletes all GDI objects owned by the library window.
            unsafe {
                if !st.bg_brush.is_invalid() {
                    let _ = DeleteObject(st.bg_brush.into());
                }
                if !st.panel_brush.is_invalid() {
                    let _ = DeleteObject(st.panel_brush.into());
                }
                if !st.font_title.is_invalid() {
                    let _ = DeleteObject(st.font_title.into());
                }
                if !st.font_body.is_invalid() {
                    let _ = DeleteObject(st.font_body.into());
                }
            }
        }
    });
}

unsafe extern "system" fn lib_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Win32 window procedure operating only on our STA-owned library window.
    unsafe {
        match msg {
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                let standalone =
                    LIB_STATE.with(|c| c.borrow().as_ref().is_some_and(|s| s.standalone));
                destroy_state_resources();
                if standalone {
                    PostQuitMessage(0);
                }
                LRESULT(0)
            }
            WM_COMMAND => {
                let id = (w.0 & 0xFFFF) as u16;
                let code = ((w.0 >> 16) & 0xFFFF) as u16;
                match (id, code) {
                    (ID_LIST, LBN_SELCHANGE) => on_selection_changed(),
                    (ID_LIST, LBN_DBLCLK) => on_open_selected(),
                    (ID_BTN_OPEN, c) if c == BN_CLICKED as u16 => on_open_selected(),
                    (ID_BTN_FOLDER, c) if c == BN_CLICKED as u16 => on_open_folder(),
                    (ID_BTN_REFRESH, c) if c == BN_CLICKED as u16 => reload_list(),
                    (ID_BTN_DELETE, c) if c == BN_CLICKED as u16 => on_delete_selected(),
                    (ID_BTN_CLOSE, c) if c == BN_CLICKED as u16 => {
                        let _ = DestroyWindow(hwnd);
                    }
                    _ => (),
                }
                LRESULT(0)
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
                let hdc = HDC(w.0 as *mut c_void);
                let handled = LIB_STATE.with(|cell| {
                    let b = cell.borrow();
                    let st = b.as_ref()?;
                    SetTextColor(hdc, st.text);
                    SetBkColor(hdc, st.bg);
                    SetBkMode(hdc, TRANSPARENT);
                    Some(LRESULT(st.bg_brush.0 as isize))
                });
                handled.unwrap_or_else(|| DefWindowProcW(hwnd, msg, w, l))
            }
            WM_CTLCOLORLISTBOX => {
                let hdc = HDC(w.0 as *mut c_void);
                let handled = LIB_STATE.with(|cell| {
                    let b = cell.borrow();
                    let st = b.as_ref()?;
                    SetTextColor(hdc, st.text);
                    SetBkColor(hdc, st.panel);
                    Some(LRESULT(st.panel_brush.0 as isize))
                });
                handled.unwrap_or_else(|| DefWindowProcW(hwnd, msg, w, l))
            }
            WM_ERASEBKGND => {
                let hdc = HDC(w.0 as *mut c_void);
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                let erased = LIB_STATE.with(|cell| {
                    let b = cell.borrow();
                    let st = b.as_ref()?;
                    FillRect(hdc, &rc, st.bg_brush);
                    Some(())
                });
                if erased.is_some() {
                    LRESULT(1)
                } else {
                    DefWindowProcW(hwnd, msg, w, l)
                }
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                LIB_STATE.with(|cell| {
                    let b = cell.borrow();
                    let Some(st) = b.as_ref() else {
                        return;
                    };
                    let rect = RECT {
                        left: PREVIEW_X,
                        top: PREVIEW_Y,
                        right: PREVIEW_X + THUMB_WIDTH as i32,
                        bottom: PREVIEW_Y + THUMB_HEIGHT as i32,
                    };
                    if let Some(thumb) = &st.preview
                        && thumb.bgra.len() == (thumb.width as usize) * (thumb.height as usize) * 4
                    {
                        let bmi = BITMAPINFO {
                            bmiHeader: BITMAPINFOHEADER {
                                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                                biWidth: thumb.width as i32,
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
                            PREVIEW_X,
                            PREVIEW_Y,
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
                        let slot = CreateSolidBrush(if st.dark {
                            colorref(38, 38, 48)
                        } else {
                            colorref(225, 229, 238)
                        });
                        FillRect(hdc, &rect, slot);
                        let _ = DeleteObject(slot.into());
                        SetBkMode(hdc, TRANSPARENT);
                        SetTextColor(
                            hdc,
                            if st.dark {
                                colorref(168, 172, 184)
                            } else {
                                colorref(96, 102, 115)
                            },
                        );
                        let mut label: Vec<u16> = "Sin portada".encode_utf16().collect();
                        let mut tr = rect;
                        let _ = windows::Win32::Graphics::Gdi::DrawTextW(
                            hdc,
                            &mut label,
                            &mut tr,
                            windows::Win32::Graphics::Gdi::DT_CENTER
                                | windows::Win32::Graphics::Gdi::DT_VCENTER
                                | windows::Win32::Graphics::Gdi::DT_SINGLELINE,
                        );
                    }
                });
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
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
    let wide = HSTRING::from(text);
    // SAFETY: creates child control owned by the library window on this STA.
    let child = unsafe {
        CreateWindowExW(
            ex_style,
            class,
            &wide,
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
    // SAFETY: assigns font owned until WM_DESTROY.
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

/// Opens the local clip library window (or brings it to front if already open).
pub fn open_or_focus(dir: PathBuf, standalone: bool) -> Result<()> {
    let existing = LIB_STATE.with(|cell| cell.borrow().as_ref().map(|s| s.hwnd));
    if let Some(hwnd) = existing {
        LIB_STATE.with(|cell| {
            if let Some(st) = cell.borrow_mut().as_mut() {
                st.dir = dir;
            }
        });
        reload_list();
        // SAFETY: brings existing library window to foreground.
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }
        return Ok(());
    }

    let dark = crate::ui::detect_dark_mode();
    let (bg, panel, text) = if dark {
        (
            colorref(24, 24, 30),
            colorref(34, 34, 42),
            colorref(240, 240, 245),
        )
    } else {
        (
            colorref(244, 246, 250),
            colorref(255, 255, 255),
            colorref(24, 26, 32),
        )
    };
    // SAFETY: brushes freed in `destroy_state_resources`.
    let (bg_brush, panel_brush) = unsafe { (CreateSolidBrush(bg), CreateSolidBrush(panel)) };
    let font_title = create_font(-18, true);
    let font_body = create_font(-13, false);

    let class_name = w!("ClipAppLibraryWindow");
    let hinstance = unsafe { GetModuleHandleW(None)? };
    let wc = WNDCLASSW {
        lpfnWndProc: Some(lib_proc),
        lpszClassName: class_name,
        hInstance: hinstance.into(),
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW)? },
        hbrBackground: bg_brush,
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
    let hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            class_name,
            w!("ClipApp · Biblioteca de clips"),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            596,
            408,
            None,
            None,
            Some(wc.hInstance),
            None,
        )?
    };
    if dark {
        let dark_val: i32 = 1;
        // SAFETY: optional DWM dark title bar.
        let _ = unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&dark_val as *const i32).cast::<c_void>(),
                size_of::<i32>() as u32,
            )
        };
    }

    make_child(
        hwnd,
        w!("STATIC"),
        "Biblioteca local",
        WINDOW_STYLE(0),
        WINDOW_EX_STYLE(0),
        18,
        14,
        220,
        26,
        0,
        font_title,
    )?;
    let lbl_summary = make_child(
        hwnd,
        w!("STATIC"),
        "Cargando...",
        WINDOW_STYLE(0),
        WINDOW_EX_STYLE(0),
        250,
        20,
        310,
        20,
        0,
        font_body,
    )?;
    let list = make_child(
        hwnd,
        w!("LISTBOX"),
        "",
        WINDOW_STYLE((LBS_NOTIFY | LBS_NOINTEGRALHEIGHT) as u32 | WS_VSCROLL.0 | WS_TABSTOP.0),
        WS_EX_CLIENTEDGE,
        18,
        52,
        382,
        254,
        ID_LIST,
        font_body,
    )?;
    let lbl_name = make_child(
        hwnd,
        w!("STATIC"),
        "Sin clip seleccionado",
        WINDOW_STYLE(0x4000), // SS_ENDELLIPSIS
        WINDOW_EX_STYLE(0),
        PREVIEW_X,
        PREVIEW_Y + THUMB_HEIGHT as i32 + 12,
        152,
        20,
        0,
        font_body,
    )?;
    let lbl_size = make_child(
        hwnd,
        w!("STATIC"),
        "",
        WINDOW_STYLE(0),
        WINDOW_EX_STYLE(0),
        PREVIEW_X,
        PREVIEW_Y + THUMB_HEIGHT as i32 + 34,
        152,
        20,
        0,
        font_body,
    )?;

    // Action row
    make_child(
        hwnd,
        w!("BUTTON"),
        "Abrir clip",
        WINDOW_STYLE(BS_DEFPUSHBUTTON as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        18,
        322,
        98,
        30,
        ID_BTN_OPEN,
        font_body,
    )?;
    make_child(
        hwnd,
        w!("BUTTON"),
        "Abrir carpeta",
        WINDOW_STYLE(BS_PUSHBUTTON as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        124,
        322,
        106,
        30,
        ID_BTN_FOLDER,
        font_body,
    )?;
    make_child(
        hwnd,
        w!("BUTTON"),
        "Actualizar",
        WINDOW_STYLE(BS_PUSHBUTTON as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        238,
        322,
        96,
        30,
        ID_BTN_REFRESH,
        font_body,
    )?;
    make_child(
        hwnd,
        w!("BUTTON"),
        "Borrar",
        WINDOW_STYLE(BS_PUSHBUTTON as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        342,
        322,
        92,
        30,
        ID_BTN_DELETE,
        font_body,
    )?;
    make_child(
        hwnd,
        w!("BUTTON"),
        "Cerrar",
        WINDOW_STYLE(BS_PUSHBUTTON as u32 | WS_TABSTOP.0),
        WINDOW_EX_STYLE(0),
        466,
        322,
        94,
        30,
        ID_BTN_CLOSE,
        font_body,
    )?;

    LIB_STATE.with(|cell| {
        *cell.borrow_mut() = Some(LibState {
            hwnd,
            lbl_summary,
            lbl_name,
            lbl_size,
            list,
            dir,
            clips: Vec::new(),
            preview: None,
            dark,
            bg,
            panel,
            text,
            bg_brush,
            panel_brush,
            font_title,
            font_body,
            standalone,
        });
    });

    reload_list();
    // SAFETY: shows our newly constructed library window.
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
    }
    Ok(())
}

/// Refreshes the list only if the library window is currently open.
pub fn refresh_if_open(dir: PathBuf) {
    let open = LIB_STATE.with(|cell| {
        if let Some(st) = cell.borrow_mut().as_mut() {
            st.dir = dir;
            true
        } else {
            false
        }
    });
    if open {
        reload_list();
    }
}

/// Closes the library window cleanly when the main app exits.
pub fn close_if_open() {
    let hwnd = LIB_STATE.with(|cell| cell.borrow().as_ref().map(|s| s.hwnd));
    if let Some(h) = hwnd {
        // SAFETY: destroys our own child/secondary top-level window on teardown.
        unsafe {
            if IsWindow(Some(h)).as_bool() {
                let _ = DestroyWindow(h);
            }
        }
    }
    destroy_state_resources();
}

/// Runs the library window standalone until closed (`--library`).
pub fn run_standalone(dir: PathBuf) -> Result<()> {
    open_or_focus(dir, true)?;
    let mut msg = MSG::default();
    // SAFETY: standard STA message loop.
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}
