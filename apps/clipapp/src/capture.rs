//! WGC runs on a dedicated MTA. Only notifications and counters cross threads.
use crate::Apartment;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError, SyncSender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows::{
    Foundation::TypedEventHandler,
    Graphics::{
        Capture::{
            Direct3D11CaptureFrame, Direct3D11CaptureFramePool as Pool, GraphicsCaptureItem,
        },
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Win32::{
        Foundation::{E_FAIL, HMODULE, S_OK},
        Graphics::{Direct3D::D3D_DRIVER_TYPE_HARDWARE, Direct3D11::*, Dxgi::IDXGIDevice},
        System::{
            Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
            WinRT::{
                Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
                RO_INIT_MULTITHREADED,
            },
        },
    },
    core::{Error, Interface, Result},
};

const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;
const BUFFERS: i32 = 2;

#[derive(Default, Debug, Clone, Copy)]
pub struct Stats {
    pub size: SizeInt32,
    pub frames: u64,
    pub frames_at_size: u64,
    pub discarded: u64,
    pub resizes: u64,
    pub last_pts: Option<i64>,
    pub regressions: u64,
    pub latency_samples: u64,
    latency_sum_ns: u128,
    pub max_latency: Duration,
    pub future_pts: u64,
    pub offset_sum: i128,
}

impl Stats {
    fn record(&mut self, pts: i64, acquired: i64) {
        self.frames += 1;
        self.frames_at_size += 1;
        if self.last_pts.replace(pts).is_some_and(|last| pts < last) {
            self.regressions += 1;
        }
        self.offset_sum += i128::from(acquired) - i128::from(pts);
        self.future_pts += u64::from(pts > acquired);
    }

    fn record_wake(&mut self, elapsed: Duration) {
        self.latency_sum_ns += elapsed.as_nanos();
        self.latency_samples += 1;
        self.max_latency = self.max_latency.max(elapsed);
    }

    pub fn mean_ms(self) -> Option<f64> {
        if self.latency_samples == 0 {
            return None;
        }
        Some(self.latency_sum_ns as f64 / self.latency_samples as f64 / 1_000_000.0)
    }
}

// Track closure across pauses, even when there is no session or frame pool.
pub struct Source {
    item: GraphicsCaptureItem,
    closed: Arc<AtomicBool>,
    token: i64,
}

impl Source {
    pub fn new(item: GraphicsCaptureItem) -> Result<Self> {
        let closed = Arc::new(AtomicBool::new(false));
        let flag = closed.clone();
        let token = item.Closed(&TypedEventHandler::new(move |_, _| {
            flag.store(true, Ordering::Release);
            Ok(())
        }))?;
        Ok(Self {
            item,
            closed,
            token,
        })
    }

    pub fn closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }
}

impl Drop for Source {
    fn drop(&mut self) {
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
}

pub struct Capture {
    state: Arc<Shared>,
    wake: SyncSender<Instant>,
    worker: Option<JoinHandle<Result<()>>>,
}

impl Capture {
    pub fn start(source: &Source) -> Result<Self> {
        if source.closed() {
            return Err(Error::new(E_FAIL, "Fuente cerrada"));
        }
        let item = source.item.clone();
        let state = Arc::new(Shared {
            closed: source.closed.clone(),
            ..Default::default()
        });
        let (wake, rx) = mpsc::sync_channel(1);
        let shared = state.clone();
        let tx = wake.clone();
        let worker = thread::Builder::new()
            .name("wgc".into())
            .spawn(move || {
                let _apartment = Apartment::new(RO_INIT_MULTITHREADED)?;
                run(item, &shared, tx, rx)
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
            let _ = self.wake.try_send(Instant::now());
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

fn device() -> Result<(ID3D11Device, IDirect3DDevice)> {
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

fn run(
    item: GraphicsCaptureItem,
    state: &Shared,
    tx: SyncSender<Instant>,
    rx: mpsc::Receiver<Instant>,
) -> Result<()> {
    let (native, device) = device()?;
    let mut frequency = 0;
    // SAFETY: valid mutable output, QPC frequency is constant on Windows 11.
    unsafe { QueryPerformanceFrequency(&mut frequency)? };
    let mut stats = Stats {
        size: item.Size()?,
        ..Stats::default()
    };
    if !valid(stats.size) {
        return Err(Error::new(E_FAIL, "Restaura la fuente antes de capturar"));
    }
    let pool = Pool::CreateFreeThreaded(&device, FORMAT, BUFFERS, stats.size)?;
    let session = pool.CreateCaptureSession(&item)?;
    state.publish(stats);
    let mut arrived = None;
    let result = (|| {
        arrived = Some(pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
            // Coalesce wakeups only. Never queue a surface or block WGC.
            let _ = tx.try_send(Instant::now());
            Ok(())
        }))?);
        if state.stop.load(Ordering::Acquire) || state.closed.load(Ordering::Acquire) {
            return Ok(());
        }
        session.StartCapture()?;
        while !state.stop.load(Ordering::Acquire) && !state.closed.load(Ordering::Acquire) {
            let notified = match rx.recv_timeout(Duration::from_secs(1)) {
                Ok(instant) => instant,
                Err(RecvTimeoutError::Timeout) => {
                    // SAFETY: native retains this device throughout the session.
                    unsafe { native.GetDeviceRemovedReason()? };
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(Error::new(E_FAIL, "Canal WGC cerrado"));
                }
            };
            // One wake can cover both buffers. Bound work even with a fast producer.
            for index in 0..BUFFERS {
                if state.stop.load(Ordering::Acquire) || state.closed.load(Ordering::Acquire) {
                    break;
                }
                let frame = match pool.TryGetNextFrame() {
                    Ok(frame) => frame,
                    // windows-core maps success + null COM result to Error::empty.
                    Err(e) if e.code() == S_OK => break,
                    Err(e) => return Err(e),
                };
                if index == 0 {
                    stats.record_wake(notified.elapsed());
                }
                let result = inspect(&frame, frequency, &mut stats);
                let close = frame.Close();
                drop(frame);
                let resize = result?;
                close?;
                if let Some(size) = resize {
                    pool.Recreate(&device, FORMAT, BUFFERS, size)?;
                    stats.size = size;
                    stats.frames_at_size = 0;
                    stats.resizes += 1;
                    break;
                }
            }
            state.publish(stats);
        }
        Ok(())
    })();
    // Capture has ended. Always deliver the exact final counters before join.
    *state.stats.lock().expect("stats lock") = stats;
    // Try all cleanup operations, including on partial subscription or startup failure.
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
    if let Some(token) = arrived {
        cleanup(pool.RemoveFrameArrived(token));
    }
    cleanup(session.Close());
    cleanup(pool.Close());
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
    frequency: i64,
    stats: &mut Stats,
) -> Result<Option<SizeInt32>> {
    let mut counter = 0;
    // SAFETY: writable stack slot. Measure dequeue time before texture inspection.
    unsafe { QueryPerformanceCounter(&mut counter)? };
    match classify(stats.size, frame.ContentSize()?) {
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
    // SAFETY: request the typed D3D texture IID, drop all references before Frame.Close.
    let _texture: ID3D11Texture2D = unsafe { access.GetInterface()? };
    stats.record(pts, qpc_ticks(counter, frequency));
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
        assert_eq!(stats.mean_ms(), None);
        stats.record(9_000, 19_000);
        stats.record(20_000, 50_000);
        assert_eq!(
            (stats.frames, stats.future_pts, stats.regressions),
            (3, 1, 1)
        );
        assert_eq!(stats.offset_sum, 39_999);
        stats.record_wake(Duration::from_millis(1));
        stats.record_wake(Duration::from_millis(3));
        assert_eq!(stats.mean_ms(), Some(2.0));
        assert_eq!(stats.max_latency, Duration::from_millis(3));
    }
}
