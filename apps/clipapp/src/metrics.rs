use crate::capture::Stats;
use std::time::Instant;
use windows::{
    Win32::{
        Foundation::FILETIME,
        System::{
            ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
            Threading::{
                ALL_PROCESSOR_GROUPS, GetActiveProcessorCount, GetCurrentProcess,
                GetProcessHandleCount, GetProcessTimes,
            },
        },
    },
    core::Result,
};

fn file_ticks(time: FILETIME) -> u64 {
    u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)
}

struct Sample {
    time: Instant,
    cpu: u64,
    private: usize,
    working: usize,
    handles: u32,
}

impl Sample {
    fn read() -> Result<Self> {
        let mut start = FILETIME::default();
        let mut end = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        let mut handles = 0u32;
        let mut mem = PROCESS_MEMORY_COUNTERS_EX {
            cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            ..Default::default()
        };
        // SAFETY: pseudo-handle for this process needs no CloseHandle. EX extends
        // the base counters at offset zero. Pass its exact size and writable storage.
        unsafe {
            let process = GetCurrentProcess();
            GetProcessTimes(process, &mut start, &mut end, &mut kernel, &mut user)?;
            GetProcessMemoryInfo(process, (&raw mut mem).cast(), mem.cb)?;
            GetProcessHandleCount(process, &mut handles)?;
        }
        Ok(Self {
            time: Instant::now(),
            cpu: file_ticks(kernel) + file_ticks(user),
            private: mem.PrivateUsage,
            working: mem.WorkingSetSize,
            handles,
        })
    }
}

pub struct Report {
    start: Sample,
    prev: Sample,
    prev_frames: u64,
    processors: u32,
}

fn cpu_percent(ticks: u64, seconds: f64, processors: u32) -> f64 {
    ticks as f64 / 100_000.0 / seconds / f64::from(processors)
}

impl Report {
    pub fn resources(&self, label: &str) -> Result<()> {
        let now = Sample::read()?;
        let seconds = (now.time - self.start.time).as_secs_f64().max(1e-9);
        let cpu = cpu_percent(
            now.cpu.saturating_sub(self.start.cpu),
            seconds,
            self.processors,
        );
        println!(
            "{label} {seconds:.3}s CPU={cpu:.2}% privada={:.2}MiB WS={:.2}MiB handles={}",
            now.private as f64 / 1048576.,
            now.working as f64 / 1048576.,
            now.handles
        );
        Ok(())
    }

    pub fn begin() -> Result<Self> {
        // SAFETY: ALL_PROCESSOR_GROUPS is the documented aggregate selector.
        let processors = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) };
        if processors == 0 {
            return Err(windows::core::Error::from_thread());
        }
        let start = Sample::read()?;
        let prev = Sample {
            time: start.time,
            cpu: start.cpu,
            private: start.private,
            working: start.working,
            handles: start.handles,
        };
        Ok(Self {
            start,
            prev,
            prev_frames: 0,
            processors,
        })
    }

    pub fn print(&mut self, stats: Stats) -> Result<()> {
        let now = Sample::read()?;
        let seconds = (now.time - self.start.time).as_secs_f64().max(1e-9);
        let dt = (now.time - self.prev.time).as_secs_f64().max(1e-9);
        let cpu = cpu_percent(
            now.cpu.saturating_sub(self.start.cpu),
            seconds,
            self.processors,
        );
        let inst_cpu = cpu_percent(now.cpu.saturating_sub(self.prev.cpu), dt, self.processors);
        let inst_fps = stats.frames.saturating_sub(self.prev_frames) as f64 / dt;
        self.prev_frames = stats.frames;
        self.prev = Sample {
            time: now.time,
            cpu: now.cpu,
            private: now.private,
            working: now.working,
            handles: now.handles,
        };
        if let Some(progress) = stats.encoder {
            progress.print();
        }
        let mib = 1_048_576.0;
        let latency = stats.mean_wake_ms().map_or_else(
            || "n/d".to_owned(),
            |ms| format!("{ms:.3}/{:.3}", stats.max_wake_ms()),
        );
        let offset = if stats.frames > 0 {
            let mean = stats.offset_sum as f64 / stats.frames as f64 / 10_000.0;
            let min = stats.offset_min.unwrap_or(0) as f64 / 10_000.0;
            let max = stats.offset_max.unwrap_or(0) as f64 / 10_000.0;
            format!("{mean:.3}[{min:.2}..{max:.2}]")
        } else {
            "n/d".to_owned()
        };
        let dpts = stats.mean_delta_pts_ms().map_or_else(
            || "n/d".to_owned(),
            |mean| {
                let min = stats.delta_pts_min.unwrap_or(0) as f64 / 10_000.0;
                let max = stats.delta_pts_max.unwrap_or(0) as f64 / 10_000.0;
                format!("{mean:.2}[{min:.2}..{max:.2}]")
            },
        );
        println!(
            "{seconds:.2}s {}x{}(tex {}x{}) frames={} fps={:.2}(i={inst_fps:.1}) descartes={} cambios={} fmt_err={} resets={} spur={} pts100ns={:?} retrocesos={} adelantados={} QPC-PTS_ms={offset} dPTS_ms={dpts} aviso_lectura_ms(media/max)={} n={} CPU={cpu:.2}%(i={inst_cpu:.2}%) privada={:.2}MiB WS={:.2}MiB handles={}",
            stats.size.Width,
            stats.size.Height,
            stats.tex_size.Width,
            stats.tex_size.Height,
            stats.frames,
            stats.frames as f64 / seconds,
            stats.discarded,
            stats.resizes,
            stats.format_mismatches,
            stats.device_resets,
            stats.wake_spurious,
            stats.last_pts,
            stats.regressions,
            stats.future_pts,
            latency,
            stats.latency_samples,
            now.private as f64 / mib,
            now.working as f64 / mib,
            now.handles
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn process_time_includes_high_word() {
        assert_eq!(
            file_ticks(FILETIME {
                dwHighDateTime: 1,
                dwLowDateTime: 3
            }),
            (1 << 32) + 3
        );
    }
    #[test]
    fn one_core_busy_on_four_processors() {
        assert_eq!(cpu_percent(20_000_000, 2.0, 4), 25.0);
    }
}
