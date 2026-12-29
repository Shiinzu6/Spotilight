//! Compositeur Windows, conservé pour toute la durée de vie de la fenêtre.
use crate::glass::enabled;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows::{
    core::{Error, Interface, Result},
    System::DispatcherQueueController,
    Win32::{
        Foundation::{HWND, RECT},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::*,
            Dxgi::{Common::*, *},
        },
        System::WinRT::{
            Composition::{ICompositorDesktopInterop, ICompositorInterop},
            CreateDispatcherQueueController, DispatcherQueueOptions, DQTAT_COM_STA,
            DQTYPE_THREAD_CURRENT,
        },
    },
    UI::{
        Color,
        Composition::{Desktop::DesktopWindowTarget, *},
    },
};
use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_HOSTBACKDROPBRUSH};

fn veil(percent: u64) -> Color {
    Color {
        A: crate::glass::veil_alpha(percent),
        R: 14,
        G: 14,
        B: 14,
    }
}
pub struct Scene {
    ready: Option<OwnedHandle>,
    flags: DXGI_SWAP_CHAIN_FLAG,
    surface: Option<(i32, i32, IDXGISwapChain1)>,
    front: SpriteVisual,
    background: SpriteVisual,
    visible: bool,
    tint: CompositionColorBrush,
    amount: u64,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    _target: DesktopWindowTarget,
    compositor: Compositor,
    _queue: DispatcherQueueController,
}
impl Scene {
    pub unsafe fn new(hwnd: windows_sys::Win32::Foundation::HWND) -> Result<Self> {
        let queue = CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_STA,
        })?;
        let compositor = Compositor::new()?;
        let interop: ICompositorDesktopInterop = compositor.cast()?;
        let target = interop.CreateDesktopWindowTarget(HWND(hwnd), true)?;
        let mut device = None;
        let mut context = None;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            Default::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
        let device = device.ok_or_else(Error::from_thread)?;
        let context = context.ok_or_else(Error::from_thread)?;

        let yes = 1i32;
        windows::core::HRESULT(DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_HOSTBACKDROPBRUSH as u32,
            (&yes as *const i32).cast(),
            4,
        ))
        .ok()?;
        let root = compositor.CreateContainerVisual()?;
        let full = windows_numerics::Vector2 { X: 1., Y: 1. };
        root.SetRelativeSizeAdjustment(full)?;
        let children = root.Children()?;
        let layer = || -> Result<SpriteVisual> {
            let v = compositor.CreateSpriteVisual()?;
            v.SetRelativeSizeAdjustment(full)?;
            children.InsertAtTop(&v)?;
            Ok(v)
        };
        let background = layer()?;
        background.SetBrush(&compositor.CreateHostBackdropBrush()?)?;
        let tint = compositor.CreateColorBrushWithColor(veil(48))?;
        layer()?.SetBrush(&tint)?;
        let front = layer()?;
        target.SetRoot(&root)?;
        Ok(Self {
            ready: None,
            flags: DXGI_SWAP_CHAIN_FLAG(0),
            surface: None,
            front,
            background,
            visible: true,
            tint,
            amount: 48,
            device,
            context,
            _target: target,
            compositor,
            _queue: queue,
        })
    }
    pub fn frame_signal(&self) -> Option<windows_sys::Win32::Foundation::HANDLE> {
        self.ready.as_ref().map(AsRawHandle::as_raw_handle)
    }
    pub unsafe fn present(
        &mut self,
        frame: &crate::render::Surface,
        dirty: windows_sys::Win32::Foundation::RECT,
        extra: Option<windows_sys::Win32::Foundation::RECT>,
        amount: u64,
    ) -> Result<()> {
        let (w, h) = (frame.w, frame.h);
        if self.visible != enabled() {
            self.background.SetIsVisible(enabled())?;
            self.visible = enabled();
        }
        if self.amount != amount {
            self.tint.SetColor(veil(amount))?;
            self.amount = amount;
        }
        let mut r = RECT {
            left: dirty.left.max(0),
            top: dirty.top.max(0),
            right: dirty.right.min(w),
            bottom: dirty.bottom.min(h),
        };
        if !matches!(self.surface,Some((a,b,_)) if (a,b)==(w,h)) {
            if let Some((_, _, chain)) = &mut self.surface {
                chain.ResizeBuffers(2, w as u32, h as u32, DXGI_FORMAT_UNKNOWN, self.flags)?;
                let tuple = self.surface.as_mut().unwrap();
                tuple.0 = w;
                tuple.1 = h;
            } else {
                let factory: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
                let mut desc = DXGI_SWAP_CHAIN_DESC1 {
                    Flags: DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32,
                    Width: w as u32,
                    Height: h as u32,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    BufferCount: 2,
                    Scaling: DXGI_SCALING_STRETCH,
                    SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                    AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                    ..Default::default()
                };
                let chain = match factory.CreateSwapChainForComposition(&self.device, &desc, None) {
                    Ok(chain) => {
                        self.flags = DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT;
                        if let Ok(paced) = chain.cast::<IDXGISwapChain2>() {
                            let _ = paced.SetMaximumFrameLatency(1);
                            let signal = paced.GetFrameLatencyWaitableObject();
                            if !signal.is_invalid() {
                                self.ready = Some(OwnedHandle::from_raw_handle(signal.0));
                            }
                        }
                        chain
                    }
                    Err(_) => {
                        desc.Flags = 0;
                        factory.CreateSwapChainForComposition(&self.device, &desc, None)?
                    }
                };
                let surface = self
                    .compositor
                    .cast::<ICompositorInterop>()?
                    .CreateCompositionSurfaceForSwapChain(&chain)?;
                self.front
                    .SetBrush(&self.compositor.CreateSurfaceBrushWithSurface(&surface)?)?;
                self.surface = Some((w, h, chain));
            }
            r = RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            };
        }
        if r.left >= r.right || r.top >= r.bottom {
            return Ok(());
        }
        let chain = &self.surface.as_ref().unwrap().2;
        let texture: ID3D11Texture2D = chain.GetBuffer(0)?;
        windows_sys::Win32::Graphics::Gdi::GdiFlush();
        let mut regions = [r, r];
        let mut count = 1;
        if let Some(other) = extra {
            let b = RECT {
                left: other.left.max(0),
                top: other.top.max(0),
                right: other.right.min(w),
                bottom: other.bottom.min(h),
            };
            if b.left < b.right && b.top < b.bottom {
                if b.top >= r.bottom || b.bottom <= r.top || b.right <= r.left || b.left >= r.right
                {
                    regions[1] = b;
                    count = 2;
                } else {
                    regions[0] = RECT {
                        left: r.left.min(b.left),
                        top: r.top.min(b.top),
                        right: r.right.max(b.right),
                        bottom: r.bottom.max(b.bottom),
                    };
                }
            }
        }
        for r in &regions[..count] {
            if !enabled() {
                for y in r.top..r.bottom {
                    let row = std::slice::from_raw_parts_mut(
                        frame.bits.add((y * w + r.left) as usize),
                        (r.right - r.left) as usize,
                    );
                    for p in row {
                        *p |= 0xff000000;
                    }
                }
            }
            let area = D3D11_BOX {
                left: r.left as u32,
                top: r.top as u32,
                front: 0,
                right: r.right as u32,
                bottom: r.bottom as u32,
                back: 1,
            };
            self.context.UpdateSubresource(
                &texture,
                0,
                Some(&area),
                frame.bits.add((r.top * w + r.left) as usize).cast(),
                w as u32 * 4,
                0,
            );
        }
        drop(texture);
        // Every pixel in this rectangle is refreshed from the retained DIB.
        // DXGI preserves the rest across flip-sequential buffer rotations.
        let params = DXGI_PRESENT_PARAMETERS {
            DirtyRectsCount: count as u32,
            pDirtyRects: regions.as_mut_ptr(),
            ..Default::default()
        };
        chain.Present1(1, DXGI_PRESENT(0), &params).ok()
    }
}
