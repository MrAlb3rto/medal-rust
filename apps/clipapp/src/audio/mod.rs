//! WASAPI system loopback and explicit opt-in microphone capture into a bounded AAC ring buffer.
//!
//! All timestamps use the Windows QPC epoch (`pu64QPCPosition` in 100 ns units),
//! matching WGC `Direct3D11CaptureFrame.SystemRelativeTime` for drift-free A/V sync.

pub(crate) mod aac;

use crate::{Apartment, fail};
use clip_core::{
    audio::{
        AAC_FRAME_SAMPLES, AUDIO_SAMPLE_RATE, AudioPacket, AudioRingBuffer, AudioSnapshot,
        AudioStats, DEFAULT_AUDIO_MAX_BYTES, f32_to_i16_stereo, mix_stereo_f32,
        resample_to_stereo_f32,
    },
    replay::TICKS_PER_SECOND,
};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};
use windows::{
    Win32::{
        Media::Audio::*,
        System::{
            Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree},
            Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
            WinRT::RO_INIT_MULTITHREADED,
        },
    },
    core::{GUID, Result},
};

const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: GUID =
    GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);
const KSDATAFORMAT_SUBTYPE_PCM: GUID = GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71);
const WAVE_FORMAT_PCM: u16 = 1;
const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;

/// Explicit audio capture selection. Microphone is ALWAYS disabled by default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AudioOptions {
    pub system_loopback: bool,
    pub microphone: bool,
}

impl AudioOptions {
    pub fn any(self) -> bool {
        self.system_loopback || self.microphone
    }
}

/// Shared handle to the bounded AAC ring buffer.
#[derive(Clone)]
pub struct AudioHandle {
    buffer: Arc<Mutex<AudioRingBuffer>>,
}

impl AudioHandle {
    pub fn new(target_seconds: u32) -> Self {
        Self {
            buffer: Arc::new(Mutex::new(AudioRingBuffer::new(
                target_seconds,
                DEFAULT_AUDIO_MAX_BYTES,
            ))),
        }
    }

    pub fn stats(&self) -> AudioStats {
        self.buffer.lock().expect("audio lock").stats()
    }

    pub fn snapshot_aligned(
        &self,
        video_origin_qpc: i64,
        video_duration_ticks: i64,
    ) -> Option<AudioSnapshot> {
        self.buffer
            .lock()
            .expect("audio lock")
            .snapshot_aligned(video_origin_qpc, video_duration_ticks)
    }

    pub fn reset(&self) {
        self.buffer.lock().expect("audio lock").clear();
    }
}

/// Lists available WASAPI render (loopback) and capture (microphone) endpoints.
pub fn list_devices() -> Result<()> {
    // SAFETY: COM initialized on caller thread; enumerator and collection released via RAII.
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        for (flow, label) in [(eRender, "Salida (loopback)"), (eCapture, "Micrófono")] {
            let collection = enumerator.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
            let count = collection.GetCount()?;
            println!("{label}: {count} dispositivo(s)");
            for i in 0..count {
                let device = collection.Item(i)?;
                let id = device.GetId()?;
                let id_str = id.to_string().unwrap_or_default();
                CoTaskMemFree(Some(id.0.cast()));
                println!("  [{i}] {id_str}");
            }
        }
    }
    Ok(())
}

/// Background WASAPI capture + AAC encoder thread.
pub struct AudioCapture {
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<Result<()>>>,
}

impl AudioCapture {
    pub fn start(options: AudioOptions, handle: AudioHandle) -> Result<Self> {
        if !options.any() {
            return Err(fail("No se solicitó ninguna fuente de audio"));
        }
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = stop.clone();
        let worker = thread::Builder::new()
            .name("wasapi-audio".into())
            .spawn(move || {
                let _apt = Apartment::new(RO_INIT_MULTITHREADED)?;
                let _mf = crate::encoder::Runtime::new()?;
                run(options, handle, stop_flag)
            })
            .map_err(|e| fail(&e.to_string()))?;
        Ok(Self {
            stop,
            worker: Some(worker),
        })
    }

    pub fn stop(mut self) -> Result<()> {
        if let Some(worker) = self.worker.take() {
            self.stop.store(true, Ordering::Release);
            worker.join().map_err(|_| fail("Pánico en hilo WASAPI"))??;
        }
        Ok(())
    }
}

impl Drop for AudioCapture {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            self.stop.store(true, Ordering::Release);
            if let Err(e) = worker.join().map_err(|_| fail("Pánico en hilo WASAPI")) {
                eprintln!("Cierre WASAPI: {e}");
            }
        }
    }
}

#[derive(Clone, Copy)]
enum SampleFmt {
    Float32,
    Pcm16,
}

struct WasapiStream {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    channels: usize,
    sample_rate: u32,
    fmt: SampleFmt,
    scratch: Vec<f32>,
    pcm_queue: VecDeque<f32>,
    loopback: bool,
}

impl WasapiStream {
    fn open(loopback: bool) -> Result<Self> {
        let (flow, flags) = if loopback {
            (eRender, AUDCLNT_STREAMFLAGS_LOOPBACK)
        } else {
            (eCapture, 0)
        };
        // SAFETY: shared-mode WASAPI stream; MixFormat memory freed via CoTaskMemFree.
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = enumerator.GetDefaultAudioEndpoint(flow, eConsole)?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            let format_ptr = client.GetMixFormat()?;
            if format_ptr.is_null() {
                return Err(fail("WASAPI no devolvió formato de mezcla"));
            }
            let fmt_header = *format_ptr;
            let channels = fmt_header.nChannels as usize;
            let sample_rate = fmt_header.nSamplesPerSec;
            let sample_fmt = parse_wave_format(format_ptr, &fmt_header);
            let init_res = client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                flags,
                1_000_000, // 100 ms ring buffer inside Windows audio engine
                0,
                format_ptr,
                None,
            );
            CoTaskMemFree(Some(format_ptr.cast()));
            init_res?;
            let fmt = sample_fmt?;
            let capture: IAudioCaptureClient = client.GetService()?;
            client.Start()?;
            Ok(Self {
                client,
                capture,
                channels,
                sample_rate,
                fmt,
                scratch: Vec::with_capacity(4096),
                pcm_queue: VecDeque::with_capacity(AUDIO_SAMPLE_RATE as usize / 2),
                loopback,
            })
        }
    }

    /// Drains all currently available WASAPI packets into `pcm_queue` (stereo 48 kHz f32).
    fn drain(&mut self) -> Result<()> {
        let mut temp_f32: Vec<f32> = Vec::new();
        // SAFETY: GetBuffer/ReleaseBuffer pairs are strictly balanced on every iteration.
        unsafe {
            loop {
                let packet_frames = self.capture.GetNextPacketSize()?;
                if packet_frames == 0 {
                    break;
                }
                let mut data_ptr = std::ptr::null_mut();
                let mut num_frames = 0u32;
                let mut flags = 0u32;
                self.capture
                    .GetBuffer(&mut data_ptr, &mut num_frames, &mut flags, None, None)?;
                let frames = num_frames as usize;
                let samples = frames * self.channels;
                let silent = (flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0;

                temp_f32.clear();
                if silent || data_ptr.is_null() {
                    temp_f32.resize(samples, 0.0);
                } else {
                    match self.fmt {
                        SampleFmt::Float32 => {
                            let slice = std::slice::from_raw_parts(data_ptr.cast::<f32>(), samples);
                            temp_f32.extend_from_slice(slice);
                        }
                        SampleFmt::Pcm16 => {
                            let slice = std::slice::from_raw_parts(data_ptr.cast::<i16>(), samples);
                            temp_f32.reserve(samples);
                            for &s in slice {
                                temp_f32.push(f32::from(s) / 32_768.0);
                            }
                        }
                    }
                }
                self.capture.ReleaseBuffer(num_frames)?;

                self.scratch.clear();
                resample_to_stereo_f32(
                    &temp_f32,
                    self.channels,
                    self.sample_rate,
                    AUDIO_SAMPLE_RATE,
                    &mut self.scratch,
                );
                self.pcm_queue.extend(self.scratch.iter().copied());
            }
        }
        // Cap queue latency at 0.5 s to keep RAM strictly bounded if a device stalls.
        let max_samples = AUDIO_SAMPLE_RATE as usize; // 0.5 s * 2 channels
        while self.pcm_queue.len() > max_samples {
            self.pcm_queue.pop_front();
        }
        Ok(())
    }

    fn take_frame(&mut self, out: &mut [f32]) {
        for slot in out.iter_mut() {
            *slot = self.pcm_queue.pop_front().unwrap_or(0.0);
        }
    }
}

impl Drop for WasapiStream {
    fn drop(&mut self) {
        // SAFETY: stops an initialized WASAPI stream before releasing COM refs.
        let _ = unsafe { self.client.Stop() };
        let _ = self.loopback;
    }
}

unsafe fn parse_wave_format(ptr: *const WAVEFORMATEX, base: &WAVEFORMATEX) -> Result<SampleFmt> {
    let tag = base.wFormatTag;
    let bits = base.wBitsPerSample;
    let cb_size = base.cbSize;
    match tag {
        WAVE_FORMAT_IEEE_FLOAT if bits == 32 => Ok(SampleFmt::Float32),
        WAVE_FORMAT_PCM if bits == 16 => Ok(SampleFmt::Pcm16),
        WAVE_FORMAT_EXTENSIBLE if cb_size >= 22 => {
            // SAFETY: cbSize >= 22 guarantees a full WAVEFORMATEXTENSIBLE header;
            // use read_unaligned because WAVEFORMATEX is packed.
            let sub = unsafe {
                let ext = ptr.cast::<WAVEFORMATEXTENSIBLE>();
                std::ptr::addr_of!((*ext).SubFormat).read_unaligned()
            };
            if sub == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT && bits == 32 {
                Ok(SampleFmt::Float32)
            } else if sub == KSDATAFORMAT_SUBTYPE_PCM && bits == 16 {
                Ok(SampleFmt::Pcm16)
            } else {
                Err(fail("Formato WASAPI extensible no soportado"))
            }
        }
        other => Err(fail(&format!(
            "Formato WASAPI no soportado (tag={other}, bits={bits})"
        ))),
    }
}

fn qpc_ticks_now() -> Result<i64> {
    let mut freq = 0i64;
    let mut counter = 0i64;
    // SAFETY: writable stack slots; QPC is monotonic and constant frequency on Windows 11.
    unsafe {
        QueryPerformanceFrequency(&mut freq)?;
        QueryPerformanceCounter(&mut counter)?;
    }
    if freq <= 0 {
        return Err(fail("Frecuencia QPC inválida"));
    }
    Ok(((i128::from(counter) * i128::from(TICKS_PER_SECOND)) / i128::from(freq)) as i64)
}

fn run(options: AudioOptions, handle: AudioHandle, stop: Arc<AtomicBool>) -> Result<()> {
    let encoder = aac::AacEncoder::open()?;
    handle
        .buffer
        .lock()
        .expect("audio lock")
        .set_stream(encoder.stream_config.clone());

    let mut loopback = if options.system_loopback {
        let s = WasapiStream::open(true)?;
        println!(
            "Audio sistema (loopback): {} Hz, {} ch -> AAC 48 kHz estéreo 192 kbps",
            s.sample_rate, s.channels
        );
        Some(s)
    } else {
        None
    };
    let mut mic = if options.microphone {
        let s = WasapiStream::open(false)?;
        println!(
            "MICRÓFONO ACTIVO (consentimiento explícito): {} Hz, {} ch",
            s.sample_rate, s.channels
        );
        Some(s)
    } else {
        None
    };

    let frame_samples = AAC_FRAME_SAMPLES * 2; // interleaved stereo
    let mut mix_buf = vec![0.0f32; frame_samples];
    let mut mic_buf = vec![0.0f32; frame_samples];
    let mut pcm_i16 = vec![0i16; frame_samples];
    let mut encoded: Vec<AudioPacket> = Vec::with_capacity(4);
    let mut next_qpc = qpc_ticks_now()?;

    while !stop.load(Ordering::Acquire) {
        if let Some(s) = loopback.as_mut() {
            s.drain()?;
        }
        if let Some(s) = mic.as_mut() {
            s.drain()?;
        }
        let now = qpc_ticks_now()?;
        // Prevent unbounded catch-up bursts after OS suspend/sleep.
        if now.saturating_sub(next_qpc) > TICKS_PER_SECOND / 2 {
            next_qpc = now;
        }
        while next_qpc + aac::AAC_FRAME_TICKS <= now {
            mix_buf.fill(0.0);
            if let Some(s) = loopback.as_mut() {
                s.take_frame(&mut mix_buf);
            }
            if let Some(s) = mic.as_mut() {
                s.take_frame(&mut mic_buf);
                mix_stereo_f32(&mut mix_buf, &mic_buf, 1.0);
            }
            f32_to_i16_stereo(&mix_buf, &mut pcm_i16);
            encoded.clear();
            encoder.encode(&pcm_i16, next_qpc, &mut encoded)?;
            if !encoded.is_empty() {
                let mut guard = handle.buffer.lock().expect("audio lock");
                for pkt in encoded.drain(..) {
                    guard.push(pkt);
                }
            }
            next_qpc += aac::AAC_FRAME_TICKS;
        }
        thread::sleep(Duration::from_millis(10));
    }

    encoded.clear();
    encoder.flush(&mut encoded)?;
    if !encoded.is_empty() {
        let mut guard = handle.buffer.lock().expect("audio lock");
        for pkt in encoded.drain(..) {
            guard.push(pkt);
        }
    }
    Ok(())
}

/// Generates a synthetic 440 Hz stereo AAC stream in memory using the real Windows
/// AAC Encoder MFT (no microphone or desktop capture), aligned on QPC ticks.
pub fn encode_sine_into(handle: &AudioHandle, origin_qpc: i64, seconds: u32) -> Result<u64> {
    let encoder = aac::AacEncoder::open()?;
    handle
        .buffer
        .lock()
        .expect("audio lock")
        .set_stream(encoder.stream_config.clone());

    let total_samples = AUDIO_SAMPLE_RATE as usize * seconds as usize;
    let total_frames = total_samples.div_ceil(AAC_FRAME_SAMPLES);
    let mut pcm = vec![0i16; AAC_FRAME_SAMPLES * 2];
    let mut encoded = Vec::with_capacity(4);
    let mut count = 0u64;

    for frame_idx in 0..total_frames {
        for i in 0..AAC_FRAME_SAMPLES {
            let sample_idx = frame_idx * AAC_FRAME_SAMPLES + i;
            let t = sample_idx as f64 / f64::from(AUDIO_SAMPLE_RATE);
            let left = (t * 440.0 * std::f64::consts::TAU).sin() * 0.25;
            let right = (t * 554.37 * std::f64::consts::TAU).sin() * 0.25;
            pcm[i * 2] = (left * f64::from(i16::MAX)) as i16;
            pcm[i * 2 + 1] = (right * f64::from(i16::MAX)) as i16;
        }
        let pts = origin_qpc + frame_idx as i64 * aac::AAC_FRAME_TICKS;
        encoded.clear();
        encoder.encode(&pcm, pts, &mut encoded)?;
        let mut guard = handle.buffer.lock().expect("audio lock");
        for pkt in encoded.drain(..) {
            if guard.push(pkt) {
                count += 1;
            }
        }
    }
    encoded.clear();
    encoder.flush(&mut encoded)?;
    let mut guard = handle.buffer.lock().expect("audio lock");
    for pkt in encoded.drain(..) {
        if guard.push(pkt) {
            count += 1;
        }
    }
    Ok(count)
}
