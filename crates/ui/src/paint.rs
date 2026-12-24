//! Paints with Direct2D into the window.

use crate::area::Area;
use crate::colours::Colour;
use lite_core::settings::Widget;
use lite_widgets::Now;
use crate::outline::{parse, Step};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use windows::core::{w, Interface, Result, PCWSTR};
use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows_numerics::{Matrix3x2, Vector2};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Side {
    #[default]
    Start,
    Middle,
    End,
}

/// How a text looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Font {
    pub size: f32,
    pub weight: u16,
    pub side: Side,
    /// At most so many lines, with dots if there is more. 0 is as many as it takes.
    pub lines: u8,
    /// A sign of the icon font of Windows.
    pub icon: bool,
}

impl Font {
    pub const TITLE: Self = Self::new(24.0, 600);
    pub const HEAD: Self = Self::new(16.0, 600);
    pub const TEXT: Self = Self::new(14.0, 400);
    pub const STRONG: Self = Self::new(14.0, 600);
    pub const SMALL: Self = Self::new(12.0, 400);
    pub const ICON: Self = Self { icon: true, side: Side::Middle, ..Self::new(16.0, 400) };

    const fn new(size: f32, weight: u16) -> Self {
        Self { size, weight, side: Side::Start, lines: 1, icon: false }
    }

    pub const fn sized(self, size: f32) -> Self {
        Self { size, ..self }
    }

    pub const fn lines(self, lines: u8) -> Self {
        Self { lines, ..self }
    }

    pub const fn side(self, side: Side) -> Self {
        Self { side, ..self }
    }

    fn key(&self) -> u64 {
        let mut hash = DefaultHasher::new();
        (self.size.to_bits(), self.weight, self.side, self.lines, self.icon).hash(&mut hash);
        hash.finish()
    }
}

struct Laid {
    layout: IDWriteTextLayout,
    size: (f32, f32),
    used: u64,
}

pub struct Paint {
    device: ID3D11Device,
    to: ID2D1DeviceContext,
    chain: IDXGISwapChain1,
    brush: ID2D1SolidColorBrush,
    factory: ID2D1Factory1,
    write: IDWriteFactory,
    fonts: HashMap<u64, IDWriteTextFormat>,
    texts: HashMap<u64, Laid>,
    images: HashMap<u64, (ID2D1BitmapBrush1, (f32, f32), u64)>,
    shapes: HashMap<usize, ID2D1PathGeometry1>,
    round: ID2D1StrokeStyle1,
    widgets: Option<lite_widgets::Canvas>,
    frame: u64,
    size: (u32, u32),
    scale: f32,
    /// Is another one after the graphics chip was lost, and all images have to be given again.
    pub born: u64,
}

fn rect(area: &Area) -> D2D_RECT_F {
    D2D_RECT_F { left: area.x, top: area.y, right: area.right(), bottom: area.bottom() }
}

fn rounded(area: &Area, radius: f32) -> D2D1_ROUNDED_RECT {
    let radius = radius.min(area.w / 2.0).min(area.h / 2.0);
    D2D1_ROUNDED_RECT { rect: rect(area), radiusX: radius, radiusY: radius }
}

fn colour(from: Colour) -> D2D1_COLOR_F {
    let [r, g, b, a] = from.0;
    D2D1_COLOR_F { r, g, b, a }
}

fn device() -> Result<ID3D11Device> {
    let how = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS;
    let make = |kind| {
        let mut device = None;
        unsafe { D3D11CreateDevice(None, kind, HMODULE::default(), how, None, D3D11_SDK_VERSION, Some(&mut device), None, None) }
            .map(|()| device.expect("a device, as there was no error"))
    };
    // Without a graphics chip, Windows can calculate the pictures itself.
    make(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| make(D3D_DRIVER_TYPE_WARP))
}

impl Paint {
    pub fn new(window: HWND, size: (u32, u32), scale: f32, born: u64) -> Result<Self> {
        unsafe {
            let device = device()?;
            let dxgi: IDXGIDevice1 = device.cast()?;
            dxgi.SetMaximumFrameLatency(1)?;
            let maker: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let about = DXGI_SWAP_CHAIN_DESC1 {
                Width: size.0.max(1),
                Height: size.1.max(1),
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_NONE,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                ..Default::default()
            };
            let chain = maker.CreateSwapChainForHwnd(&device, window, &about, None, None)?;
            maker.MakeWindowAssociation(window, DXGI_MWA_NO_ALT_ENTER)?;
            let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let to = factory.CreateDevice(&dxgi)?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            to.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = to.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
            let ends = D2D1_STROKE_STYLE_PROPERTIES1 {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                ..Default::default()
            };
            let mut paint = Self {
                write: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
                round: factory.CreateStrokeStyle(&ends, None)?,
                device,
                to,
                chain,
                brush,
                factory,
                fonts: HashMap::new(),
                texts: HashMap::new(),
                images: HashMap::new(),
                shapes: HashMap::new(),
                widgets: None,
                frame: 0,
                size,
                scale,
                born,
            };
            paint.attach()?;
            Ok(paint)
        }
    }

    /// Paints on the current picture of the swap chain from now on.
    fn attach(&mut self) -> Result<()> {
        let kind = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
            dpiX: 96.0 * self.scale,
            dpiY: 96.0 * self.scale,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            ..Default::default()
        };
        unsafe {
            let surface: IDXGISurface = self.chain.GetBuffer(0)?;
            self.to.SetTarget(&self.to.CreateBitmapFromDxgiSurface(&surface, Some(&kind))?);
            self.to.SetDpi(96.0 * self.scale, 96.0 * self.scale);
        }
        Ok(())
    }

    pub fn resize(&mut self, size: (u32, u32), scale: f32) -> Result<()> {
        if (self.size, self.scale) == (size, scale) {
            return Ok(());
        }
        (self.size, self.scale) = (size, scale);
        unsafe {
            self.to.SetTarget(None);
            let (wide, high) = (size.0.max(1), size.1.max(1));
            self.chain.ResizeBuffers(0, wide, high, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
        }
        self.attach()
    }

    /// The whole window in units of an [`Area`].
    pub fn area(&self) -> Area {
        Area::new(0.0, 0.0, self.size.0 as f32 / self.scale, self.size.1 as f32 / self.scale)
    }

    pub fn begin(&mut self, back: Colour) {
        self.frame += 1;
        unsafe {
            self.to.BeginDraw();
            self.to.Clear(Some(&colour(back)));
        }
    }

    /// Shows what was painted. It waits for the screen if `smooth`, for steady movements.
    pub fn end(&mut self, smooth: bool) -> Result<()> {
        unsafe {
            self.to.EndDraw(None, None)?;
            self.chain.Present(u32::from(smooth), DXGI_PRESENT(0)).ok()?;
        }
        // What was not needed for some time is made again when it is.
        let old = self.frame.saturating_sub(120);
        if self.frame % 60 == 0 {
            self.texts.retain(|_, text| text.used > old);
        }
        if self.images.len() > 240 {
            self.images.retain(|_, image| image.2 > old);
        }
        Ok(())
    }

    /// Gives memory back that is only there to be faster.
    pub fn rest(&mut self) {
        self.texts.clear();
        self.images.clear();
        if let Ok(device) = self.device.cast::<IDXGIDevice3>() {
            unsafe { device.Trim() };
        }
    }

    fn with(&self, of: Colour) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&colour(of)) };
        &self.brush
    }

    pub fn fill(&self, area: &Area, radius: f32, of: Colour) {
        if area.is_empty() || of.0[3] <= 0.0 {
            return;
        }
        let brush = self.with(of);
        unsafe {
            if radius > 0.0 {
                self.to.FillRoundedRectangle(&rounded(area, radius), brush);
            } else {
                self.to.FillRectangle(&rect(area), brush);
            }
        }
    }

    /// A line around the area, on the inside of it.
    pub fn frame(&self, area: &Area, radius: f32, wide: f32, of: Colour) {
        let inner = area.inside(wide / 2.0);
        unsafe { self.to.DrawRoundedRectangle(&rounded(&inner, radius - wide / 2.0), self.with(of), wide, None) };
    }

    pub fn line(&self, from: (f32, f32), to: (f32, f32), wide: f32, of: Colour) {
        let point = |at: (f32, f32)| Vector2 { X: at.0, Y: at.1 };
        unsafe { self.to.DrawLine(point(from), point(to), self.with(of), wide, &self.round) };
    }

    /// Makes something look as if it was above the rest.
    pub fn shadow(&self, area: &Area, radius: f32, strength: f32) {
        for step in 1..=8 {
            let by = step as f32 * 2.0;
            self.fill(&area.inside(-by).moved(0.0, 4.0), radius + by, Colour([0.0, 0.0, 0.0, 0.035 * strength]));
        }
    }

    fn font(&mut self, font: &Font) -> Result<IDWriteTextFormat> {
        let key = font.key();
        if let Some(known) = self.fonts.get(&key) {
            return Ok(known.clone());
        }
        let family: PCWSTR = if font.icon { w!("Segoe MDL2 Assets") } else { w!("Segoe UI") };
        let format = unsafe {
            let (normal, wide) = (DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL);
            let format = self.write.CreateTextFormat(family, None, DWRITE_FONT_WEIGHT(font.weight.into()), normal, wide, font.size, w!(""))?;
            format.SetTextAlignment(match font.side {
                Side::Start => DWRITE_TEXT_ALIGNMENT_LEADING,
                Side::Middle => DWRITE_TEXT_ALIGNMENT_CENTER,
                Side::End => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            format.SetWordWrapping(if font.lines == 1 { DWRITE_WORD_WRAPPING_NO_WRAP } else { DWRITE_WORD_WRAPPING_WRAP })?;
            if !font.icon {
                let dots = self.write.CreateEllipsisTrimmingSign(&format)?;
                let cut = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
                format.SetTrimming(&cut, &dots)?;
            }
            format
        };
        self.fonts.insert(key, format.clone());
        Ok(format)
    }

    /// The text in lines that are at most `width` long.
    fn lay(&mut self, text: &str, font: &Font, width: f32) -> Result<&Laid> {
        let mut hash = DefaultHasher::new();
        (text, font.key(), width.to_bits()).hash(&mut hash);
        let key = hash.finish();
        if !self.texts.contains_key(&key) {
            let format = self.font(font)?;
            let letters: Vec<u16> = text.encode_utf16().collect();
            let layout = unsafe { self.write.CreateTextLayout(&letters, &format, width.max(0.0), 1e5) }?;
            let mut about = DWRITE_TEXT_METRICS::default();
            unsafe { layout.GetMetrics(&mut about) }?;
            if font.lines > 1 && about.lineCount > u32::from(font.lines) {
                let line = about.height / about.lineCount as f32;
                unsafe {
                    layout.SetMaxHeight(line * f32::from(font.lines) + 0.5)?;
                    layout.GetMetrics(&mut about)?;
                }
                about.height = line * f32::from(font.lines);
            }
            let size = (about.widthIncludingTrailingWhitespace.ceil(), about.height);
            self.texts.insert(key, Laid { layout, size, used: 0 });
        }
        let laid = self.texts.get_mut(&key).expect("it was put there just now");
        laid.used = self.frame;
        Ok(laid)
    }

    /// Width and height that a text needs.
    pub fn measure(&mut self, text: &str, font: &Font, width: f32) -> (f32, f32) {
        self.lay(text, font, width).map_or((0.0, 0.0), |laid| laid.size)
    }

    /// Writes into the area; a text that is lower than the area stands in the middle of its height.
    pub fn text(&mut self, text: &str, font: &Font, area: &Area, of: Colour) {
        if area.is_empty() || text.is_empty() {
            return;
        }
        let Ok(laid) = self.lay(text, font, area.w) else {
            return;
        };
        let (layout, high) = (laid.layout.clone(), laid.size.1);
        // Whole pixels, or the letters look washed out.
        let top = area.y + ((area.h - high) / 2.0).max(0.0);
        let at = Vector2 { X: self.pixel(area.x), Y: self.pixel(top) };
        unsafe { self.to.DrawTextLayout(at, &layout, self.with(of), D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT) };
    }

    /// The nearest place where a pixel begins.
    pub fn pixel(&self, at: f32) -> f32 {
        (at * self.scale).round() / self.scale
    }

    /// Which letter of a line is at `x`, counted in UTF-16, and where letter `letter` begins.
    pub fn letter_at(&mut self, text: &str, font: &Font, x: f32) -> usize {
        let Ok(laid) = self.lay(text, font, 1e5) else {
            return 0;
        };
        let (mut after, mut inside, mut about) = (false.into(), false.into(), DWRITE_HIT_TEST_METRICS::default());
        let _ = unsafe { laid.layout.HitTestPoint(x, 0.0, &mut after, &mut inside, &mut about) };
        about.textPosition as usize + if after.as_bool() { about.length as usize } else { 0 }
    }

    pub fn place_of(&mut self, text: &str, font: &Font, letter: usize) -> f32 {
        let Ok(laid) = self.lay(text, font, 1e5) else {
            return 0.0;
        };
        let (mut x, mut y, mut about) = (0.0, 0.0, DWRITE_HIT_TEST_METRICS::default());
        let _ = unsafe { laid.layout.HitTestTextPosition(letter as u32, false, &mut x, &mut y, &mut about) };
        x
    }

    pub fn has_image(&self, key: u64) -> bool {
        self.images.contains_key(&key)
    }

    /// Keeps a picture under `key`. Its pixels are BGRA with the colours already multiplied.
    pub fn put_image(&mut self, key: u64, size: (u32, u32), pixels: &[u8]) -> Result<()> {
        if size.0 == 0 || size.1 == 0 || pixels.len() < size.0 as usize * size.1 as usize * 4 {
            return Ok(());
        }
        let kind = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        unsafe {
            let room = D2D_SIZE_U { width: size.0, height: size.1 };
            let image = self.to.CreateBitmap(room, Some(pixels.as_ptr().cast()), size.0 * 4, &kind)?;
            let how = D2D1_BITMAP_BRUSH_PROPERTIES1 {
                interpolationMode: D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                ..Default::default()
            };
            let brush = self.to.CreateBitmapBrush(&image, Some(&how), None)?;
            self.images.insert(key, (brush, (size.0 as f32, size.1 as f32), self.frame));
        }
        Ok(())
    }

    /// Fills the area with the picture; what does not fit is cut off. `zoom` shows less of it, larger.
    pub fn image(&mut self, key: u64, area: &Area, radius: f32, solid: f32, zoom: f32) -> bool {
        let Some((brush, size, used)) = self.images.get_mut(&key) else {
            return false;
        };
        *used = self.frame;
        let scale = (area.w / size.0).max(area.h / size.1) * zoom;
        let (x, y) = (area.x + (area.w - size.0 * scale) / 2.0, area.y + (area.h - size.1 * scale) / 2.0);
        unsafe {
            brush.SetTransform(&Matrix3x2 { M11: scale, M12: 0.0, M21: 0.0, M22: scale, M31: x, M32: y });
            brush.SetOpacity(solid);
            self.to.FillRoundedRectangle(&rounded(area, radius), &*brush);
        }
        true
    }

    /// A drawing that is part of the program, such as a logo, in the path data of an SVG file for a
    /// square of `side`.
    pub fn shape(&mut self, path: &'static str, side: f32, area: &Area, of: Colour) {
        let key = path.as_ptr() as usize;
        if !self.shapes.contains_key(&key) {
            if let Ok(shape) = self.outline(&parse(path).unwrap_or_default()) {
                self.shapes.insert(key, shape);
            }
        }
        let Some(shape) = self.shapes.get(&key).cloned() else {
            return;
        };
        let scale = area.w.min(area.h) / side;
        let to = Matrix3x2 { M11: scale, M12: 0.0, M21: 0.0, M22: scale, M31: area.x, M32: area.y };
        unsafe {
            self.to.SetTransform(&to);
            self.to.FillGeometry(&shape, self.with(of), None);
            self.to.SetTransform(&Matrix3x2::identity());
        }
    }

    /// The same picture of a widget that is on the desktop, as large as `area`.
    pub fn widget(&mut self, widget: &Widget, now: &Now, area: &Area, solid: f32) {
        if self.widgets.is_none() {
            self.widgets = self.to.cast().and_then(|to| lite_widgets::Canvas::new(&to)).ok();
        }
        let Some(canvas) = &self.widgets else {
            return;
        };
        let scale = area.w / lite_widgets::size(widget.kind).0;
        let to = Matrix3x2 { M11: scale, M12: 0.0, M21: 0.0, M22: scale, M31: area.x, M32: area.y };
        unsafe {
            if solid < 1.0 {
                let layer = D2D1_LAYER_PARAMETERS1 {
                    contentBounds: rect(area),
                    maskTransform: Matrix3x2::identity(),
                    opacity: solid,
                    ..Default::default()
                };
                self.to.PushLayer(&layer, None);
            }
            self.to.SetTransform(&to);
            lite_widgets::draw(canvas, widget, now);
            self.to.SetTransform(&Matrix3x2::identity());
            if solid < 1.0 {
                self.to.PopLayer();
            }
        }
    }

    fn outline(&self, steps: &[Step]) -> Result<ID2D1PathGeometry1> {
        let point = |x: f32, y: f32| Vector2 { X: x, Y: y };
        unsafe {
            let shape = self.factory.CreatePathGeometry()?;
            let sink = shape.Open()?;
            sink.SetFillMode(D2D1_FILL_MODE_ALTERNATE);
            let mut open = false;
            for step in steps {
                match *step {
                    Step::Move(x, y) => {
                        if std::mem::replace(&mut open, true) {
                            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        }
                        sink.BeginFigure(point(x, y), D2D1_FIGURE_BEGIN_FILLED);
                    }
                    Step::Line(x, y) => sink.AddLine(point(x, y)),
                    Step::Curve([ax, ay, bx, by, x, y]) => {
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT { point1: point(ax, ay), point2: point(bx, by), point3: point(x, y) });
                    }
                    // Every figure of a filled outline is closed anyway.
                    Step::Close => {}
                }
            }
            if open {
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            }
            sink.Close()?;
            Ok(shape)
        }
    }

    /// Nothing is painted outside of the area until [`Paint::unclip`].
    pub fn clip(&self, area: &Area) {
        unsafe { self.to.PushAxisAlignedClip(&rect(area), D2D1_ANTIALIAS_MODE_ALIASED) };
    }

    pub fn unclip(&self) {
        unsafe { self.to.PopAxisAlignedClip() };
    }
}
