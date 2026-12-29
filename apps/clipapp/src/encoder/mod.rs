//! Media Foundation hardware discovery and encoder diagnostics.
use crate::fail;
use windows::{
    Win32::{Media::MediaFoundation::*, System::Com::CoTaskMemFree},
    core::{GUID, Result},
};

pub struct Runtime;
impl Runtime {
    pub fn new() -> Result<Self> {
        // SAFETY: the caller initialized COM. All MF objects drop before Runtime.
        unsafe {
            MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
        }
        Ok(Self)
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        // SAFETY: balances MFStartup outside of the MF work queues.
        if let Err(e) = unsafe { MFShutdown() } {
            eprintln!("MFShutdown: {e}");
        }
    }
}

fn candidates() -> Result<Vec<IMFActivate>> {
    let output = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: MFVideoFormat_H264,
    };
    let mut raw = std::ptr::null_mut();
    let mut count = 0;
    // SAFETY: MF allocates count interface slots with CoTaskMemAlloc. Move each
    // owned reference out once, free the array even for an empty enumeration.
    unsafe {
        MFTEnumEx(
            MFT_CATEGORY_VIDEO_ENCODER,
            MFT_ENUM_FLAG_HARDWARE,
            None,
            Some(&output),
            &mut raw,
            &mut count,
        )?;
        let mut items = Vec::with_capacity(count as usize);
        for i in 0..count as usize {
            if let Some(item) = raw.add(i).read() {
                items.push(item);
            }
        }
        CoTaskMemFree(Some(raw.cast()));
        if items.is_empty() {
            return Err(fail(
                "Media Foundation no encontró ningún encoder H.264 hardware. Comprueba el driver y Windows Media Feature Pack.",
            ));
        }
        Ok(items)
    }
}

fn name(item: &IMFActivate) -> Result<String> {
    // SAFETY: reserve the NUL in addition to the reported UTF-16 length.
    unsafe {
        let n = item.GetStringLength(&MFT_FRIENDLY_NAME_Attribute)? as usize;
        let mut text = vec![0; n + 1];
        item.GetString(&MFT_FRIENDLY_NAME_Attribute, &mut text, None)?;
        Ok(String::from_utf16_lossy(&text[..n]))
    }
}

pub fn list() -> Result<()> {
    for item in candidates()? {
        // SAFETY: attributes read from this activation, no transform started.
        unsafe {
            let clsid: GUID = item.GetGUID(&MFT_TRANSFORM_CLSID_Attribute)?;
            println!(
                "H.264 hardware: {} · {:?} · LUID={:?}",
                name(&item)?,
                clsid,
                item.GetUINT64(&MFT_ENUM_ADAPTER_LUID).ok()
            );
        }
    }
    Ok(())
}

mod gpu;
mod mp4;
mod replay;
mod thumb;
mod transform;
pub(crate) use mp4::check_output;
pub use replay::{ExportSummary, ReplayExporter, ReplayHandle};
pub use thumb::{Thumbnail, extract_thumbnail, extract_thumbnail_sized};

use crate::Apartment;
use std::sync::{Arc, Mutex};
use std::{
    sync::mpsc::{self, Receiver, SyncSender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows::Win32::{Graphics::Direct3D11::*, System::WinRT::RO_INIT_MULTITHREADED};

const MAX_SECONDS: u32 = 3600;
const QUEUE_DEPTH: usize = 4;
const TICKS: i64 = 10_000_000;
#[derive(Clone, Copy, Debug)]
pub struct Config {
    width: u32,
    height: u32,
    fps: u32,
    bitrate: u32,
    gop: u32,
    pub seconds: u32,
}

impl Config {
    pub fn parse(args: &[std::ffi::OsString]) -> Result<Self> {
        let arg = |i: usize, default: &str| {
            args.get(i)
                .map_or_else(|| default.to_owned(), |s| s.to_string_lossy().into_owned())
        };
        let (width, height, fps) = match arg(0, "1080p60").as_str() {
            "720p30" => (1280, 720, 30),
            "720p60" => (1280, 720, 60),
            "1080p30" => (1920, 1080, 30),
            "1080p60" => (1920, 1080, 60),
            _ => return Err(fail("Preset no válido")),
        };
        let number = |i, default, limit| {
            arg(i, default)
                .parse::<u32>()
                .ok()
                .filter(|n| (1..=limit).contains(n))
                .ok_or_else(|| fail("Usa Mbps 1-100, GOP 1-10 s y duración 1-3600 s (enteros)"))
        };
        if args.len() > 4 {
            return Err(fail("Demasiados argumentos"));
        }
        Ok(Self {
            width,
            height,
            fps,
            bitrate: number(1, "15", 100)? * 1_000_000,
            gop: number(2, "2", 10)? * fps,
            seconds: number(3, "6", MAX_SECONDS)?,
        })
    }
    fn period(self) -> i64 {
        TICKS / i64::from(self.fps)
    }
    pub fn fps(self) -> u32 {
        self.fps
    }
}

#[derive(Default)]
struct Timeline {
    origin: Option<i64>,
    last: Option<i64>,
    slot: i64,
}
impl Timeline {
    fn take(&mut self, pts: i64, fps: u32) -> Option<i64> {
        if pts < 0 {
            return None;
        }
        let offset = pts.checked_sub(*self.origin.get_or_insert(pts))?;
        let slot = ((i128::from(offset) * i128::from(fps) + i128::from(TICKS) / 20)
            / i128::from(TICKS)) as i64;
        if self
            .last
            .is_some_and(|last| offset <= last || slot <= self.slot)
        {
            return None;
        }
        self.slot = slot;
        self.last = Some(offset);
        Some(offset)
    }
}

pub(super) struct Nv12Slot {
    pub id: usize,
    pub texture: ID3D11Texture2D,
}

struct Frame {
    slot_id: usize,
    pts: i64,
    arrival: Instant,
    offline: bool,
}
enum Message {
    Frame(Frame),
    Event(Result<u32>),
    End,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Progress {
    received: u64,
    rate_drop: u64,
    busy_drop: u64,
    stale: u64,
    encoded: u64,
    total: Duration,
    mft: Duration,
    elapsed: Duration,
}
impl Progress {
    pub fn print(self) {
        let seconds = self.elapsed.as_secs_f64().max(1e-6);
        let ms = 1000. / self.encoded.max(1) as f64;
        println!(
            "H264 t={seconds:.2}s entrada={} salida={} fps_in={:.2} fps_out={:.2} descartes_cadencia={} descartes_cola={} descartes_obsoletos={} latencia_media_ms={:.3} mft_media_ms={:.3}",
            self.received,
            self.encoded,
            self.received as f64 / seconds,
            self.encoded as f64 / seconds,
            self.rate_drop,
            self.busy_drop,
            self.stale,
            self.total.as_secs_f64() * ms,
            self.mft.as_secs_f64() * ms
        );
    }
}

trait Backend {
    fn run(
        &mut self,
        rx: Receiver<Message>,
        free_tx: SyncSender<Nv12Slot>,
        progress: Arc<Mutex<Progress>>,
        ready: SyncSender<()>,
        replay: Option<replay::ReplayHandle>,
    ) -> Result<()>;
}

pub struct Pipeline {
    config: Config,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    free_rx: Receiver<Nv12Slot>,
    converter: Option<gpu::Converter>,
    send: SyncSender<Message>,
    worker: Option<JoinHandle<Result<()>>>,
    progress: Arc<Mutex<Progress>>,
    replay_origin: Option<ReplayHandle>,
    timeline: Timeline,
    received: u64,
    rate_drop: u64,
    busy_drop: u64,
    convert_time: Duration,
    began: Instant,
}

impl Pipeline {
    pub fn start(
        device: &ID3D11Device,
        config: Config,
        replay: Option<ReplayHandle>,
    ) -> Result<Self> {
        let context = gpu::protect(device)?;
        // Bounded queue: at most QUEUE_DEPTH pre-converted NV12 frames,
        // one outstanding MF event and one end marker.
        let (free_tx, free_rx) = mpsc::sync_channel(QUEUE_DEPTH);
        let (send, rx) = mpsc::sync_channel(QUEUE_DEPTH + 2);
        let dev = device.clone();
        let notify = send.clone();
        let (ready, started) = mpsc::sync_channel(1);
        let progress = Arc::new(Mutex::new(Progress::default()));
        let snapshot = progress.clone();
        let replay_origin = replay.clone();
        let worker = thread::Builder::new()
            .name("mf-h264".into())
            .spawn(move || {
                let _apt = Apartment::new(RO_INIT_MULTITHREADED)?;
                let mut backend = transform::Hardware::open(dev, config, notify)?;
                backend.run(rx, free_tx, snapshot, ready, replay)
            })
            .map_err(|e| fail(&e.to_string()))?;
        if started.recv().is_err() {
            return Err(worker
                .join()
                .map_err(|_| fail("Pánico al iniciar MFT"))?
                .err()
                .unwrap_or_else(|| fail("MFT no arrancó")));
        }
        Ok(Self {
            config,
            device: device.clone(),
            context,
            free_rx,
            converter: None,
            send,
            worker: Some(worker),
            progress,
            replay_origin,
            timeline: Timeline::default(),
            received: 0,
            rate_drop: 0,
            busy_drop: 0,
            convert_time: Duration::ZERO,
            began: Instant::now(),
        })
    }

    pub fn snapshot(&self) -> Option<Progress> {
        let output = *self.progress.try_lock().ok()?;
        Some(Progress {
            received: self.received,
            rate_drop: self.rate_drop,
            busy_drop: self.busy_drop,
            elapsed: self.began.elapsed(),
            ..output
        })
    }

    pub fn check(&mut self) -> Result<()> {
        if self.worker.as_ref().is_some_and(JoinHandle::is_finished) {
            self.join()?;
            return Err(fail("El encoder se detuvo antes de finalizar"));
        }
        Ok(())
    }

    pub fn push(&mut self, src: &ID3D11Texture2D, size: (u32, u32), pts: i64) -> Result<()> {
        self.enqueue(src, size, pts, false)
    }

    fn take_slot(&self, fixture: bool) -> Result<Option<Nv12Slot>> {
        if fixture {
            self.free_rx
                .recv_timeout(Duration::from_secs(5))
                .map(Some)
                .map_err(|_| fail("Timeout del generador de prueba"))
        } else {
            match self.free_rx.try_recv() {
                Ok(slot) => Ok(Some(slot)),
                Err(mpsc::TryRecvError::Empty) => Ok(None),
                Err(mpsc::TryRecvError::Disconnected) => Err(fail("Encoder desconectado")),
            }
        }
    }

    fn enqueue(
        &mut self,
        src: &ID3D11Texture2D,
        size: (u32, u32),
        pts: i64,
        fixture: bool,
    ) -> Result<()> {
        self.check()?;
        self.received += 1;
        let raw_pts = pts;
        let Some(pts) = self.timeline.take(raw_pts, self.config.fps) else {
            self.rate_drop += 1;
            return Ok(());
        };
        if pts == 0
            && let Some(handle) = &self.replay_origin
        {
            handle.set_origin_qpc(raw_pts);
        }
        if pts >= i64::from(self.config.seconds) * TICKS {
            self.rate_drop += 1;
            return Ok(());
        }

        let Some(slot) = self.take_slot(fixture).or_else(|e| {
            // A disconnected allocator can be the first symptom of an I/O
            // failure. Join to propagate the worker's original diagnostic.
            self.join()?;
            Err(e)
        })?
        else {
            if fixture || pts == 0 {
                return Err(fail(
                    "El pool NV12 no pudo entregar una muestra obligatoria",
                ));
            }
            self.busy_drop += 1;
            return Ok(());
        };
        let arrival = Instant::now();
        if self.converter.as_ref().is_none_or(|v| v.size != size) {
            self.converter = Some(gpu::Converter::new(&self.device, size, self.config)?);
        }
        // Single-pass direct GPU BGRA -> NV12 conversion (no intermediate BGRA copy).
        // Flushing immediately lets WDDM batch multiple conversions inside one 3D time-slice.
        self.converter
            .as_mut()
            .unwrap()
            .convert_direct(src, &slot.texture)?;
        // SAFETY: protected immediate context, submits queued blit work now before Frame.Close.
        unsafe {
            self.context.Flush();
        }
        self.convert_time += arrival.elapsed();
        let msg = Message::Frame(Frame {
            slot_id: slot.id,
            pts,
            arrival,
            offline: fixture,
        });
        if fixture {
            self.send
                .send(msg)
                .map_err(|_| fail("Canal de entrada MFT interrumpido"))
        } else {
            match self.send.try_send(msg) {
                Ok(()) => Ok(()),
                Err(mpsc::TrySendError::Full(_)) => {
                    self.busy_drop += 1;
                    Ok(())
                }
                Err(mpsc::TrySendError::Disconnected(_)) => {
                    self.join()?;
                    Err(fail("Encoder desconectado"))
                }
            }
        }
    }

    fn join(&mut self) -> Result<()> {
        if let Some(worker) = self.worker.take() {
            let _ = self.send.send(Message::End);
            worker.join().map_err(|_| fail("Pánico del encoder"))??;
        }
        Ok(())
    }

    pub fn finish(mut self) -> Result<()> {
        let secs = self.began.elapsed().as_secs_f64().max(1e-6);
        let result = self.join();
        println!(
            "Entrada={} fps_entrada={:.2} descartes_cadencia={} descartes_cola={} blit_flush={:?}",
            self.received,
            self.received as f64 / secs,
            self.rate_drop,
            self.busy_drop,
            self.convert_time
        );
        result
    }
}
impl Drop for Pipeline {
    fn drop(&mut self) {
        if let Err(e) = self.join() {
            eprintln!("Cierre encoder: {e}");
        }
    }
}

pub fn synthetic(config: Config, fixture: bool) -> Result<()> {
    println!(
        "Patrón GPU: {}",
        if fixture {
            "sin reloj de pared"
        } else {
            "tiempo real"
        }
    );
    let (device, _wrapper) = crate::capture::device()?;
    let mut pipe = Pipeline::start(&device, config, None)?;
    let pattern = gpu::Pattern::new(&device, (config.width, config.height))?;
    let start = Instant::now();
    let report = crate::metrics::Report::begin()?;
    let mut last_report = Instant::now();
    for index in 0..config.fps * config.seconds {
        let pts = i64::from(index) * TICKS / i64::from(config.fps);
        if !fixture {
            thread::sleep(Duration::from_nanos(pts as u64 * 100).saturating_sub(start.elapsed()));
        }
        pattern.draw(index);
        pipe.enqueue(
            &pattern.texture,
            (config.width, config.height),
            pts,
            fixture,
        )?;
        if last_report.elapsed() >= Duration::from_secs(5) {
            report.resources("Generación y codificación")?;
            if let Some(progress) = pipe.snapshot() {
                progress.print();
            }
            last_report = Instant::now();
        }
    }
    if !fixture {
        thread::sleep(
            Duration::from_secs(u64::from(config.seconds)).saturating_sub(start.elapsed()),
        );
    }
    report.resources("Generación y codificación")?;
    pipe.finish()
}

/// End-to-end replay test: encodes GPU pattern into bounded memory ring buffer,
/// takes a live snapshot mid-session, exports MP4 asynchronously without
/// re-encoding, and verifies the saved clip via the child decoder process.
pub fn replay_synthetic(config: Config, clip_seconds: u32, run_seconds: u32) -> Result<()> {
    let handle = ReplayHandle::default_budget(clip_seconds, config.fps)?;
    let exporter = ReplayExporter::start()?;
    let (device, _wrapper) = crate::capture::device()?;
    let run_cfg = Config {
        seconds: run_seconds,
        ..config
    };
    let mut pipe = Pipeline::start(&device, run_cfg, Some(handle.clone()))?;
    let pattern = gpu::Pattern::new(&device, (run_cfg.width, run_cfg.height))?;
    let start = Instant::now();
    let report = crate::metrics::Report::begin()?;
    let mut saved = false;
    for index in 0..run_cfg.fps * run_cfg.seconds {
        let pts = i64::from(index) * TICKS / i64::from(run_cfg.fps);
        thread::sleep(Duration::from_nanos(pts as u64 * 100).saturating_sub(start.elapsed()));
        pattern.draw(index);
        pipe.enqueue(
            &pattern.texture,
            (run_cfg.width, run_cfg.height),
            pts,
            false,
        )?;
        // Trigger a live asynchronous snapshot ~1 s before stopping to verify
        // zero blocking on the encoding path while frames continue arriving.
        if !saved
            && start.elapsed() >= Duration::from_secs(u64::from(run_seconds.saturating_sub(1)))
            && let Some(snap) = handle.snapshot(clip_seconds)
        {
            println!(
                "Snapshot en vivo: {} frames dur={:.2}s truncado={}",
                snap.packets.len(),
                snap.actual_duration_ticks as f64 / TICKS as f64,
                snap.truncated
            );
            exporter.save(snap, None, clip_seconds)?;
            saved = true;
        }
    }
    thread::sleep(Duration::from_secs(u64::from(run_seconds)).saturating_sub(start.elapsed()));
    if !saved {
        let snap = handle
            .snapshot(clip_seconds)
            .ok_or_else(|| fail("Buffer de replay vacío al guardar"))?;
        println!(
            "Snapshot final: {} frames dur={:.2}s truncado={}",
            snap.packets.len(),
            snap.actual_duration_ticks as f64 / TICKS as f64,
            snap.truncated
        );
        exporter.save(snap, None, clip_seconds)?;
    }
    report.resources("Fin replay:")?;
    pipe.finish()?;
    let results = exporter.finish();
    if results.is_empty() {
        return Err(fail("No se recibió resultado de exportación"));
    }
    for res in results {
        let summary = res?;
        println!(
            "Clip replay guardado: {} ({} frames, {} audio pkts, {:.3}s, {} bytes, truncado={}, export={:?})",
            summary.path.display(),
            summary.frames,
            summary.audio_packets,
            summary.duration_secs,
            summary.bytes,
            summary.truncated,
            summary.elapsed
        );
    }
    Ok(())
}

/// End-to-end A/V sync test: encodes synthetic 720p30 video + 440/554 Hz AAC
/// audio on the same QPC clock, muxes both with zero re-encoding, and decodes
/// both tracks back via `MFCreateSourceReaderFromURL` to verify sync.
pub fn audio_av_test(seconds: u32) -> Result<()> {
    let cfg = Config::parse(&[
        "720p30".into(),
        "8".into(),
        "2".into(),
        seconds.to_string().into(),
    ])?;
    let video_handle = ReplayHandle::default_budget(seconds, cfg.fps)?;
    let audio_handle = crate::audio::AudioHandle::new(seconds);
    let exporter = ReplayExporter::start()?;
    let (device, _wrapper) = crate::capture::device()?;
    let mut pipe = Pipeline::start(&device, cfg, Some(video_handle.clone()))?;
    let pattern = gpu::Pattern::new(&device, (cfg.width, cfg.height))?;
    let origin_qpc = {
        let mut freq = 0i64;
        let mut counter = 0i64;
        // SAFETY: writable stack slots for QPC epoch reference.
        unsafe {
            windows::Win32::System::Performance::QueryPerformanceFrequency(&mut freq)?;
            windows::Win32::System::Performance::QueryPerformanceCounter(&mut counter)?;
        }
        ((i128::from(counter) * i128::from(TICKS)) / i128::from(freq)) as i64
    };
    let aac_count = crate::audio::encode_sine_into(&audio_handle, origin_qpc, seconds)?;
    println!("AAC sintético generado: {aac_count} paquetes (48 kHz estéreo 192 kbps)");

    let start = Instant::now();
    for index in 0..cfg.fps * cfg.seconds {
        let rel = i64::from(index) * TICKS / i64::from(cfg.fps);
        thread::sleep(Duration::from_nanos(rel as u64 * 100).saturating_sub(start.elapsed()));
        pattern.draw(index);
        pipe.enqueue(
            &pattern.texture,
            (cfg.width, cfg.height),
            origin_qpc + rel,
            false,
        )?;
    }
    thread::sleep(Duration::from_secs(u64::from(seconds)).saturating_sub(start.elapsed()));
    pipe.finish()?;

    let vsnap = video_handle
        .snapshot(seconds)
        .ok_or_else(|| fail("Sin frames de vídeo para audio-test"))?;
    let v_origin = video_handle.origin_qpc().unwrap_or(origin_qpc) + vsnap.origin_pts;
    let asnap = audio_handle
        .snapshot_aligned(v_origin, vsnap.actual_duration_ticks)
        .ok_or_else(|| fail("Sin paquetes de audio alineados para audio-test"))?;
    println!(
        "Snapshot A/V: vídeo={} frames ({:.3}s) audio={} pkts",
        vsnap.packets.len(),
        vsnap.actual_duration_ticks as f64 / TICKS as f64,
        asnap.packets.len()
    );
    exporter.save(vsnap, Some(asnap), seconds)?;
    let results = exporter.finish();
    let summary = results
        .into_iter()
        .next()
        .ok_or_else(|| fail("Exportador no devolvió resultado"))??;
    println!(
        "MP4 A/V guardado: {} ({} frames vídeo, {} pkts audio, {:.3}s, {} bytes)",
        summary.path.display(),
        summary.frames,
        summary.audio_packets,
        summary.duration_secs,
        summary.bytes
    );
    verify_audio_track(&summary.path, summary.duration_secs)?;
    Ok(())
}

fn verify_audio_track(path: &std::path::Path, video_dur_secs: f64) -> Result<()> {
    use windows::core::HSTRING;
    let url = HSTRING::from(path.as_os_str());
    let stream = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
    // SAFETY: reopen finalized MP4 and decode the AAC track to PCM to confirm
    // valid container metadata, non-silent audio, and A/V duration alignment.
    unsafe {
        let reader = MFCreateSourceReaderFromURL(&url, None)?;
        let out_type = MFCreateMediaType()?;
        out_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        out_type.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
        reader.SetCurrentMediaType(stream, None, &out_type)?;
        let mut count = 0u64;
        let mut end = 0i64;
        let mut eos = false;
        let mut peak = 0i16;
        for _ in 0..10_000 {
            let mut flags = 0u32;
            let mut sample = None;
            reader.ReadSample(stream, 0, None, Some(&mut flags), None, Some(&mut sample))?;
            if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                return Err(fail("Error decodificando pista AAC del MP4"));
            }
            if let Some(s) = sample {
                let pts = s.GetSampleTime()?;
                let dur = s.GetSampleDuration()?;
                end = end.max(pts + dur);
                let mem = s.ConvertToContiguousBuffer()?;
                let mut ptr = std::ptr::null_mut();
                let mut len = 0u32;
                mem.Lock(&mut ptr, None, Some(&mut len))?;
                let samples = std::slice::from_raw_parts(ptr.cast::<i16>(), len as usize / 2);
                for &v in samples {
                    peak = peak.max(v.saturating_abs());
                }
                let _ = mem.Unlock();
                count += 1;
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                eos = true;
                break;
            }
        }
        let audio_dur = end as f64 / TICKS as f64;
        let skew_ms = (audio_dur - video_dur_secs).abs() * 1000.0;
        println!(
            "Decodificado AAC->PCM: bloques={count} duración={audio_dur:.4}s pico={peak}/32767 desfase_AV={skew_ms:.2}ms EOS={eos}"
        );
        if !eos || count == 0 || peak == 0 || skew_ms > 100.0 {
            return Err(fail(&format!(
                "Validación AAC/sincronía fallida (eos={eos}, bloques={count}, pico={peak}, desfase={skew_ms:.2}ms)"
            )));
        }
    }
    Ok(())
}

fn attrs() -> Result<IMFAttributes> {
    let mut out = None;
    // SAFETY: MF creates an owned interface in this output slot.
    unsafe {
        MFCreateAttributes(&mut out, 5)?;
    }
    out.ok_or_else(|| fail("MF sin atributos"))
}
fn media(config: Config, format: GUID) -> Result<IMFMediaType> {
    // SAFETY: GUID keys expect the indicated MF scalar types. Ratios and
    // dimensions pack the numerator/width into the high half.
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, &format)?;
        t.SetUINT64(
            &MF_MT_FRAME_SIZE,
            (u64::from(config.width) << 32) | u64::from(config.height),
        )?;
        t.SetUINT64(&MF_MT_FRAME_RATE, (u64::from(config.fps) << 32) | 1)?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1 << 32) | 1)?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
        if format == MFVideoFormat_H264 {
            t.SetUINT32(&MF_MT_AVG_BITRATE, config.bitrate)?;
            t.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_Main.0 as u32)?;
        } else {
            t.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)?;
        }
        Ok(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn config_limits_and_defaults() {
        let c = Config::parse(&[]).unwrap();
        assert_eq!(
            (c.width, c.height, c.fps, c.gop, c.bitrate),
            (1920, 1080, 60, 120, 15_000_000)
        );
        for v in ["0", "101", "-1", "no"] {
            assert!(Config::parse(&["720p30".into(), v.into()]).is_err());
        }
        assert!(Config::parse(&["1080p120".into()]).is_err());
    }
    #[test]
    fn diagnostic_seconds_are_bounded_to_one_hour() {
        for seconds in [0, 1, 30, 31, 1800, 3600, 3601, u32::MAX] {
            let cfg = Config::parse(&[
                "1080p60".into(),
                "15".into(),
                "2".into(),
                seconds.to_string().into(),
            ]);
            assert_eq!(cfg.is_ok(), (1..=3600).contains(&seconds));
        }
    }

    #[test]
    fn clock_keeps_wgc_gaps_and_rejects_reversals() {
        let mut t = Timeline::default();
        for (src, want) in [
            (99, Some(0)),
            (99, None),
            (98, None),
            (100, None),
            (166_760, Some(166_661)),
            (800_100, Some(800_001)),
        ] {
            assert_eq!(t.take(src, 60), want);
        }
    }
    #[test]
    fn rate_limit_does_not_accumulate_rounding_drift() {
        let mut t = Timeline::default();
        assert_eq!(
            (0..1800)
                .filter(|i| t.take(i * TICKS / 180, 30).is_some())
                .count(),
            300
        );
    }
}
