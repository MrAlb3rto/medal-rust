//! Temporary diagnostic controls. No capture work occurs on this STA.
use std::sync::mpsc;
use windows::{
    Graphics::Capture::{GraphicsCaptureItem, GraphicsCapturePicker},
    Win32::{
        Foundation::*,
        Graphics::Gdi::{COLOR_WINDOW, GetSysColorBrush},
        System::{
            LibraryLoader::GetModuleHandleW, WinRT::Graphics::Capture::IGraphicsCaptureItemInterop,
        },
        UI::{
            Input::KeyboardAndMouse::{HOT_KEY_MODIFIERS, RegisterHotKey, UnregisterHotKey},
            Shell::{
                IInitializeWithWindow, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE,
                NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW,
            },
            WindowsAndMessaging::*,
        },
    },
    core::{Error, Interface, PCWSTR, Result, factory, w},
};

const TRAY: u32 = WM_APP + 1;
const PICK_DONE: u32 = WM_APP + 2;
pub(crate) const SOURCE_CLOSED_MSG: u32 = WM_APP + 3;
pub(crate) const EXPORT_DONE_MSG: u32 = WM_APP + 4;
const TICK: usize = 1;
const ANIMATE: usize = 2;

/// Diagnostic only. No arbitrary HWND, title or executable can be supplied.
pub fn external_fixture() -> Result<(std::process::Child, GraphicsCaptureItem)> {
    use std::{
        io::{BufRead, BufReader},
        process::{Command, Stdio},
    };
    let exe = std::env::var_os("SystemRoot").ok_or_else(|| crate::fail("Falta SystemRoot"))?;
    let mut child = Command::new(
        std::path::PathBuf::from(exe).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"),
    )
    .args([
        "-NoProfile",
        "-NonInteractive",
        "-STA",
        "-WindowStyle",
        "Hidden",
        "-Command",
        include_str!("../../../scripts/window-fixture.ps1"),
    ])
    .stdout(Stdio::piped())
    .spawn()
    .map_err(|e| crate::fail(&e.to_string()))?;
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .map_err(|e| crate::fail(&e.to_string()))?;
    let handle = line
        .trim()
        .parse::<isize>()
        .map_err(|_| crate::fail("WinForms no entregó su ventana"))?;
    let hwnd = HWND(handle as _);
    let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    let mut pid = 0;
    // SAFETY: check the top-level window's owner against our live child before
    // constructing a capture item. No process enumeration or external input.
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid != child.id()
            || child
                .try_wait()
                .map_err(|e| crate::fail(&e.to_string()))?
                .is_some()
        {
            return Err(crate::fail("La ventana no pertenece a la prueba"));
        }
        Ok((child, interop.CreateForWindow(hwnd)?))
    }
}

/// Thread-safe handle slot used to wake the owner's STA message loop immediately
/// from WinRT callbacks (`PickSingleItemAsync` completion, `GraphicsCaptureItem::Closed`).
/// The slot is cleared on `Drop` before the owner window can be destroyed.
#[derive(Clone, Default)]
pub struct WakeOwner(std::sync::Arc<std::sync::Mutex<Option<isize>>>);

impl WakeOwner {
    pub(crate) fn from_hwnd(hwnd: HWND) -> Self {
        Self(std::sync::Arc::new(std::sync::Mutex::new(Some(
            hwnd.0 as isize,
        ))))
    }

    pub fn notify_closed(&self) {
        self.post(SOURCE_CLOSED_MSG);
    }

    pub fn notify_export_done(&self) {
        self.post(EXPORT_DONE_MSG);
    }

    fn notify_pick_done(&self) {
        self.post(PICK_DONE);
    }

    fn post(&self, msg: u32) {
        let Ok(guard) = self.0.lock() else {
            return;
        };
        if let Some(raw) = *guard {
            let hwnd = HWND(raw as *mut core::ffi::c_void);
            // SAFETY: while the slot holds Some(raw), the owner HWND is guaranteed alive
            // because `clear()` runs before `DestroyWindow`. PostMessageW is thread-safe.
            let _ = unsafe { PostMessageW(Some(hwnd), msg, WPARAM(0), LPARAM(0)) };
        }
    }

    pub fn clear(&self) {
        if let Ok(mut guard) = self.0.lock() {
            *guard = None;
        }
    }
}

pub struct WakeGuard(WakeOwner);

impl Drop for WakeGuard {
    fn drop(&mut self) {
        self.0.clear();
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Win32 supplies these arguments. Keep the owner alive until the
    // main loop has stopped the capture and removed the tray icon.
    unsafe {
        if msg == WM_CLOSE {
            PostQuitMessage(0);
            LRESULT(0)
        } else {
            DefWindowProcW(hwnd, msg, w, l)
        }
    }
}

pub enum Event {
    Tick,
    Animate,
    Toggle,
    ChangeSource,
    Save,
    Hotkey(i32),
    SourceClosed,
    PickDone,
    Exit,
    Other,
}

pub enum WindowMode {
    Inspect,
    Encode,
    Replay,
}

pub fn next(owner: &Window) -> Result<Event> {
    let mut msg = MSG::default();
    // SAFETY: dispatch only messages obtained for this thread from GetMessageW.
    unsafe {
        match GetMessageW(&mut msg, None, 0, 0).0 {
            -1 => return Err(Error::from_thread()),
            0 => return Ok(Event::Exit),
            _ => (),
        }
        if msg.hwnd == owner.0 {
            match (msg.message, msg.wParam.0, msg.lParam.0 as u32) {
                (WM_TIMER, TICK, _) => return Ok(Event::Tick),
                (WM_TIMER, ANIMATE, _) => return Ok(Event::Animate),
                (WM_HOTKEY, id, _) => return Ok(Event::Hotkey(id as i32)),
                (SOURCE_CLOSED_MSG, _, _) => return Ok(Event::SourceClosed),
                (PICK_DONE, _, _) => return Ok(Event::PickDone),
                (WM_KEYDOWN, 0x20, flags) if flags & (1 << 30) == 0 => return Ok(Event::Toggle),
                (WM_KEYDOWN, 0x4e, flags) if flags & (1 << 30) == 0 => {
                    return Ok(Event::ChangeSource);
                }
                (WM_KEYDOWN, 0x53 | 0x77, flags) if flags & (1 << 30) == 0 => {
                    return Ok(Event::Save);
                }
                (TRAY, _, WM_LBUTTONUP) => return Ok(Event::Toggle),
                (WM_KEYDOWN, 0x1b, _) | (TRAY, _, WM_RBUTTONUP) => return Ok(Event::Exit),
                _ => (),
            }
        }
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    Ok(Event::Other)
}

pub struct Window(HWND);

impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: only created and dropped on the owner thread. A test source
        // may have been closed manually via its own system menu.
        unsafe {
            if IsWindow(Some(self.0)).as_bool()
                && let Err(e) = DestroyWindow(self.0)
            {
                eprintln!("DestroyWindow: {e}");
            }
        }
    }
}

impl Window {
    pub fn owner(mode: WindowMode) -> Result<Self> {
        let banner = match mode {
            WindowMode::Inspect => {
                w!(
                    "Espacio: pausa / reanuda     Esc: salir\nMétricas en consola. No se guarda vídeo."
                )
            }
            WindowMode::Encode => w!(
                "MP4 local sin audio. Espacio: pausa / reanuda.\nEsc o X: finalizar y guardar. Espera la verificación en consola."
            ),
            WindowMode::Replay => w!(
                "Replay activo. Atajo global o S/F8: guardar clip.\nEspacio: pausa/reanuda · N: cambiar fuente · Esc: salir."
            ),
        };
        // SAFETY: class name is static, system cursor/brush are shared, callback
        // has Win32 ABI. Child is owned and destroyed by the top-level window.
        unsafe {
            let class = WNDCLASSW {
                lpfnWndProc: Some(procedure),
                lpszClassName: w!("ClipAppDiagnostic"),
                hInstance: GetModuleHandleW(None)?.into(),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                hbrBackground: GetSysColorBrush(COLOR_WINDOW),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return Err(Error::from_thread());
            }
            let owner = Self(CreateWindowExW(
                Default::default(),
                class.lpszClassName,
                w!("ClipApp · Diagnóstico WGC"),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                480,
                150,
                None,
                None,
                Some(class.hInstance),
                None,
            )?);
            CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                banner,
                WS_CHILD | WS_VISIBLE,
                16,
                16,
                430,
                58,
                Some(owner.0),
                None,
                None,
                None,
            )?;
            owner.timer(TICK, 1000)?;
            Ok(owner)
        }
    }

    fn timer(&self, id: usize, ms: u32) -> Result<()> {
        // SAFETY: timer is tied to this window and posts WM_TIMER, no callback.
        if unsafe { SetTimer(Some(self.0), id, ms, None) } == 0 {
            Err(Error::new(E_FAIL, "SetTimer falló"))
        } else {
            Ok(())
        }
    }

    pub fn wake_handle(&self) -> (WakeOwner, WakeGuard) {
        let wake = WakeOwner::from_hwnd(self.0);
        let guard = WakeGuard(wake.clone());
        (wake, guard)
    }

    pub fn pick(&self) -> Result<Option<GraphicsCaptureItem>> {
        let picker = GraphicsCapturePicker::new()?;
        let init: IInitializeWithWindow = picker.cast()?;
        // SAFETY: picker owner is a live top-level HWND on this STA.
        unsafe { init.Initialize(self.0)? };
        let request = picker.PickSingleItemAsync()?;
        let (tx, rx) = mpsc::sync_channel(1);
        let (wake, _guard) = self.wake_handle();
        request.when(move |result| {
            let _ = tx.try_send(result);
            wake.notify_pick_done();
        })?;
        loop {
            match rx.try_recv() {
                Ok(Ok(item)) => return Ok(Some(item)),
                Ok(Err(e)) if is_picker_cancelled(e.code()) => {
                    return Ok(None);
                }
                Ok(Err(e)) => return Err(e),
                Err(mpsc::TryRecvError::Disconnected) => {
                    return Err(Error::new(E_FAIL, "Selector desconectado"));
                }
                Err(mpsc::TryRecvError::Empty) => (),
            }
            // Pump the STA while the modal system picker is open. Completion wakes us
            // immediately via PICK_DONE posted by the callback above.
            if matches!(next(self)?, Event::Exit) {
                let _ = request.Cancel();
                return Ok(None);
            }
        }
    }

    pub fn test_source(&self) -> Result<(Self, GraphicsCaptureItem)> {
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        // SAFETY: this branch only uses the HWND just created here, never a
        // handle supplied by the caller or selected from another process.
        unsafe {
            let window = Self(CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!("ClipApp · Fuente sintética A"),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                80,
                80,
                640,
                360,
                None,
                None,
                None,
                None,
            )?);
            let item = interop.CreateForWindow(window.0)?;
            self.timer(ANIMATE, 33)?;
            Ok((window, item))
        }
    }

    pub fn animate(&self, odd: bool) -> Result<()> {
        let label = if odd {
            w!("ClipApp · Fuente sintética A")
        } else {
            w!("ClipApp · Fuente sintética B")
        };
        // SAFETY: static, NUL-terminated text for the owned test window.
        unsafe { SetWindowTextW(self.0, label) }
    }

    pub fn resize(&self) -> Result<()> {
        // SAFETY: owned test window, preserve position and stacking order.
        unsafe {
            SetWindowPos(
                self.0,
                None,
                0,
                0,
                800,
                450,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            )
        }
    }
}

const HRESULT_FROM_WIN32_CANCELLED: windows::core::HRESULT =
    windows::core::HRESULT::from_components(1, 7, ERROR_CANCELLED.0);

fn is_picker_cancelled(code: windows::core::HRESULT) -> bool {
    code == S_OK || code == E_ABORT || code == HRESULT_FROM_WIN32_CANCELLED
}

const HRESULT_HOTKEY_CONFLICT: windows::core::HRESULT =
    windows::core::HRESULT::from_components(1, 7, ERROR_HOTKEY_ALREADY_REGISTERED.0);

/// RAII guard for a Win32 global hotkey (`MOD_NOREPEAT` always enabled).
/// Always drops before the owner `Window` so `UnregisterHotKey` runs on a live HWND.
pub struct GlobalHotkey {
    hwnd: HWND,
    id: i32,
    spec: clip_core::hotkey::Hotkey,
}

impl GlobalHotkey {
    pub fn register(owner: &Window, id: i32, spec: clip_core::hotkey::Hotkey) -> Result<Self> {
        Self::register_hwnd(owner.0, id, spec)
    }

    pub(crate) fn register_hwnd(
        hwnd: HWND,
        id: i32,
        spec: clip_core::hotkey::Hotkey,
    ) -> Result<Self> {
        let flags = HOT_KEY_MODIFIERS(spec.modifiers.win32_flags());
        // SAFETY: `hwnd` is a live top-level HWND created on this STA thread.
        unsafe {
            RegisterHotKey(Some(hwnd), id, flags, spec.vk).map_err(|e| {
                if e.code() == HRESULT_HOTKEY_CONFLICT {
                    Error::new(
                        e.code(),
                        format!(
                            "El atajo '{spec}' ya está registrado por otra aplicación. Elige otro."
                        ),
                    )
                } else {
                    Error::new(e.code(), format!("No se pudo registrar '{spec}': {e}"))
                }
            })?;
        }
        Ok(Self { hwnd, id, spec })
    }

    pub fn spec(&self) -> clip_core::hotkey::Hotkey {
        self.spec
    }
}

impl Drop for GlobalHotkey {
    fn drop(&mut self) {
        // SAFETY: balances a successful `RegisterHotKey` on the owner thread.
        if let Err(e) = unsafe { UnregisterHotKey(Some(self.hwnd), self.id) } {
            eprintln!("UnregisterHotKey '{}': {e}", self.spec);
        }
    }
}

/// Verifies registration, duplicate-conflict detection, and clean unregistration
/// of a global hotkey without starting capture or encoding.
pub fn self_test_hotkey(spec: clip_core::hotkey::Hotkey) -> Result<()> {
    let owner = Window::owner(WindowMode::Inspect)?;
    let primary = GlobalHotkey::register(&owner, 1, spec)?;
    match GlobalHotkey::register(&owner, 2, spec) {
        Ok(_) => return Err(crate::fail("No se detectó el conflicto de atajo duplicado")),
        Err(e) if e.code() == HRESULT_HOTKEY_CONFLICT => {
            println!("Conflicto detectado correctamente: {e}");
        }
        Err(e) => return Err(e),
    }
    drop(primary);
    // Confirm the OS released the hotkey after Drop.
    let _reacquired = GlobalHotkey::register(&owner, 1, spec)?;
    println!("PASS: registro, detección de conflicto y liberación de '{spec}'.");
    Ok(())
}

pub struct Tray(NOTIFYICONDATAW);

impl Tray {
    pub fn new(owner: &Window) -> Result<Self> {
        let mut tray = Self(NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: owner.0,
            uID: 1,
            uCallbackMessage: TRAY,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            ..Default::default()
        });
        tray.update(clip_core::session::SessionState::Active, true)?;
        Ok(tray)
    }

    pub fn set_state(&mut self, state: clip_core::session::SessionState) -> Result<()> {
        self.update(state, false)
    }

    fn update(&mut self, state: clip_core::session::SessionState, initial: bool) -> Result<()> {
        use clip_core::session::SessionState;
        let (title, tip, icon): (PCWSTR, String, PCWSTR) = match state {
            SessionState::NoSource => (
                w!("ClipApp · Sin fuente"),
                "ClipApp · Sin fuente · Clic para elegir ventana · Derecho para salir".into(),
                IDI_WARNING,
            ),
            SessionState::Active => (
                w!("ClipApp · Captura activa"),
                "ClipApp · Captura activa · Clic para pausar · Derecho para salir".into(),
                IDI_APPLICATION,
            ),
            SessionState::Paused => (
                w!("ClipApp · Pausada"),
                "ClipApp · Pausada · Clic para reanudar · Derecho para salir".into(),
                IDI_WARNING,
            ),
            SessionState::SourceClosed => (
                w!("ClipApp · Fuente cerrada"),
                "ClipApp · Fuente cerrada · Clic para elegir otra · Derecho para salir".into(),
                IDI_WARNING,
            ),
            SessionState::Recovering {
                attempt,
                max_attempts,
            } => (
                w!("ClipApp · Recuperando"),
                format!(
                    "ClipApp · Recuperando GPU ({attempt}/{max_attempts}) · Derecho para salir"
                ),
                IDI_WARNING,
            ),
            SessionState::Error => (
                w!("ClipApp · Error"),
                "ClipApp · Error · Clic para elegir fuente · Derecho para salir".into(),
                IDI_ERROR,
            ),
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
        // SAFETY: shared system icon, initialized structure and live owner HWND.
        unsafe {
            SetWindowTextW(self.0.hWnd, title)?;
            self.0.hIcon = LoadIconW(None, icon)?;
            let op = if initial { NIM_ADD } else { NIM_MODIFY };
            if !Shell_NotifyIconW(op, &self.0).as_bool() {
                return Err(Error::new(E_FAIL, "Bandeja de Windows no disponible"));
            }
        }
        Ok(())
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        // SAFETY: delete only our own (HWND, uID) notification icon.
        if !unsafe { Shell_NotifyIconW(NIM_DELETE, &self.0) }.as_bool() {
            eprintln!("No se pudo retirar el icono de bandeja");
        }
    }
}
