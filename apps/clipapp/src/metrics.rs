use crate::capture::Stats;
use std::time::Instant;
use windows::{
    Win32::{
        Foundation::FILETIME,
        System::{
            ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
            Threading::{
                ALL_PROCESSOR_GROUPS, GetActiveProcessorCount, GetCurrentProcess, GetProcessTimes,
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
}

impl Sample {
    fn read() -> Result<Self> {
        let mut start = FILETIME::default();
        let mut end = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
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
        }
        Ok(Self {
            time: Instant::now(),
            cpu: file_ticks(kernel) + file_ticks(user),
            private: mem.PrivateUsage,
            working: mem.WorkingSetSize,
        })
    }
}

pub struct Report {
    start: Sample,
    processors: u32,
}

fn cpu_percent(ticks: u64, seconds: f64, processors: u32) -> f64 {
    ticks as f64 / 100_000.0 / seconds / f64::from(processors)
}

impl Report {
    pub fn begin() -> Result<Self> {
        // SAFETY: ALL_PROCESSOR_GROUPS is the documented aggregate selector.
        let processors = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) };
        if processors == 0 {
            return Err(windows::core::Error::from_thread());
        }
        Ok(Self {
            start: Sample::read()?,
            processors,
        })
    }

    pub fn print(&self, stats: Stats) -> Result<()> {
        let now = Sample::read()?;
        let seconds = (now.time - self.start.time).as_secs_f64().max(1e-9);
        let cpu = cpu_percent(
            now.cpu.saturating_sub(self.start.cpu),
            seconds,
            self.processors,
        );
        let mib = 1_048_576.0;
        let latency = stats.mean_ms().map_or_else(
            || "n/d".to_owned(),
            |ms| format!("{ms:.3}/{:.3}", stats.max_latency.as_secs_f64() * 1000.0),
        );
        let offset = if stats.frames > 0 {
            format!(
                "{:.3}",
                stats.offset_sum as f64 / stats.frames as f64 / 10_000.0
            )
        } else {
            "n/d".to_owned()
        };
        println!(
            "{seconds:.2}s {}x{} frames={} fps={:.2} descartes={} cambios={} pts100ns={:?} retrocesos={} adelantados={} QPC-PTS_ms={offset} aviso_lectura_ms(media/max)={} n={} CPU={cpu:.2}% privada={:.2}MiB WS={:.2}MiB",
            stats.size.Width,
            stats.size.Height,
            stats.frames,
            stats.frames as f64 / seconds,
            stats.discarded,
            stats.resizes,
            stats.last_pts,
            stats.regressions,
            stats.future_pts,
            latency,
            stats.latency_samples,
            now.private as f64 / mib,
            now.working as f64 / mib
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
