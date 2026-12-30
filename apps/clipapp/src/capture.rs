//! WGC runs on a dedicated MTA. The optional encoder receives owned GPU copies.
//!
//! Phase 02 integration boundary:
//!   Inside `inspect()`, `texture: ID3D11Texture2D` (BGRA8, verified via `GetDesc`)
//!   is live together with `content_size: SizeInt32`, `pts_100ns: i64`, and the owning
//!   `ID3D11Device`. The encoder protects the shared context
//!   and copies before Frame.Close. The WGC callback still only signals.
use crate::{
    Apartment,
    desktop::WakeOwner,
    encoder::{Config, Pipeline, ReplayHandle},
};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicI64, Ordering},
        mpsc::{self, RecvTimeoutError, SyncSender},
    },
    thread::{self, JoinHandle},
    time::Duration,
};
use windows::{
    Foundation::TypedEventHandler,
    Graphics::{
        Capture::{
            Direct3D11CaptureFrame, Direct3D11CaptureFramePool as Pool, GraphicsCaptureAccess,
            GraphicsCaptureAccessKind, GraphicsCaptureItem, GraphicsCaptureSession,
        },
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Security::Authorization::AppCapabilityAccess::AppCapabilityAccessStatus,
    Win32::{
        Foundation::{E_FAIL, HMODULE, S_OK},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::*,
            Dxgi::{
                Common::DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ERROR_DEVICE_HUNG,
                DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET,
                DXGI_ERROR_DRIVER_INTERNAL_ERROR, IDXGIDevice,
            },
        },
        System::{
            Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
            WinRT::{
                Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
                RO_INIT_MULTITHREADED,
            },
        },
    },
    core::{Error, HRESULT, Interface, Result},
};

const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;
const BUFFERS: i32 = 2;
const MAX_DEVICE_RESETS: u64 = clip_core::session::MAX_DEVICE_RESETS as u64;
const MINIMIZED_POLL: Duration = Duration::from_millis(250);
const HEALTH_POLL: Duration = Duration::from_secs(1);

#[derive(Default, Debug, Clone, Copy)]
pub struct Stats {
    pub encoder: Option<crate::encoder::Progress>,
    pub size: SizeInt32,
    pub tex_size: SizeInt32,
    pub frames: u64,
    pub frames_at_size: u64,
    pub discarded: u64,
    pub resizes: u64,
    pub format_mismatches: u64,
    pub device_resets: u64,
    pub recovering: bool,
    pub wake_spurious: u64,
    pub last_pts: Option<i64>,
    pub regressions: u64,
    pub latency_samples: u64,
    latency_sum_ticks: u128,
    pub max_latency_ticks: u64,
    pub future_pts: u64,
    pub offset_sum: i128,
    pub offset_min: Option<i64>,
    pub offset_max: Option<i64>,
    pub delta_pts_samples: u64,
    delta_pts_sum: i128,
    pub delta_pts_min: Option<i64>,
    pub delta_pts_max: Option<i64>,
}

impl Stats {
    fn record(&mut self, pts: i64, acquired_ticks: i64) {
        self.frames += 1;
        self.frames_at_size += 1;
        if let Some(last) = self.last_pts.replace(pts) {
            let delta = pts - last;
            if delta < 0 {
                self.regressions += 1;
            } else {
                self.delta_pts_samples += 1;
                self.delta_pts_sum += i128::from(delta);
                self.delta_pts_min = Some(self.delta_pts_min.map_or(delta, |m| m.min(delta)));
                self.delta_pts_max = Some(self.delta_pts_max.map_or(delta, |m| m.max(delta)));
            }
        }
        let offset = acquired_ticks - pts;
        self.offset_sum += i128::from(offset);
        self.offset_min = Some(self.offset_min.map_or(offset, |m| m.min(offset)));
        self.offset_max = Some(self.offset_max.map_or(offset, |m| m.max(offset)));
        self.future_pts += u64::from(pts > acquired_ticks);
    }

    fn record_wake_ticks(&mut self, elapsed_ticks: u64) {
        self.latency_sum_ticks += u128::from(elapsed_ticks);
        self.latency_samples += 1;
        self.max_latency_ticks = self.max_latency_ticks.max(elapsed_ticks);
    }

    pub fn mean_wake_ms(self) -> Option<f64> {
        if self.latency_samples == 0 {
            return None;
        }
        Some(self.latency_sum_ticks as f64 / self.latency_samples as f64 / 10_000.0)
    }

    pub fn max_wake_ms(self) -> f64 {
        self.max_latency_ticks as f64 / 10_000.0
    }

    pub fn mean_delta_pts_ms(self) -> Option<f64> {
        if self.delta_pts_samples == 0 {
            return None;
        }
        Some(self.delta_pts_sum as f64 / self.delta_pts_samples as f64 / 10_000.0)
    }
}

type WakeSlot = Arc<Mutex<Option<SyncSender<()>>>>;

// Track closure across pauses, even when there is no session or frame pool.
pub struct Source {
    item: GraphicsCaptureItem,
    closed: Arc<AtomicBool>,
    worker_wake: WakeSlot,
    token: i64,
}

impl Source {
    pub fn new(item: GraphicsCaptureItem, owner_wake: WakeOwner) -> Result<Self> {
        let closed = Arc::new(AtomicBool::new(false));
        let worker_wake: WakeSlot = Arc::new(Mutex::new(None));
        let flag = closed.clone();
        let wake_slot = worker_wake.clone();
        let token = item.Closed(&TypedEventHandler::new(move |_, _| {
            flag.store(true, Ordering::Release);
            if let Ok(guard) = wake_slot.lock()
                && let Some(tx) = guard.as_ref()
            {
                let _ = tx.try_send(());
            }
            owner_wake.notify_closed();
            Ok(())
        }))?;
        Ok(Self {
            item,
            closed,
            worker_wake,
            token,
        })
    }

    pub fn closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.worker_wake.lock() {
            *guard = None;
        }
        if let Err(e) = self.item.RemoveClosed(self.token) {
            eprintln!("RemoveClosed: {e}");
        }
    }
}

#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    closed: Arc<AtomicBool>,
    stats: Mutex<Stats>,
}

impl Shared {
    // A delayed reader may miss a snapshot, never stall frame acquisition.
    fn publish(&self, stats: Stats) {
        if let Ok(mut snapshot) = self.stats.try_lock() {
            *snapshot = stats;
        }
    }

    fn stopping(&self) -> bool {
        self.stop.load(Ordering::Acquire) || self.closed.load(Ordering::Acquire)
    }
}

struct WorkerWakeGuard(WakeSlot);

impl Drop for WorkerWakeGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.0.lock() {
            *guard = None;
        }
    }
}

pub struct Capture {
    state: Arc<Shared>,
    wake: SyncSender<()>,
    worker: Option<JoinHandle<Result<()>>>,
}

impl Capture {
    pub fn start(
        source: &Source,
        config: Option<Config>,
        replay: Option<ReplayHandle>,
    ) -> Result<Self> {
        if source.closed() {
            return Err(Error::new(E_FAIL, "Fuente cerrada"));
        }
        let item = source.item.clone();
        let state = Arc::new(Shared {
            closed: source.closed.clone(),
            ..Default::default()
        });
        let (wake, rx) = mpsc::sync_channel(1);
        // Register the wake sender before re-checking `closed` so no Closed event is missed.
        let wake_guard = {
            if let Ok(mut guard) = source.worker_wake.lock() {
                *guard = Some(wake.clone());
            }
            WorkerWakeGuard(source.worker_wake.clone())
        };
        if source.closed() {
            return Err(Error::new(E_FAIL, "Fuente cerrada"));
        }
        let shared = state.clone();
        let tx = wake.clone();
        let worker = thread::Builder::new()
            .name("wgc".into())
            .spawn(move || {
                let _wake_guard = wake_guard;
                let _apartment = Apartment::new(RO_INIT_MULTITHREADED)?;
                run(item, &shared, tx, rx, config, replay)
            })
            .map_err(|e| Error::new(E_FAIL, e.to_string()))?;
        Ok(Self {
            state,
            wake,
            worker: Some(worker),
        })
    }

    pub fn stats(&self) -> Stats {
        *self.state.stats.lock().expect("stats lock")
    }

    pub fn finished(&self) -> bool {
        self.worker.as_ref().is_none_or(JoinHandle::is_finished)
    }

    fn join(&mut self) -> Result<()> {
        if let Some(worker) = self.worker.take() {
            self.state.stop.store(true, Ordering::Release);
            // Full means another wakeup is already pending. Disconnected means exit.
            let _ = self.wake.try_send(());
            worker
                .join()
                .map_err(|_| Error::new(E_FAIL, "Pánico del hilo WGC"))??;
        }
        Ok(())
    }

    pub fn stop(mut self) -> Result<Stats> {
        self.join()?;
        Ok(self.stats())
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        if let Err(e) = self.join() {
            eprintln!("Error al detener WGC: {e}");
        }
    }
}

pub(crate) fn device() -> Result<(ID3D11Device, IDirect3DDevice)> {
    let mut device = None;
    // SAFETY: default hardware adapter, no software module, valid output slot.
    // Leave D3D11 multithreading enabled for WGC. No immediate context needed.
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )?;
    }
    let device = device.ok_or_else(|| Error::new(E_FAIL, "D3D11 sin dispositivo"))?;
    let dxgi: IDXGIDevice = device.cast()?;
    // SAFETY: DXGI interface belongs to the live D3D11 device above.
    let wrapper = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi)? }.cast()?;
    Ok((device, wrapper))
}

fn is_device_lost(code: HRESULT) -> bool {
    matches!(
        code,
        DXGI_ERROR_DEVICE_REMOVED
            | DXGI_ERROR_DEVICE_RESET
            | DXGI_ERROR_DEVICE_HUNG
            | DXGI_ERROR_DRIVER_INTERNAL_ERROR
    )
}

fn check_device_reason(native: &ID3D11Device, err: Error) -> Error {
    // SAFETY: native retains this device throughout the session.
    match unsafe { native.GetDeviceRemovedReason() } {
        Ok(()) => err,
        Err(reason) => reason,
    }
}

fn qpc_now() -> i64 {
    let mut counter = 0;
    // SAFETY: writable stack slot. QPC always succeeds on Windows 11.
    let _ = unsafe { QueryPerformanceCounter(&mut counter) };
    counter
}

fn wait_for_valid_size(
    item: &GraphicsCaptureItem,
    state: &Shared,
    rx: &mpsc::Receiver<()>,
) -> Result<Option<SizeInt32>> {
    loop {
        if state.stopping() {
            return Ok(None);
        }
        let size = item.Size()?;
        if valid(size) {
            return Ok(Some(size));
        }
        match rx.recv_timeout(MINIMIZED_POLL) {
            Ok(()) | Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => {
                return Err(Error::new(E_FAIL, "Canal WGC cerrado"));
            }
        }
    }
}

fn reset_backoff(attempt: u64) -> Duration {
    Duration::from_millis(clip_core::session::recovery_backoff_ms(attempt as u32))
}

fn run(
    item: GraphicsCaptureItem,
    state: &Shared,
    tx: SyncSender<()>,
    rx: mpsc::Receiver<()>,
    config: Option<Config>,
    replay: Option<ReplayHandle>,
) -> Result<()> {
    let mut frequency = 0;
    // SAFETY: valid mutable output, QPC frequency is constant on Windows 11.
    unsafe { QueryPerformanceFrequency(&mut frequency)? };
    if frequency <= 0 {
        return Err(Error::new(E_FAIL, "Frecuencia QPC no válida"));
    }
    let mut stats = Stats::default();
    loop {
        let encode = config.map(|c| (c, replay.clone()));
        let session_result = run_session(&item, state, frequency, &tx, &rx, &mut stats, encode);
        // Always deliver the exact latest counters after each session attempt.
        *state.stats.lock().expect("stats lock") = stats;
        match session_result {
            Ok(()) => return Ok(()),
            Err(e) if state.stopping() && config.is_none() => {
                eprintln!("Cierre concurrente WGC ignorado: {e}");
                return Ok(());
            }
            Err(e)
                if !state.stopping()
                    && is_device_lost(e.code())
                    && clip_core::session::should_retry_recovery(
                        stats.device_resets as u32,
                        clip_core::session::MAX_DEVICE_RESETS,
                    ) =>
            {
                stats.device_resets += 1;
                stats.recovering = true;
                eprintln!(
                    "Dispositivo gráfico perdido ({e}). Reintento {}/{MAX_DEVICE_RESETS}...",
                    stats.device_resets
                );
                state.publish(stats);
                match rx.recv_timeout(reset_backoff(stats.device_resets)) {
                    Ok(()) | Err(RecvTimeoutError::Timeout) => continue,
                    Err(RecvTimeoutError::Disconnected) => {
                        return Err(Error::new(E_FAIL, "Canal WGC cerrado"));
                    }
                }
            }
            Err(e) => return Err(e),
        }
    }
}

fn try_disable_capture_border(session: &GraphicsCaptureSession) {
    // Request the official Windows 11 borderless capture capability.
    // On desktop apps this honors the user's "Screenshot borders" OS privacy setting;
    // if denied or unsupported, capture continues normally with the OS border.
    let allowed = GraphicsCaptureAccess::RequestAccessAsync(GraphicsCaptureAccessKind::Borderless)
        .and_then(|op| op.join())
        .map(|status| status == AppCapabilityAccessStatus::Allowed)
        .unwrap_or(false);
    if allowed {
        if let Err(e) = session.SetIsBorderRequired(false) {
            eprintln!("WGC SetIsBorderRequired(false): {e}");
        }
    } else {
        eprintln!(
            "WGC sin permiso para ocultar borde (revisar Privacidad > Bordes de captura en Windows 11)."
        );
    }
}

fn run_session(
    item: &GraphicsCaptureItem,
    state: &Shared,
    frequency: i64,
    tx: &SyncSender<()>,
    rx: &mpsc::Receiver<()>,
    stats: &mut Stats,
    encode: Option<(Config, Option<ReplayHandle>)>,
) -> Result<()> {
    let Some(initial_size) = wait_for_valid_size(item, state, rx)? else {
        return Ok(());
    };
    stats.size = initial_size;
    stats.frames_at_size = 0;
    let (native, device) = device()?;
    let mut encoder = encode
        .map(|(c, replay)| Pipeline::start(&native, c, replay))
        .transpose()?;
    let pool = Pool::CreateFreeThreaded(&device, FORMAT, BUFFERS, stats.size)?;
    let session = pool.CreateCaptureSession(item)?;
    try_disable_capture_border(&session);
    stats.recovering = false;
    state.publish(*stats);
    let mut arrived = None;
    let tx_cb = tx.clone();
    let wake_qpc = Arc::new(AtomicI64::new(0));
    let wake_cb = wake_qpc.clone();
    let result = (|| {
        arrived = Some(pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
            // Coalesce wakeups only. Record the arrival QPC atomically without
            // overwriting an older unread timestamp if the queue was already armed.
            // Never queue a surface or block WGC.
            let _ = wake_cb.compare_exchange(0, qpc_now(), Ordering::AcqRel, Ordering::Acquire);
            let _ = tx_cb.try_send(());
            Ok(())
        }))?);
        if state.stopping() {
            return Ok(());
        }
        session.StartCapture()?;
        while !state.stopping() {
            if let Some(pipe) = encoder.as_mut() {
                pipe.check().map_err(|e| check_device_reason(&native, e))?;
                if let Some(progress) = pipe.snapshot() {
                    stats.encoder = Some(progress);
                    state.publish(*stats);
                }
            }
            match rx.recv_timeout(HEALTH_POLL) {
                Ok(()) => (),
                Err(RecvTimeoutError::Timeout) => {
                    // SAFETY: native retains this device throughout the session.
                    unsafe { native.GetDeviceRemovedReason()? };
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(Error::new(E_FAIL, "Canal WGC cerrado"));
                }
            }
            let wake_counter = wake_qpc.swap(0, Ordering::AcqRel);
            let mut got_any = false;
            // One wake can cover both buffers. Bound work even with a fast producer.
            for index in 0..BUFFERS {
                if state.stopping() {
                    break;
                }
                let frame = match pool.TryGetNextFrame() {
                    Ok(frame) => frame,
                    // windows-core maps success + null COM result to Error::empty.
                    Err(e) if e.code() == S_OK => break,
                    Err(e) => return Err(check_device_reason(&native, e)),
                };
                got_any = true;
                let acquired_counter = qpc_now();
                if index == 0 && wake_counter > 0 && acquired_counter >= wake_counter {
                    let elapsed_ticks =
                        qpc_ticks(acquired_counter - wake_counter, frequency).max(0) as u64;
                    stats.record_wake_ticks(elapsed_ticks);
                }
                let result = inspect(&frame, acquired_counter, frequency, stats, encoder.as_mut());
                let close = frame.Close();
                drop(frame);
                let resize = result.map_err(|e| check_device_reason(&native, e))?;
                close.map_err(|e| check_device_reason(&native, e))?;
                if let Some(size) = resize {
                    pool.Recreate(&device, FORMAT, BUFFERS, size)
                        .map_err(|e| check_device_reason(&native, e))?;
                    stats.size = size;
                    stats.frames_at_size = 0;
                    stats.resizes += 1;
                    break;
                }
            }
            if !got_any && !state.stopping() {
                stats.wake_spurious += 1;
            }
            state.publish(*stats);
        }
        Ok(())
    })();
    // Try all cleanup operations, including on partial subscription or startup failure.
    // Close the session before unregistering the handler so no new frames arrive.
    let mut outcome = result;
    let mut cleanup = |step: Result<()>| {
        if let Err(e) = step {
            if outcome.is_ok() {
                outcome = Err(e);
            } else {
                eprintln!("Cierre WGC: {e}");
            }
        }
    };
    cleanup(session.Close());
    if let Some(token) = arrived {
        cleanup(pool.RemoveFrameArrived(token));
    }
    cleanup(pool.Close());
    if let Some(pipe) = encoder {
        cleanup(pipe.finish().map_err(|e| check_device_reason(&native, e)));
    }
    cleanup(device.Close());
    outcome
}

fn valid(size: SizeInt32) -> bool {
    size.Width > 0 && size.Height > 0
}

fn classify(current: SizeInt32, actual: SizeInt32) -> Action {
    if !valid(actual) {
        Action::Skip
    } else if current != actual {
        Action::Resize(actual)
    } else {
        Action::Use
    }
}

#[derive(Debug, PartialEq)]
enum Action {
    Skip,
    Resize(SizeInt32),
    Use,
}

fn qpc_ticks(counter: i64, frequency: i64) -> i64 {
    (i128::from(counter) * 10_000_000 / i128::from(frequency)) as i64
}

fn inspect(
    frame: &Direct3D11CaptureFrame,
    acquired_counter: i64,
    frequency: i64,
    stats: &mut Stats,
    encoder: Option<&mut Pipeline>,
) -> Result<Option<SizeInt32>> {
    let content = frame.ContentSize()?;
    match classify(stats.size, content) {
        Action::Use => (),
        action => {
            stats.discarded += 1;
            return Ok(if let Action::Resize(size) = action {
                Some(size)
            } else {
                None
            });
        }
    }
    let pts = frame.SystemRelativeTime()?.duration;
    let surface = frame.Surface()?;
    let access: IDirect3DDxgiInterfaceAccess = surface.cast()?;
    // SAFETY: request the typed D3D texture IID, read its descriptor on the stack,
    // and drop all COM/WinRT references before Frame.Close.
    let texture: ID3D11Texture2D = unsafe { access.GetInterface()? };
    let mut desc = D3D11_TEXTURE2D_DESC::default();
    // SAFETY: `texture` is a valid live ID3D11Texture2D and `desc` is writable stack storage.
    unsafe { texture.GetDesc(&mut desc) };
    stats.tex_size = SizeInt32 {
        Width: desc.Width as i32,
        Height: desc.Height as i32,
    };
    let size_ok = desc.Width >= content.Width as u32 && desc.Height >= content.Height as u32;
    if desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM || !size_ok {
        stats.format_mismatches += 1;
    } else if let Some(pipe) = encoder {
        pipe.push(&texture, (content.Width as u32, content.Height as u32), pts)?;
    }
    drop(texture);
    drop(access);
    drop(surface);
    stats.record(pts, qpc_ticks(acquired_counter, frequency));
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    const SIZE: SizeInt32 = SizeInt32 {
        Width: 640,
        Height: 480,
    };

    #[test]
    fn delayed_reader_only_skips_intermediate_stats() {
        let state = Shared::default();
        let reader = state.stats.lock().unwrap();
        let mut stats = Stats::default();
        stats.record(1, 2);
        state.publish(stats);
        assert_eq!(reader.frames, 0);
        drop(reader);
        stats.record(2, 3);
        state.publish(stats);
        assert_eq!(state.stats.lock().unwrap().frames, 2);
    }

    #[test]
    fn stable_size_reuses_pool() {
        assert_eq!(classify(SIZE, SIZE), Action::Use);
    }

    #[test]
    fn minimize_does_not_create_empty_pool() {
        for width in [-1, 0] {
            assert_eq!(
                classify(
                    SIZE,
                    SizeInt32 {
                        Width: width,
                        ..SIZE
                    }
                ),
                Action::Skip
            );
        }
        assert_eq!(
            classify(SIZE, SizeInt32 { Height: 0, ..SIZE }),
            Action::Skip
        );
    }

    #[test]
    fn shrink_and_grow_discard_transition() {
        for width in [320, 1280] {
            let next = SizeInt32 {
                Width: width,
                ..SIZE
            };
            assert_eq!(classify(SIZE, next), Action::Resize(next));
            assert_eq!(classify(next, next), Action::Use);
        }
    }

    #[test]
    fn qpc_uses_wide_intermediate() {
        assert_eq!(qpc_ticks(4_000_000_000_000, 20_000_000), 2_000_000_000_000);
    }

    #[test]
    fn future_pts_do_not_bias_wake_latency() {
        let mut stats = Stats::default();
        stats.record(10_000, 9_999);
        assert_eq!(stats.mean_wake_ms(), None);
        stats.record(9_000, 19_000);
        stats.record(20_000, 50_000);
        assert_eq!(
            (stats.frames, stats.future_pts, stats.regressions),
            (3, 1, 1)
        );
        assert_eq!(stats.offset_sum, 39_999);
        assert_eq!(
            (stats.offset_min, stats.offset_max),
            (Some(-1), Some(30_000))
        );
        assert_eq!(
            (
                stats.delta_pts_samples,
                stats.delta_pts_min,
                stats.delta_pts_max
            ),
            (1, Some(11_000), Some(11_000))
        );
        stats.record_wake_ticks(10_000);
        stats.record_wake_ticks(30_000);
        assert_eq!(stats.mean_wake_ms(), Some(2.0));
        assert_eq!(stats.max_wake_ms(), 3.0);
    }

    #[test]
    fn device_lost_codes_are_classified() {
        assert!(is_device_lost(DXGI_ERROR_DEVICE_REMOVED));
        assert!(is_device_lost(DXGI_ERROR_DEVICE_RESET));
        assert!(is_device_lost(DXGI_ERROR_DEVICE_HUNG));
        assert!(is_device_lost(DXGI_ERROR_DRIVER_INTERNAL_ERROR));
        assert!(!is_device_lost(S_OK));
        assert!(!is_device_lost(E_FAIL));
    }
}
