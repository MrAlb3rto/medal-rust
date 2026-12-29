//! Diagnostic MP4 only. Input to the sink writer is already H.264.
use super::*;
use std::path::{Path, PathBuf};
use windows::core::{HSTRING, Interface};

struct Mux {
    path: PathBuf,
    writer: IMFSinkWriter,
    stream: u32,
}

impl Mux {
    fn new(t: &IMFMediaType, cfg: Config) -> Result<Self> {
        let dir = std::env::current_dir()
            .map_err(|e| fail(&e.to_string()))?
            .join("clips");
        std::fs::create_dir_all(&dir).map_err(|e| fail(&e.to_string()))?;
        let id = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| fail("Reloj inválido"))?
            .as_nanos();
        let path = dir.join(format!(
            "diagnostic-{}p{}-{id}.partial.mp4",
            cfg.height, cfg.fps
        ));
        if path.exists() {
            return Err(fail("El archivo de destino ya existe"));
        }
        let url = HSTRING::from(path.as_os_str());
        // SAFETY: local generated filename. Use the same compressed media type
        // at both ends with transforms disabled; no second encoder.
        unsafe {
            let a = attrs()?;
            a.SetUINT32(&MF_READWRITE_DISABLE_CONVERTERS, 1)?;
            let writer = MFCreateSinkWriterFromURL(&url, None, &a)?;
            let stream = writer.AddStream(t)?;
            writer.SetInputMediaType(stream, t, None)?;
            writer.BeginWriting()?;
            Ok(Self {
                path,
                writer,
                stream,
            })
        }
    }

    fn write(&self, s: &IMFSample, duration: i64) -> Result<()> {
        // SAFETY: owned output sample, single ordered writer on the MTA.
        unsafe {
            s.SetSampleDuration(duration)?;
            self.writer.WriteSample(self.stream, s)
        }
    }
}

pub(super) struct Output {
    config: Config,
    mux: Option<Mux>,
    previous: Option<IMFSample>,
    last: i64,
    frames: u64,
    keys: u64,
    bytes: u64,
    latency: Duration,
    peak: Duration,
    start: Instant,
    timestamps: Vec<i64>,
    e2e_samples_us: Vec<u32>,
    mft_samples_us: Vec<u32>,
    mft_time: Duration,
    mft_peak: Duration,
    implicit_dts: u64,
}

impl Output {
    pub fn new(config: Config) -> Self {
        let cap = (config.fps * config.seconds + 1) as usize;
        Self {
            config,
            mux: None,
            previous: None,
            last: -1,
            frames: 0,
            keys: 0,
            bytes: 0,
            latency: Duration::ZERO,
            peak: Duration::ZERO,
            start: Instant::now(),
            timestamps: Vec::with_capacity(cap),
            e2e_samples_us: Vec::with_capacity(cap),
            mft_samples_us: Vec::with_capacity(cap),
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
        if self.timestamps.len() >= self.timestamps.capacity() {
            return Err(fail("El diagnóstico superó el límite de timestamps"));
        }
        self.latency += latency;
        self.peak = self.peak.max(latency);
        self.e2e_samples_us
            .push(latency.as_micros().min(u128::from(u32::MAX)) as u32);
        self.mft_samples_us
            .push(mft.as_micros().min(u128::from(u32::MAX)) as u32);
        // SAFETY: read metadata and compressed byte count only. Reject any
        // observed reordering even when the driver refuses the B=0 control.
        unsafe {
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
            if self.mux.is_none() {
                if !key || pts != 0 {
                    return Err(fail("El stream no comienza en un keyframe a tiempo cero"));
                }
                let t = transform.GetOutputCurrentType(0)?;
                println!(
                    "SPS/PPS MFT={} bytes",
                    t.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER)?
                );
                self.mux = Some(Mux::new(&t, self.config)?);
            }
            if key {
                self.keys += 1;
                println!("Keyframe #{} PTS={pts} DTS={dts}", self.frames);
            }
            self.bytes += u64::from(sample.GetTotalLength()?);
            if let Some(prev) = self.previous.replace(sample) {
                self.mux.as_ref().unwrap().write(&prev, pts - self.last)?;
            }
            self.frames += 1;
            self.last = pts;
            self.timestamps.push(pts);
        }
        Ok(())
    }

    pub fn finish(mut self) -> Result<()> {
        let mux = self
            .mux
            .ok_or_else(|| fail("Sin fotogramas H.264 para finalizar"))?;
        mux.write(&self.previous.unwrap(), self.config.period())?;
        // SAFETY: all samples were submitted, finalize once and release before reopening.
        unsafe {
            mux.writer.Finalize()?;
        }
        drop(mux.writer);
        let seconds = self.start.elapsed().as_secs_f64();
        let (e2e_p50, e2e_p95) = percentiles_ms(&mut self.e2e_samples_us);
        let (mft_p50, mft_p95) = percentiles_ms(&mut self.mft_samples_us);
        println!("DTS inferidos por orden FIFO={}", self.implicit_dts);
        println!(
            "H264 salida={} fps_pared={:.2} claves={} bytes={} latencia_ms(media/p50/p95/max)={:.3}/{e2e_p50:.3}/{e2e_p95:.3}/{:.3}",
            self.frames,
            self.frames as f64 / seconds,
            self.keys,
            self.bytes,
            self.latency.as_secs_f64() * 1000. / self.frames as f64,
            self.peak.as_secs_f64() * 1000.
        );
        println!(
            "ProcessInput→salida_ms(media/p50/p95/max)={:.3}/{mft_p50:.3}/{mft_p95:.3}/{:.3}",
            self.mft_time.as_secs_f64() * 1000. / self.frames as f64,
            self.mft_peak.as_secs_f64() * 1000.
        );
        check_in_child(&mux.path, self.config, &self.timestamps)?;
        let dest = mux.path.with_extension("").with_extension("mp4");
        if dest.exists() {
            return Err(fail("Ya existe el destino del diagnóstico"));
        }
        std::fs::rename(&mux.path, &dest).map_err(|e| fail(&e.to_string()))?;
        println!("MP4 verificado: {}", dest.display());
        Ok(())
    }
}

fn percentiles_ms(samples_us: &mut [u32]) -> (f64, f64) {
    if samples_us.is_empty() {
        return (0.0, 0.0);
    }
    samples_us.sort_unstable();
    let n = samples_us.len();
    let p50 = samples_us[n / 2] as f64 / 1000.0;
    let p95 = samples_us[(n * 95) / 100] as f64 / 1000.0;
    (p50, p95)
}

// The decoder's driver allocations must not persist across capture sessions.
// Bound the pipe to timestamps only (at most 1801 i64s), never video data.
fn check_in_child(path: &Path, cfg: Config, pts: &[i64]) -> Result<()> {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let io = |e: std::io::Error| fail(&e.to_string());
    let mut child = Command::new(std::env::current_exe().map_err(io)?)
        .arg("--check-output")
        .arg(path.file_name().unwrap())
        .arg(format!("{}p{}", cfg.height, cfg.fps))
        .stdin(Stdio::piped())
        .spawn()
        .map_err(io)?;
    let sent = {
        let mut input = std::io::BufWriter::new(child.stdin.take().unwrap());
        pts.iter()
            .try_for_each(|pts| input.write_all(&pts.to_le_bytes()))
            .and_then(|_| input.flush())
    };
    let status = child.wait().map_err(io)?;
    sent.map_err(io)?;
    if !status.success() {
        return Err(fail("El verificador MP4 falló. Se conserva .partial.mp4"));
    }
    Ok(())
}

pub(crate) fn check_output(filename: &std::ffi::OsStr, cfg: Config) -> Result<()> {
    use std::io::Read;
    let filename = filename.to_str().ok_or_else(|| fail("Nombre inválido"))?;
    if !filename.starts_with("diagnostic-")
        || !filename.ends_with(".partial.mp4")
        || !filename
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
    {
        return Err(fail("Solo se verifican diagnósticos locales"));
    }
    let path = std::env::current_dir()
        .map_err(|e| fail(&e.to_string()))?
        .join("clips")
        .join(filename);
    let mut data = Vec::new();
    std::io::stdin()
        .take(1801 * 8 + 1)
        .read_to_end(&mut data)
        .map_err(|e| fail(&e.to_string()))?;
    if data.is_empty() || !data.len().is_multiple_of(8) {
        return Err(fail("Tabla de tiempos inválida"));
    }
    let timestamps: Vec<i64> = data
        .as_chunks::<8>()
        .0
        .iter()
        .copied()
        .map(i64::from_le_bytes)
        .collect();
    let frames = timestamps.len() as u64;
    let expected = timestamps
        .last()
        .unwrap()
        .checked_add(cfg.period())
        .ok_or_else(|| fail("Duración inválida"))?;
    let (device, _wrapper) = crate::capture::device()?;
    gpu::protect(&device)?;
    let manager = gpu::manager(&device)?;
    let url = HSTRING::from(path.as_os_str());
    let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    // SAFETY: the source reader owns its decoder and reads only our finalized
    // file. Verify DXGI buffers without locking any uncompressed pixel data.
    unsafe {
        let a = attrs()?;
        a.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &manager)?;
        let reader = MFCreateSourceReaderFromURL(&url, &a)?;
        let native = reader.GetNativeMediaType(stream, 0)?;
        let size = native.GetUINT64(&MF_MT_FRAME_SIZE)?;
        let header = native.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER)?;
        let rate = native.GetUINT64(&MF_MT_FRAME_RATE)?;
        if native.GetGUID(&MF_MT_SUBTYPE)? != MFVideoFormat_H264
            || header == 0
            || size >> 32 != u64::from(cfg.width)
            || size as u32 != cfg.height
        {
            return Err(fail("Tipo H.264, cabecera o dimensiones MP4 incorrectas"));
        }
        let decoded = MFCreateMediaType()?;
        decoded.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        decoded.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
        reader.SetCurrentMediaType(stream, None, &decoded)?;
        let mut count = 0;
        let mut last = -1;
        let mut end = 0;
        let mut eos = false;
        let mut max_error = 0u64;
        for _ in 0..frames + 32 {
            let mut flags = 0;
            let mut sample = None;
            reader.ReadSample(stream, 0, None, Some(&mut flags), None, Some(&mut sample))?;
            if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                return Err(fail("Error de decodificación MP4"));
            }
            if let Some(sample) = sample {
                let pts = sample.GetSampleTime()?;
                if pts <= last || (count == 0 && pts != 0) {
                    return Err(fail("PTS MP4 no monotónicos o sin normalizar"));
                }
                let _surface: IMFDXGIBuffer = sample.GetBufferByIndex(0)?.cast()?;
                let reference = timestamps
                    .get(count as usize)
                    .ok_or_else(|| fail("MP4 contiene frames adicionales"))?;
                max_error = max_error.max(pts.abs_diff(*reference));
                last = pts;
                end = pts + sample.GetSampleDuration()?;
                count += 1;
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                eos = true;
                break;
            }
        }
        println!(
            "Decodificado H264 {}x{} NV12 DXGI frames={count} duración={:.4}s FPS_real={:.3} FPS_metadatos={}/{} SPS/PPS={header} bytes",
            size >> 32,
            size as u32,
            end as f64 / TICKS as f64,
            count as f64 * TICKS as f64 / end as f64,
            rate >> 32,
            rate as u32
        );
        println!("Error máximo PTS del MP4={max_error} × 100ns");
        if !eos
            || rate >> 32 == 0
            || rate as u32 == 0
            || count != frames
            || max_error > 10_000
            || end.abs_diff(expected) > cfg.period() as u64
        {
            return Err(fail(
                "FPS, duración, timestamps o conteo de frames MP4 incorrectos",
            ));
        }
    }
    Ok(())
}
