//! In-memory replay sink and asynchronous zero-re-encode MP4 exporter.
use super::*;
use clip_core::{
    audio::AudioSnapshot,
    replay::{
        DEFAULT_REPLAY_MAX_BYTES, Packet, ReplayBuffer, ReplayConfig, ReplayStats, Snapshot,
        StreamConfig,
    },
};
use std::{
    fs::File,
    io::{BufWriter, Seek, Write},
    path::PathBuf,
    sync::mpsc::TrySendError,
};
use windows::core::HSTRING;

/// Maximum queued/in-flight MP4 exports at once.
const MAX_PENDING_EXPORTS: usize = 2;

/// Compressed packet held briefly until the next packet's PTS gives its exact duration.
struct PendingPacket {
    data: Arc<[u8]>,
    pts: i64,
    dts: i64,
    keyframe: bool,
}

impl PendingPacket {
    fn into_packet(self, duration: i64) -> Packet {
        Packet {
            data: self.data,
            pts: self.pts,
            dts: self.dts,
            duration,
            keyframe: self.keyframe,
        }
    }
}

/// Shared handle allowing the UI/hotkey thread to request a snapshot without
/// touching the encoder or D3D11 device.
#[derive(Clone)]
pub struct ReplayHandle {
    state: Arc<Mutex<ReplayState>>,
}

struct ReplayState {
    buffer: ReplayBuffer,
    pending: Option<PendingPacket>,
    nominal_period: i64,
    origin_qpc: Option<i64>,
}

impl ReplayHandle {
    pub fn new(target_seconds: u32, max_bytes: usize, fps: u32) -> Result<Self> {
        let cfg = ReplayConfig::new(target_seconds, max_bytes)
            .ok_or_else(|| fail("Duración o presupuesto de replay no válidos (1-600 s)"))?;
        Ok(Self {
            state: Arc::new(Mutex::new(ReplayState {
                buffer: ReplayBuffer::new(cfg),
                pending: None,
                nominal_period: TICKS / i64::from(fps.max(1)),
                origin_qpc: None,
            })),
        })
    }

    pub fn default_budget(target_seconds: u32, fps: u32) -> Result<Self> {
        Self::new(target_seconds, DEFAULT_REPLAY_MAX_BYTES, fps)
    }

    /// Records the raw QPC timestamp of the first captured video frame in this segment.
    pub fn set_origin_qpc(&self, qpc_pts: i64) {
        let mut guard = self.state.lock().expect("replay lock");
        if guard.origin_qpc.is_none() {
            guard.origin_qpc = Some(qpc_pts);
        }
    }

    pub fn origin_qpc(&self) -> Option<i64> {
        self.state.lock().expect("replay lock").origin_qpc
    }

    pub fn stats(&self) -> ReplayStats {
        self.state.lock().expect("replay lock").buffer.stats()
    }

    /// Takes a zero-payload-copy snapshot (`Arc<[u8]>` clones only) covering up
    /// to `requested_seconds`, including the latest in-flight packet.
    pub fn snapshot(&self, requested_seconds: u32) -> Option<Snapshot> {
        let guard = self.state.lock().expect("replay lock");
        let trailing = guard.pending.as_ref().map(|p| Packet {
            data: p.data.clone(),
            pts: p.pts,
            dts: p.dts,
            duration: guard.nominal_period,
            keyframe: p.keyframe,
        });
        guard.buffer.snapshot(requested_seconds, trailing)
    }

    /// Clears buffered history (used on pause/resume or segment reset).
    pub fn reset(&self) {
        let mut guard = self.state.lock().expect("replay lock");
        guard.pending = None;
        guard.origin_qpc = None;
        guard.buffer.clear();
    }
}

/// Sink used by `transform::Hardware` when running in replay mode.
/// Performs no disk I/O and never blocks the WGC capture thread.
pub(super) struct ReplaySink {
    config: Config,
    handle: ReplayHandle,
    initialized: bool,
    last: i64,
    frames: u64,
    keys: u64,
    bytes: u64,
    latency: Duration,
    peak: Duration,
    e2e: mp4::Histogram,
    mft: mp4::Histogram,
    mft_time: Duration,
    mft_peak: Duration,
    implicit_dts: u64,
}

impl ReplaySink {
    pub fn new(config: Config, handle: ReplayHandle) -> Self {
        handle.reset();
        Self {
            config,
            handle,
            initialized: false,
            last: -1,
            frames: 0,
            keys: 0,
            bytes: 0,
            latency: Duration::ZERO,
            peak: Duration::ZERO,
            e2e: mp4::Histogram::new(),
            mft: mp4::Histogram::new(),
            mft_time: Duration::ZERO,
            mft_peak: Duration::ZERO,
            implicit_dts: 0,
        }
    }

    pub fn packet(
        &mut self,
        transform: &IMFTransform,
        sample: IMFSample,
        expected: i64,
        arrival: Instant,
        submitted: Instant,
    ) -> Result<()> {
        let latency = arrival.elapsed();
        let mft = submitted.elapsed();
        self.mft_time += mft;
        self.mft_peak = self.mft_peak.max(mft);
        self.latency += latency;
        self.peak = self.peak.max(latency);
        self.e2e.record(latency);
        self.mft.record(mft);

        // SAFETY: read compressed metadata and copy only the encoded H.264 bytes
        // into an immutable Arc<[u8]>. Unlocks the buffer even on error.
        let (pts, dts, key, payload, seq_header) = unsafe {
            let pts = sample.GetSampleTime()?;
            let dts = match sample.GetUINT64(&MFSampleExtension_DecodeTimestamp) {
                Ok(v) => v as i64,
                Err(e) if e.code() == MF_E_ATTRIBUTENOTFOUND => {
                    self.implicit_dts += 1;
                    pts
                }
                Err(e) => return Err(e),
            };
            if pts != expected || pts <= self.last || dts != pts {
                return Err(fail(&format!(
                    "Orden H.264 inesperado: PTS={pts} DTS={dts} esperado={expected}"
                )));
            }
            let key = match sample.GetUINT32(&MFSampleExtension_CleanPoint) {
                Ok(v) => v != 0,
                Err(e) if e.code() == MF_E_ATTRIBUTENOTFOUND => false,
                Err(e) => return Err(e),
            };
            let seq_header = if !self.initialized {
                if !key || pts != 0 {
                    return Err(fail("El stream no comienza en un keyframe a tiempo cero"));
                }
                let t = transform.GetOutputCurrentType(0)?;
                let len = t.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER)? as usize;
                let mut hdr = vec![0u8; len];
                t.GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut hdr, None)?;
                println!("SPS/PPS replay={len} bytes");
                Some(Arc::<[u8]>::from(hdr))
            } else {
                None
            };
            let buffer = sample.ConvertToContiguousBuffer()?;
            let mut ptr = std::ptr::null_mut();
            let mut len = 0u32;
            buffer.Lock(&mut ptr, None, Some(&mut len))?;
            let bytes = std::slice::from_raw_parts(ptr, len as usize).to_vec();
            let _ = buffer.Unlock();
            (pts, dts, key, Arc::<[u8]>::from(bytes), seq_header)
        };

        if let Some(sequence_header) = seq_header {
            let stream = StreamConfig {
                width: self.config.width,
                height: self.config.height,
                fps: self.config.fps,
                bitrate: self.config.bitrate,
                sequence_header,
            };
            let mut guard = self.handle.state.lock().expect("replay lock");
            guard.nominal_period = self.config.period();
            guard.buffer.set_stream(stream);
            self.initialized = true;
        }

        let payload_len = payload.len() as u64;
        {
            let mut guard = self.handle.state.lock().expect("replay lock");
            let next = PendingPacket {
                data: payload,
                pts,
                dts,
                keyframe: key,
            };
            if let Some(prev) = guard.pending.replace(next) {
                let dur = pts - prev.pts;
                guard.buffer.push(prev.into_packet(dur));
            }
        }

        if key {
            self.keys += 1;
        }
        self.bytes += payload_len;
        self.frames += 1;
        self.last = pts;
        Ok(())
    }

    pub fn progress(&self, stale: u64) -> Progress {
        Progress {
            encoded: self.frames,
            total: self.latency,
            mft: self.mft_time,
            stale,
            ..Progress::default()
        }
    }

    pub fn finish(self) -> Result<()> {
        // Flush the final in-flight packet using the nominal frame period.
        let stats = {
            let mut guard = self.handle.state.lock().expect("replay lock");
            let period = guard.nominal_period;
            if let Some(prev) = guard.pending.take() {
                guard.buffer.push(prev.into_packet(period));
            }
            guard.buffer.stats()
        };
        let (e2e_p50, e2e_p95) = self.e2e.percentiles_ms();
        let (mft_p50, mft_p95) = self.mft.percentiles_ms();
        println!("DTS inferidos por orden FIFO={}", self.implicit_dts);
        println!(
            "Replay salida={} claves={} bytes={} latencia_ms(media/p50/p95/max)={:.3}/{e2e_p50:.3}/{e2e_p95:.3}/{:.3}",
            self.frames,
            self.keys,
            self.bytes,
            if self.frames > 0 {
                self.latency.as_secs_f64() * 1000. / self.frames as f64
            } else {
                0.0
            },
            self.peak.as_secs_f64() * 1000.
        );
        println!(
            "ProcessInput→salida_ms(media/p50/p95/max)={:.3}/{mft_p50:.3}/{mft_p95:.3}/{:.3}",
            if self.frames > 0 {
                self.mft_time.as_secs_f64() * 1000. / self.frames as f64
            } else {
                0.0
            },
            self.mft_peak.as_secs_f64() * 1000.
        );
        println!(
            "Buffer replay final: packets={} keyframes={} bytes={} ({:.2} MiB) dur={:.2}s evict_gops={} evict_pkts={}",
            stats.packets,
            stats.keyframes,
            stats.bytes,
            stats.bytes as f64 / 1_048_576.0,
            stats.duration_ticks as f64 / TICKS as f64,
            stats.evicted_gops,
            stats.evicted_packets
        );
        Ok(())
    }
}

/// Summary of one completed (or failed) asynchronous clip export.
#[derive(Debug)]
pub struct ExportSummary {
    pub path: PathBuf,
    pub frames: usize,
    pub audio_packets: usize,
    pub duration_secs: f64,
    pub bytes: u64,
    pub truncated: bool,
    pub elapsed: Duration,
    pub thumbnail: Option<super::thumb::Thumbnail>,
}

enum ExportMsg {
    Save {
        snapshot: Snapshot,
        audio: Option<AudioSnapshot>,
        requested_seconds: u32,
        output_dir: Option<PathBuf>,
    },
    Stop,
}

/// Asynchronous, bounded MP4 exporter that remuxes compressed H.264 packets
/// from a `Snapshot` without re-encoding.
pub struct ReplayExporter {
    tx: SyncSender<ExportMsg>,
    results: Receiver<Result<ExportSummary>>,
    worker: Option<JoinHandle<()>>,
}

impl ReplayExporter {
    pub fn start() -> Result<Self> {
        Self::start_with_wake(None)
    }

    /// Starts the async exporter, posting `EXPORT_DONE_MSG` to `wake` the instant each export completes.
    pub fn start_with_wake(wake: Option<crate::desktop::WakeOwner>) -> Result<Self> {
        let (tx, rx) = mpsc::sync_channel(MAX_PENDING_EXPORTS);
        let (res_tx, results) = mpsc::sync_channel(MAX_PENDING_EXPORTS + 2);
        let worker = thread::Builder::new()
            .name("mp4-export".into())
            .spawn(move || {
                let Ok(_apt) = Apartment::new(RO_INIT_MULTITHREADED) else {
                    let _ = res_tx.try_send(Err(fail("No se pudo inicializar COM en exportador")));
                    if let Some(w) = &wake {
                        w.notify_export_done();
                    }
                    return;
                };
                let Ok(_mf) = Runtime::new() else {
                    let _ = res_tx.try_send(Err(fail("No se pudo inicializar MF en exportador")));
                    if let Some(w) = &wake {
                        w.notify_export_done();
                    }
                    return;
                };
                while let Ok(msg) = rx.recv() {
                    match msg {
                        ExportMsg::Save {
                            snapshot,
                            audio,
                            requested_seconds,
                            output_dir,
                        } => {
                            let outcome =
                                write_snapshot(snapshot, audio, requested_seconds, output_dir);
                            let _ = res_tx.try_send(outcome);
                            if let Some(w) = &wake {
                                w.notify_export_done();
                            }
                        }
                        ExportMsg::Stop => break,
                    }
                }
            })
            .map_err(|e| fail(&e.to_string()))?;
        Ok(Self {
            tx,
            results,
            worker: Some(worker),
        })
    }

    /// Enqueues a clip export without blocking capture or encoding.
    pub fn save(
        &self,
        snapshot: Snapshot,
        audio: Option<AudioSnapshot>,
        requested_seconds: u32,
    ) -> Result<()> {
        self.save_to(snapshot, audio, requested_seconds, None)
    }

    /// Enqueues a clip export targeting `output_dir` (or default `clips/` if `None`).
    pub fn save_to(
        &self,
        snapshot: Snapshot,
        audio: Option<AudioSnapshot>,
        requested_seconds: u32,
        output_dir: Option<PathBuf>,
    ) -> Result<()> {
        match self.tx.try_send(ExportMsg::Save {
            snapshot,
            audio,
            requested_seconds,
            output_dir,
        }) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(_)) => Err(fail(
                "Exportación ocupada (máx. 2 clips pendientes). Espera a que termine el guardado actual.",
            )),
            Err(TrySendError::Disconnected(_)) => Err(fail("Exportador MP4 cerrado")),
        }
    }

    /// Polls any finished export notifications without blocking.
    pub fn poll_results(&self) -> Vec<Result<ExportSummary>> {
        let mut out = Vec::new();
        while let Ok(r) = self.results.try_recv() {
            out.push(r);
        }
        out
    }

    /// Stops the worker after finishing all already-queued exports.
    pub fn finish(mut self) -> Vec<Result<ExportSummary>> {
        if let Some(worker) = self.worker.take() {
            let _ = self.tx.send(ExportMsg::Stop);
            let _ = worker.join();
        }
        self.poll_results()
    }
}

impl Drop for ReplayExporter {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            let _ = self.tx.send(ExportMsg::Stop);
            let _ = worker.join();
        }
    }
}

fn compressed_type(stream: &StreamConfig) -> Result<IMFMediaType> {
    // SAFETY: reconstruct compressed H.264 media type solely from captured stream
    // parameters and SPS/PPS sequence header. No encoder is instantiated.
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
        t.SetUINT64(
            &MF_MT_FRAME_SIZE,
            (u64::from(stream.width) << 32) | u64::from(stream.height),
        )?;
        t.SetUINT64(&MF_MT_FRAME_RATE, (u64::from(stream.fps) << 32) | 1)?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1 << 32) | 1)?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_AVG_BITRATE, stream.bitrate)?;
        t.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_Main.0 as u32)?;
        t.SetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &stream.sequence_header)?;
        Ok(t)
    }
}

fn write_snapshot(
    snapshot: Snapshot,
    audio: Option<AudioSnapshot>,
    requested_seconds: u32,
    output_dir: Option<PathBuf>,
) -> Result<ExportSummary> {
    let started = Instant::now();
    if snapshot.packets.is_empty() {
        return Err(fail("Snapshot de replay vacío"));
    }
    let dir = match output_dir {
        Some(p) => p,
        None => mp4::clips_dir()?,
    };
    std::fs::create_dir_all(&dir)
        .map_err(|e| mp4::file_error("Crear directorio de clips", &dir, e))?;
    let id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| fail("Reloj inválido"))?
        .as_nanos();
    let partial = dir.join(format!(
        "clip-{}p{}-{}s-{id}.partial.mp4",
        snapshot.config.height, snapshot.config.fps, requested_seconds
    ));
    if partial
        .try_exists()
        .map_err(|e| mp4::file_error("Comprobar clip temporal", &partial, e))?
    {
        return Err(fail("El archivo de clip ya existe"));
    }
    let mut pts_writer = BufWriter::with_capacity(
        8192,
        mp4::timestamp_file(&partial.with_extension("pts.tmp"))?,
    );
    let media_type = compressed_type(&snapshot.config)?;
    let audio_media_type = audio
        .as_ref()
        .map(|a| crate::audio::aac::compressed_media_type(&a.config))
        .transpose()?;
    let audio_packet_count = audio.as_ref().map_or(0, |a| a.packets.len());
    let url = HSTRING::from(partial.as_os_str());
    let origin = snapshot.origin_pts;
    let mut total_bytes = 0u64;

    // SAFETY: mux already-compressed H.264 (and optional AAC) packets with converters
    // disabled. Zero re-encoding occurs. Every buffer Lock is paired with Unlock.
    let writer = unsafe {
        let a = attrs()?;
        a.SetUINT32(&MF_READWRITE_DISABLE_CONVERTERS, 1)?;
        let writer = MFCreateSinkWriterFromURL(&url, None, &a)
            .map_err(|e| mp4::media_error("MFCreateSinkWriterFromURL", &partial, e))?;
        let v_stream = writer.AddStream(&media_type)?;
        writer.SetInputMediaType(v_stream, &media_type, None)?;
        let a_stream = if let Some(amt) = &audio_media_type {
            let s = writer.AddStream(amt)?;
            writer.SetInputMediaType(s, amt, None)?;
            Some(s)
        } else {
            None
        };
        writer
            .BeginWriting()
            .map_err(|e| mp4::media_error("BeginWriting", &partial, e))?;

        let write_buf = |stream: u32, data: &[u8], pts: i64, dur: i64, key: bool| -> Result<()> {
            let buf = MFCreateMemoryBuffer(data.len() as u32)?;
            let mut ptr = std::ptr::null_mut();
            buf.Lock(&mut ptr, None, None)?;
            std::ptr::copy_nonoverlapping(data.as_ptr(), ptr, data.len());
            let _ = buf.Unlock();
            buf.SetCurrentLength(data.len() as u32)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buf)?;
            sample.SetSampleTime(pts)?;
            sample.SetSampleDuration(dur)?;
            if key {
                sample.SetUINT32(&MFSampleExtension_CleanPoint, 1)?;
            }
            writer
                .WriteSample(stream, &sample)
                .map_err(|e| mp4::media_error("WriteSample", &partial, e))
        };

        // Interleave video and audio in ascending rebased PTS order.
        let v_pkts = &snapshot.packets;
        let a_pkts = audio.as_ref().map_or(&[][..], |a| a.packets.as_slice());
        let mut vi = 0usize;
        let mut ai = 0usize;
        while vi < v_pkts.len() || ai < a_pkts.len() {
            let next_v = v_pkts.get(vi).and_then(|p| p.pts.checked_sub(origin));
            let next_a = a_pkts.get(ai).map(|p| p.qpc_pts);
            let take_video = match (next_v, next_a) {
                (Some(vp), Some(ap)) => vp <= ap,
                (Some(_), None) => true,
                (None, Some(_)) => false,
                (None, None) => break,
            };
            if take_video {
                let p = &v_pkts[vi];
                let rebased = next_v.ok_or_else(|| fail("Timestamp rebobinado inválido"))?;
                write_buf(v_stream, &p.data, rebased, p.duration, p.keyframe)?;
                pts_writer
                    .write_all(&rebased.to_le_bytes())
                    .map_err(|e| mp4::file_error("Escribir PTS del clip", &partial, e))?;
                total_bytes += p.data.len() as u64;
                vi += 1;
            } else if let Some(stream) = a_stream {
                let p = &a_pkts[ai];
                write_buf(stream, &p.data, p.qpc_pts, p.duration, true)?;
                total_bytes += p.data.len() as u64;
                ai += 1;
            } else {
                break;
            }
        }
        writer
            .Finalize()
            .map_err(|e| mp4::media_error("Finalize", &partial, e))?;
        writer
    };
    drop(writer);

    pts_writer
        .rewind()
        .map_err(|e| mp4::file_error("Rebobinar PTS del clip", &partial, e))?;
    let pts_file: File = pts_writer
        .into_inner()
        .map_err(|e| mp4::file_error("Finalizar PTS del clip", &partial, e.into_error()))?;
    let verify_cfg = Config {
        width: snapshot.config.width,
        height: snapshot.config.height,
        fps: snapshot.config.fps,
        bitrate: snapshot.config.bitrate,
        gop: snapshot.config.fps * 2,
        seconds: (snapshot.actual_duration_ticks / TICKS + 2).clamp(1, i64::from(MAX_SECONDS))
            as u32,
    };
    mp4::check_in_child(&partial, verify_cfg, pts_file)?;

    let dest = partial.with_extension("").with_extension("mp4");
    if dest
        .try_exists()
        .map_err(|e| mp4::file_error("Comprobar destino MP4", &dest, e))?
    {
        return Err(fail("Ya existe el destino del clip"));
    }
    std::fs::rename(&partial, &dest)
        .map_err(|e| mp4::file_error("Publicar clip MP4 verificado", &dest, e))?;

    // Extract a real frame thumbnail strictly after final publication.
    // Failure here never invalidates the already-saved clip.
    let thumbnail = match super::thumb::extract_thumbnail(&dest) {
        Ok(t) => Some(t),
        Err(e) => {
            eprintln!(
                "Aviso: no se pudo generar miniatura de '{}': {e}",
                dest.display()
            );
            None
        }
    };

    Ok(ExportSummary {
        path: dest,
        frames: snapshot.packets.len(),
        audio_packets: audio_packet_count,
        duration_secs: snapshot.actual_duration_ticks as f64 / TICKS as f64,
        bytes: total_bytes,
        truncated: snapshot.truncated,
        elapsed: started.elapsed(),
        thumbnail,
    })
}
