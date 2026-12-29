#[cfg(not(all(target_os = "windows", target_arch = "x86_64", target_env = "msvc")))]
compile_error!("ClipApp requires Windows 11 x64/MSVC.");

mod capture;
mod desktop;
mod encoder;
mod metrics;

use capture::Capture;
use desktop::{Event, Tray, Window};
use metrics::Report;
use std::time::Instant;
use windows::{
    Graphics::Capture::GraphicsCaptureSession,
    System::Profile::AnalyticsInfo,
    Win32::{
        Foundation::E_FAIL,
        System::{
            SystemInformation::IMAGE_FILE_MACHINE_AMD64,
            Threading::{GetCurrentProcess, IsWow64Process2},
            WinRT::{RO_INIT_SINGLETHREADED, RO_INIT_TYPE, RoInitialize, RoUninitialize},
        },
    },
    core::{Error, Result},
};

struct Apartment(std::marker::PhantomData<*mut ()>);
impl Apartment {
    fn new(kind: RO_INIT_TYPE) -> Result<Self> {
        // SAFETY: initialize once per participating thread before using WinRT.
        unsafe { RoInitialize(kind)? };
        Ok(Self(std::marker::PhantomData))
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: non-Send guard balances successful initialization on this thread.
        unsafe { RoUninitialize() };
    }
}

fn fail(message: &str) -> Error {
    Error::new(E_FAIL, message)
}

fn platform() -> Result<()> {
    let version = AnalyticsInfo::VersionInfo()?
        .DeviceFamilyVersion()?
        .to_string_lossy()
        .parse::<u64>()
        .map_err(|_| fail("Versión de Windows desconocida"))?;
    let build = (version >> 16) & 0xffff;
    let mut process = Default::default();
    let mut native = Default::default();
    // SAFETY: current process pseudo-handle and two distinct output slots.
    unsafe { IsWow64Process2(GetCurrentProcess(), &mut process, Some(&mut native))? };
    if version >> 48 != 10 || build < 22000 || native != IMAGE_FILE_MACHINE_AMD64 {
        return Err(fail("Se requiere Windows 11 x64"));
    }
    if !GraphicsCaptureSession::IsSupported()? {
        return Err(fail("WGC no disponible"));
    }
    println!("Windows build {build} · x64 · WGC disponible");
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if let [arg, file, preset] = args.as_slice()
        && arg == "--check-output"
    {
        let config = encoder::Config::parse(std::slice::from_ref(preset))?;
        let _apartment = Apartment::new(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED)?;
        let _mf = encoder::Runtime::new()?;
        return encoder::check_output(file, config);
    }
    if let [arg, options @ ..] = args.as_slice()
        && (arg == "--encode-test" || arg == "--encode-fixture")
    {
        let config = encoder::Config::parse(options)?;
        let _apartment = Apartment::new(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED)?;
        platform()?;
        let _mf = encoder::Runtime::new()?;
        return encoder::synthetic(config, arg == "--encode-fixture");
    }
    if matches!(args.as_slice(), [arg] if arg == "--encoders") {
        let _apartment = Apartment::new(RO_INIT_SINGLETHREADED)?;
        platform()?;
        let _mf = encoder::Runtime::new()?;
        return encoder::list();
    }
    let (mode, config) = match args.as_slice() {
        [arg, options @ ..] if arg == "--encode-pick" => {
            (Mode::Pick, Some(encoder::Config::parse(options)?))
        }
        [arg] if arg == "--encode-external" => (
            Mode::External,
            Some(encoder::Config::parse(&["720p30".into()])?),
        ),
        [arg, options @ ..] if arg == "--encode-window" => (
            if options.is_empty() {
                Mode::Probe
            } else {
                Mode::TimedWindow
            },
            Some(encoder::Config::parse(options)?),
        ),
        [] => {
            help();
            return Ok(());
        }
        [arg] if arg == "--help" || arg == "-h" => {
            help();
            return Ok(());
        }
        [arg] if arg == "--pick" => (Mode::Pick, None),
        [arg] if arg == "--self-test" => (Mode::Probe, None),
        _ => {
            help();
            return Err(fail("Argumentos no válidos"));
        }
    };
    let _apartment = Apartment::new(RO_INIT_SINGLETHREADED)?;
    platform()?;
    let _mf = config.map(|_| encoder::Runtime::new()).transpose()?;
    diagnose(mode, config)
}

fn help() {
    println!(
        "{} · Diagnóstico WGC/D3D11\n  --pick       Elegir ventana o monitor y capturar hasta salir\n  --self-test  Capturar solo una ventana sintética propia\nEspacio o clic en bandeja para pausar/reanudar. Esc o clic derecho para salir.\nSin audio. Solo los modos --encode-* escriben vídeo.\n  --encoders       Enumerar MFT H.264 hardware\n  --encode-test    Patrón GPU en tiempo real a MP4\n  --encode-fixture Patrón GPU sin reloj de pared (mismas opciones)\n  --encode-external Ventana WinForms de prueba en proceso propio\n  --encode-window  Autoprueba WGC o, con opciones, fuente propia temporizada\n  --encode-pick    Seleccionar y guardar un MP4 por sesión. Esc o X finaliza y verifica el segmento\nOpciones para --encode-test y --encode-pick: [720p30|720p60|1080p30|1080p60] [Mbps] [GOP_s] [segundos 1-3600]\nValores iniciales: 1080p60 15 2 6. Archivos en clips/.",
        clip_core::APP_NAME
    );
}

struct Probe {
    window: Option<Window>,
    start: Instant,
    odd: bool,
    resized: bool,
    resumed: bool,
}

impl Probe {
    fn animate(&mut self) -> Result<()> {
        if let Some(window) = &self.window {
            self.odd = !self.odd;
            window.animate(self.odd)?;
        }
        Ok(())
    }

    // Request the same pause/resume path as the interactive controls.
    fn should_toggle(&mut self, snapshot: Option<capture::Stats>) -> Result<bool> {
        let seconds = self.start.elapsed().as_secs();
        if seconds >= 16 {
            return Err(fail("Timeout esperando frames, resize, reinicio o Closed"));
        }
        let Some(window) = &self.window else {
            return Ok(false);
        };
        let Some(stats) = snapshot else {
            self.resumed = true;
            return Ok(true);
        };
        if stats.regressions > 0 {
            return Err(fail("Timestamp regresivo"));
        }
        if stats.format_mismatches > 0 {
            return Err(fail("Formato o tamaño de textura inesperado"));
        }
        if stats.frames_at_size < 2 || stats.latency_samples == 0 {
            return Ok(false);
        }
        if self.resumed {
            if seconds >= 8 {
                drop(self.window.take());
            }
        } else if !self.resized && seconds >= 2 {
            window.resize()?;
            self.resized = true;
        } else if self.resized && seconds >= 4 && stats.resizes > 0 {
            return Ok(true);
        }
        Ok(false)
    }
}

#[derive(PartialEq)]
enum Mode {
    Pick,
    External,
    Probe,
    TimedWindow,
}

fn diagnose(mode: Mode, config: Option<encoder::Config>) -> Result<()> {
    let test = mode == Mode::Probe;
    let owner = Window::owner(config.is_some())?;
    let mut fixture = None;
    let (mut probe, item) = if mode == Mode::External {
        let (child, item) = desktop::external_fixture()?;
        fixture = Some(child);
        (None, item)
    } else if test || mode == Mode::TimedWindow {
        let (window, item) = owner.test_source()?;
        (
            Some(Probe {
                window: Some(window),
                start: Instant::now(),
                odd: false,
                resized: false,
                resumed: false,
            }),
            item,
        )
    } else {
        let Some(item) = owner.pick()? else {
            println!("Selección cancelada. Sin captura.");
            return Ok(());
        };
        (None, item)
    };
    let (owner_wake, _wake_guard) = owner.wake_handle();
    let source = capture::Source::new(item, owner_wake)?;
    let mut tray = Tray::new(&owner)?;
    let mut report = Report::begin()?;
    let mut active = Some(Capture::start(&source, config)?);
    let mut began = Instant::now();
    loop {
        let event = desktop::next(&owner)?;
        if source.closed() || active.as_ref().is_some_and(Capture::finished) {
            if let Some(engine) = active.take() {
                let stats_fallback = engine.stats();
                let stats = match engine.stop() {
                    Ok(stats) => stats,
                    Err(e) if source.closed() && config.is_none() => {
                        eprintln!("Error concurrente al cerrar fuente: {e}");
                        stats_fallback
                    }
                    Err(e) => return Err(e),
                };
                println!(
                    "Fin de sesión · {} frames · {} descartes · {} resets · {} fmt_err",
                    stats.frames, stats.discarded, stats.device_resets, stats.format_mismatches
                );
                if test && stats.regressions > 0 {
                    return Err(fail("Timestamp regresivo"));
                }
                if test && stats.format_mismatches > 0 {
                    return Err(fail("Formato o tamaño de textura inesperado"));
                }
            }
            if !source.closed() {
                return Err(fail("Captura detenida inesperadamente"));
            }
            println!("Fuente cerrada.");
            if let Some(mut child) = fixture {
                if !child.wait().map_err(|e| fail(&e.to_string()))?.success() {
                    return Err(fail("El proceso WinForms falló"));
                }
                println!("PASS: fuente WinForms externa cerrada.");
            }
            if test && let Some(probe) = probe {
                if probe.window.is_some() {
                    return Err(fail("Cierre prematuro de fuente"));
                }
                println!("PASS: texturas, timestamps, resize, pausa, reinicio y Closed.");
            }
            return Ok(());
        }
        match event {
            Event::Exit => {
                if let Some(engine) = active {
                    if config.is_some() {
                        println!(
                            "Fin anticipado. Drenando y verificando el MP4. Espera la confirmación antes de cerrar la consola."
                        );
                    }
                    report.print(engine.stats())?;
                    engine.stop()?;
                }
                if test {
                    return Err(fail("Autoprueba interrumpida"));
                }
                return Ok(());
            }
            Event::Animate => {
                if let Some(probe) = &mut probe {
                    probe.animate()?;
                }
                continue;
            }
            Event::Tick => {
                let stats = active.as_ref().map(Capture::stats);
                if let Some(stats) = stats {
                    report.print(stats)?;
                }
                if !test
                    && config.is_some_and(|cfg| began.elapsed().as_secs() >= u64::from(cfg.seconds))
                    && let Some(engine) = active.take()
                {
                    engine.stop()?;
                    return Ok(());
                }
                if !test {
                    continue;
                }
                let Some(probe) = &mut probe else {
                    continue;
                };
                if !probe.should_toggle(stats)? {
                    continue;
                }
            }
            Event::Toggle if !test => (),
            _ => continue,
        }

        if let Some(engine) = active.take() {
            let stats = engine.stop()?;
            if !test {
                report.print(stats)?;
            }
            tray.status(true)?;
            println!("Pausa. Sesión liberada.");
        } else {
            tray.status(false)?;
            report = Report::begin()?;
            active = Some(Capture::start(&source, config)?);
            began = Instant::now();
            println!("Nueva sesión.");
        }
    }
}
