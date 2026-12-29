//! Diagnostic MP4 only. Input to the sink writer is already H.264.
use super::*;
use std::{
    fs::File,
    io::{BufWriter, Read, Seek, Write},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};
use windows::Win32::Storage::FileSystem::FILE_FLAG_DELETE_ON_CLOSE;
use windows::core::{HSTRING, Interface};

pub(super) fn clips_dir() -> Result<PathBuf> {
    std::env::current_dir()
        .map(|cwd| cwd.join("clips"))
        .map_err(|e| fail(&format!("Resolver directorio de trabajo de ClipApp: {e}")))
}

pub(super) fn file_error(op: &str, path: &Path, e: std::io::Error) -> windows::core::Error {
    let code = e
        .raw_os_error()
        .map_or(windows::Win32::Foundation::E_FAIL, |v| {
            windows::core::HRESULT::from_components(1, 7, v as u32 & 0xffff)
        });
    windows::core::Error::new(code, format!("{op} '{}': {e}", path.display()))
}

pub(super) fn media_error(op: &str, path: &Path, e: windows::core::Error) -> windows::core::Error {
    windows::core::Error::new(e.code(), format!("{op} '{}': {e}", path.display()))
}

// The child inherits this file as stdin. The last handle closes it even on
// failure. The only data on disk besides the MP4 is one i64 per encoded PTS.
pub(super) fn timestamp_file(path: &Path) -> Result<File> {
    File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE.0)
        .open(path)
        .map_err(|e| file_error("Crear temporal de PTS", path, e))
}

struct Mux {
    path: PathBuf,
    writer: IMFSinkWriter,
    pts: BufWriter<File>,
    stream: u32,
}

impl Mux {
    fn new(t: &IMFMediaType, cfg: Config) -> Result<Self> {
        let dir = clips_dir()?;
        std::fs::create_dir_all(&dir)
            .map_err(|e| file_error("Crear directorio de clips", &dir, e))?;
        let id = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| fail("Reloj inválido"))?
            .as_nanos();
        let path = dir.join(format!(
            "diagnostic-{}p{}-{id}.partial.mp4",
            cfg.height, cfg.fps
        ));
        if path
            .try_exists()
            .map_err(|e| file_error("Comprobar MP4 temporal", &path, e))?
        {
            return Err(fail("El archivo de destino ya existe"));
        }
        let pts = BufWriter::with_capacity(8192, timestamp_file(&path.with_extension("pts.tmp"))?);
        let url = HSTRING::from(path.as_os_str());
        // SAFETY: local generated filename. Use the same compressed media type
        // at both ends with transforms disabled; no second encoder.
        unsafe {
            let a = attrs()?;
            a.SetUINT32(&MF_READWRITE_DISABLE_CONVERTERS, 1)?;
            let writer = MFCreateSinkWriterFromURL(&url, None, &a)
                .map_err(|e| media_error("MFCreateSinkWriterFromURL", &path, e))?;
            let stream = writer.AddStream(t)?;
            writer.SetInputMediaType(stream, t, None)?;
            writer
                .BeginWriting()
                .map_err(|e| media_error("BeginWriting", &path, e))?;
            Ok(Self {
                path,
                writer,
                pts,
                stream,
            })
        }
    }

    fn write(&self, s: &IMFSample, duration: i64) -> Result<()> {
        // SAFETY: owned output sample, single ordered writer on the MTA.
        unsafe {
            s.SetSampleDuration(duration)?;
            self.writer
                .WriteSample(self.stream, s)
                .map_err(|e| media_error("WriteSample", &self.path, e))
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
    e2e: Histogram,
    mft: Histogram,
    mft_time: Duration,
    mft_peak: Duration,
    implicit_dts: u64,
}

impl Output {
    pub fn new(config: Config) -> Self {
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
            e2e: Histogram::new(),
            mft: Histogram::new(),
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
        if self.frames >= u64::from(self.config.fps * self.config.seconds + 1) {
            return Err(fail("El diagnóstico superó el límite de timestamps"));
        }
        self.latency += latency;
        self.peak = self.peak.max(latency);
        self.e2e.record(latency);
        self.mft.record(mft);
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
            let mux = self.mux.as_mut().unwrap();
            mux.pts
                .write_all(&pts.to_le_bytes())
                .map_err(|e| file_error("Escribir PTS del MP4", &mux.path, e))?;
        }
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
        let mut mux = self
            .mux
            .ok_or_else(|| fail("Sin fotogramas H.264 para finalizar"))?;
        mux.write(&self.previous.unwrap(), self.config.period())?;
        // SAFETY: all samples were submitted, finalize once and release before reopening.
        unsafe {
            mux.writer
                .Finalize()
                .map_err(|e| media_error("Finalize", &mux.path, e))?;
        }
        drop(mux.writer);
        let seconds = self.start.elapsed().as_secs_f64();
        let (e2e_p50, e2e_p95) = self.e2e.percentiles_ms();
        let (mft_p50, mft_p95) = self.mft.percentiles_ms();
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
        mux.pts
            .rewind()
            .map_err(|e| file_error("Vaciar y rebobinar PTS del MP4", &mux.path, e))?;
        let pts = mux
            .pts
            .into_inner()
            .map_err(|e| file_error("Finalizar PTS del MP4", &mux.path, e.into_error()))?;
        if pts
            .metadata()
            .map_err(|e| file_error("Comprobar tamaño de PTS", &mux.path, e))?
            .len()
            != self.frames * 8
        {
            return Err(fail(
                "Tamaño de tabla PTS distinto del número de muestras codificadas",
            ));
        }
        check_in_child(&mux.path, self.config, pts)?;
        let dest = mux.path.with_extension("").with_extension("mp4");
        if dest
            .try_exists()
            .map_err(|e| file_error("Comprobar destino MP4", &dest, e))?
        {
            return Err(fail("Ya existe el destino del diagnóstico"));
        }
        std::fs::rename(&mux.path, &dest)
            .map_err(|e| file_error("Publicar MP4 verificado", &dest, e))?;
        println!("MP4 verificado: {}", dest.display());
        Ok(())
    }
}

// Fixed 0.1 ms bins to 1 s. The last bin includes the long tail, so
// its value is a lower bound. Means and maxima retain full precision.
pub(super) struct Histogram {
    bins: Box<[u32]>,
    count: u32,
}
impl Histogram {
    pub(super) fn new() -> Self {
        Self {
            bins: vec![0; 10_001].into_boxed_slice(),
            count: 0,
        }
    }
    pub(super) fn record(&mut self, time: Duration) {
        let bin = (time.as_micros() / 100).min(10_000) as usize;
        self.bins[bin] += 1;
        self.count += 1;
    }
    pub(super) fn percentiles_ms(&self) -> (f64, f64) {
        let quantile = |percent: u32| {
            let rank = self.count * percent / 100;
            let mut total = 0;
            for (bin, n) in self.bins.iter().enumerate() {
                total += n;
                if total > rank {
                    return bin as f64 / 10.;
                }
            }
            0.
        };
        (quantile(50), quantile(95))
    }
}

// Decode in a separate process to release driver allocations after each run.
pub(super) fn check_in_child(path: &Path, cfg: Config, pts: File) -> Result<()> {
    let exe = std::env::current_exe().map_err(|e| fail(&format!("Localizar verificador: {e}")))?;
    let status = std::process::Command::new(exe)
        .arg("--check-output")
        .arg(path.file_name().unwrap())
        .arg(format!("{}p{}", cfg.height, cfg.fps))
        .stdin(pts)
        .status()
        .map_err(|e| file_error("Ejecutar verificador MP4", path, e))?;
    if !status.success() {
        return Err(fail("El verificador MP4 falló. Se conserva .partial.mp4"));
    }
    Ok(())
}

fn next_pts(reader: &mut impl Read) -> Result<i64> {
    let mut bytes = [0; 8];
    reader
        .read_exact(&mut bytes)
        .map_err(|e| fail(&format!("Leer referencia PTS incompleta: {e}")))?;
    Ok(i64::from_le_bytes(bytes))
}

fn check_end(reader: &mut impl Read) -> Result<()> {
    if reader
        .read(&mut [0])
        .map_err(|e| fail(&format!("Comprobar fin de tabla PTS: {e}")))?
        != 0
    {
        return Err(fail("Sobran datos PTS al terminar el MP4"));
    }
    Ok(())
}

pub(crate) fn check_output(filename: &std::ffi::OsStr, cfg: Config) -> Result<()> {
    let filename = filename.to_str().ok_or_else(|| fail("Nombre inválido"))?;
    if !(filename.starts_with("diagnostic-") || filename.starts_with("clip-"))
        || !filename.ends_with(".partial.mp4")
        || !filename
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
    {
        return Err(fail("Solo se verifican diagnósticos o clips locales"));
    }
    let path = clips_dir()?.join(filename);
    let mut timestamps = std::io::stdin().lock();
    let report = crate::metrics::Report::begin()?;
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
        let reader = MFCreateSourceReaderFromURL(&url, &a)
            .map_err(|e| media_error("MFCreateSourceReaderFromURL", &path, e))?;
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
        let mut reference = -1;
        let mut last_report = Instant::now();
        for _ in 0..cfg.fps * MAX_SECONDS + 33 {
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
                reference = next_pts(&mut timestamps)?;
                max_error = max_error.max(pts.abs_diff(reference));
                last = pts;
                end = pts
                    .checked_add(sample.GetSampleDuration()?)
                    .ok_or_else(|| fail("Fin MP4 inválido"))?;
                count += 1;
                if last_report.elapsed() >= Duration::from_secs(5) {
                    report.resources("Verificador MP4")?;
                    last_report = Instant::now();
                }
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                eos = true;
                break;
            }
        }
        check_end(&mut timestamps)?;
        let expected = reference
            .checked_add(cfg.period())
            .ok_or_else(|| fail("Duración inválida"))?;
        report.resources("Verificador MP4")?;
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
            || count == 0
            || count > cfg.fps * MAX_SECONDS + 1
            || end <= 0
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_errors_preserve_operation_path_and_win32_code() {
        let path = Path::new(r"C:\example\clips");
        let err = file_error(
            "Crear directorio de clips",
            path,
            std::io::Error::from_raw_os_error(5),
        );
        assert_eq!(err.code(), windows::Win32::Foundation::E_ACCESSDENIED);
        assert!(err.to_string().contains("Crear directorio de clips"));
        assert!(err.to_string().contains(r"C:\example\clips"));
    }

    #[test]
    fn hour_of_pts_streams_in_order_and_temp_is_removed() {
        let path = std::env::temp_dir().join(format!("clipapp-pts-{}.tmp", std::process::id()));
        let mut writer = BufWriter::with_capacity(8192, timestamp_file(&path).unwrap());
        let frames = 60 * i64::from(MAX_SECONDS);
        for n in 0..frames {
            writer.write_all(&(n * TICKS / 60).to_le_bytes()).unwrap();
        }
        writer.rewind().unwrap();
        assert_eq!(
            writer.get_ref().metadata().unwrap().len(),
            frames as u64 * 8
        );
        let mut reader = std::io::BufReader::new(writer.into_inner().unwrap());
        for n in 0..frames {
            assert_eq!(next_pts(&mut reader).unwrap(), n * TICKS / 60);
        }
        check_end(&mut reader).unwrap();
        drop(reader);
        assert!(!path.try_exists().unwrap());
    }

    #[test]
    fn rejects_missing_truncated_and_extra_timestamps() {
        for len in 0..8 {
            assert!(next_pts(&mut &[0; 8][..len]).is_err());
        }
        assert!(check_end(&mut &[1][..]).is_err());
        assert!(check_end(&mut &[1; 8][..]).is_err());
    }

    #[test]
    fn fixed_histogram_tracks_rank_and_handles_outliers() {
        let mut samples = Histogram::new();
        assert_eq!(samples.percentiles_ms(), (0., 0.));
        for n in 0..216_000 {
            samples.record(Duration::from_micros((n % 100) * 100 + 99));
        }
        assert_eq!(samples.percentiles_ms(), (5., 9.5));
        assert_eq!(samples.bins.len(), 10_001);
        samples.record(Duration::from_secs(8));
        assert_eq!(samples.bins[10_000], 1);
    }
}
