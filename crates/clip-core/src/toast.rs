//! Platform-independent toast placement, thumbnail aspect fitting and copy formatting.
use crate::config::ToastPosition;

pub const TOAST_WIDTH: i32 = 356;
pub const TOAST_HEIGHT: i32 = 104;
pub const TOAST_MARGIN: i32 = 16;
pub const THUMB_WIDTH: u32 = 144;
pub const THUMB_HEIGHT: u32 = 81;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Success,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkArea {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToastRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Computes the toast screen rectangle inside `work`, honoring corner and margin.
/// Clamps inside `work` on very small displays.
pub fn compute_toast_rect(
    work: WorkArea,
    position: ToastPosition,
    width: i32,
    height: i32,
    margin: i32,
) -> ToastRect {
    let w = width.max(1);
    let h = height.max(1);
    let m = margin.max(0);
    let x = match position {
        ToastPosition::BottomRight | ToastPosition::TopRight => work.right - w - m,
        ToastPosition::BottomLeft | ToastPosition::TopLeft => work.left + m,
    };
    let y = match position {
        ToastPosition::BottomRight | ToastPosition::BottomLeft => work.bottom - h - m,
        ToastPosition::TopRight | ToastPosition::TopLeft => work.top + m,
    };
    let max_x = (work.right - w).max(work.left);
    let max_y = (work.bottom - h).max(work.top);
    ToastRect {
        x: x.clamp(work.left, max_x),
        y: y.clamp(work.top, max_y),
        width: w,
        height: h,
    }
}

/// Computes an aspect-preserving `(draw_w, draw_h, offset_x, offset_y)` box inside
/// `(dst_w, dst_h)` without distorting the clip frame.
pub fn fit_thumbnail(src_w: u32, src_h: u32, dst_w: u32, dst_h: u32) -> (u32, u32, u32, u32) {
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return (0, 0, 0, 0);
    }
    let src_num = u64::from(src_w) * u64::from(dst_h);
    let dst_num = u64::from(src_h) * u64::from(dst_w);
    let (w, h) = if src_num >= dst_num {
        let h = ((u64::from(src_h) * u64::from(dst_w)) / u64::from(src_w)).max(1) as u32;
        (dst_w, h.min(dst_h))
    } else {
        let w = ((u64::from(src_w) * u64::from(dst_h)) / u64::from(src_h)).max(1) as u32;
        (w.min(dst_w), dst_h)
    };
    let ox = (dst_w - w) / 2;
    let oy = (dst_h - h) / 2;
    (w, h, ox, oy)
}

/// Concise Spanish metadata line shown inside the clip confirmation toast.
pub fn format_clip_meta(duration_secs: f64, bytes: u64, audio_packets: usize) -> String {
    let mib = bytes as f64 / 1_048_576.0;
    let audio = if audio_packets > 0 {
        "Con audio"
    } else {
        "Sin audio"
    };
    format!("{duration_secs:.1} s · {mib:.1} MiB · {audio}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const HD_WORK: WorkArea = WorkArea {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1032, // 1080 minus 48px taskbar
    };

    #[test]
    fn places_toast_in_all_four_corners() {
        assert_eq!(
            compute_toast_rect(HD_WORK, ToastPosition::BottomRight, 356, 104, 16),
            ToastRect {
                x: 1548,
                y: 912,
                width: 356,
                height: 104
            }
        );
        assert_eq!(
            compute_toast_rect(HD_WORK, ToastPosition::BottomLeft, 356, 104, 16),
            ToastRect {
                x: 16,
                y: 912,
                width: 356,
                height: 104
            }
        );
        assert_eq!(
            compute_toast_rect(HD_WORK, ToastPosition::TopRight, 356, 104, 16),
            ToastRect {
                x: 1548,
                y: 16,
                width: 356,
                height: 104
            }
        );
        assert_eq!(
            compute_toast_rect(HD_WORK, ToastPosition::TopLeft, 356, 104, 16),
            ToastRect {
                x: 16,
                y: 16,
                width: 356,
                height: 104
            }
        );
    }

    #[test]
    fn clamps_toast_inside_tiny_work_area() {
        let tiny = WorkArea {
            left: 10,
            top: 20,
            right: 200,
            bottom: 100,
        };
        let r = compute_toast_rect(tiny, ToastPosition::BottomRight, 356, 104, 16);
        assert_eq!(r.x, 10);
        assert_eq!(r.y, 20);
    }

    #[test]
    fn fits_thumbnail_preserving_aspect_ratio() {
        assert_eq!(fit_thumbnail(1920, 1080, 144, 81), (144, 81, 0, 0));
        assert_eq!(fit_thumbnail(1024, 768, 144, 81), (108, 81, 18, 0));
        assert_eq!(fit_thumbnail(3440, 1440, 144, 81), (144, 60, 0, 10));
        assert_eq!(fit_thumbnail(0, 1080, 144, 81), (0, 0, 0, 0));
    }

    #[test]
    fn formats_clip_metadata_honestly() {
        assert_eq!(
            format_clip_meta(30.0, 44_040_192, 1400),
            "30.0 s · 42.0 MiB · Con audio"
        );
        assert_eq!(
            format_clip_meta(15.24, 10_485_760, 0),
            "15.2 s · 10.0 MiB · Sin audio"
        );
    }
}
