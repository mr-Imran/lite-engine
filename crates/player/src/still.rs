//! Pictures and GIFs, as textures like those of a video.

use crate::brush::Coding;
use crate::canvas::{seconds, After, Canvas, Piece};
use crate::gpu::Gpu;
use crate::video::{About, Next, Picture};
use std::path::Path;
use windows::core::{w, Interface, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

/// A GIF up to this size stays on the graphics chip and is only taken apart once.
const KEPT: usize = 96 << 20;
/// Larger pictures are made smaller: no screen shows more, and some chips cannot take it.
const LONGEST: u32 = 8192;

pub(crate) struct Still {
    factory: IWICImagingFactory,
    decoder: IWICBitmapDecoder,
    count: u32,
    pub(crate) about: About,
    canvas: Canvas,
    next: u32,
    at: f64,
    /// Finished pictures and when they are due.
    kept: Vec<(ID3D11Texture2D, f64)>,
    keep: bool,
    length: f64,
}

fn number(from: &IWICMetadataQueryReader, name: PCWSTR) -> Option<u16> {
    let mut value = PROPVARIANT::default();
    unsafe { from.GetMetadataByName(name, &mut value) }.ok()?;
    u16::try_from(&value).ok()
}

/// Quarter turns to the right that a camera asks for.
fn turns(frame: &IWICBitmapFrameDecode) -> u8 {
    let Ok(says) = (unsafe { frame.GetMetadataQueryReader() }) else {
        return 0;
    };
    let way = number(&says, w!("/app1/ifd/{ushort=274}")).or_else(|| number(&says, w!("/ifd/{ushort=274}")));
    match way {
        Some(3) => 2,
        Some(6) => 1,
        Some(8) => 3,
        _ => 0,
    }
}

fn piece(frame: &IWICBitmapFrameDecode, size: (u32, u32)) -> (Piece, f64) {
    let says = unsafe { frame.GetMetadataQueryReader() }.ok();
    let read = |name: PCWSTR| says.as_ref().and_then(|says| number(says, name)).unwrap_or(0);
    let after = match read(w!("/grctlext/Disposal")) {
        2 => After::Cleared,
        3 => After::Undone,
        _ => After::Stays,
    };
    let (left, top) = (read(w!("/imgdesc/Left")).into(), read(w!("/imgdesc/Top")).into());
    let piece = Piece { left, top, wide: size.0 as usize, high: size.1 as usize, after };
    (piece, seconds(read(w!("/grctlext/Delay"))))
}

impl Still {
    pub(crate) fn open(file: &Path) -> Result<Self> {
        unsafe {
            let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let name = HSTRING::from(file);
            let decoder = factory.CreateDecoderFromFilename(&name, None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
            let gif = decoder.GetContainerFormat()? == GUID_ContainerFormatGif;
            let first = decoder.GetFrame(0)?;
            let mut size = (0, 0);
            first.GetSize(&mut size.0, &mut size.1)?;
            if gif {
                if let Ok(says) = decoder.GetMetadataQueryReader() {
                    let whole = [w!("/logscrdesc/Width"), w!("/logscrdesc/Height")].map(|name| number(&says, name));
                    if let [Some(wide @ 1..), Some(high @ 1..)] = whole {
                        size = (wide.into(), high.into());
                    }
                }
            } else {
                size = smaller(size, LONGEST);
            }
            let count = if gif { decoder.GetFrameCount()? } else { 1 };
            let turns = if gif { 0 } else { turns(&first) };
            let about = About { size, turns, per_second: 10.0, coding: Coding::Plain, whole_range: true };
            let bytes = size.0 as usize * size.1 as usize * 4;
            let canvas = Canvas::new(size.0 as usize, size.1 as usize);
            // Windows goes on showing a single picture without us.
            let keep = count > 1 && bytes.saturating_mul(count as usize) <= KEPT;
            Ok(Self { factory, decoder, count, about, canvas, next: 0, at: 0.0, kept: Vec::new(), keep, length: 0.0 })
        }
    }

    pub(crate) fn moves(&self) -> bool {
        self.count > 1
    }

    /// Time from the beginning to the end.
    pub(crate) fn length(&self) -> f64 {
        self.length
    }

    pub(crate) fn rewind(&mut self) {
        (self.next, self.at) = (0, 0.0);
        self.canvas = Canvas::new(self.about.size.0 as usize, self.about.size.1 as usize);
    }

    pub(crate) fn next(&mut self, gpu: &Gpu) -> Result<Next> {
        if !self.moves() {
            // It is asked for again when its window has changed.
            self.next = 0;
        }
        if self.next >= self.count {
            return Ok(Next::End);
        }
        let index = self.next as usize;
        self.next += 1;
        if let Some((texture, at)) = self.kept.get(index) {
            return Ok(Next::Picture(Picture { texture: texture.clone(), layer: 0, at: *at, sample: None }));
        }
        let texture = self.make(index as u32, gpu)?;
        let (at, stays) = texture.1;
        if self.keep {
            self.kept.push((texture.0.clone(), at));
        }
        self.at = at + stays;
        self.length = self.length.max(self.at);
        if !self.moves() {
            // The pixels are on the graphics chip now.
            self.canvas.pixels = Vec::new();
        }
        Ok(Next::Picture(Picture { texture: texture.0, layer: 0, at, sample: None }))
    }

    /// The picture with its time and how long it is seen.
    fn make(&mut self, index: u32, gpu: &Gpu) -> Result<(ID3D11Texture2D, (f64, f64))> {
        unsafe {
            let frame = self.decoder.GetFrame(index)?;
            let plain = self.factory.CreateFormatConverter()?;
            let (dither, palette) = (WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom);
            plain.Initialize(&frame, &GUID_WICPixelFormat32bppPBGRA, dither, None, 0.0, palette)?;
            let mut source: IWICBitmapSource = plain.cast()?;
            let mut size = (0, 0);
            source.GetSize(&mut size.0, &mut size.1)?;
            let mut stays = 0.0;
            if self.moves() {
                let mut pixels = vec![0; size.0 as usize * size.1 as usize * 4];
                source.CopyPixels(std::ptr::null(), size.0 * 4, &mut pixels)?;
                let (piece, time) = piece(&frame, size);
                self.canvas.lay(piece, &pixels);
                stays = time;
            } else {
                if size != self.about.size {
                    let scaler = self.factory.CreateBitmapScaler()?;
                    scaler.Initialize(&source, self.about.size.0, self.about.size.1, WICBitmapInterpolationModeFant)?;
                    source = scaler.cast()?;
                }
                self.canvas.pixels.resize(self.about.size.0 as usize * self.about.size.1 as usize * 4, 0);
                source.CopyPixels(std::ptr::null(), self.about.size.0 * 4, &mut self.canvas.pixels)?;
            }
            Ok((texture(gpu, self.about.size, &self.canvas.pixels, !self.moves())?, (self.at, stays)))
        }
    }
}

/// `fine` is for a picture that is much larger than the screen: smaller copies of it are made as well,
/// so that nothing of it is left out when it is drawn.
fn texture(gpu: &Gpu, size: (u32, u32), pixels: &[u8], fine: bool) -> Result<ID3D11Texture2D> {
    let (binds, extra) = if fine { (D3D11_BIND_RENDER_TARGET.0, D3D11_RESOURCE_MISC_GENERATE_MIPS.0) } else { (0, 0) };
    let about = D3D11_TEXTURE2D_DESC {
        Width: size.0,
        Height: size.1,
        MipLevels: if fine { 0 } else { 1 },
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | binds) as u32,
        CPUAccessFlags: 0,
        MiscFlags: extra as u32,
    };
    let (mut texture, mut view) = (None, None);
    unsafe {
        gpu.device.CreateTexture2D(&about, None, Some(&mut texture))?;
        let texture = texture.expect("a texture, as there was no error");
        gpu.context.UpdateSubresource(&texture, 0, None, pixels.as_ptr().cast(), size.0 * 4, 0);
        if fine {
            gpu.device.CreateShaderResourceView(&texture, None, Some(&mut view))?;
            gpu.context.GenerateMips(view.as_ref().expect("a view, as there was no error"));
        }
        Ok(texture)
    }
}

fn smaller(size: (u32, u32), longest: u32) -> (u32, u32) {
    let long = size.0.max(size.1);
    if long <= longest {
        return size;
    }
    let scale = |side: u32| ((u64::from(side) * u64::from(longest) / u64::from(long)) as u32).max(1);
    (scale(size.0), scale(size.1))
}

#[cfg(test)]
mod tests {
    use super::smaller;

    #[test]
    fn huge_pictures_keep_their_shape() {
        assert_eq!(smaller((1920, 1080), 8192), (1920, 1080));
        assert_eq!(smaller((16384, 8192), 8192), (8192, 4096));
        assert_eq!(smaller((100_000, 3), 8192), (8192, 1));
    }
}
