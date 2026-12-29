#![cfg_attr(not(test), windows_subsystem = "windows")]
#[cfg(not(all(target_os = "windows", target_arch = "x86_64", target_env = "msvc")))]
compile_error!("ClipApp requires Windows 11 x64/MSVC.");

mod audio;
mod capture;
mod config;
mod desktop;
mod dropdown;
mod encoder;
mod library;
mod metrics;
mod session;
mod source_picker;
mod toast;
mod ui;

use capture::Capture;
use clip_core::session::{SessionEvent, SessionState, TransitionOutcome, transition};
use desktop::{Event, Tray, Window, WindowMode};
use metrics::Report;
use std::time::Instant;
use windows::{
    Graphics::Capture::GraphicsCaptureSession,
    System::Profile::AnalyticsInfo,
    Win32::{
        Foundation::E_FAIL,
        System::{
            Console::{ATTACH_PARENT_PROCESS, AttachConsole},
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

fn attach_parent_console_if_cli(args: &[std::ffi::OsString]) {
    let is_gui_only =
        args.is_empty() || matches!(args, [a] if a == "--ui" || a == "--tray" || a == "--library");
    if !is_gui_only {
        // SAFETY: only attaches to the launching terminal when invoked with CLI flags;
        // double-clicking clipapp.exe never opens or allocates a console window.
        let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    attach_parent_console_if_cli(&args);
    if args.is_empty() {
        let _apartment = Apartment::new(RO_INIT_SINGLETHREADED)?;
        platform()?;
        let _mf = encoder::Runtime::new()?;
        return ui::run(false, ui::InitialTab::Settings);
    }
    if let [arg, file, preset] = args.as_slice()
        && arg == "--check-output"
    {
        let config = encoder::Config::parse(std::slice::from_ref(preset))?;
        let _apartment = Apartment::new(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED)?;
        let _mf = encoder::Runtime::new()?;
        return encoder::check_output(file, config);
    }
    if let [arg, options @ ..] = args.as_slice()
        && arg == "--replay-test"
    {
        // Args: [preset] [Mbps] [GOP_s] [clip_s] [run_s]
        let (cfg, clip_s, run_s) = parse_replay_args(options, true)?;
        let _apartment = Apartment::new(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED)?;
        platform()?;
        let _mf = encoder::Runtime::new()?;
        return encoder::replay_synthetic(cfg, clip_s, run_s);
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
    if let [arg, rest @ ..] = args.as_slice()
        && arg == "--hotkey-test"
    {
        let spec = match rest {
            [] => clip_core::hotkey::Hotkey::default(),
            [raw] => {
                clip_core::hotkey::Hotkey::parse(&raw.to_string_lossy()).map_err(|m| fail(&m))?
            }
            _ => return Err(fail("Uso: --hotkey-test [COMBINACION]")),
        };
        let _apartment = Apartment::new(RO_INIT_SINGLETHREADED)?;
        platform()?;
        return desktop::self_test_hotkey(spec);
    }
    if matches!(args.as_slice(), [arg] if arg == "--config-test") {
        return config::self_test_config();
    }
    if matches!(args.as_slice(), [arg] if arg == "--clips") {
        let cfg_path = config::default_config_path();
        let (cfg, _) = config::load(&cfg_path).unwrap_or_default();
        return library::print_clips(&config::resolve_clips_dir(&cfg.clips_dir));
    }
    if matches!(args.as_slice(), [arg] if arg == "--library") {
        let _apartment = Apartment::new(RO_INIT_SINGLETHREADED)?;
        platform()?;
        let _mf = encoder::Runtime::new()?;
        return ui::run(false, ui::InitialTab::Library);
    }
    if let [arg, rest @ ..] = args.as_slice()
        && arg == "--toast-test"
    {
        let error_mode = match rest {
            [] => false,
            [m] if m == "success" || m == "ok" => false,
            [m] if m == "error" || m == "err" => true,
            _ => return Err(fail("Uso: --toast-test [ok|error]")),
        };
        let _apartment = Apartment::new(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED)?;
        platform()?;
        let _mf = encoder::Runtime::new()?;
        return toast::self_test_toast(error_mode);
    }
    if matches!(args.as_slice(), [arg] if arg == "--ui" || arg == "--tray") {
        let start_hidden = args[0] == "--tray";
        let _apartment = Apartment::new(RO_INIT_SINGLETHREADED)?;
        platform()?;
        let _mf = encoder::Runtime::new()?;
        return ui::run(start_hidden, ui::InitialTab::Settings);
    }
    if matches!(args.as_slice(), [arg] if arg == "--windows") {
        let _apartment = Apartment::new(RO_INIT_SINGLETHREADED)?;
        platform()?;
        return session::print_windows();
    }
    if matches!(args.as_slice(), [arg] if arg == "--audio-devices") {
        let _apartment = Apartment::new(RO_INIT_SINGLETHREADED)?;
        platform()?;
        return audio::list_devices();
    }
    if let [arg, rest @ ..] = args.as_slice()
        && arg == "--audio-test"
    {
        let secs = match rest {
            [] => 4,
            [raw] => raw
                .to_string_lossy()
                .parse::<u32>()
                .ok()
                .filter(|v| (1..=30).contains(v))
                .ok_or_else(|| fail("Duración para --audio-test inválida (1-30 s)"))?,
            _ => return Err(fail("Uso: --audio-test [segundos 1-30]")),
        };
        let _apartment = Apartment::new(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED)?;
        platform()?;
        let _mf = encoder::Runtime::new()?;
        return encoder::audio_av_test(secs);
    }
    let flags = extract_flags(&args)?;
    let (mode, config, replay_secs) = match flags.args.as_slice() {
        [arg, options @ ..] if arg == "--replay-pick" => {
            let (cfg, clip_s, _) = parse_replay_args(options, false)?;
            (Mode::Pick, Some(cfg), Some(clip_s))
        }
        [arg, options @ ..] if arg == "--encode-pick" => {
            (Mode::Pick, Some(encoder::Config::parse(options)?), None)
        }
        [arg] if arg == "--encode-external" => (
            Mode::External,
            Some(encoder::Config::parse(&["720p30".into()])?),
            None,
        ),
        [arg, options @ ..] if arg == "--encode-window" => (
            if options.is_empty() {
                Mode::Probe
            } else {
                Mode::TimedWindow
            },
            Some(encoder::Config::parse(options)?),
            None,
        ),
        [] => {
            help();
            return Ok(());
        }
        [arg] if arg == "--help" || arg == "-h" => {
            help();
            return Ok(());
        }
        [arg] if arg == "--pick" => (Mode::Pick, None, None),
        [arg] if arg == "--self-test" => (Mode::Probe, None, None),
        _ => {
            help();
            return Err(fail("Argumentos no válidos"));
        }
    };
    let _apartment = Apartment::new(RO_INIT_SINGLETHREADED)?;
    platform()?;
    let _mf = config.map(|_| encoder::Runtime::new()).transpose()?;
    diagnose(
        mode,
        config,
        replay_secs,
        flags.hotkey,
        flags.audio,
        flags.match_hint,
    )
}

struct CliFlags {
    args: Vec<std::ffi::OsString>,
    hotkey: Option<clip_core::hotkey::Hotkey>,
    audio: audio::AudioOptions,
    match_hint: Option<String>,
}

fn extract_flags(args: &[std::ffi::OsString]) -> Result<CliFlags> {
    let mut clean = Vec::with_capacity(args.len());
    let mut hotkey = None;
    let mut audio_opts = audio::AudioOptions::default();
    let mut match_hint = None;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == "--hotkey" {
            if hotkey.is_some() {
                return Err(fail("Flag --hotkey duplicado"));
            }
            let raw = iter
                .next()
                .ok_or_else(|| fail("Falta valor para --hotkey (ej. Ctrl+Alt+F8)"))?;
            let parsed =
                clip_core::hotkey::Hotkey::parse(&raw.to_string_lossy()).map_err(|m| fail(&m))?;
            hotkey = Some(parsed);
        } else if arg == "--match" {
            if match_hint.is_some() {
                return Err(fail("Flag --match duplicado"));
            }
            let raw = iter
                .next()
                .ok_or_else(|| fail("Falta texto para --match (ej. --match juego)"))?;
            let text = raw.to_string_lossy().trim().to_owned();
            if text.is_empty() {
                return Err(fail("El valor de --match no puede estar vacío"));
            }
            match_hint = Some(text);
        } else if arg == "--audio" {
            audio_opts.system_loopback = true;
        } else if arg == "--mic" {
            audio_opts.microphone = true;
        } else {
            clean.push(arg.clone());
        }
    }
    Ok(CliFlags {
        args: clean,
        hotkey,
        audio: audio_opts,
        match_hint,
    })
}

fn parse_replay_args(
    args: &[std::ffi::OsString],
    with_run_secs: bool,
) -> Result<(encoder::Config, u32, u32)> {
    let base_len = args.len().min(3);
    let mut cfg_args = args[..base_len].to_vec();
    // Pass maximum duration (3600s per segment) to encoder::Config for live replay.
    cfg_args.push("3600".into());
    let cfg = encoder::Config::parse(&cfg_args)?;
    let parse_u32 = |idx: usize, default: u32, max: u32, label: &str| {
        args.get(idx)
            .map_or(Ok(default), |s| {
                s.to_string_lossy()
                    .parse::<u32>()
                    .map_err(|_| fail(&format!("{label} inválido (1-{max})")))
            })
            .and_then(|v| {
                if (1..=max).contains(&v) {
                    Ok(v)
                } else {
                    Err(fail(&format!("{label} fuera de rango (1-{max})")))
                }
            })
    };
    if (!with_run_secs && args.len() > 4) || (with_run_secs && args.len() > 5) {
        return Err(fail("Demasiados argumentos para replay"));
    }
    let clip_default = if with_run_secs {
        5
    } else {
        clip_core::DEFAULT_REPLAY_SECONDS
    };
    let clip_s = parse_u32(
        3,
        clip_default,
        clip_core::replay::MAX_REPLAY_SECONDS,
        "Duración de clip",
    )?;
    let run_s = if with_run_secs {
        parse_u32(4, clip_s + 3, 3600, "Duración de prueba")?
    } else {
        3600
    };
    Ok((cfg, clip_s, run_s))
}

fn help() {
    println!(
        "{} · Diagnóstico WGC/D3D11\n  --ui         Abrir ventana de configuración + bandeja (sin captura hasta elegir fuente)\n  --tray       Iniciar oculto en la bandeja del sistema (clic para abrir configuración)\n  --library    Abrir biblioteca local de clips (abrir, revelar en carpeta o borrar con confirmación)\n  --clips      Listar clips MP4 finalizados en la carpeta configurada\n  --config-test Probar carga por defecto, escritura atómica y recarga de config.toml\n  --toast-test Probar aviso visual sin foco + miniatura real + sonido [ok|error]\n  --pick       Elegir ventana o monitor y capturar hasta salir (opcional: --match <texto>)\n  --windows    Listar ventanas capturables sin iniciar captura\n  --self-test  Capturar solo una ventana sintética propia\nEspacio o clic en bandeja para pausar/reanudar. N para cambiar fuente (en replay). Esc o clic derecho para salir.\n  --encoders       Enumerar MFT H.264 hardware\n  --audio-devices  Listar dispositivos de audio (salida y micrófono)\n  --audio-test     Prueba A/V sintética 720p30 + AAC 440/554 Hz y verificación de sincronía [1-30 s]\n  --hotkey-test    Probar registro, conflicto y liberación de atajo global [COMBINACION]\n  --encode-test    Patrón GPU en tiempo real a MP4\n  --encode-fixture Patrón GPU sin reloj de pared (mismas opciones)\n  --encode-external Ventana WinForms de prueba en proceso propio\n  --encode-window  Autoprueba WGC o, con opciones, fuente propia temporizada\n  --encode-pick    Seleccionar y guardar un MP4 por sesión. Esc o X finaliza y verifica el segmento\n  --replay-test    Búfer circular GPU y exportación MP4 sin recodificar [preset] [Mbps] [GOP_s] [clip_s] [run_s]\n  --replay-pick    Captura en RAM (128 MiB). Atajo global (Ctrl+Alt+F8 / --hotkey). Opcionales: --match <texto> --audio --mic\nOpciones para --encode-test y --encode-pick: [720p30|720p60|1080p30|1080p60] [Mbps] [GOP_s] [segundos 1-3600]\nValores iniciales: 1080p60 15 2 6 (replay: clip 30 s, --hotkey Ctrl+Alt+F8). Archivos en clips/.",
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

const HOTKEY_ID: i32 = 1;
const HOTKEY_COOLDOWN: std::time::Duration = std::time::Duration::from_millis(250);

fn diagnose(
    mode: Mode,
    config: Option<encoder::Config>,
    replay_secs: Option<u32>,
    hotkey_opt: Option<clip_core::hotkey::Hotkey>,
    audio_opts: audio::AudioOptions,
    match_hint: Option<String>,
) -> Result<()> {
    let test = mode == Mode::Probe;
    let interactive_replay = replay_secs.is_some();
    let window_mode = if interactive_replay {
        WindowMode::Replay
    } else if config.is_some() {
        WindowMode::Encode
    } else {
        WindowMode::Inspect
    };
    let owner = Window::owner(window_mode)?;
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
        let Some(item) = session::resolve_source(&owner, match_hint.as_deref())? else {
            println!("Selección cancelada. Sin captura.");
            return Ok(());
        };
        (None, item)
    };
    let (replay_handle, global_hotkey) = match (config, replay_secs) {
        (Some(cfg), Some(secs)) => {
            let spec = hotkey_opt.unwrap_or_default();
            let hk = desktop::GlobalHotkey::register(&owner, HOTKEY_ID, spec)?;
            println!(
                "Replay activo: últimos {secs} s en RAM (128 MiB). Atajo global: '{}' (MOD_NOREPEAT). N cambia fuente, Espacio pausa, Esc sale.",
                hk.spec()
            );
            (
                Some(encoder::ReplayHandle::default_budget(secs, cfg.fps())?),
                Some(hk),
            )
        }
        _ => (None, None),
    };
    let mut last_save: Option<Instant> = None;
    let exporter = if replay_handle.is_some() {
        Some(encoder::ReplayExporter::start()?)
    } else {
        None
    };
    let audio_handle = if replay_handle.is_some() && audio_opts.any() {
        replay_secs.map(audio::AudioHandle::new)
    } else {
        None
    };
    let mut active_audio = match (&audio_handle, audio_opts.any()) {
        (Some(ah), true) => Some(audio::AudioCapture::start(audio_opts, ah.clone())?),
        _ => None,
    };
    if replay_handle.is_some() {
        println!(
            "Audio: sistema={} · micrófono={}",
            if audio_opts.system_loopback {
                "activo"
            } else {
                "desactivado"
            },
            if audio_opts.microphone {
                "ACTIVO"
            } else {
                "desactivado"
            }
        );
    }
    let (owner_wake, _wake_guard) = owner.wake_handle();
    let mut source = Some(capture::Source::new(item, owner_wake.clone())?);
    let mut tray = Tray::new(&owner)?;
    let mut session_state = SessionState::Active;
    let mut report = Report::begin()?;
    let mut active = source
        .as_ref()
        .map(|src| Capture::start(src, config, replay_handle.clone()))
        .transpose()?;
    let mut began = Instant::now();
    let apply_state = |cur: &mut SessionState, tray: &mut Tray, ev: SessionEvent| -> Result<()> {
        if let TransitionOutcome::Changed(next) = transition(*cur, ev) {
            *cur = next;
            tray.set_state(next)?;
        }
        Ok(())
    };
    let report_exports = |results: Vec<Result<encoder::ExportSummary>>| {
        for r in results {
            match r {
                Ok(s) => println!(
                    "Clip guardado: {} ({} frames, {} pkts audio, {:.2}s, {} bytes, truncado={}, export={:?})",
                    s.path.display(),
                    s.frames,
                    s.audio_packets,
                    s.duration_secs,
                    s.bytes,
                    s.truncated,
                    s.elapsed
                ),
                Err(e) => eprintln!("Error exportando clip: {e}"),
            }
        }
    };
    loop {
        let event = desktop::next(&owner)?;
        if let Some(exp) = &exporter {
            report_exports(exp.poll_results());
        }
        let source_closed = source.as_ref().is_some_and(capture::Source::closed);
        let capture_finished = active.as_ref().is_some_and(Capture::finished);
        if source_closed || capture_finished {
            if let Some(engine) = active.take() {
                let stats_fallback = engine.stats();
                let stats = match engine.stop() {
                    Ok(stats) => stats,
                    Err(e) if source_closed && config.is_none() => {
                        eprintln!("Error concurrente al cerrar fuente: {e}");
                        stats_fallback
                    }
                    Err(e) if source_closed && interactive_replay => {
                        eprintln!("Error concurrente al cerrar fuente en replay: {e}");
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
            if let Some(a) = active_audio.take() {
                let _ = a.stop();
            }
            if let Some(handle) = &replay_handle {
                handle.reset();
            }
            if let Some(ah) = &audio_handle {
                ah.reset();
            }
            if interactive_replay && source_closed {
                source = None;
                apply_state(&mut session_state, &mut tray, SessionEvent::Closed)?;
                println!(
                    "Fuente cerrada. Pulsa N (o clic en bandeja) para elegir otra fuente, o Esc para salir."
                );
                continue;
            }
            if let Some(exp) = exporter {
                report_exports(exp.finish());
            }
            if !source_closed {
                apply_state(&mut session_state, &mut tray, SessionEvent::Fail)?;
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
                    if config.is_some() && replay_secs.is_none() {
                        println!(
                            "Fin anticipado. Drenando y verificando el MP4. Espera la confirmación antes de cerrar la consola."
                        );
                    }
                    report.print(engine.stats())?;
                    engine.stop()?;
                }
                if let Some(a) = active_audio.take() {
                    let _ = a.stop();
                }
                if let Some(exp) = exporter {
                    println!("Esperando exportaciones pendientes...");
                    report_exports(exp.finish());
                }
                if test {
                    return Err(fail("Autoprueba interrumpida"));
                }
                return Ok(());
            }
            Event::ChangeSource if interactive_replay => {
                println!(
                    "Abriendo selector de nueva fuente (cancelar mantiene el estado actual)..."
                );
                let picked = match owner.pick() {
                    Ok(item) => item,
                    Err(e) => {
                        eprintln!("Error abriendo selector: {e}");
                        None
                    }
                };
                let Some(new_item) = picked else {
                    println!(
                        "Cambio cancelado. Estado actual: {}.",
                        session_state.label()
                    );
                    continue;
                };
                if let Some(engine) = active.take() {
                    if let Some(a) = active_audio.take() {
                        let _ = a.stop();
                    }
                    let _ = engine.stop();
                }
                if let Some(handle) = &replay_handle {
                    handle.reset();
                }
                if let Some(ah) = &audio_handle {
                    ah.reset();
                }
                let new_source = capture::Source::new(new_item, owner_wake.clone())?;
                source = Some(new_source);
                report = Report::begin()?;
                if let Some(ah) = &audio_handle {
                    active_audio = Some(audio::AudioCapture::start(audio_opts, ah.clone())?);
                }
                if let Some(src) = source.as_ref() {
                    active = Some(Capture::start(src, config, replay_handle.clone())?);
                }
                began = Instant::now();
                apply_state(&mut session_state, &mut tray, SessionEvent::SourceSelected)?;
                println!("Nueva fuente activa.");
                continue;
            }
            Event::Save | Event::Hotkey(HOTKEY_ID) => {
                if matches!(event, Event::Hotkey(_))
                    && last_save.is_some_and(|t| t.elapsed() < HOTKEY_COOLDOWN)
                {
                    continue;
                }
                if let (Some(handle), Some(exp), Some(secs)) =
                    (&replay_handle, &exporter, replay_secs)
                {
                    last_save = Some(Instant::now());
                    let t0 = Instant::now();
                    let label = match (&event, &global_hotkey) {
                        (Event::Hotkey(_), Some(hk)) => format!("Atajo '{}'", hk.spec()),
                        _ => "Tecla local".to_owned(),
                    };
                    match handle.snapshot(secs) {
                        Some(snap) => {
                            let frames = snap.packets.len();
                            let dur = snap.actual_duration_ticks as f64 / 10_000_000.0;
                            let trunc = if snap.truncated {
                                " (historial parcial)"
                            } else {
                                ""
                            };
                            let audio_snap = match (&audio_handle, handle.origin_qpc()) {
                                (Some(ah), Some(vqpc)) => ah.snapshot_aligned(
                                    vqpc.saturating_add(snap.origin_pts),
                                    snap.actual_duration_ticks,
                                ),
                                _ => None,
                            };
                            let audio_label = audio_snap.as_ref().map_or(0, |a| a.packets.len());
                            if let Err(e) = exp.save(snap, audio_snap, secs) {
                                eprintln!("{label}: no se pudo encolar clip: {e}");
                            } else {
                                println!(
                                    "{label} -> snapshot encolado en {:.3} ms ({frames} frames, {audio_label} pkts audio, {dur:.2}s{trunc})",
                                    t0.elapsed().as_secs_f64() * 1000.0
                                );
                            }
                        }
                        None => println!("{label}: búfer de replay aún sin keyframe."),
                    }
                }
                continue;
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
                    if stats.recovering {
                        apply_state(
                            &mut session_state,
                            &mut tray,
                            SessionEvent::DeviceLost {
                                attempt: stats.device_resets as u32,
                                max_attempts: clip_core::session::MAX_DEVICE_RESETS,
                            },
                        )?;
                    } else if matches!(session_state, SessionState::Recovering { .. }) {
                        apply_state(&mut session_state, &mut tray, SessionEvent::DeviceRecovered)?;
                        println!("Dispositivo gráfico recuperado. Captura activa.");
                    }
                }
                if active.is_some()
                    && let Some(handle) = &replay_handle
                {
                    let rs = handle.stats();
                    println!(
                        "Replay buf: pkts={} keys={} {:.2}MiB dur={:.2}s evict_gops={} evict_pkts={}",
                        rs.packets,
                        rs.keyframes,
                        rs.bytes as f64 / 1_048_576.0,
                        rs.duration_ticks as f64 / 10_000_000.0,
                        rs.evicted_gops,
                        rs.evicted_packets
                    );
                }
                if active.is_some()
                    && let Some(ah) = &audio_handle
                {
                    let a = ah.stats();
                    println!(
                        "Audio buf: pkts={} {:.2}MiB dur={:.2}s evict={} drop={}",
                        a.packets,
                        a.bytes as f64 / 1_048_576.0,
                        a.duration_ticks as f64 / 10_000_000.0,
                        a.evicted_packets,
                        a.dropped_invalid
                    );
                }
                if !test
                    && replay_secs.is_none()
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
            Event::Toggle if !test => {
                if interactive_replay && source.is_none() {
                    let Some(new_item) = owner.pick()? else {
                        println!("Selección cancelada. Sigue en: {}.", session_state.label());
                        continue;
                    };
                    let new_source = capture::Source::new(new_item, owner_wake.clone())?;
                    source = Some(new_source);
                    report = Report::begin()?;
                    if let Some(ah) = &audio_handle {
                        active_audio = Some(audio::AudioCapture::start(audio_opts, ah.clone())?);
                    }
                    if let Some(src) = source.as_ref() {
                        active = Some(Capture::start(src, config, replay_handle.clone())?);
                    }
                    began = Instant::now();
                    apply_state(&mut session_state, &mut tray, SessionEvent::SourceSelected)?;
                    println!("Nueva fuente activa.");
                    continue;
                }
            }
            _ => continue,
        }

        if let Some(engine) = active.take() {
            if let Some(a) = active_audio.take() {
                let _ = a.stop();
            }
            let stats = engine.stop()?;
            if !test {
                report.print(stats)?;
            }
            if let Some(handle) = &replay_handle {
                handle.reset();
            }
            if let Some(ah) = &audio_handle {
                ah.reset();
            }
            apply_state(&mut session_state, &mut tray, SessionEvent::Pause)?;
            println!("Pausa. Sesión liberada.");
        } else if let Some(src) = source.as_ref() {
            apply_state(&mut session_state, &mut tray, SessionEvent::Resume)?;
            report = Report::begin()?;
            if let Some(ah) = &audio_handle {
                active_audio = Some(audio::AudioCapture::start(audio_opts, ah.clone())?);
            }
            active = Some(Capture::start(src, config, replay_handle.clone())?);
            began = Instant::now();
            println!("Nueva sesión.");
        }
    }
}
