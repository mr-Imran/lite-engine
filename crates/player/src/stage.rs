//! A window that shows pictures.

use crate::brush::{Alone, Coding, Stroke};
use crate::gpu::Gpu;
use crate::play::Target;
use crate::video::{About, Picture};
use lite_core::settings::Picture as Colours;
use std::time::Duration;
use windows::core::{Interface, Result};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D::D3D_SRV_DIMENSION_TEXTURE2DARRAY;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;

pub(crate) struct Stage {
    target: Target,
    chain: IDXGISwapChain1,
    out: Option<Machine>,
    drawn: bool,
    layers: Layers,
}

/// What the compositor of Windows needs. It goes on showing the last picture by itself.
struct Layers {
    device: IDCompositionDevice,
    _target: IDCompositionTarget,
    root: IDCompositionVisual,
}

/// Draws pictures of one kind.
struct Machine {
    about: About,
    /// Of the textures.
    size: (u32, u32),
    stroke: Stroke,
    out: ID3D11RenderTargetView,
    /// The decoder has a dozen places that it uses in turn.
    seen: Vec<((usize, u32), Views)>,
    copy: Option<ID3D11Texture2D>,
}

impl Stage {
    pub(crate) fn new(gpu: &Gpu, target: Target) -> Result<Self> {
        let window = HWND(target.window as *mut _);
        let about = DXGI_SWAP_CHAIN_DESC1 {
            Width: target.size.0.max(1),
            Height: target.size.1.max(1),
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            AlphaMode: DXGI_ALPHA_MODE_IGNORE,
            ..Default::default()
        };
        unsafe {
            let factory: IDXGIFactory2 = gpu.dxgi.GetAdapter()?.GetParent()?;
            let chain = factory.CreateSwapChainForComposition(&gpu.device, &about, None)?;
            let device: IDCompositionDevice = DCompositionCreateDevice(&gpu.dxgi)?;
            let place = device.CreateTargetForHwnd(window, true)?;
            let root = device.CreateVisual()?;
            root.SetContent(&chain)?;
            place.SetRoot(&root)?;
            Ok(Self { target, chain, out: None, drawn: false, layers: Layers { device, _target: place, root } })
        }
    }

    /// Lets the first picture appear, slowly if wanted. Windows does the fading.
    pub(crate) fn appear(&self, within: Duration) -> Result<()> {
        let device = &self.layers.device;
        let seconds = within.as_secs_f64();
        unsafe {
            if seconds > 0.0 {
                let rise = device.CreateAnimation()?;
                rise.AddCubic(0.0, 0.0, (1.0 / seconds) as f32, 0.0, 0.0)?;
                rise.End(seconds, 1.0)?;
                let effect = device.CreateEffectGroup()?;
                effect.SetOpacity(&rise)?;
                self.layers.root.SetEffect(&effect)?;
            }
            device.Commit()
        }
    }

    /// The same window with another size or fit.
    pub(crate) fn set(&mut self, target: Target) -> Result<()> {
        let before = std::mem::replace(&mut self.target, target);
        if before != target {
            self.out = None;
        }
        if before.size != target.size {
            let (wide, high) = (target.size.0.max(1), target.size.1.max(1));
            unsafe { self.chain.ResizeBuffers(0, wide, high, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0)) }?;
        }
        Ok(())
    }

    /// Nothing was drawn since it was changed.
    pub(crate) fn is_outdated(&self) -> bool {
        self.out.is_none()
    }

    /// Something about the pictures or their colours is new.
    pub(crate) fn renew(&mut self) {
        self.out = None;
    }

    /// Draws a picture where nobody sees it yet.
    pub(crate) fn draw(&mut self, gpu: &Gpu, picture: &Picture, about: About, colours: &Colours) -> Result<()> {
        let mut texture = D3D11_TEXTURE2D_DESC::default();
        unsafe { picture.texture.GetDesc(&mut texture) };
        let size = (texture.Width, texture.Height);
        if self.out.as_ref().is_none_or(|machine| (machine.about, machine.size) != (about, size)) {
            self.out = None;
            self.out = Some(Machine::new(gpu, &self.chain, about, &texture, &self.target, colours)?);
        }
        if let Some(machine) = &mut self.out {
            machine.draw(gpu, picture, &texture)?;
            self.drawn = true;
        }
        Ok(())
    }

    /// Shows what was drawn last.
    pub(crate) fn show(&mut self) -> Result<()> {
        if !std::mem::take(&mut self.drawn) {
            return Ok(());
        }
        unsafe { self.chain.Present(0, DXGI_PRESENT(0)) }.ok()
    }
}

/// The views of a picture: brightness and colours of a video, or only one.
type Views = [Option<ID3D11ShaderResourceView>; 2];

impl Machine {
    fn new(gpu: &Gpu, chain: &IDXGISwapChain1, about: About, texture: &D3D11_TEXTURE2D_DESC, target: &Target, colours: &Colours) -> Result<Self> {
        let size = (texture.Width, texture.Height);
        let stroke = gpu.brush.stroke(&gpu.device, &about, size, target, colours)?;
        let mut out = None;
        unsafe {
            let back: ID3D11Texture2D = chain.GetBuffer(0)?;
            gpu.device.CreateRenderTargetView(&back, None, Some(&mut out))?;
        }
        Ok(Self { about, size, stroke, out: out.expect("a view, as there was no error"), seen: Vec::new(), copy: None })
    }

    /// Something that can be looked at. Some decoders keep their textures for themselves, and then
    /// the picture has to be copied.
    fn open(&mut self, gpu: &Gpu, picture: &Picture, about: &D3D11_TEXTURE2D_DESC) -> Result<(ID3D11Texture2D, u32)> {
        if about.BindFlags & D3D11_BIND_SHADER_RESOURCE.0 as u32 != 0 {
            return Ok((picture.texture.clone(), picture.layer));
        }
        let copy = match &self.copy {
            Some(copy) => copy.clone(),
            None => {
                let own = D3D11_TEXTURE2D_DESC {
                    MipLevels: 1,
                    ArraySize: 1,
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                    CPUAccessFlags: 0,
                    MiscFlags: 0,
                    ..*about
                };
                let mut copy = None;
                unsafe { gpu.device.CreateTexture2D(&own, None, Some(&mut copy)) }?;
                self.copy.insert(copy.expect("a texture, as there was no error")).clone()
            }
        };
        unsafe { gpu.context.CopySubresourceRegion(&copy, 0, 0, 0, 0, &picture.texture, picture.layer, None) };
        Ok((copy, 0))
    }

    fn views(&mut self, gpu: &Gpu, texture: &ID3D11Texture2D, layer: u32) -> Result<Views> {
        let key = (texture.as_raw() as usize, layer);
        if let Some((_, views)) = self.seen.iter().find(|(known, _)| *known == key) {
            return Ok(views.clone());
        }
        let view = |format: DXGI_FORMAT| {
            let kind = D3D11_SHADER_RESOURCE_VIEW_DESC {
                Format: format,
                ViewDimension: D3D_SRV_DIMENSION_TEXTURE2DARRAY,
                Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                    Texture2DArray: D3D11_TEX2D_ARRAY_SRV { MostDetailedMip: 0, MipLevels: u32::MAX, FirstArraySlice: layer, ArraySize: 1 },
                },
            };
            let mut view = None;
            unsafe { gpu.device.CreateShaderResourceView(texture, Some(&kind), Some(&mut view)) }.map(|()| view)
        };
        if self.about.coding == Coding::Plain {
            // A view keeps its texture alive, and pictures may have a new one every time.
            return Ok([view(DXGI_FORMAT_B8G8R8A8_UNORM)?, None]);
        }
        let views = [view(DXGI_FORMAT_R8_UNORM)?, view(DXGI_FORMAT_R8G8_UNORM)?];
        // The same goes for a decoder, should one ever not use its textures again.
        if self.seen.len() >= 32 {
            self.seen.clear();
        }
        self.seen.push((key, views.clone()));
        Ok(views)
    }

    fn draw(&mut self, gpu: &Gpu, picture: &Picture, about: &D3D11_TEXTURE2D_DESC) -> Result<()> {
        let _alone = Alone::with(&gpu.lock);
        let (texture, layer) = self.open(gpu, picture, about)?;
        let views = self.views(gpu, &texture, layer)?;
        gpu.brush.draw(&gpu.context, &self.stroke, &views, &self.out);
        Ok(())
    }
}
