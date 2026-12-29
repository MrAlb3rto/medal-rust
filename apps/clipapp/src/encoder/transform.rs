//! Explicit asynchronous hardware MFT. No codec discovery through a sink writer.
use super::*;
use std::{collections::VecDeque, mem::ManuallyDrop};
use windows::{
    Win32::{Foundation::E_NOTIMPL, System::Variant::VARIANT},
    core::{Error, Interface, Ref, implement_decl},
};

struct Callback(SyncSender<Message>);
implement_decl! { impl Callback as Callback_Impl: [IMFAsyncCallback] }
impl IMFAsyncCallback_Impl for Callback_Impl {
    fn GetParameters(&self, _: *mut u32, _: *mut u32) -> Result<()> {
        Err(Error::from_hresult(E_NOTIMPL))
    }
    fn Invoke(&self, result: Ref<IMFAsyncResult>) -> Result<()> {
        let event = (|| {
            let result = result.ok()?;
            // SAFETY: BeginGetEvent stores its own generator as state. Consume
            // exactly one result per subscription, sending only a scalar to Rust.
            unsafe {
                let source: IMFMediaEventGenerator = result.GetState()?.cast()?;
                let e = source.EndGetEvent(result)?;
                e.GetStatus()?.ok()?;
                e.GetType()
            }
        })();
        // One subscription at a time. On shutdown the receiver may be gone.
        let _ = self.0.try_send(Message::Event(event));
        Ok(())
    }
}

struct Activation(IMFActivate);
impl Drop for Activation {
    fn drop(&mut self) {
        // SAFETY: shutdown also releases any outstanding event subscription.
        if let Err(e) = unsafe { self.0.ShutdownObject() } {
            eprintln!("ShutdownObject: {e}");
        }
    }
}

pub(super) struct Hardware {
    _activation: Activation,
    transform: IMFTransform,
    api: ICodecAPI,
    events: IMFMediaEventGenerator,
    callback: IMFAsyncCallback,
    _manager: IMFDXGIDeviceManager,
    pool: IMFVideoSampleAllocatorEx,
    _device: ID3D11Device,
    config: Config,
    next_key: i64,
}

fn key_interval(c: Config) -> i64 {
    i64::from(c.gop) * TICKS / i64::from(c.fps)
}

fn should_drop_oldest_live(live: bool, len: usize, first_pts: Option<i64>) -> bool {
    // Keep the first sample at PTS=0 even when NeedInput is delayed.
    // Allow QUEUE_DEPTH pre-converted NV12 frames to batch inside one WDDM 3D slice.
    live && len >= QUEUE_DEPTH && first_pts.is_some_and(|pts| pts != 0)
}

impl Hardware {
    pub fn open(device: ID3D11Device, config: Config, tx: SyncSender<Message>) -> Result<Self> {
        let manager = gpu::manager(&device)?;
        for item in candidates()? {
            let label = name(&item)?;
            match Self::activate(item, &device, &manager, config, tx.clone()) {
                Ok(hw) => {
                    println!("MFT={label} hardware=true async=true D3D11=true {config:?}");
                    return Ok(hw);
                }
                Err(e) => eprintln!("{label} rechazado: {e:?}"),
            }
        }
        Err(fail(
            "Ningún MFT H.264 hardware compatible con D3D11/NV12 y el preset solicitado. Sin fallback software.",
        ))
    }

    fn activate(
        item: IMFActivate,
        device: &ID3D11Device,
        manager: &IMFDXGIDeviceManager,
        config: Config,
        tx: SyncSender<Message>,
    ) -> Result<Self> {
        // SAFETY: item is from hardware-only MFTEnumEx. Unlock the async MFT
        // before negotiation and bind our live manager for its whole lifetime.
        unsafe {
            let transform: IMFTransform = item
                .ActivateObject()
                .inspect_err(|_| eprintln!("ActivateObject"))?;
            let activation = Activation(item);
            let a = transform
                .GetAttributes()
                .inspect_err(|_| eprintln!("GetAttributes"))?;
            if a.GetUINT32(&MF_TRANSFORM_ASYNC)? == 0 || a.GetUINT32(&MF_SA_D3D11_AWARE)? == 0 {
                return Err(fail("El MFT no admite D3D11 asíncrono"));
            }
            a.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)
                .inspect_err(|_| eprintln!("Async unlock"))?;
            a.SetUINT32(&MF_LOW_LATENCY, 1)
                .inspect_err(|_| eprintln!("Low latency"))?;
            transform
                .ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, manager.as_raw() as usize)
                .inspect_err(|_| eprintln!("DXGI manager"))?;
            let api: ICodecAPI = transform.cast()?;
            for (key, value) in [
                (&CODECAPI_AVLowLatencyMode, VARIANT::from(true)),
                (&CODECAPI_AVEncCommonQualityVsSpeed, VARIANT::from(0u32)),
            ] {
                if let Err(e) = api.SetValue(key, &value) {
                    eprintln!("Control opcional {key:?}: {e}");
                }
            }
            api.SetValue(&CODECAPI_AVEncMPVGOPSize, &VARIANT::from(config.gop))
                .inspect_err(|_| eprintln!("GOP"))?;
            let output = media(config, MFVideoFormat_H264)?;
            let input = media(config, MFVideoFormat_NV12)?;
            transform
                .SetOutputType(0, &output, 0)
                .inspect_err(|_| eprintln!("H264 output"))?;
            transform
                .SetInputType(0, &input, 0)
                .inspect_err(|_| eprintln!("NV12 input"))?;
            // Try setting B=0 after output/input types are negotiated (some drivers require it).
            if let Err(e) =
                api.SetValue(&CODECAPI_AVEncMPVDefaultBPictureCount, &VARIANT::from(0u32))
            {
                eprintln!("Control B=0 rechazado ({e}). Se exige orden de salida PTS=DTS.");
            }
            let actual = transform.GetOutputCurrentType(0)?;
            if actual.GetUINT32(&MF_MT_AVG_BITRATE)? != config.bitrate {
                return Err(fail("El MFT cambió el bitrate solicitado"));
            }
            let pool =
                gpu::allocator(manager, &input).inspect_err(|_| eprintln!("NV12 allocator"))?;
            let events = transform.cast()?;
            Ok(Self {
                _activation: activation,
                transform,
                api,
                events,
                callback: Callback(tx).into(),
                _device: device.clone(),
                _manager: manager.clone(),
                pool,
                config,
                next_key: key_interval(config),
            })
        }
    }

    fn listen(&self) -> Result<()> {
        // SAFETY: keep generator and callback alive until drain or shutdown.
        unsafe { self.events.BeginGetEvent(&self.callback, &self.events) }
    }
    fn message(&self, kind: MFT_MESSAGE_TYPE) -> Result<()> {
        // SAFETY: only called for parameterless streaming messages.
        unsafe { self.transform.ProcessMessage(kind, 0) }
    }

    fn submit(&mut self, sample: &IMFSample, pts: i64) -> Result<()> {
        // SAFETY: sample holds an allocator-owned NV12 texture already converted on GPU.
        // Releasing our reference does not recycle NV12 before the MFT finishes reading it.
        unsafe {
            sample.SetSampleTime(pts)?;
            sample.SetSampleDuration(self.config.period())?;
            // GOPSize counts frames, so VFR and queue pressure also need a
            // deadline on the WGC presentation clock.
            if pts >= self.next_key {
                self.api
                    .SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &VARIANT::from(1u32))
                    .inspect_err(|_| eprintln!("ForceKeyFrame"))?;
                self.next_key = pts + key_interval(self.config);
            }
            self.transform.ProcessInput(0, sample, 0)
        }
    }

    fn refill_slots(
        &self,
        slots: &mut [Option<IMFSample>],
        free_tx: &SyncSender<Nv12Slot>,
        ending: bool,
    ) -> Result<()> {
        if ending {
            return Ok(());
        }
        for (id, entry) in slots.iter_mut().enumerate() {
            if entry.is_some() {
                continue;
            }
            // SAFETY: allocator owns NV12 surfaces; we keep `sample` alive on this thread
            // in `slots[id]` while the producer writes into `texture`.
            let sample = unsafe {
                match self.pool.AllocateSample() {
                    Ok(s) => s,
                    Err(e) if e.code() == MF_E_SAMPLEALLOCATOR_EMPTY => break,
                    Err(e) => return Err(e),
                }
            };
            let texture = unsafe {
                let dx: IMFDXGIBuffer = sample.GetBufferByIndex(0)?.cast()?;
                let mut raw = std::ptr::null_mut();
                dx.GetResource(&ID3D11Texture2D::IID, &mut raw)?;
                let tex = ID3D11Texture2D::from_raw(raw);
                if dx.GetSubresourceIndex()? != 0 {
                    return Err(fail("NV12 array no soportado"));
                }
                tex
            };
            if free_tx.try_send(Nv12Slot { id, texture }).is_ok() {
                *entry = Some(sample);
            } else {
                // Channel full or disconnected; drop sample to return lease immediately.
                break;
            }
        }
        Ok(())
    }

    fn output(&self) -> Result<Option<IMFSample>> {
        // SAFETY: the MFT either supplies its own sample or writes into the
        // requested compressed buffer. Extract both ManuallyDrop fields even
        // on failure. All raw frame data stays in D3D11.
        unsafe {
            let info = self.transform.GetOutputStreamInfo(0)?;
            let mut out = MFT_OUTPUT_DATA_BUFFER::default();
            if info.dwFlags
                & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0)
                    as u32
                == 0
            {
                let sample = MFCreateSample()?;
                sample.AddBuffer(&MFCreateMemoryBuffer(info.cbSize)?)?;
                out.pSample = ManuallyDrop::new(Some(sample));
            }
            let mut status = 0;
            let result =
                self.transform
                    .ProcessOutput(0, std::slice::from_mut(&mut out), &mut status);
            let sample = ManuallyDrop::take(&mut out.pSample);
            drop(ManuallyDrop::take(&mut out.pEvents));
            match result {
                Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => Ok(None),
                Err(e) => Err(e),
                Ok(()) => Ok(sample),
            }
        }
    }
}

impl Backend for Hardware {
    fn run(
        &mut self,
        rx: Receiver<Message>,
        free_tx: SyncSender<Nv12Slot>,
        snapshot: Arc<Mutex<Progress>>,
        ready: SyncSender<()>,
        replay: Option<replay::ReplayHandle>,
    ) -> Result<()> {
        self.listen()?;
        self.message(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING)?;
        self.message(MFT_MESSAGE_NOTIFY_START_OF_STREAM)?;
        let mut slots: Vec<Option<IMFSample>> = vec![None; QUEUE_DEPTH];
        self.refill_slots(&mut slots, &free_tx, false)?;
        // PTS zero is mandatory. Do not race its producer against pool setup.
        if slots.iter().all(Option::is_none) {
            return Err(fail("El encoder no obtuvo la primera superficie NV12"));
        }
        ready
            .send(())
            .map_err(|_| fail("Inicio de captura cancelado"))?;
        let mut frames: VecDeque<Frame> = VecDeque::with_capacity(QUEUE_DEPTH);
        let mut pending = VecDeque::with_capacity(32);
        let mut credits = 0usize;
        let mut ending = false;
        let mut draining = false;
        let mut sink = match replay {
            Some(handle) => Sink::Replay(replay::ReplaySink::new(self.config, handle)),
            None => Sink::Diagnostic(mp4::Output::new(self.config)),
        };
        let mut stale = 0;
        let mut progress = Instant::now();
        let mut submit_time = Duration::ZERO;
        let mut output_time = Duration::ZERO;
        let mut mux_time = Duration::ZERO;
        loop {
            let message = match rx.recv_timeout(Duration::from_secs(5)) {
                Ok(m) => m,
                Err(mpsc::RecvTimeoutError::Timeout)
                    if !ending && frames.is_empty() && credits > 0 =>
                {
                    self.refill_slots(&mut slots, &free_tx, ending)?;
                    continue;
                }
                Err(_) => return Err(fail("Timeout esperando al encoder H.264")),
            };
            match message {
                Message::Frame(frame) => {
                    // Keep up to QUEUE_DEPTH pre-converted NV12 frames so WDDM can
                    // batch multiple VideoProcessorBlts inside one 3D time-slice.
                    // Only evict stale live frames once full, never dropping PTS=0.
                    if should_drop_oldest_live(
                        !frame.offline,
                        frames.len(),
                        frames.front().map(|f| f.pts),
                    ) {
                        if let Some(old) = frames.pop_front() {
                            slots[old.slot_id] = None;
                        }
                        stale += 1;
                    }
                    if credits == 0 && progress.elapsed() > Duration::from_secs(5) {
                        return Err(fail("El MFT no solicita más datos"));
                    }
                    if frames.len() >= QUEUE_DEPTH {
                        return Err(fail("El encoder excedió la cola de superficies NV12"));
                    }
                    frames.push_back(frame);
                }
                Message::End => ending = true,
                Message::Event(event) => {
                    let kind = MF_EVENT_TYPE(event? as i32);
                    progress = Instant::now();
                    if kind == METransformDrainComplete && draining {
                        break;
                    }
                    self.listen()?;
                    match kind {
                        k if k == METransformNeedInput => credits += 1,
                        k if k == METransformHaveOutput => {
                            let tick = Instant::now();
                            if let Some(sample) = self.output()? {
                                output_time += tick.elapsed();
                                let tick = Instant::now();
                                let (pts, arrival, submitted) = pending
                                    .pop_front()
                                    .ok_or_else(|| fail("MFT produjo una muestra inesperada"))?;
                                sink.packet(&self.transform, sample, pts, arrival, submitted)?;
                                if let Ok(mut stats) = snapshot.try_lock() {
                                    *stats = sink.progress(stale);
                                }
                                mux_time += tick.elapsed();
                            }
                        }
                        k if k == MEError => return Err(fail("Evento de error MFT")),
                        _ => (),
                    }
                }
            }
            while credits > 0 && !frames.is_empty() {
                let frame = frames.pop_front().unwrap();
                if pending.len() == 32 {
                    return Err(fail("MFT superó 32 entradas pendientes"));
                }
                let sample = slots[frame.slot_id]
                    .take()
                    .ok_or_else(|| fail("Slot NV12 sin muestra asociada"))?;
                let tick = Instant::now();
                self.submit(&sample, frame.pts)?;
                drop(sample);
                credits -= 1;
                progress = Instant::now();
                submit_time += tick.elapsed();
                pending.push_back((frame.pts, frame.arrival, Instant::now()));
            }
            self.refill_slots(&mut slots, &free_tx, ending)?;
            if ending && frames.is_empty() && !draining {
                self.message(MFT_MESSAGE_NOTIFY_END_OF_STREAM)?;
                self.message(MFT_MESSAGE_COMMAND_DRAIN)?;
                draining = true;
            }
        }
        self.message(MFT_MESSAGE_NOTIFY_END_STREAMING)?;
        if !pending.is_empty() {
            return Err(fail("El MFT perdió entradas durante el drenaje"));
        }
        println!(
            "Descartes_obsoletos={stale} process_input={submit_time:?} output={output_time:?} mux={mux_time:?}"
        );
        sink.finish()
    }
}

enum Sink {
    Diagnostic(mp4::Output),
    Replay(replay::ReplaySink),
}

impl Sink {
    fn packet(
        &mut self,
        transform: &IMFTransform,
        sample: IMFSample,
        expected: i64,
        arrival: Instant,
        submitted: Instant,
    ) -> Result<()> {
        match self {
            Self::Diagnostic(out) => out.packet(transform, sample, expected, arrival, submitted),
            Self::Replay(out) => out.packet(transform, sample, expected, arrival, submitted),
        }
    }

    fn progress(&self, stale: u64) -> Progress {
        match self {
            Self::Diagnostic(out) => out.progress(stale),
            Self::Replay(out) => out.progress(stale),
        }
    }

    fn finish(self) -> Result<()> {
        match self {
            Self::Diagnostic(out) => out.finish(),
            Self::Replay(out) => out.finish(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn backpressure_only_evicts_full_live_queue() {
        assert!(!should_drop_oldest_live(true, 0, None));
        assert!(!should_drop_oldest_live(true, QUEUE_DEPTH - 1, Some(1)));
        assert!(!should_drop_oldest_live(true, QUEUE_DEPTH, Some(0)));
        assert!(should_drop_oldest_live(true, QUEUE_DEPTH, Some(1)));
        assert!(!should_drop_oldest_live(false, QUEUE_DEPTH, Some(2)));
    }
    #[test]
    fn keyframe_deadline_uses_presentation_clock() {
        for preset in ["720p30", "720p60", "1080p30", "1080p60"] {
            let config = Config::parse(&[preset.into()]).unwrap();
            assert_eq!(key_interval(config), 2 * TICKS);
        }
    }
}
