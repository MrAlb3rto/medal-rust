//! Platform-independent audio ring buffer, PCM conversion, and mixing helpers.
//!
//! Uses 100-nanosecond QPC ticks (same epoch as video `SystemRelativeTime`) so
//! audio and video align accurately during zero-re-encode MP4 export.

use std::{collections::VecDeque, sync::Arc};

use crate::replay::TICKS_PER_SECOND;

/// Standard capture/mix sample rate for AAC encoding.
pub const AUDIO_SAMPLE_RATE: u32 = 48_000;
/// Standard channel count (stereo).
pub const AUDIO_CHANNELS: u16 = 2;
/// Standard AAC-LC target bitrate (192 kbps stereo).
pub const AUDIO_BITRATE: u32 = 192_000;
/// Default compressed AAC memory budget (16 MiB).
/// 60 s × 192 kbps ≈ 1.44 MB decimal; 16 MiB gives wide headroom.
pub const DEFAULT_AUDIO_MAX_BYTES: usize = 16 * 1024 * 1024;
/// Samples per AAC-LC access unit frame at 48 kHz (21.33 ms).
pub const AAC_FRAME_SAMPLES: usize = 1024;

/// Compressed AAC stream configuration stored with the ring buffer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioStreamConfig {
    pub sample_rate: u32,
    pub channels: u16,
    pub bitrate: u32,
    /// Raw `MF_MT_USER_DATA` blob emitted by the AAC Encoder MFT.
    pub user_data: Arc<[u8]>,
}

/// Immutable compressed AAC packet with absolute QPC timestamp (100 ns units).
#[derive(Clone, Debug)]
pub struct AudioPacket {
    pub data: Arc<[u8]>,
    pub qpc_pts: i64,
    pub duration: i64,
}

impl AudioPacket {
    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    pub fn end_qpc(&self) -> i64 {
        self.qpc_pts.saturating_add(self.duration)
    }
}

/// Rebased, video-aligned audio snapshot ready for zero-re-encode MP4 muxing.
#[derive(Clone, Debug)]
pub struct AudioSnapshot {
    pub config: AudioStreamConfig,
    /// Packets with `qpc_pts` already rebased relative to video clip origin (`>= 0`).
    pub packets: Vec<AudioPacket>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AudioStats {
    pub packets: usize,
    pub bytes: usize,
    pub duration_ticks: i64,
    pub evicted_packets: u64,
    pub dropped_invalid: u64,
}

/// Bounded ring buffer retaining compressed AAC packets keyed by absolute QPC time.
pub struct AudioRingBuffer {
    max_ticks: i64,
    max_bytes: usize,
    stream: Option<AudioStreamConfig>,
    packets: VecDeque<AudioPacket>,
    total_bytes: usize,
    evicted_packets: u64,
    dropped_invalid: u64,
}

impl AudioRingBuffer {
    pub fn new(target_seconds: u32, max_bytes: usize) -> Self {
        // Keep a small margin past the video target so GOP-aligned clips stay covered.
        let max_ticks = i64::from(target_seconds.saturating_add(6)) * TICKS_PER_SECOND;
        Self {
            max_ticks,
            max_bytes,
            stream: None,
            packets: VecDeque::new(),
            total_bytes: 0,
            evicted_packets: 0,
            dropped_invalid: 0,
        }
    }

    pub fn set_stream(&mut self, stream: AudioStreamConfig) {
        if self.stream.as_ref() != Some(&stream) {
            self.clear_packets();
            self.stream = Some(stream);
        }
    }

    pub fn clear(&mut self) {
        self.clear_packets();
        self.stream = None;
    }

    fn clear_packets(&mut self) {
        while let Some(old) = self.packets.pop_front() {
            self.total_bytes = self.total_bytes.saturating_sub(old.len());
            self.evicted_packets += 1;
        }
    }

    pub fn push(&mut self, packet: AudioPacket) -> bool {
        if self.stream.is_none()
            || packet.is_empty()
            || packet.duration <= 0
            || packet.len() > self.max_bytes
        {
            self.dropped_invalid += 1;
            return false;
        }
        if let Some(last) = self.packets.back()
            && packet.qpc_pts <= last.qpc_pts
        {
            self.dropped_invalid += 1;
            return false;
        }
        self.total_bytes += packet.len();
        self.packets.push_back(packet);
        self.trim();
        true
    }

    fn trim(&mut self) {
        while self.total_bytes > self.max_bytes {
            if let Some(old) = self.packets.pop_front() {
                self.total_bytes = self.total_bytes.saturating_sub(old.len());
                self.evicted_packets += 1;
            }
        }
        if let Some(last) = self.packets.back() {
            let cutoff = last.end_qpc().saturating_sub(self.max_ticks);
            while let Some(front) = self.packets.front() {
                if front.end_qpc() <= cutoff {
                    let old = self.packets.pop_front().unwrap();
                    self.total_bytes = self.total_bytes.saturating_sub(old.len());
                    self.evicted_packets += 1;
                } else {
                    break;
                }
            }
        }
    }

    pub fn stats(&self) -> AudioStats {
        let duration_ticks = match (self.packets.front(), self.packets.back()) {
            (Some(a), Some(b)) => b.end_qpc().saturating_sub(a.qpc_pts),
            _ => 0,
        };
        AudioStats {
            packets: self.packets.len(),
            bytes: self.total_bytes,
            duration_ticks,
            evicted_packets: self.evicted_packets,
            dropped_invalid: self.dropped_invalid,
        }
    }

    /// Returns a zero-payload-copy snapshot of audio packets overlapping
    /// `[video_origin_qpc, video_origin_qpc + video_duration_ticks]`, rebased to `0`.
    pub fn snapshot_aligned(
        &self,
        video_origin_qpc: i64,
        video_duration_ticks: i64,
    ) -> Option<AudioSnapshot> {
        let config = self.stream.as_ref()?.clone();
        if self.packets.is_empty() || video_duration_ticks <= 0 {
            return None;
        }
        let video_end_qpc = video_origin_qpc.saturating_add(video_duration_ticks);
        let mut packets = Vec::new();
        for p in &self.packets {
            if p.end_qpc() <= video_origin_qpc {
                continue;
            }
            if p.qpc_pts >= video_end_qpc {
                break;
            }
            // Start slightly trimmed packets at 0 to avoid negative MP4 sample times.
            let raw_pts = p.qpc_pts.saturating_sub(video_origin_qpc);
            let rebased_pts = raw_pts.max(0);
            let trim_front = rebased_pts.saturating_sub(raw_pts);
            let mut dur = p.duration.saturating_sub(trim_front);
            let remaining = video_duration_ticks.saturating_sub(rebased_pts);
            if dur > remaining {
                dur = remaining;
            }
            if dur <= 0 {
                continue;
            }
            // Ensure strict monotonicity even when the first packet was clamped to 0.
            if let Some(prev) = packets.last() {
                let prev: &AudioPacket = prev;
                if rebased_pts <= prev.qpc_pts {
                    continue;
                }
            }
            packets.push(AudioPacket {
                data: p.data.clone(),
                qpc_pts: rebased_pts,
                duration: dur,
            });
        }
        if packets.is_empty() {
            return None;
        }
        Some(AudioSnapshot { config, packets })
    }
}

/// Mixes interleaved stereo `f32` samples from `src` into `dst` with gain.
pub fn mix_stereo_f32(dst: &mut [f32], src: &[f32], gain: f32) {
    for (d, s) in dst.iter_mut().zip(src.iter()) {
        *d += *s * gain;
    }
}

/// Converts interleaved stereo `f32` samples to clamped little-endian `i16` PCM.
pub fn f32_to_i16_stereo(src: &[f32], dst: &mut [i16]) {
    for (out, &sample) in dst.iter_mut().zip(src.iter()) {
        let clamped = sample.clamp(-1.0, 1.0);
        *out = (clamped * f32::from(i16::MAX)).round() as i16;
    }
}

/// Converts multi-channel `f32` frames at `src_rate` to interleaved stereo `f32`
/// frames at `dst_rate` using linear interpolation (lightweight, zero allocations
/// when appending into a caller-owned buffer).
pub fn resample_to_stereo_f32(
    src: &[f32],
    src_channels: usize,
    src_rate: u32,
    dst_rate: u32,
    out: &mut Vec<f32>,
) {
    if src_channels == 0 || src_rate == 0 || dst_rate == 0 {
        return;
    }
    let src_frames = src.len() / src_channels;
    if src_frames == 0 {
        return;
    }
    let read_lr = |frame_idx: usize| -> (f32, f32) {
        let base = frame_idx * src_channels;
        let l = src[base];
        let r = if src_channels >= 2 { src[base + 1] } else { l };
        (l, r)
    };
    if src_rate == dst_rate {
        out.reserve(src_frames * 2);
        for i in 0..src_frames {
            let (l, r) = read_lr(i);
            out.push(l);
            out.push(r);
        }
        return;
    }
    let dst_frames =
        ((src_frames as u64 * u64::from(dst_rate)) / u64::from(src_rate)).max(1) as usize;
    let step = f64::from(src_rate) / f64::from(dst_rate);
    out.reserve(dst_frames * 2);
    for i in 0..dst_frames {
        let pos = i as f64 * step;
        let idx = pos.floor() as usize;
        let frac = (pos - idx as f64) as f32;
        let (l0, r0) = read_lr(idx.min(src_frames - 1));
        let (l1, r1) = read_lr((idx + 1).min(src_frames - 1));
        out.push(l0 + (l1 - l0) * frac);
        out.push(r0 + (r1 - r0) * frac);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_cfg() -> AudioStreamConfig {
        AudioStreamConfig {
            sample_rate: AUDIO_SAMPLE_RATE,
            channels: AUDIO_CHANNELS,
            bitrate: AUDIO_BITRATE,
            user_data: Arc::from([0x11u8, 0x90]),
        }
    }

    fn apkt(pts_ms: i64, dur_ms: i64, len: usize) -> AudioPacket {
        AudioPacket {
            data: Arc::from(vec![0xAA; len]),
            qpc_pts: pts_ms * 10_000,
            duration: dur_ms * 10_000,
        }
    }

    #[test]
    fn aligns_and_rebases_audio_to_video_qpc_window() {
        let mut buf = AudioRingBuffer::new(30, 1024 * 1024);
        buf.set_stream(test_cfg());
        for i in 0..10 {
            assert!(buf.push(apkt(i * 20, 20, 16)));
        }
        // Video covers [50 ms, 130 ms)
        let snap = buf.snapshot_aligned(50 * 10_000, 80 * 10_000).unwrap();
        // Packets overlapping: 40..60 (clamped to 0, dur 10ms), 60..80, 80..100, 100..120, 120..140 (clamped to dur 10ms)
        assert_eq!(snap.packets.len(), 5);
        assert_eq!(snap.packets[0].qpc_pts, 0);
        assert_eq!(snap.packets[0].duration, 10 * 10_000);
        assert_eq!(snap.packets[1].qpc_pts, 10 * 10_000);
        assert_eq!(snap.packets[4].qpc_pts, 70 * 10_000);
        assert_eq!(snap.packets[4].duration, 10 * 10_000);
    }

    #[test]
    fn evicts_by_bytes_and_rejects_non_monotonic() {
        let mut buf = AudioRingBuffer::new(60, 50);
        buf.set_stream(test_cfg());
        assert!(buf.push(apkt(0, 20, 20)));
        assert!(!buf.push(apkt(0, 20, 10))); // duplicate
        assert!(buf.push(apkt(20, 20, 20)));
        assert!(buf.push(apkt(40, 20, 20))); // evicts first -> 40 bytes <= 50
        assert!(buf.stats().bytes <= 50);
        assert_eq!(buf.stats().evicted_packets, 1);
        assert_eq!(buf.stats().dropped_invalid, 1);
    }

    #[test]
    fn converts_mono_and_resamples_to_stereo_i16() {
        let mut stereo = Vec::new();
        resample_to_stereo_f32(&[0.5, -0.5, 1.5], 1, 24_000, 48_000, &mut stereo);
        assert_eq!(stereo.len(), 12); // 6 stereo frames
        let mut pcm = vec![0i16; stereo.len()];
        f32_to_i16_stereo(&stereo, &mut pcm);
        // Out-of-range 1.5 must clamp cleanly to i16::MAX.
        assert_eq!(pcm[pcm.len() - 1], i16::MAX);
    }
}
