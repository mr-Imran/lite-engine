//! Draws the dock and the panel with the window previews.

use super::badges::Badge;
use super::edge::Edge;
use super::icons::{shrink, Icon};
use super::raster::Canvas;
use crate::win::to_wide;
use crate::surface::{forget_tools, tools, Surface, Tools};
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::Arc;
use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Brush, ID2D1DCRenderTarget, ID2D1SolidColorBrush, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_ROUNDED_RECT,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    IDWriteTextFormat, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_METRICS, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Gdi::{GetCurrentObject, GetObjectW, DIBSECTION, OBJ_BITMAP};
use windows_numerics::Vector2;

/// The colours of the shelf.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Look {
    pub(crate) rgb: u32,
    pub(crate) alpha: u8,
    pub(crate) light: bool,
    /// Marks the program in use.
    pub(crate) accent: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Area {
    pub(crate) left: f32,
    pub(crate) top: f32,
    pub(crate) right: f32,
    pub(crate) bottom: f32,
}

impl Area {
    pub(crate) fn new(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self { left, top, right, bottom }
    }

    pub(super) fn grown(self, by: f32) -> Self {
        Self::new(self.left - by, self.top - by, self.right + by, self.bottom + by)
    }

    pub(crate) fn holds(&self, x: f32, y: f32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }

    fn raw(self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.left, top: self.top, right: self.right, bottom: self.bottom }
    }
}

/// One thing on the shelf.
pub(crate) struct Thing {
    /// `None` is the line between programs and bin.
    pub(crate) icon: Option<Arc<Icon>>,
    pub(crate) centre: f32,
    pub(crate) bottom: f32,
    pub(crate) size: f32,
    pub(crate) alpha: f32,
    /// How many dots it gets, and whether it is the program in use.
    pub(crate) dots: usize,
    pub(crate) active: bool,
    pub(crate) alert: bool,
    pub(crate) badge: Option<Arc<Badge>>,
    /// The strip that belongs to it, for the pointer.
    pub(crate) cell: Area,
}

/// Everything on the window, as if the dock stood at the bottom.
pub(crate) struct Scene {
    /// Where it really stands, and how deep the window is there.
    pub(crate) edge: Edge,
    pub(crate) deep: f32,
    pub(crate) shelf: Area,
    pub(crate) radius: f32,
    pub(crate) scale: f32,
    /// Size of an icon at rest; there it is drawn pixel by pixel.
    pub(crate) rest: f32,
    pub(crate) look: Look,
    pub(crate) things: Vec<Thing>,
    /// Name, middle, lower edge and strength of the bubble.
    pub(crate) bubble: Option<(String, f32, f32, f32)>,
}

/// One window in the panel.
pub(crate) struct Pane {
    pub(crate) title: String,
    pub(crate) area: Area,
    pub(crate) picture: Area,
    pub(crate) close: Area,
    pub(crate) hot: bool,
    pub(crate) close_hot: bool,
}

#[derive(Default)]
pub(crate) struct Painter {
    tools: Option<Tools>,
    /// Icons in the smaller sizes they are drawn from.
    pictures: HashMap<(u64, u32), Vec<u8>>,
    bubbles: HashMap<String, Bubble>,
    fonts: HashMap<(u32, bool), IDWriteTextFormat>,
}

/// A name in its bubble, drawn once; the pointer comes by many of them quickly.
struct Bubble {
    /// Scale, room and whether it is light.
    about: (f32, f32, bool),
    size: (i32, i32),
    pixels: Vec<u8>,
}

/// Empty pixels around a bubble, for its edge.
fn margin(scale: f32) -> f32 {
    (2.0 * scale).ceil() + 1.0
}

/// Room for a name beside a dock that stands upright, at 100 %.
pub(super) const NAME: f32 = 220.0;

/// Numbers sit at the upper corner of an icon, symbols at the lower one as Windows has them.
fn badge_place(badge: &Badge, icon: &Area, scale: f32) -> Area {
    let (wide, high) = (badge.size.0 as f32, badge.size.1 as f32);
    let tall = ((icon.right - icon.left) * 0.43).clamp(14.0 * scale, 26.0 * scale);
    // Text is sharpest in the size it was drawn in.
    let by = if (tall / high - 1.0).abs() < 0.08 { 1.0 } else { tall / high };
    let (wide, tall) = (wide * by, high * by);
    let right = icon.right + tall * if badge.number { 0.22 } else { 0.10 };
    let top = if badge.number { (icon.top - tall * 0.18).max(0.0) } else { icon.bottom - tall * 0.92 };
    let (left, top) = if by == 1.0 { ((right - wide).round(), top.round()) } else { (right - wide, top) };
    Area::new(left, top, left + wide, top + tall)
}

/// The picture that is nearest above the wanted size, so that little is left to scale.
fn sized<'a>(pictures: &'a mut HashMap<(u64, u32), Vec<u8>>, icon: &'a Icon, size: f32, rest: u32) -> (&'a [u8], u32) {
    let wanted = size.ceil().max(1.0) as u32;
    let mut side = icon.side;
    if wanted == rest && rest < side {
        side = rest;
    } else {
        while side / 2 >= wanted && side > 16 {
            side /= 2;
        }
    }
    if side == icon.side {
        return (&icon.pixels, side);
    }
    (pictures.entry((icon.id, side)).or_insert_with(|| shrink(&icon.pixels, icon.side, side)), side)
}

fn colour(rgb: u32, alpha: f32) -> D2D1_COLOR_F {
    let part = |shift: u32| ((rgb >> shift) & 0xFF) as f32 / 255.0;
    D2D1_COLOR_F { r: part(16), g: part(8), b: part(0), a: alpha.clamp(0.0, 1.0) }
}

impl Painter {
    /// Everything between here and `end` lands on `dib`.
    fn begin(&mut self, dib: &Surface, size: (i32, i32)) -> bool {
        let Some(tools) = tools() else {
            return false;
        };
        let target = &tools.target;
        let area = RECT { left: 0, top: 0, right: size.0, bottom: size.1 };
        unsafe {
            if target.BindDC(dib.dc, &area).is_err() {
                self.lost();
                return false;
            }
            target.BeginDraw();
            target.SetTransform(&windows_numerics::Matrix3x2 { M11: 1.0, M22: 1.0, ..Default::default() });
            target.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            target.Clear(Some(&colour(0, 0.0)));
        }
        self.tools = Some(tools);
        true
    }

    fn end(&mut self) -> bool {
        let done = self.tools.as_ref().is_some_and(|tools| unsafe { tools.target.EndDraw(None, None) }.is_ok());
        if !done {
            self.lost();
        }
        done
    }

    fn lost(&mut self) {
        self.tools = None;
        forget_tools();
    }

    fn solid(&self, rgb: u32, alpha: f32) -> Option<(&ID2D1DCRenderTarget, &ID2D1SolidColorBrush)> {
        let tools = self.tools.as_ref()?;
        unsafe { tools.brush.SetColor(&colour(rgb, alpha)) };
        Some((&tools.target, &tools.brush))
    }

    fn fill(&self, area: Area, radius: f32, rgb: u32, alpha: f32) {
        if let Some((target, brush)) = self.solid(rgb, alpha) {
            let shape = D2D1_ROUNDED_RECT { rect: area.raw(), radiusX: radius, radiusY: radius };
            unsafe { target.FillRoundedRectangle(&shape, brush) };
        }
    }

    fn outline(&self, area: Area, radius: f32, wide: f32, rgb: u32, alpha: f32) {
        if let Some((target, brush)) = self.solid(rgb, alpha) {
            let shape = D2D1_ROUNDED_RECT { rect: area.raw(), radiusX: radius, radiusY: radius };
            unsafe { target.DrawRoundedRectangle(&shape, brush, wide, None) };
        }
    }

    fn line(&self, from: (f32, f32), to: (f32, f32), wide: f32, rgb: u32, alpha: f32) {
        if let Some((target, brush)) = self.solid(rgb, alpha) {
            let point = |at: (f32, f32)| Vector2 { X: at.0, Y: at.1 };
            unsafe { target.DrawLine(point(from), point(to), brush, wide, None) };
        }
    }

    fn circle(&self, centre: (f32, f32), radius: f32, rgb: u32, alpha: f32, wide: Option<f32>) {
        if let Some((target, brush)) = self.solid(rgb, alpha) {
            let shape = D2D1_ELLIPSE { point: Vector2 { X: centre.0, Y: centre.1 }, radiusX: radius, radiusY: radius };
            unsafe {
                match wide {
                    Some(wide) => target.DrawEllipse(&shape, brush, wide, None),
                    None => target.FillEllipse(&shape, brush),
                }
            }
        }
    }

    /// Fills from `top` to `bottom`; both are colour and strength.
    fn shade(&self, area: Area, radius: f32, top: (u32, f32), bottom: (u32, f32)) {
        let Some(tools) = &self.tools else {
            return;
        };
        let stops = [
            D2D1_GRADIENT_STOP { position: 0.0, color: colour(top.0, top.1) },
            D2D1_GRADIENT_STOP { position: 1.0, color: colour(bottom.0, bottom.1) },
        ];
        let line = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: Vector2 { X: 0.0, Y: area.top },
            endPoint: Vector2 { X: 0.0, Y: area.bottom },
        };
        unsafe {
            let Ok(stops) = tools.target.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else {
                return;
            };
            if let Ok(brush) = tools.target.CreateLinearGradientBrush(&line, None, &stops) {
                let shape = D2D1_ROUNDED_RECT { rect: area.raw(), radiusX: radius, radiusY: radius };
                if let Ok(brush) = brush.cast::<ID2D1Brush>() {
                    tools.target.FillRoundedRectangle(&shape, &brush);
                }
            }
        }
    }

    fn font(&mut self, size: f32, centred: bool) -> Option<IDWriteTextFormat> {
        let key = ((size * 8.0).round() as u32, centred);
        if let Some(known) = self.fonts.get(&key) {
            return Some(known.clone());
        }
        let write = &self.tools.as_ref()?.write;
        let (family, locale) = (to_wide("Segoe UI"), to_wide("en-US"));
        unsafe {
            let font = write
                .CreateTextFormat(
                    PCWSTR(family.as_ptr()),
                    None,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    PCWSTR(locale.as_ptr()),
                )
                .ok()?;
            let side = if centred { DWRITE_TEXT_ALIGNMENT_CENTER } else { DWRITE_TEXT_ALIGNMENT_LEADING };
            let _ = font.SetTextAlignment(side);
            let _ = font.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = font.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            let trimming = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
            if let Ok(sign) = write.CreateEllipsisTrimmingSign(&font) {
                let _ = font.SetTrimming(&trimming, &sign);
            }
            self.fonts.insert(key, font.clone());
            Some(font)
        }
    }

    fn text(&mut self, text: &str, area: Area, size: f32, centred: bool, rgb: u32, alpha: f32) {
        let Some(font) = self.font(size, centred) else {
            return;
        };
        let wide: Vec<u16> = text.encode_utf16().collect();
        if let Some((target, brush)) = self.solid(rgb, alpha) {
            unsafe {
                target.DrawText(&wide, &font, &area.raw(), brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL)
            };
        }
    }

    fn text_width(&mut self, text: &str, size: f32) -> f32 {
        let wide: Vec<u16> = text.encode_utf16().collect();
        let guess = wide.len() as f32 * size * 0.6;
        let (Some(font), Some(tools)) = (self.font(size, true), &self.tools) else {
            return guess;
        };
        let mut found = DWRITE_TEXT_METRICS::default();
        unsafe {
            match tools.write.CreateTextLayout(&wide, &font, 4000.0, 100.0) {
                Ok(layout) if layout.GetMetrics(&mut found).is_ok() => found.widthIncludingTrailingWhitespace,
                _ => guess,
            }
        }
    }

    /// Forgets the pictures of icons that are gone, and of sizes no longer used.
    pub(crate) fn keep(&mut self, icons: &[u64]) {
        self.pictures.retain(|(id, _), _| icons.contains(id));
    }

    pub(crate) fn dock(&mut self, dib: &Surface, size: (i32, i32), scene: &Scene) -> bool {
        let (look, scale, radius) = (scene.look, scene.scale, scene.radius);
        // Beside an upright dock the window is only as wide as names usually are.
        let room = if scene.edge.upright() { NAME * scale + 8.0 } else { size.0 as f32 };
        let turn = |area: Area| scene.edge.turn(area, scene.deep);
        if let Some((name, ..)) = &scene.bubble {
            if !self.name(name, (scale, room, look.light)) {
                return false;
            }
        }
        let Some(bits) = bits_of(dib) else {
            return false;
        };
        let pixels = unsafe { std::slice::from_raw_parts_mut(bits, (size.0 * size.1 * 4) as usize) };
        let Some(mut canvas) = Canvas::new(pixels, size.0 as usize) else {
            return false;
        };
        canvas.clear();
        // A strip that cannot be seen but still belongs to the dock: icons stick out of the shelf,
        // and the pointer must not fall through between them.
        for thing in &scene.things {
            canvas.strip(turn(thing.cell));
        }
        let (base, alpha) = (scene.shelf, f32::from(look.alpha) / 255.0);
        let shelf = turn(base);
        canvas.outline(shelf.grown(1.5 * scale), radius + 1.5 * scale, 2.0 * scale, 0, 0.05);
        canvas.outline(shelf.grown(0.5 * scale), radius + 0.5 * scale, scale, 0, if look.light { 0.10 } else { 0.28 });
        canvas.fill(shelf, radius, look.rgb, alpha);
        // Light from above, as on glass.
        let shine = if look.light { (0.34, 0.02) } else { (0.13, 0.01) };
        canvas.shade(shelf, radius, 0xFFFFFF, shine.0, shine.1);
        canvas.outline(shelf.grown(-0.5 * scale), radius - 0.5 * scale, scale, 0xFFFFFF, if look.light { 0.62 } else { 0.20 });

        let ink = if look.light { 0x1D1D1F } else { 0xFFFFFF };
        for thing in &scene.things {
            let Some(icon) = &thing.icon else {
                let (x, half) = (thing.centre.round() + 0.5, scale.round().max(1.0) / 2.0);
                let inset = (base.bottom - base.top) * 0.2;
                let line = Area::new(x - half, base.top + inset, x + half, base.bottom - inset);
                canvas.fill(turn(line), 0.0, ink, 0.26 * thing.alpha);
                continue;
            };
            let rest = scene.rest.round();
            let resting = (thing.size - scene.rest).abs() < 0.3 && (scene.rest - rest).abs() < 0.01;
            let size = if resting { rest } else { thing.size };
            let (picture, side) = sized(&mut self.pictures, icon, size, rest as u32);
            let left = thing.centre - size / 2.0;
            let mut place = turn(Area::new(left, thing.bottom - size, left + size, thing.bottom));
            if resting {
                (place.left, place.top) = (place.left.round(), place.top.round());
                (place.right, place.bottom) = (place.left + size, place.top + size);
            }
            canvas.picture(picture, side as usize, place, thing.alpha);
            if let Some(badge) = &thing.badge {
                canvas.picture(&badge.pixels, badge.size.0, badge_place(badge, &place, scale), thing.alpha);
            }
            if thing.alert && thing.badge.as_ref().is_none_or(|badge| !badge.number) {
                let radius = (size * 0.11).max(3.0 * scale);
                let centre = (place.right - radius * 0.9, place.top + radius * 0.9);
                canvas.circle(centre, radius + scale, 0xFFFFFF, 0.95);
                canvas.circle(centre, radius, 0xFF3B30, 1.0);
            }
        }
        // The dots stand on the shelf and do not move up with a hopping icon.
        let dot = (scene.rest * 0.052).max(1.5 * scale);
        let y = base.bottom - scene.rest * 0.115;
        for thing in scene.things.iter().filter(|thing| thing.dots > 0) {
            if thing.active {
                let half = dot * 3.0;
                let bar = Area::new(thing.centre - half, y - dot, thing.centre + half, y + dot);
                canvas.fill(turn(bar), dot, look.accent, thing.alpha);
            } else {
                let step = dot * 3.0;
                let first = thing.centre - step * (thing.dots - 1) as f32 / 2.0;
                for index in 0..thing.dots {
                    let x = first + step * index as f32;
                    canvas.fill(turn(Area::new(x - dot, y - dot, x + dot, y + dot)), dot, ink, 0.62 * thing.alpha);
                }
            }
        }
        let bubble = scene.bubble.as_ref().and_then(|bubble| Some((bubble, self.bubbles.get(&bubble.0)?)));
        if let Some(((_, middle, bottom, alpha), bubble)) = bubble {
            let (margin, wide, high) = (margin(scale), bubble.size.0 as f32, bubble.size.1 as f32);
            // Without its margin: how long and deep it is there, on the side away from the edge.
            let (long, tall) = if scene.edge.upright() { (high, wide) } else { (wide, high) };
            let (long, tall) = (long - 2.0 * margin, tall - 2.0 * margin);
            let end = if scene.edge.upright() { size.1 } else { size.0 } as f32;
            let left = (middle - long / 2.0).clamp(4.0, (end - long - 4.0).max(4.0)).round();
            let place = turn(Area::new(left, bottom.round() - tall, left + long, bottom.round())).grown(margin);
            canvas.picture(&bubble.pixels, bubble.size.0 as usize, place, *alpha);
        }
        true
    }

    /// Sees to it that there is a bubble with this name.
    fn name(&mut self, name: &str, about: (f32, f32, bool)) -> bool {
        if self.bubbles.get(name).is_some_and(|known| known.about == about) {
            return true;
        }
        // Titles of windows change, and old ones are of no use.
        if self.bubbles.len() >= 48 {
            self.bubbles.clear();
        }
        let ((scale, room, light), margin) = (about, margin(about.0));
        let (size, high, air) = (12.5 * scale, (26.0 * scale).round(), 11.0 * scale);
        // Measuring needs the tools too, which only come with a picture.
        let Some(probe) = Surface::new(1, 1).filter(|probe| self.begin(probe, (1, 1)) && self.end()) else {
            return false;
        };
        drop(probe);
        let wide = (self.text_width(name, size) + 2.0 * air).min(320.0 * scale).min(room - 8.0).ceil();
        let whole = ((wide + 2.0 * margin) as i32, (high + 2.0 * margin) as i32);
        let Some(dib) = Surface::new(whole.0, whole.1).filter(|dib| self.begin(dib, whole)) else {
            return false;
        };
        let area = Area::new(margin, margin, margin + wide, margin + high);
        let radius = 7.0 * scale;
        let (paper, ink) = if light { (0xFDFDFE, 0x1D1D1F) } else { (0x2B2B30, 0xF5F5F7) };
        self.outline(area.grown(scale), radius + scale, 2.0 * scale, 0, 0.10);
        self.fill(area, radius, paper, 0.97);
        self.outline(area.grown(-0.5 * scale), radius, scale, if light { 0 } else { 0xFFFFFF }, 0.10);
        let inner = Area::new(area.left + air - 1.0, area.top - scale, area.right - air + 1.0, area.bottom - scale);
        self.text(name, inner, size, true, ink, 1.0);
        let Some(pixels) = self.end().then(|| pixels_of(&dib, whole)).flatten() else {
            return false;
        };
        self.bubbles.insert(name.into(), Bubble { about, size: whole, pixels });
        true
    }

    pub(crate) fn panel(&mut self, dib: &Surface, size: (i32, i32), panes: &[Pane], scale: f32, light: bool) -> bool {
        if !self.begin(dib, size) {
            return false;
        }
        let all = Area::new(0.0, 0.0, size.0 as f32, size.1 as f32);
        let (paper, ink) = if light { (0xF4F5F8, 0x1D1D1F) } else { (0x232327, 0xF5F5F7) };
        let strong = if light { 0 } else { 0xFFFFFF };
        self.fill(all, 0.0, paper, 1.0);
        self.outline(all.grown(-0.5 * scale), 10.0 * scale, scale, strong, 0.16);
        for pane in panes {
            if pane.hot {
                self.fill(pane.area, 7.0 * scale, strong, 0.08);
            }
            self.fill(pane.picture, 4.0 * scale, strong, 0.05);
            let title = Area::new(pane.picture.left, pane.area.top, pane.close.left - 4.0 * scale, pane.picture.top);
            self.text(&pane.title, title, 12.0 * scale, false, ink, 0.92);
            if pane.hot {
                if pane.close_hot {
                    self.fill(pane.close, 5.0 * scale, 0xE5484D, 1.0);
                }
                let area = pane.close.grown(-7.0 * scale);
                let rgb = if pane.close_hot { 0xFFFFFF } else { ink };
                self.line((area.left, area.top), (area.right, area.bottom), 1.4 * scale, rgb, 0.9);
                self.line((area.left, area.bottom), (area.right, area.top), 1.4 * scale, rgb, 0.9);
            }
        }
        self.end()
    }

    /// Start, search and Task View as icons that suit the others.
    pub(crate) fn tile(&mut self, kind: Tile) -> Option<Arc<Icon>> {
        const SIDE: i32 = 128;
        let dib = Surface::new(SIDE, SIDE)?;
        if !self.begin(&dib, (SIDE, SIDE)) {
            return None;
        }
        let area = Area::new(7.0, 7.0, 121.0, 121.0);
        let (top, bottom) = match kind {
            Tile::Start => (0x55B8FF, 0x0A62DE),
            Tile::Search => (0xFFFFFF, 0xDCE1EA),
            Tile::TaskView => (0x9C86FF, 0x5A3BE0),
        };
        self.outline(area.grown(1.0), 28.0, 2.0, 0, 0.16);
        self.shade(area, 27.0, (top, 1.0), (bottom, 1.0));
        self.outline(area.grown(-1.0), 26.0, 2.0, 0xFFFFFF, 0.30);
        match kind {
            Tile::Start => {
                for (x, y) in [(34.0, 34.0), (66.5, 34.0), (34.0, 66.5), (66.5, 66.5)] {
                    self.fill(Area::new(x, y, x + 27.5, y + 27.5), 4.0, 0xFFFFFF, 1.0);
                }
            }
            Tile::Search => {
                self.line((74.0, 74.0), (93.0, 93.0), 11.0, 0x3A4150, 1.0);
                self.circle((93.0, 93.0), 5.5, 0x3A4150, 1.0, None);
                self.circle((57.0, 57.0), 22.0, 0x3A4150, 1.0, Some(9.5));
            }
            Tile::TaskView => {
                self.fill(Area::new(29.0, 40.0, 73.0, 88.0), 7.0, 0xFFFFFF, 1.0);
                self.fill(Area::new(80.0, 40.0, 99.0, 61.0), 5.0, 0xFFFFFF, 0.72);
                self.fill(Area::new(80.0, 67.0, 99.0, 88.0), 5.0, 0xFFFFFF, 0.72);
            }
        }
        if !self.end() {
            return None;
        }
        Some(Icon::new(SIDE as u32, pixels_of(&dib, (SIDE, SIDE))?))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tile {
    Start,
    Search,
    TaskView,
}

/// Where the pixels of the picture are: BGRA from top to bottom.
fn bits_of(dib: &Surface) -> Option<*mut u8> {
    unsafe {
        let mut about = DIBSECTION::default();
        let size = std::mem::size_of::<DIBSECTION>() as i32;
        let into = Some((&mut about as *mut DIBSECTION).cast::<c_void>());
        if GetObjectW(GetCurrentObject(dib.dc, OBJ_BITMAP), size, into) != size || about.dsBm.bmBits.is_null() {
            return None;
        }
        let _ = windows::Win32::Graphics::Gdi::GdiFlush();
        Some(about.dsBm.bmBits.cast::<u8>())
    }
}

/// Makes the picture empty.
pub(super) fn wipe(dib: &Surface, (wide, high): (i32, i32)) {
    if let Some(bits) = bits_of(dib) {
        unsafe { std::ptr::write_bytes(bits, 0, (wide * high * 4) as usize) };
    }
}

/// What is on the picture now.
pub(crate) fn pixels_of(dib: &Surface, (wide, high): (i32, i32)) -> Option<Vec<u8>> {
    let bits = bits_of(dib)?;
    Some(unsafe { std::slice::from_raw_parts(bits, (wide * high * 4) as usize) }.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) const LOOK: Look = Look { rgb: 0xF3F3F3, alpha: 110, light: true, accent: 0x0A84FF };

    #[test]
    fn the_dock_is_closed_for_the_pointer_and_open_around() {
        let mut painter = Painter::default();
        let icon = Icon::new(64, [40u8, 80, 160, 255].repeat(64 * 64));
        let thing = |centre: f32, size: f32, dots: usize, active: bool| Thing {
            icon: Some(icon.clone()),
            centre,
            bottom: 112.0,
            size,
            alpha: 1.0,
            dots,
            active,
            alert: false,
            badge: None,
            cell: Area::new(centre - size * 0.62, 112.0 - size, centre + size * 0.62, 119.0),
        };
        let scene = Scene {
            edge: Edge::Bottom,
            deep: 120.0,
            shelf: Area::new(60.0, 80.0, 240.0, 119.0),
            radius: 12.0,
            scale: 1.0,
            rest: 28.0,
            look: LOOK,
            things: vec![thing(100.0, 28.0, 1, false), thing(160.0, 60.0, 1, true)],
            bubble: Some(("Name".into(), 160.0, 46.0, 1.0)),
        };
        let dib = Surface::new(300, 120).unwrap();
        assert!(painter.dock(&dib, (300, 120), &scene));
        let pixels = pixels_of(&dib, (300, 120)).unwrap();
        let at = |x: usize, y: usize| <[u8; 4]>::try_from(&pixels[(y * 300 + x) * 4..][..4]).unwrap();
        assert_eq!((at(10, 100)[3], at(100, 60)[3], at(290, 5)[3]), (0, 0, 0), "nothing beside the dock");
        assert!(at(70, 100)[3] > 100, "the shelf");
        // The strip around the large icon counts for the pointer but cannot be seen.
        let gap = at(125, 60);
        assert!(gap[3] >= 1 && gap[3] <= 3, "{gap:?}");
        assert_eq!(at(160, 90), [40, 80, 160, 255], "the icon itself");
        assert!(at(160, 115)[0] > 200 && at(160, 115)[2] < 60, "the mark of the program in use is blue");
        assert!(at(160, 30)[3] > 200, "the bubble");
    }

    #[test]
    fn a_dock_looks_the_same_at_every_edge() {
        let mut painter = Painter::default();
        let icon = Icon::new(64, [40u8, 80, 160, 255].repeat(64 * 64));
        for edge in [Edge::Bottom, Edge::Top, Edge::Left, Edge::Right] {
            let cell = Area::new(130.0, 60.0, 190.0, 119.0);
            let badge = Some(Arc::new(Badge { id: 1, number: true, size: (17, 17), pixels: vec![255; 17 * 17 * 4] }));
            let (centre, icon) = (160.0, Some(icon.clone()));
            let thing = Thing { icon, centre, bottom: 110.0, size: 40.0, alpha: 1.0, dots: 1, active: false, alert: true, badge, cell };
            let shelf = Area::new(60.0, 65.0, 240.0, 119.0);
            let scene = Scene {
                edge,
                deep: 120.0,
                shelf,
                radius: 12.0,
                scale: 1.0,
                rest: 40.0,
                look: LOOK,
                things: vec![thing],
                bubble: None,
            };
            let size = edge.window((300, 120));
            let dib = Surface::new(size.0, size.1).unwrap();
            assert!(painter.dock(&dib, size, &scene));
            let pixels = pixels_of(&dib, size).unwrap();
            let at = |x: f32, y: f32| {
                let there = edge.turn(Area::new(x - 0.5, y - 0.5, x + 0.5, y + 0.5), 120.0);
                <[u8; 4]>::try_from(&pixels[((there.top as i32 * size.0 + there.left as i32) * 4) as usize..][..4]).unwrap()
            };
            assert_eq!(at(150.5, 95.5), [40, 80, 160, 255], "{edge:?} icon");
            assert!(at(70.5, 90.5)[3] > 100 && at(20.5, 90.5)[3] == 0, "{edge:?} shelf");
            assert!(at(160.5, 114.5)[2] < 120, "{edge:?} dot");
            // The badge is at the upper right corner of the icon, however the dock stands.
            let icon = edge.turn(Area::new(140.0, 70.0, 180.0, 110.0), 120.0);
            let corner = &pixels[(((icon.top as i32 + 3) * size.0 + icon.right as i32 - 3) * 4) as usize..][..4];
            assert_eq!(corner, [255; 4], "{edge:?} badge");
        }
    }

    /// Pictures of a light and a dark dock. Run by hand with `--ignored`; needs `DOCK_PICTURES`.
    #[test]
    #[ignore]
    fn draws_samples() {
        let target = std::env::var("DOCK_PICTURES").expect("a folder");
        let mut painter = Painter::default();
        let tiles = [Tile::Start, Tile::Search, Tile::TaskView].map(|kind| painter.tile(kind).unwrap());
        for (name, look) in [("light", LOOK), ("dark", Look { rgb: 0x1C1C1E, alpha: 120, light: false, ..LOOK })] {
            let things = (0..9).map(|index| {
                let centre = 60.0 + index as f32 * 50.0;
                let cell = Area::new(centre - 25.0, 60.0, centre + 25.0, 120.0);
                let icon = (index != 7).then(|| tiles[index % 3].clone());
                let (dots, active, alert) = (index % 4, index == 5, index == 4);
                Thing { icon, centre, bottom: 104.0, size: 40.0, alpha: 1.0, dots, active, alert, badge: None, cell }
            });
            let scene = Scene {
                edge: Edge::Bottom,
                deep: 120.0,
                shelf: Area::new(28.0, 58.0, 492.0, 112.0),
                radius: 19.0,
                scale: 1.0,
                rest: 40.0,
                look,
                things: things.collect(),
                bubble: Some(("Name of a program".into(), 260.0, 50.0, 1.0)),
            };
            let dib = Surface::new(520, 120).unwrap();
            assert!(painter.dock(&dib, (520, 120), &scene));
            std::fs::write(format!("{target}/{name}.bgra"), pixels_of(&dib, (520, 120)).unwrap()).unwrap();
        }
    }

    /// Time for one picture of a full dock. Run by hand with `--release --ignored --nocapture`.
    #[test]
    #[ignore]
    fn times_a_frame() {
        let mut painter = Painter::default();
        let tiles = [Tile::Start, Tile::Search, Tile::TaskView].map(|kind| painter.tile(kind).unwrap());
        let dib = Surface::new(1024, 139).unwrap();
        for (name, icons) in [("empty shelf", 0), ("24 icons", 24)] {
            let started = std::time::Instant::now();
            for frame in 0..400 {
                let shift = frame as f32 * 0.13 % 3.0;
                let things = (0..icons).map(|index| {
                    let size = 27.0 + (22.0 - (index as f32 - 10.0 + shift).abs() * 7.0).max(0.0);
                    let centre = 60.0 + index as f32 * 38.0 + shift;
                    let cell = Area::new(centre - 19.0, 133.0 - size, centre + 19.0, 139.0);
                    let icon = Some(tiles[index % 3].clone());
                    Thing { icon, centre, bottom: 131.0, size, alpha: 1.0, dots: 1, active: false, alert: false, badge: None, cell }
                });
                let shelf = Area::new(30.0 + shift, 100.0, 990.0 - shift, 137.0);
                let bubble = Some(("Name".into(), 500.0 + shift, 50.0, 1.0));
                let scene = Scene { edge: Edge::Bottom, deep: 139.0, shelf, radius: 13.0, scale: 1.0, rest: 27.0, look: LOOK, things: things.collect(), bubble };
                assert!(painter.dock(&dib, (1024, 139), &scene));
            }
            println!("{name}: {:.3} ms", started.elapsed().as_secs_f64() * 1000.0 / 400.0);
        }
    }

    #[test]
    fn every_tile_is_a_full_icon() {
        let mut painter = Painter::default();
        for kind in [Tile::Start, Tile::Search, Tile::TaskView] {
            let icon = painter.tile(kind).unwrap();
            let filled = icon.pixels.chunks_exact(4).filter(|pixel| pixel[3] > 200).count();
            assert!(filled as u32 > icon.side * icon.side * 6 / 10, "{kind:?}");
            assert_eq!(icon.pixels[3], 0, "round corners");
        }
    }
}
