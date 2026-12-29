//! Windows 11 window discovery and opt-in source resolution.
//! Full executable paths are never printed or retained; only basenames are kept.
use crate::desktop::Window;
use clip_core::session::{
    MatchOutcome, WindowCandidate, is_capturable_window_filter, resolve_candidates,
};
use std::ffi::c_void;
use windows::{
    Graphics::Capture::GraphicsCaptureItem,
    Win32::{
        Foundation::{CloseHandle, HANDLE, HWND, LPARAM, RECT},
        Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO},
        System::{
            Threading::{
                OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                QueryFullProcessImageNameW,
            },
            WinRT::Graphics::Capture::IGraphicsCaptureItemInterop,
        },
        UI::WindowsAndMessaging::{
            EnumWindows, GW_OWNER, GWL_EXSTYLE, GetClassNameW, GetWindow, GetWindowLongPtrW,
            GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow,
            IsWindowVisible, WS_EX_TOOLWINDOW,
        },
    },
    core::{BOOL, PWSTR, Result, factory},
};

const MAX_WINDOWS: usize = 256;

struct ProcessHandle(HANDLE);

impl Drop for ProcessHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: owns the handle returned by a successful OpenProcess call.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

struct EnumCtx {
    self_pid: u32,
    candidates: Vec<WindowCandidate>,
}

fn read_exe_basename(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    // SAFETY: request minimal read-only query permission; no elevation or memory access.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let _guard = ProcessHandle(handle);
    let mut buf = [0u16; 512];
    let mut len = buf.len() as u32;
    // SAFETY: valid live process handle and writable UTF-16 stack buffer.
    unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .ok()?;
    }
    let full = String::from_utf16_lossy(&buf[..len as usize]);
    let base = full.rsplit(['\\', '/']).next()?.trim();
    if base.is_empty() {
        None
    } else {
        Some(base.to_owned())
    }
}

unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: `lparam` points to the live stack-allocated `EnumCtx` inside `list_windows`,
    // and `EnumWindows` invokes this callback synchronously on the same thread.
    let ctx = unsafe { &mut *(lparam.0 as *mut EnumCtx) };
    if ctx.candidates.len() >= MAX_WINDOWS {
        return BOOL(0);
    }

    // SAFETY: Win32 supplies `hwnd` during synchronous enumeration.
    let visible = unsafe { IsWindowVisible(hwnd).as_bool() };
    if !visible {
        return BOOL(1);
    }

    // SAFETY: query text length first to avoid touching empty-titled chrome windows.
    let title_len = unsafe { GetWindowTextLengthW(hwnd) };
    if title_len <= 0 {
        return BOOL(1);
    }

    let mut pid = 0u32;
    // SAFETY: valid HWND and writable stack `pid`.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    let is_self = pid == ctx.self_pid;

    // SAFETY: read owner handle and extended style flags.
    let has_owner = unsafe {
        GetWindow(hwnd, GW_OWNER)
            .ok()
            .is_some_and(|h| !h.0.is_null())
    };
    let ex_style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
    let is_tool = (ex_style & WS_EX_TOOLWINDOW.0) != 0;

    let mut class_buf = [0u16; 128];
    // SAFETY: writable stack buffer for class name.
    let class_len = unsafe { GetClassNameW(hwnd, &mut class_buf) } as usize;
    let class_name = String::from_utf16_lossy(&class_buf[..class_len]);

    let mut title_buf = [0u16; 256];
    // SAFETY: writable stack buffer for window title (truncated safely if longer than 255).
    let read_len = unsafe { GetWindowTextW(hwnd, &mut title_buf) } as usize;
    let title = String::from_utf16_lossy(&title_buf[..read_len]);

    if !is_capturable_window_filter(&title, &class_name, visible, has_owner, is_tool, is_self) {
        return BOOL(1);
    }

    // SAFETY: read minimized state of live enumerated window.
    let is_minimized = unsafe { IsIconic(hwnd).as_bool() };
    let exe_name = read_exe_basename(pid);
    ctx.candidates.push(WindowCandidate {
        id: hwnd.0 as usize as u64,
        title,
        exe_name,
        is_minimized,
    });
    BOOL(1)
}

/// Enumerates visible, unowned, non-tool top-level windows (excluding this process).
/// Bounded to `MAX_WINDOWS` (256) entries.
pub fn list_windows() -> Result<Vec<WindowCandidate>> {
    let mut ctx = EnumCtx {
        self_pid: std::process::id(),
        candidates: Vec::new(),
    };
    let ptr = (&mut ctx as *mut EnumCtx) as isize;
    // SAFETY: `ctx` outlives the synchronous `EnumWindows` call.
    let _ = unsafe { EnumWindows(Some(enum_proc), LPARAM(ptr)) };
    ctx.candidates.sort_by(|a, b| {
        a.is_minimized
            .cmp(&b.is_minimized)
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });
    Ok(ctx.candidates)
}

/// Prints capturable windows without starting any capture.
pub fn print_windows() -> Result<()> {
    let windows = list_windows()?;
    if windows.is_empty() {
        println!("No se encontraron ventanas capturables.");
        return Ok(());
    }
    println!("Ventanas capturables ({}):", windows.len());
    for (idx, w) in windows.iter().enumerate() {
        let exe = w.exe_name.as_deref().unwrap_or("(exe restringido)");
        let state = if w.is_minimized { " [minimizada]" } else { "" };
        println!("  [{idx:02}] {exe} · {}{state}", w.title);
    }
    Ok(())
}

/// Minimal metadata for a connected display monitor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorCandidate {
    pub id: u64,
    pub label: String,
    pub primary: bool,
    pub rect: (i32, i32, i32, i32), // (left, top, width, height)
}

unsafe extern "system" fn monitor_proc(
    hmon: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    // SAFETY: `lparam` points to the live stack-allocated Vec inside `list_monitors`.
    let out = unsafe { &mut *(lparam.0 as *mut Vec<MonitorCandidate>) };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: queries standard monitor rectangle and primary flag.
    if unsafe { GetMonitorInfoW(hmon, &mut info).as_bool() } {
        let w = (info.rcMonitor.right - info.rcMonitor.left).abs();
        let h = (info.rcMonitor.bottom - info.rcMonitor.top).abs();
        let primary = (info.dwFlags & 1) != 0; // MONITORINFOF_PRIMARY
        let idx = out.len() + 1;
        let label = if primary {
            format!("Pantalla {idx} · {w}×{h} (principal)")
        } else {
            format!("Pantalla {idx} · {w}×{h}")
        };
        out.push(MonitorCandidate {
            id: hmon.0 as usize as u64,
            label,
            primary,
            rect: (info.rcMonitor.left, info.rcMonitor.top, w, h),
        });
    }
    BOOL(1)
}

/// Enumerates connected display monitors (primary first).
pub fn list_monitors() -> Vec<MonitorCandidate> {
    let mut list: Vec<MonitorCandidate> = Vec::new();
    let ptr = (&mut list as *mut Vec<MonitorCandidate>) as isize;
    // SAFETY: `list` outlives the synchronous `EnumDisplayMonitors` call.
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(monitor_proc), LPARAM(ptr)) };
    list.sort_by_key(|m| !m.primary);
    list
}

/// Builds a WGC capture item for an already-enumerated HWND after verifying it is still alive.
pub fn create_item_for_window(hwnd_raw: u64) -> Result<GraphicsCaptureItem> {
    let hwnd = HWND(hwnd_raw as usize as *mut c_void);
    // SAFETY: check the handle is still a valid window before calling WinRT interop.
    if !unsafe { IsWindow(Some(hwnd)).as_bool() } {
        return Err(crate::fail(
            "La ventana detectada se cerró antes de capturar",
        ));
    }
    let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    // SAFETY: `hwnd` was enumerated from `EnumWindows` and verified live with `IsWindow`.
    unsafe { interop.CreateForWindow(hwnd) }
}

/// Builds a WGC capture item for an already-enumerated monitor handle.
pub fn create_item_for_monitor(hmon_raw: u64) -> Result<GraphicsCaptureItem> {
    let hmon = HMONITOR(hmon_raw as usize as *mut c_void);
    let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    // SAFETY: `hmon` was enumerated synchronously from `EnumDisplayMonitors`.
    unsafe { interop.CreateForMonitor(hmon) }
}

/// Resolves a capture source using opt-in matching if `hint` is provided.
/// Whenever zero or multiple windows match, opens the system picker so the user
/// chooses explicitly instead of guessing.
pub fn resolve_source(owner: &Window, hint: Option<&str>) -> Result<Option<GraphicsCaptureItem>> {
    let Some(raw_hint) = hint.map(str::trim).filter(|h| !h.is_empty()) else {
        return owner.pick();
    };
    let windows = list_windows()?;
    match resolve_candidates(&windows, Some(raw_hint)) {
        MatchOutcome::Unique(candidate) => {
            let exe = candidate.exe_name.as_deref().unwrap_or("(exe restringido)");
            let min = if candidate.is_minimized {
                " [minimizada]"
            } else {
                ""
            };
            println!(
                "Coincidencia única para '{raw_hint}': {exe} · {}{min}",
                candidate.title
            );
            match create_item_for_window(candidate.id) {
                Ok(item) => Ok(Some(item)),
                Err(e) => {
                    eprintln!(
                        "No se pudo abrir la ventana detectada ({e}). Abriendo selector manual."
                    );
                    owner.pick()
                }
            }
        }
        MatchOutcome::Ambiguous(matches) => {
            println!(
                "Selección ambigua para '{raw_hint}' ({} coincidencias). Elige explícitamente en el selector:",
                matches.len()
            );
            for (idx, w) in matches.iter().enumerate() {
                let exe = w.exe_name.as_deref().unwrap_or("(exe restringido)");
                let min = if w.is_minimized { " [minimizada]" } else { "" };
                println!("  [{idx:02}] {exe} · {}{min}", w.title);
            }
            owner.pick()
        }
        MatchOutcome::None => {
            println!("Sin coincidencias para '{raw_hint}'. Abriendo selector manual.");
            owner.pick()
        }
    }
}
