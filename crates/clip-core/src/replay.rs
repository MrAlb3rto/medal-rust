//! Bounded, GOP-aligned replay ring buffer for compressed video packets.
//!
//! Pure platform-independent logic so eviction, snapshot alignment, and memory
//! budgets are thoroughly unit-tested without GPU or Windows APIs.

use std::{collections::VecDeque, sync::Arc};

/// 100-nanosecond ticks per second (matches Media Foundation / WGC).
pub const TICKS_PER_SECOND: i64 = 10_000_000;

/// Default compressed packet memory budget (128 MiB).
/// 60 s × 10 Mbps ≈ 75 MB decimal; 128 MiB leaves room for VBR peaks and GOP headroom.
pub const DEFAULT_REPLAY_MAX_BYTES: usize = 128 * 1024 * 1024;

/// Maximum configurable replay duration in seconds (10 minutes).
pub const MAX_REPLAY_SECONDS: u32 = 600;

/// Codec and stream parameters belonging to a single contiguous segment.
/// Changing any parameter requires resetting the buffer so clips never mix
/// incompatible SPS/PPS headers, resolutions, or frame rates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StreamConfig {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate: u32,
    pub sequence_header: Arc<[u8]>,
}

/// Immutable compressed video packet stored in the ring buffer.
/// Snapshots clone only the `Arc<[u8]>` handle — zero payload byte copies.
#[derive(Clone, Debug)]
pub struct Packet {
    pub data: Arc<[u8]>,
    pub pts: i64,
    pub dts: i64,
    pub duration: i64,
    pub keyframe: bool,
}

impl Packet {
    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    pub fn end_pts(&self) -> i64 {
        self.pts.saturating_add(self.duration)
    }
}

/// Configuration for the bounded ring buffer.
#[derive(Clone, Copy, Debug)]
pub struct ReplayConfig {
    pub target_seconds: u32,
    pub max_bytes: usize,
}

impl ReplayConfig {
    pub fn new(target_seconds: u32, max_bytes: usize) -> Option<Self> {
        if target_seconds == 0 || target_seconds > MAX_REPLAY_SECONDS || max_bytes == 0 {
            return None;
        }
        Some(Self {
            target_seconds,
            max_bytes,
        })
    }

    pub fn target_ticks(self) -> i64 {
        i64::from(self.target_seconds) * TICKS_PER_SECOND
    }
}

/// Live accounting metrics for the replay buffer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReplayStats {
    pub packets: usize,
    pub keyframes: usize,
    pub bytes: usize,
    pub duration_ticks: i64,
    pub evicted_packets: u64,
    pub evicted_bytes: u64,
    pub evicted_gops: u64,
    pub dropped_non_keyframe_start: u64,
    pub dropped_oversized: u64,
    pub dropped_invalid_order: u64,
    pub resets: u64,
}

/// Decodable, immutable view of the tail of the buffer starting on a keyframe.
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub config: StreamConfig,
    pub packets: Vec<Packet>,
    pub requested_ticks: i64,
    pub actual_duration_ticks: i64,
    pub truncated: bool,
    pub origin_pts: i64,
}

/// Ring buffer retaining compressed packets bounded by both time and bytes.
///
/// Invariants:
/// - If non-empty, `packets.front()` is always a keyframe.
/// - `pts` values are strictly increasing and `dts == pts` (no reordering).
/// - `total_bytes <= config.max_bytes`.
pub struct ReplayBuffer {
    config: ReplayConfig,
    stream: Option<StreamConfig>,
    packets: VecDeque<Packet>,
    total_bytes: usize,
    keyframes: usize,
    stats: ReplayStats,
}

impl ReplayBuffer {
    pub fn new(config: ReplayConfig) -> Self {
        Self {
            config,
            stream: None,
            packets: VecDeque::new(),
            total_bytes: 0,
            keyframes: 0,
            stats: ReplayStats::default(),
        }
    }

    pub fn config(&self) -> ReplayConfig {
        self.config
    }

    pub fn stream(&self) -> Option<&StreamConfig> {
        self.stream.as_ref()
    }

    /// Starts a new contiguous stream segment, clearing incompatible prior packets.
    pub fn set_stream(&mut self, stream: StreamConfig) {
        if self.stream.as_ref() != Some(&stream) {
            if !self.packets.is_empty() {
                self.clear_packets();
            }
            self.stream = Some(stream);
            self.stats.resets += 1;
        }
    }

    /// Clears all buffered packets (e.g. on pause, resume, resize, or device reset).
    pub fn clear(&mut self) {
        self.clear_packets();
        self.stream = None;
        self.stats.resets += 1;
    }

    fn clear_packets(&mut self) {
        self.evict_count(self.packets.len());
    }

    /// Pushes one compressed packet. Returns `true` if retained, `false` if dropped.
    pub fn push(&mut self, packet: Packet) -> bool {
        if packet.is_empty() || packet.duration <= 0 || packet.dts != packet.pts {
            self.stats.dropped_invalid_order += 1;
            return false;
        }
        if self.stream.is_none() {
            self.stats.dropped_invalid_order += 1;
            return false;
        }
        if packet.len() > self.config.max_bytes {
            self.stats.dropped_oversized += 1;
            return false;
        }
        if self.packets.is_empty() && !packet.keyframe {
            self.stats.dropped_non_keyframe_start += 1;
            return false;
        }
        if let Some(last) = self.packets.back()
            && packet.pts <= last.pts
        {
            self.stats.dropped_invalid_order += 1;
            return false;
        }

        self.total_bytes += packet.len();
        if packet.keyframe {
            self.keyframes += 1;
        }
        self.packets.push_back(packet);

        self.trim();
        self.sync_stats();
        true
    }

    fn evict_count(&mut self, count: usize) {
        if count == 0 {
            return;
        }
        for _ in 0..count {
            if let Some(removed) = self.packets.pop_front() {
                self.total_bytes = self.total_bytes.saturating_sub(removed.len());
                if removed.keyframe {
                    self.keyframes = self.keyframes.saturating_sub(1);
                    self.stats.evicted_gops += 1;
                }
                self.stats.evicted_packets += 1;
                self.stats.evicted_bytes += removed.len() as u64;
            }
        }
    }

    fn next_keyframe_after_front(&self) -> Option<usize> {
        self.packets.iter().enumerate().skip(1).find_map(
            |(i, p)| {
                if p.keyframe { Some(i) } else { None }
            },
        )
    }

    fn trim(&mut self) {
        // 1. Enforce strict byte budget: always evict oldest complete GOP(s).
        while self.total_bytes > self.config.max_bytes {
            if let Some(next_key) = self.next_keyframe_after_front() {
                self.evict_count(next_key);
            } else {
                // Single GOP exceeds entire budget — clear so byte budget is never violated.
                self.evict_count(self.packets.len());
                return;
            }
        }

        // 2. Enforce target duration while keeping the keyframe at or before
        //    `end - target_ticks` so snapshots can cover the full requested window.
        let target = self.config.target_ticks();
        while let Some(next_key) = self.next_keyframe_after_front() {
            let end = self.packets.back().unwrap().end_pts();
            let cutoff = end.saturating_sub(target);
            if self.packets[next_key].pts <= cutoff {
                self.evict_count(next_key);
            } else {
                break;
            }
        }
    }

    fn sync_stats(&mut self) {
        self.stats.packets = self.packets.len();
        self.stats.keyframes = self.keyframes;
        self.stats.bytes = self.total_bytes;
        self.stats.duration_ticks = match (self.packets.front(), self.packets.back()) {
            (Some(first), Some(last)) => last.end_pts().saturating_sub(first.pts),
            _ => 0,
        };
    }

    pub fn stats(&self) -> ReplayStats {
        let mut s = self.stats;
        s.packets = self.packets.len();
        s.keyframes = self.keyframes;
        s.bytes = self.total_bytes;
        s.duration_ticks = match (self.packets.front(), self.packets.back()) {
            (Some(first), Some(last)) => last.end_pts().saturating_sub(first.pts),
            _ => 0,
        };
        s
    }

    /// Takes a decodable snapshot covering at least `requested_seconds` (if available).
    ///
    /// Optionally appends one in-flight `trailing` packet (the latest compressed
    /// packet whose exact duration is not yet known) without mutating the buffer.
    pub fn snapshot(&self, requested_seconds: u32, trailing: Option<Packet>) -> Option<Snapshot> {
        let stream = self.stream.as_ref()?.clone();
        if self.packets.is_empty() && trailing.is_none() {
            return None;
        }
        let trailing_valid = trailing.filter(|t| {
            !t.is_empty()
                && t.duration > 0
                && t.dts == t.pts
                && self
                    .packets
                    .back()
                    .map_or(t.keyframe, |last| t.pts > last.pts)
        });
        let end_pts = trailing_valid
            .as_ref()
            .or_else(|| self.packets.back())?
            .end_pts();
        let requested_ticks = i64::from(requested_seconds) * TICKS_PER_SECOND;
        let cutoff = end_pts.saturating_sub(requested_ticks);

        // Pick the latest keyframe at or before `cutoff`; if none exists, fall back
        // to the oldest keyframe in the buffer and mark `truncated = true`.
        let mut start_idx = None;
        for (i, p) in self.packets.iter().enumerate() {
            if p.keyframe && p.pts <= cutoff {
                start_idx = Some(i);
            }
        }
        let (start_idx, truncated) = match start_idx {
            Some(i) => (i, false),
            None => (
                0,
                self.packets
                    .front()
                    .is_none_or(|first| end_pts.saturating_sub(first.pts) < requested_ticks),
            ),
        };

        let mut packets = Vec::with_capacity(
            self.packets.len().saturating_sub(start_idx) + usize::from(trailing_valid.is_some()),
        );
        for p in self.packets.iter().skip(start_idx) {
            packets.push(p.clone());
        }
        if let Some(t) = trailing_valid {
            packets.push(t);
        }
        let first = packets.first()?;
        if !first.keyframe {
            return None;
        }
        let origin_pts = first.pts;
        let actual_duration_ticks = packets.last()?.end_pts().saturating_sub(origin_pts);
        Some(Snapshot {
            config: stream,
            packets,
            requested_ticks,
            actual_duration_ticks,
            truncated,
            origin_pts,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_stream(width: u32, height: u32) -> StreamConfig {
        StreamConfig {
            width,
            height,
            fps: 60,
            bitrate: 10_000_000,
            sequence_header: Arc::from([0u8, 0, 0, 1, 0x67, 0x4d]),
        }
    }

    fn pkt(index: i64, size: usize, keyframe: bool) -> Packet {
        let dur = TICKS_PER_SECOND / 30;
        let pts = index * dur;
        Packet {
            data: Arc::from(vec![if keyframe { 0x65 } else { 0x41 }; size]),
            pts,
            dts: pts,
            duration: dur,
            keyframe,
        }
    }

    #[test]
    fn rejects_packets_before_first_keyframe_and_invalid_order() {
        let mut buf = ReplayBuffer::new(ReplayConfig::new(30, 1024).unwrap());
        buf.set_stream(test_stream(1280, 720));

        assert!(!buf.push(pkt(0, 10, false)));
        assert_eq!(buf.stats().dropped_non_keyframe_start, 1);

        assert!(buf.push(pkt(0, 10, true)));
        assert!(!buf.push(pkt(0, 10, false))); // duplicate PTS
        assert!(!buf.push(pkt(-1, 10, false))); // regression
        let mut reordered = pkt(1, 10, false);
        reordered.dts = reordered.pts - 10;
        assert!(!buf.push(reordered));
        assert_eq!(buf.stats().dropped_invalid_order, 3);
        assert_eq!(buf.stats().packets, 1);
    }

    #[test]
    fn evicts_whole_gops_by_duration_and_keeps_keyframe_head() {
        // 30 fps, GOP = 1 s (30 frames). Target = 3 s.
        let mut buf = ReplayBuffer::new(ReplayConfig::new(3, 1024 * 1024).unwrap());
        buf.set_stream(test_stream(1920, 1080));

        for i in 0..180 {
            assert!(buf.push(pkt(i, 100, i % 30 == 0)));
        }
        let s = buf.stats();
        assert!(buf.packets.front().unwrap().keyframe);
        // Must cover at least 3 s and have evicted the oldest GOPs (0..60).
        assert!(s.duration_ticks >= 3 * TICKS_PER_SECOND);
        assert!(s.evicted_gops >= 2);
        assert_eq!(s.bytes, s.packets * 100);

        let snap = buf.snapshot(3, None).unwrap();
        assert!(snap.packets[0].keyframe);
        assert!(!snap.truncated);
        assert!(snap.actual_duration_ticks >= 3 * TICKS_PER_SECOND);
    }

    #[test]
    fn enforces_strict_byte_budget_on_gop_boundaries() {
        // Budget fits 2 GOPs of 10 frames × 10 bytes = 200 bytes.
        let mut buf = ReplayBuffer::new(ReplayConfig::new(60, 200).unwrap());
        buf.set_stream(test_stream(1280, 720));

        for i in 0..35 {
            assert!(buf.push(pkt(i, 10, i % 10 == 0)));
            assert!(buf.stats().bytes <= 200);
            assert!(buf.packets.front().is_none_or(|p| p.keyframe));
        }
        assert_eq!(buf.stats().evicted_gops, 2);
        let snap = buf.snapshot(15, None).unwrap();
        assert!(snap.truncated);
        assert!(snap.packets[0].keyframe);
    }

    #[test]
    fn rejects_oversized_packet_and_clears_single_oversized_gop() {
        let mut buf = ReplayBuffer::new(ReplayConfig::new(15, 50).unwrap());
        buf.set_stream(test_stream(1280, 720));

        assert!(!buf.push(pkt(0, 51, true)));
        assert_eq!(buf.stats().dropped_oversized, 1);

        assert!(buf.push(pkt(1, 30, true)));
        assert!(buf.push(pkt(2, 25, false))); // pushes GOP to 55 > 50 -> evicted cleanly
        assert_eq!(buf.stats().packets, 0);
        assert_eq!(buf.stats().bytes, 0);
    }

    #[test]
    fn reset_prevents_mixing_incompatible_streams() {
        let mut buf = ReplayBuffer::new(ReplayConfig::new(15, 1024).unwrap());
        buf.set_stream(test_stream(1280, 720));
        assert!(buf.push(pkt(0, 10, true)));
        buf.set_stream(test_stream(1920, 1080));
        assert_eq!(buf.stats().packets, 0);
        assert_eq!(buf.stats().resets, 2);
    }

    #[test]
    fn snapshot_shares_arc_payload_and_includes_trailing_packet() {
        let mut buf = ReplayBuffer::new(ReplayConfig::new(15, 1024).unwrap());
        buf.set_stream(test_stream(1280, 720));
        let p0 = pkt(0, 16, true);
        let ptr_before = p0.data.as_ptr();
        assert!(buf.push(p0));

        let snap = buf.snapshot(15, Some(pkt(1, 16, false))).unwrap();
        assert_eq!(snap.packets.len(), 2);
        assert_eq!(snap.packets[0].data.as_ptr(), ptr_before);
        assert_eq!(snap.origin_pts, 0);
        assert!(snap.truncated);
    }
}
