//! D3D11 video processing. The allocator owns NV12 leases until MF releases them.
use super::*;
use std::mem::ManuallyDrop;
use windows::{
    Win32::{
        Foundation::RECT,
        Graphics::Dxgi::{Common::*, IDXGIDevice},
    },
    core::Interface,
};

pub(super) fn protect(device: &ID3D11Device) -> Result<ID3D11DeviceContext> {
    // SAFETY: executed before the context is shared with the worker or the MFT.
    unsafe {
        let ctx = device.GetImmediateContext()?;
        let guard: ID3D11Multithread = ctx.cast()?;
        let _previous = guard.SetMultithreadProtected(true);
        if !guard.GetMultithreadProtected().as_bool() {
            return Err(fail("D3D11 sin protección multihilo"));
        }
        let desc = device.cast::<IDXGIDevice>()?.GetAdapter()?.GetDesc()?;
        println!(
            "D3D11: {} vendor={:04x} multithread=true",
            String::from_utf16_lossy(&desc.Description).trim_end_matches('\0'),
            desc.VendorId
        );
        Ok(ctx)
    }
}

pub(super) fn bgra(device: &ID3D11Device, size: (u32, u32)) -> Result<ID3D11Texture2D> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: size.0,
        Height: size.1,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        BindFlags: (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE).0 as u32,
        ..Default::default()
    };
    let mut out = None;
    // SAFETY: default GPU-only resource, no initial data, valid output slot.
    unsafe {
        device.CreateTexture2D(&desc, None, Some(&mut out))?;
    }
    out.ok_or_else(|| fail("Textura BGRA no disponible"))
}

pub(super) struct Pattern {
    pub texture: ID3D11Texture2D,
    view: ID3D11RenderTargetView,
    ctx: ID3D11DeviceContext1,
    size: (u32, u32),
}
impl Pattern {
    pub fn new(device: &ID3D11Device, size: (u32, u32)) -> Result<Self> {
        let texture = bgra(device, size)?;
        let mut view = None;
        // SAFETY: default RTV over this single BGRA surface on the same device.
        unsafe {
            device.CreateRenderTargetView(&texture, None, Some(&mut view))?;
            Ok(Self {
                texture,
                view: view.ok_or_else(|| fail("RTV ausente"))?,
                ctx: device.GetImmediateContext()?.cast()?,
                size,
            })
        }
    }

    pub fn draw(&self, index: u32) {
        let (w, h) = (self.size.0 as i32, self.size.1 as i32);
        let x = (index as i32 * 11) % (w - 96);
        // SAFETY: rectangles lie within the RTV and are borrowed only for ClearView.
        unsafe {
            self.ctx
                .ClearRenderTargetView(&self.view, &[0.035, 0.07, 0.16, 1.0]);
            for i in 0..12 {
                let v = ((index as i32 + 17 * i) % 90) as f32 / 90.0;
                let top = h - 50 - (v * (h - 100) as f32) as i32;
                self.ctx.ClearView(
                    &self.view,
                    &[0.12, 0.35 + v * 0.6, 0.86, 1.0],
                    Some(&[RECT {
                        left: i * w / 12 + 4,
                        right: (i + 1) * w / 12 - 4,
                        top,
                        bottom: h - 50,
                    }]),
                );
            }
            self.ctx.ClearView(
                &self.view,
                &[1., 0.65, 0.12, 1.],
                Some(&[RECT {
                    left: x,
                    top: 15,
                    right: x + 96,
                    bottom: h - 15,
                }]),
            );
        }
    }
}

pub(super) fn manager(device: &ID3D11Device) -> Result<IMFDXGIDeviceManager> {
    let mut token = 0;
    let mut manager = None;
    // SAFETY: the token and manager come from the same call. Keep device alive.
    unsafe {
        MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
        let manager = manager.ok_or_else(|| fail("Sin DXGI manager"))?;
        manager.ResetDevice(device, token)?;
        Ok(manager)
    }
}

pub(super) fn allocator(
    manager: &IMFDXGIDeviceManager,
    input: &IMFMediaType,
) -> Result<IMFVideoSampleAllocatorEx> {
    let mut ptr = std::ptr::null_mut();
    // SAFETY: IID and ownership match from_raw. MF retains DXGI references.
    unsafe {
        MFCreateVideoSampleAllocatorEx(&IMFVideoSampleAllocatorEx::IID, &mut ptr)?;
        let pool = IMFVideoSampleAllocatorEx::from_raw(ptr);
        pool.SetDirectXManager(manager)?;
        let flags = super::attrs()?;
        flags.SetUINT32(&MF_SA_D3D11_BINDFLAGS, D3D11_BIND_RENDER_TARGET.0 as u32)?;
        pool.InitializeSampleAllocatorEx(4, 8, &flags, input)?;
        Ok(pool)
    }
}

pub(super) struct Converter {
    pub size: (u32, u32),
    video: ID3D11VideoDevice,
    ctx: ID3D11VideoContext1,
    en: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    outputs: Vec<(ID3D11Texture2D, ID3D11VideoProcessorOutputView)>,
}

impl Converter {
    pub fn new(device: &ID3D11Device, size: (u32, u32), cfg: Config) -> Result<Self> {
        let video: ID3D11VideoDevice = device.cast()?;
        let rate = DXGI_RATIONAL {
            Numerator: cfg.fps,
            Denominator: 1,
        };
        let desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: rate,
            InputWidth: size.0,
            InputHeight: size.1,
            OutputFrameRate: rate,
            OutputWidth: cfg.width,
            OutputHeight: cfg.height,
            Usage: D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
        };
        // SAFETY: single progressive stream on the protected immediate context.
        unsafe {
            let ctx: ID3D11VideoContext1 = device.GetImmediateContext()?.cast()?;
            let en = video.CreateVideoProcessorEnumerator(&desc)?;
            let processor = video.CreateVideoProcessor(&en, 0)?;
            ctx.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
            ctx.VideoProcessorSetStreamColorSpace1(
                &processor,
                0,
                DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709,
            );
            ctx.VideoProcessorSetOutputColorSpace1(
                &processor,
                DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709,
            );
            // Guarantee opaque black bars when letterboxing non-matching aspect ratios.
            let black = D3D11_VIDEO_COLOR {
                Anonymous: D3D11_VIDEO_COLOR_0 {
                    RGBA: D3D11_VIDEO_COLOR_RGBA {
                        R: 0.0,
                        G: 0.0,
                        B: 0.0,
                        A: 1.0,
                    },
                },
            };
            ctx.VideoProcessorSetOutputBackgroundColor(&processor, false, &black);
            let src_rect = RECT {
                left: 0,
                top: 0,
                right: size.0 as i32,
                bottom: size.1 as i32,
            };
            ctx.VideoProcessorSetStreamSourceRect(&processor, 0, true, Some(&src_rect));
            let dst = fit(size, (cfg.width, cfg.height));
            ctx.VideoProcessorSetStreamDestRect(&processor, 0, true, Some(&dst));
            Ok(Self {
                size,
                video,
                ctx,
                en,
                processor,
                outputs: Vec::with_capacity(8),
            })
        }
    }

    /// Converts `src` BGRA texture directly into the allocator-owned NV12 texture
    /// without an intermediate BGRA copy. The caller flushes the context before
    /// closing any WGC frame lease. No COM reference to `src` is retained.
    pub fn convert_direct(&mut self, src: &ID3D11Texture2D, dst: &ID3D11Texture2D) -> Result<()> {
        // SAFETY: only use surfaces of this device. `dst` comes from an active
        // IMFSample lease held on the encoder thread until the MFT releases it.
        // Output view cache holds allocator textures for the converter's lifetime;
        // input view is created and released before returning so WGC surfaces are
        // never retained past Frame.Close.
        unsafe {
            let out = if let Some((_, view)) = self.outputs.iter().find(|(t, _)| t == dst) {
                view
            } else {
                let mut desc = D3D11_TEXTURE2D_DESC::default();
                dst.GetDesc(&mut desc);
                if desc.Format != DXGI_FORMAT_NV12 || desc.ArraySize != 1 {
                    return Err(fail("Superficie de salida incompatible"));
                }
                let mut view = None;
                self.video.CreateVideoProcessorOutputView(
                    dst,
                    &self.en,
                    &D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                        ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                        ..Default::default()
                    },
                    Some(&mut view),
                )?;
                if self.outputs.len() == 8 {
                    self.outputs.clear();
                }
                self.outputs
                    .push((dst.clone(), view.ok_or_else(|| fail("Vista NV12 ausente"))?));
                &self.outputs.last().unwrap().1
            };
            let mut input_view = None;
            self.video.CreateVideoProcessorInputView(
                src,
                &self.en,
                &D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                    ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                    ..Default::default()
                },
                Some(&mut input_view),
            )?;
            let input = input_view.ok_or_else(|| fail("Vista BGRA ausente"))?;
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: ManuallyDrop::new(Some(input)),
                ..Default::default()
            };
            let result =
                self.ctx
                    .VideoProcessorBlt(&self.processor, out, 0, std::slice::from_ref(&stream));
            // The generated union-style stream does not release its own view.
            ManuallyDrop::drop(&mut stream.pInputSurface);
            result
        }
    }
}

fn fit(src: (u32, u32), dst: (u32, u32)) -> RECT {
    let ratio = (dst.0 as f64 / src.0 as f64).min(dst.1 as f64 / src.1 as f64);
    let w = ((src.0 as f64 * ratio).round() as i32 & !1).max(2);
    let h = ((src.1 as f64 * ratio).round() as i32 & !1).max(2);
    let left = ((dst.0 as i32 - w) / 2) & !1;
    let top = ((dst.1 as i32 - h) / 2) & !1;
    RECT {
        left,
        top,
        right: left + w,
        bottom: top + h,
    }
}

#[test]
fn aspect_ratio_and_chroma_alignment() {
    let r = fit((640, 480), (1920, 1080));
    assert_eq!((r.left, r.right, r.top, r.bottom), (240, 1680, 0, 1080));
}
