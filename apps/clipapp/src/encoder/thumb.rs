//! On-demand single-frame thumbnail extractor from a finalized MP4 clip.
//! Runs strictly on the async export worker (never on the capture path).
use clip_core::toast::{THUMB_HEIGHT, THUMB_WIDTH, fit_thumbnail};
use std::path::Path;
use windows::{
    Win32::Media::MediaFoundation::*,
    core::{HSTRING, Result},
};

/// Top-down BGRA thumbnail image ready for `StretchDIBits`.
#[derive(Debug, Clone)]
pub struct Thumbnail {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// Extracts a real opening frame from `mp4_path` and downscales it preserving aspect ratio.
/// Expects COM/MTA and Media Foundation to already be initialized on the calling thread.
pub fn extract_thumbnail(mp4_path: &Path) -> Result<Thumbnail> {
    extract_thumbnail_sized(mp4_path, THUMB_WIDTH, THUMB_HEIGHT)
}

pub fn extract_thumbnail_sized(mp4_path: &Path, dst_w: u32, dst_h: u32) -> Result<Thumbnail> {
    if dst_w == 0 || dst_h == 0 {
        return Err(crate::fail("Tamaño de miniatura inválido"));
    }
    let url = HSTRING::from(mp4_path.as_os_str());
    // SAFETY: reads only the local finalized MP4 file with MF video processing enabled
    // so the decoder emits RGB32/BGRA pixels on demand without touching the capture GPU path.
    unsafe {
        let mut attrs = None;
        MFCreateAttributes(&mut attrs, 1)?;
        let attrs = attrs.ok_or_else(|| crate::fail("MFCreateAttributes sin atributos"))?;
        attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
        let reader = MFCreateSourceReaderFromURL(&url, &attrs)?;
        let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

        let req = MFCreateMediaType()?;
        req.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        req.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        reader.SetCurrentMediaType(stream, None, &req)?;

        let actual = reader.GetCurrentMediaType(stream)?;
        let frame_size = actual.GetUINT64(&MF_MT_FRAME_SIZE)?;
        let src_w = (frame_size >> 32) as u32;
        let src_h = (frame_size & 0xFFFF_FFFF) as u32;
        if src_w == 0 || src_h == 0 {
            return Err(crate::fail("Miniatura: resolución del MP4 inválida"));
        }
        let default_stride = actual
            .GetUINT32(&MF_MT_DEFAULT_STRIDE)
            .map(|v| v as i32)
            .unwrap_or((src_w * 4) as i32);

        for _ in 0..4 {
            let mut flags = 0u32;
            let mut sample = None;
            reader.ReadSample(stream, 0, None, Some(&mut flags), None, Some(&mut sample))?;
            if (flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                break;
            }
            let Some(sample) = sample else {
                continue;
            };
            let buf = sample.ConvertToContiguousBuffer()?;
            let mut ptr = std::ptr::null_mut();
            let mut len = 0u32;
            buf.Lock(&mut ptr, None, Some(&mut len))?;
            let result = if ptr.is_null() {
                Err(crate::fail("Miniatura: búfer MF nulo"))
            } else {
                let bytes = std::slice::from_raw_parts(ptr, len as usize);
                downscale_rgb32(bytes, src_w, src_h, default_stride, dst_w, dst_h)
            };
            let _ = buf.Unlock();
            return result;
        }
        Err(crate::fail("Miniatura: el MP4 no devolvió fotogramas"))
    }
}

fn downscale_rgb32(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    stride: i32,
    dst_w: u32,
    dst_h: u32,
) -> Result<Thumbnail> {
    let abs_stride = stride.unsigned_abs() as usize;
    let row_bytes = (src_w as usize).saturating_mul(4);
    if abs_stride < row_bytes || src.len() < abs_stride.saturating_mul(src_h as usize) {
        return Err(crate::fail("Miniatura: tamaño de búfer insuficiente"));
    }
    let bottom_up = stride < 0;
    let (fit_w, fit_h, off_x, off_y) = fit_thumbnail(src_w, src_h, dst_w, dst_h);
    // Fill backing with subtle dark charcoal (#18181E) so letterbox bars blend neatly.
    let mut out = vec![0u8; (dst_w as usize) * (dst_h as usize) * 4];
    for px in out.as_chunks_mut::<4>().0 {
        px[0] = 30;
        px[1] = 24;
        px[2] = 24;
        px[3] = 255;
    }

    for dy in 0..fit_h {
        let sy = ((u64::from(dy) * u64::from(src_h)) / u64::from(fit_h.max(1))) as usize;
        let src_row = if bottom_up {
            (src_h as usize).saturating_sub(1 + sy)
        } else {
            sy
        };
        let row_start = src_row * abs_stride;
        let dst_y = (off_y + dy) as usize;
        for dx in 0..fit_w {
            let sx = ((u64::from(dx) * u64::from(src_w)) / u64::from(fit_w.max(1))) as usize;
            let s_idx = row_start + sx * 4;
            let d_idx = (dst_y * (dst_w as usize) + (off_x + dx) as usize) * 4;
            out[d_idx] = src[s_idx];
            out[d_idx + 1] = src[s_idx + 1];
            out[d_idx + 2] = src[s_idx + 2];
            out[d_idx + 3] = 255;
        }
    }

    Ok(Thumbnail {
        width: dst_w,
        height: dst_h,
        bgra: out,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downscale_handles_top_down_and_bottom_up_strides() {
        // 2x2 image: top row red, bottom row blue.
        let top_down = vec![
            0, 0, 255, 255, 0, 0, 255, 255, // row 0 (top): red
            255, 0, 0, 255, 255, 0, 0, 255, // row 1 (bottom): blue
        ];
        let td = downscale_rgb32(&top_down, 2, 2, 8, 2, 2).unwrap();
        assert_eq!(&td.bgra[0..4], &[0, 0, 255, 255]);
        assert_eq!(&td.bgra[8..12], &[255, 0, 0, 255]);

        // Bottom-up buffer stores bottom row first with negative stride.
        let bottom_up = vec![
            255, 0, 0, 255, 255, 0, 0, 255, // stored row 0 = bottom (blue)
            0, 0, 255, 255, 0, 0, 255, 255, // stored row 1 = top (red)
        ];
        let bu = downscale_rgb32(&bottom_up, 2, 2, -8, 2, 2).unwrap();
        assert_eq!(&bu.bgra[0..4], &[0, 0, 255, 255]);
        assert_eq!(&bu.bgra[8..12], &[255, 0, 0, 255]);
    }

    #[test]
    fn downscale_rejects_short_or_zero_stride_buffers() {
        let tiny = vec![0u8; 4];
        assert!(downscale_rgb32(&tiny, 2, 2, 8, 2, 2).is_err());
        assert!(downscale_rgb32(&tiny, 2, 2, 0, 2, 2).is_err());
    }
}
