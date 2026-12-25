//! Simple shapes and words.

use crate::curve::Graph;
use crate::letters::{Book, Side, Type, SIGNS};
use lite_sources::Cover;
use lite_style::tokens::Colour;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::mem::ManuallyDrop;
use windows::core::{Interface, Result};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::{DWRITE_GLYPH_OFFSET, DWRITE_GLYPH_RUN, DWRITE_MEASURING_MODE_NATURAL};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows_numerics::{Matrix3x2, Vector2};

/// Left, top, width and height.
pub type Spot = (f32, f32, f32, f32);
pub type Point = (f32, f32);

fn vector((x, y): Point) -> Vector2 {
    Vector2 { X: x, Y: y }
}

fn edges((x, y, w, h): Spot) -> D2D_RECT_F {
    D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }
}

fn rounded(spot: Spot, radius: f32) -> D2D1_ROUNDED_RECT {
    let radius = radius.min(spot.2 / 2.0).min(spot.3 / 2.0).max(0.0);
    D2D1_ROUNDED_RECT { rect: edges(spot), radiusX: radius, radiusY: radius }
}

fn d2d(Colour([r, g, b, a]): Colour, fade: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a: a * fade }
}

/// A point on a circle; a turn starts at the top and goes with the clock.
pub fn around((x, y): Point, radius: f32, turn: f32) -> Point {
    let (sin, cos) = ((turn - 0.25) * std::f32::consts::TAU).sin_cos();
    (x + radius * cos, y + radius * sin)
}

/// Colours of the two ends, as bits.
type Ends = [[u32; 4]; 2];

pub struct Canvas {
    to: ID2D1RenderTarget,
    factory: ID2D1Factory,
    brush: ID2D1SolidColorBrush,
    round: ID2D1StrokeStyle,
    book: Book,
    falls: RefCell<HashMap<Ends, ID2D1LinearGradientBrush>>,
    lights: RefCell<HashMap<Ends, ID2D1RadialGradientBrush>>,
    /// Pictures of songs and wallpapers, by their number.
    covers: RefCell<Vec<(u64, ID2D1BitmapBrush)>>,
    /// Everything is less solid by this factor.
    fade: Cell<f32>,
    /// How large everything is and where, on top of the resolution.
    way: Cell<(f32, Point)>,
}

/// More different colours than that do not have to be kept.
const MOST: usize = 64;
const COVERS: usize = 8;

impl Canvas {
    pub fn new(to: &ID2D1RenderTarget) -> Result<Self> {
        let ends = D2D1_STROKE_STYLE_PROPERTIES {
            startCap: D2D1_CAP_STYLE_ROUND,
            endCap: D2D1_CAP_STYLE_ROUND,
            lineJoin: D2D1_LINE_JOIN_ROUND,
            ..Default::default()
        };
        unsafe {
            let factory = to.GetFactory()?;
            Ok(Self {
                brush: to.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?,
                round: factory.CreateStrokeStyle(&ends, None)?,
                book: Book::new()?,
                falls: RefCell::default(),
                lights: RefCell::default(),
                covers: RefCell::default(),
                fade: Cell::new(1.0),
                way: Cell::new((1.0, (0.0, 0.0))),
                to: to.clone(),
                factory,
            })
        }
    }

    pub(crate) fn target(&self) -> &ID2D1RenderTarget {
        &self.to
    }

    pub(crate) fn factory(&self) -> &ID2D1Factory {
        &self.factory
    }

    pub(crate) fn round(&self) -> &ID2D1StrokeStyle {
        &self.round
    }

    /// Pixels for one unit.
    pub fn scale(&self) -> f32 {
        let mut dpi = (96.0, 96.0);
        unsafe { self.to.GetDpi(&mut dpi.0, &mut dpi.1) };
        dpi.0 / 96.0
    }

    /// Everything that `draw` paints is less solid by `fade`, larger by `large` around `middle`, and
    /// then moved by `by`.
    pub fn moved<T>(&self, fade: f32, large: f32, middle: Point, by: Point, draw: impl FnOnce() -> T) -> T {
        let (fade_before, way_before) = (self.fade.get(), self.way.get());
        self.fade.set(fade_before * fade);
        let (scale, (x, y)) = way_before;
        let to = (middle.0 * (1.0 - large) + by.0, middle.1 * (1.0 - large) + by.1);
        self.go((scale * large, (x + scale * to.0, y + scale * to.1)));
        let result = draw();
        self.fade.set(fade_before);
        self.go(way_before);
        result
    }

    fn go(&self, way: (f32, Point)) {
        if self.way.replace(way) != way {
            unsafe { self.to.SetTransform(&self.matrix(way)) };
        }
    }

    fn matrix(&self, (scale, (x, y)): (f32, Point)) -> Matrix3x2 {
        Matrix3x2 { M11: scale, M22: scale, M31: x, M32: y, ..Default::default() }
    }

    /// Where `spot` is without what [`Canvas::moved`] has done, on whole pixels around it.
    pub fn pixels(&self, spot: Spot) -> [i32; 4] {
        let (large, (x, y)) = self.way.get();
        let scale = self.scale();
        let at = |from: f32, by: f32| (from + by * large) * scale;
        [at(x, spot.0).floor(), at(y, spot.1).floor(), at(x, spot.0 + spot.2).ceil(), at(y, spot.1 + spot.3).ceil()].map(|side| side as i32)
    }

    /// Nothing is painted outside of `spot`.
    pub fn within<T>(&self, spot: Spot, draw: impl FnOnce() -> T) -> T {
        unsafe { self.to.PushAxisAlignedClip(&edges(spot), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
        let result = draw();
        unsafe { self.to.PopAxisAlignedClip() };
        result
    }

    fn with(&self, ink: Colour) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&d2d(ink, self.fade.get())) };
        &self.brush
    }

    pub fn fill(&self, spot: Spot, radius: f32, ink: Colour) {
        unsafe { self.to.FillRoundedRectangle(&rounded(spot, radius), self.with(ink)) }
    }

    pub fn frame(&self, spot: Spot, radius: f32, wide: f32, ink: Colour) {
        unsafe { self.to.DrawRoundedRectangle(&rounded(spot, radius), self.with(ink), wide, None) }
    }

    /// A frame of exactly one pixel inside of `spot`, at every scaling.
    pub fn edge(&self, spot: Spot, radius: f32, ink: Colour) {
        let pixel = 1.0 / self.scale();
        let half = pixel / 2.0;
        self.frame((spot.0 + half, spot.1 + half, spot.2 - pixel, spot.3 - pixel), radius - half, pixel, ink);
    }

    fn stops(&self, ends: [Colour; 2]) -> Result<ID2D1GradientStopCollection> {
        let stops = [0, 1].map(|index| D2D1_GRADIENT_STOP { position: index as f32, color: d2d(ends[index], 1.0) });
        unsafe { self.to.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) }
    }

    /// Between two points, one colour becomes the other.
    fn falling(&self, from: Point, to: Point, ends: [Colour; 2]) -> Result<ID2D1LinearGradientBrush> {
        let key = ends.map(|end| end.0.map(f32::to_bits));
        let mut known = self.falls.borrow_mut();
        if known.len() >= MOST {
            known.clear();
        }
        let brush = match known.get(&key) {
            Some(brush) => brush.clone(),
            None => {
                let line = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES::default();
                let brush = unsafe { self.to.CreateLinearGradientBrush(&line, None, &self.stops(ends)?)? };
                known.insert(key, brush.clone());
                brush
            }
        };
        unsafe {
            brush.SetStartPoint(vector(from));
            brush.SetEndPoint(vector(to));
            brush.SetOpacity(self.fade.get());
        }
        Ok(brush)
    }

    /// Filled from one colour at the top to another one at the bottom.
    pub fn fall(&self, spot: Spot, radius: f32, top: Colour, bottom: Colour) {
        if let Ok(brush) = self.falling((spot.0, spot.1), (spot.0 + spot.2 * 0.15, spot.1 + spot.3), [top, bottom]) {
            unsafe { self.to.FillRoundedRectangle(&rounded(spot, radius), &brush) };
        }
    }

    /// Light that gets weaker away from its middle, as far as `spot` reaches.
    pub fn light(&self, spot: Spot, radius: f32, middle: Point, reach: Point, ink: Colour) {
        let key = [ink, ink.at(0.0)].map(|end| end.0.map(f32::to_bits));
        let mut known = self.lights.borrow_mut();
        if known.len() >= MOST {
            known.clear();
        }
        let brush = known.get(&key).cloned().map_or_else(
            || {
                let brush = unsafe { self.to.CreateRadialGradientBrush(&D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES::default(), None, &self.stops([ink, ink.at(0.0)])?)? };
                known.insert(key, brush.clone());
                Ok::<_, windows::core::Error>(brush)
            },
            Ok,
        );
        if let Ok(brush) = brush {
            unsafe {
                brush.SetCenter(vector(middle));
                brush.SetRadiusX(reach.0);
                brush.SetRadiusY(reach.1);
                brush.SetOpacity(self.fade.get());
                self.to.FillRoundedRectangle(&rounded(spot, radius), &brush);
            }
        }
    }

    pub fn glow(&self, middle: Point, radius: f32, ink: Colour) {
        self.light((middle.0 - radius, middle.1 - radius, 2.0 * radius, 2.0 * radius), radius, middle, (radius, radius), ink);
    }

    pub fn dot(&self, middle: Point, radius: f32, ink: Colour) {
        let shape = D2D1_ELLIPSE { point: vector(middle), radiusX: radius, radiusY: radius };
        unsafe { self.to.FillEllipse(&shape, self.with(ink)) }
    }

    pub fn ring(&self, middle: Point, radius: f32, wide: f32, ink: Colour) {
        let shape = D2D1_ELLIPSE { point: vector(middle), radiusX: radius, radiusY: radius };
        unsafe { self.to.DrawEllipse(&shape, self.with(ink), wide, None) }
    }

    pub fn line(&self, from: Point, to: Point, wide: f32, ink: Colour) {
        unsafe { self.to.DrawLine(vector(from), vector(to), self.with(ink), wide, &self.round) }
    }

    fn shape(&self, start: Point, closed: bool, draw: impl FnOnce(&ID2D1GeometrySink)) -> Result<ID2D1PathGeometry> {
        unsafe {
            let shape = self.factory.CreatePathGeometry()?;
            let sink = shape.Open()?;
            sink.BeginFigure(vector(start), if closed { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW });
            draw(&sink);
            sink.EndFigure(if closed { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
            sink.Close()?;
            Ok(shape)
        }
    }

    /// A part of a circle; both the start and the length are in turns.
    pub fn arc(&self, middle: Point, radius: f32, start: f32, length: f32, wide: f32, ink: Colour) {
        if length <= 0.0005 {
            return;
        }
        if length >= 0.9995 {
            return self.ring(middle, radius, wide, ink);
        }
        let shape = self.shape(around(middle, radius, start), false, |sink| unsafe {
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: vector(around(middle, radius, start + length)),
                size: D2D_SIZE_F { width: radius, height: radius },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: if length > 0.5 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
            });
        });
        let _ = shape.map(|shape| unsafe { self.to.DrawGeometry(&shape, self.with(ink), wide, &self.round) });
    }

    fn through(&self, points: &[Point], closed: bool) -> Option<ID2D1PathGeometry> {
        // Direct2D does not check whether there are any points to go to.
        let [first, rest @ ..] = points else {
            return None;
        };
        if rest.is_empty() {
            return None;
        }
        self.shape(*first, closed, |sink| rest.iter().for_each(|point| unsafe { sink.AddLine(vector(*point)) })).ok()
    }

    pub fn path(&self, points: &[Point], wide: f32, ink: Colour) {
        if let Some(shape) = self.through(points, false) {
            unsafe { self.to.DrawGeometry(&shape, self.with(ink), wide, &self.round) };
        }
    }

    pub fn area(&self, points: &[Point], ink: Colour) {
        if let Some(shape) = self.through(points, true) {
            unsafe { self.to.FillGeometry(&shape, self.with(ink), None) };
        }
    }

    /// Paints a graph into `spot`, moved to the left by `gone`.
    pub fn graph(&self, graph: &Graph, spot: Spot, gone: f32, ink: Colour) {
        let (Some((line, under)), Ok(to)) = (graph.parts(), self.to.cast::<ID2D1DeviceContext1>()) else {
            return;
        };
        self.within(spot, || {
            self.moved(1.0, 1.0, (0.0, 0.0), (spot.0 - gone, spot.1), || unsafe {
                if let Ok(brush) = self.falling((0.0, 0.0), (0.0, spot.3), [ink.at(0.28), ink.at(0.0)]) {
                    to.DrawGeometryRealization(under, &brush);
                }
                to.DrawGeometryRealization(line, self.with(ink));
            });
        });
    }

    /// One line in the middle of the height of `spot`.
    pub fn text(&self, text: &str, how: Type, spot: Spot, ink: Colour) {
        self.letters(text, how, spot, ink, false);
    }

    /// A sign of Windows in the middle of `spot`, by its number in the font for them.
    pub fn sign(&self, sign: char, size: f32, spot: Spot, ink: Colour) {
        self.text(sign.encode_utf8(&mut [0; 4]), Type(size, SIGNS, Side::Middle), spot, ink);
    }

    /// As many lines as there is place for.
    pub fn words(&self, text: &str, how: Type, spot: Spot, ink: Colour) {
        self.letters(text, how, spot, ink, true);
    }

    fn letters(&self, text: &str, how: Type, (x, y, w, h): Spot, ink: Colour, wraps: bool) {
        if let Ok(laid) = self.book.lay(text, how, (w, h), wraps) {
            let how = D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT;
            unsafe { self.to.DrawTextLayout(vector((x, y)), &laid.layout, self.with(ink), how) };
        }
    }

    /// How wide a line is.
    pub fn wide(&self, text: &str, how: Type) -> f32 {
        self.book.lay(text, Type(how.0, how.1, Side::Left), (4000.0, 100.0), false).map_or(0.0, |laid| laid.wide)
    }

    /// Digits, signs and simple letters, for what may change in every frame: nothing is laid out for it.
    /// Its height is in the middle of `spot`. The answer is how wide it is.
    pub fn number(&self, text: &str, Type(size, weight, side): Type, spot: Spot, ink: Colour) -> f32 {
        let Ok(face) = self.book.face(size, weight) else {
            return 0.0;
        };
        let (mut glyphs, mut wides, mut shifts, mut count, mut wide) = ([0u16; 48], [0f32; 48], [DWRITE_GLYPH_OFFSET::default(); 48], 0, 0.0);
        for (letter, place) in text.chars().zip(0..48) {
            let (glyph, room, shift) = face.glyph(letter);
            shifts[place].advanceOffset = shift * size;
            (glyphs[place], wides[place], count, wide) = (glyph, room * size, place + 1, wide + room * size);
        }
        let x = match side {
            Side::Left => spot.0,
            Side::Middle => spot.0 + (spot.2 - wide) / 2.0,
            Side::Right => spot.0 + spot.2 - wide,
        };
        let y = spot.1 + (spot.3 + face.high * size) / 2.0;
        let mut run = DWRITE_GLYPH_RUN {
            fontFace: ManuallyDrop::new(Some(face.face.clone())),
            fontEmSize: size,
            glyphCount: count as u32,
            glyphIndices: glyphs.as_ptr(),
            glyphAdvances: wides.as_ptr(),
            glyphOffsets: shifts.as_ptr(),
            ..Default::default()
        };
        unsafe {
            self.to.DrawGlyphRun(vector((x, y)), &run, self.with(ink), DWRITE_MEASURING_MODE_NATURAL);
            ManuallyDrop::drop(&mut run.fontFace);
        }
        wide
    }

    /// How wide [`Canvas::number`] would be.
    pub fn number_wide(&self, text: &str, Type(size, weight, _): Type) -> f32 {
        self.book.face(size, weight).map_or(0.0, |face| face.wide(text, size))
    }

    /// Draws the picture of a song so that it fills `spot`.
    pub fn cover(&self, cover: &Cover, spot: Spot, radius: f32) {
        let (w, h) = (cover.size.0 as f32, cover.size.1 as f32);
        let scale = (spot.2 / w).max(spot.3 / h);
        let whole = (spot.0 + (spot.2 - w * scale) / 2.0, spot.1 + (spot.3 - h * scale) / 2.0, w * scale, h * scale);
        self.through_hole(cover, whole, spot, radius);
    }

    /// The part of a picture that is seen through `spot`, if all of it is as large as `whole`.
    pub fn through_hole(&self, cover: &Cover, whole: Spot, spot: Spot, radius: f32) {
        let mut known = self.covers.borrow_mut();
        if !known.iter().any(|(number, _)| *number == cover.number) {
            let about = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let size = D2D_SIZE_U { width: cover.size.0, height: cover.size.1 };
            let made = unsafe { self.to.CreateBitmap(size, Some(cover.pixels.as_ptr().cast()), cover.size.0 * 4, &about) };
            let Ok(brush) = made.and_then(|bitmap| unsafe { self.to.CreateBitmapBrush(&bitmap, None, None) }) else {
                return;
            };
            // A new one is seen while an old one fades away, and there is one for every screen.
            if known.len() >= COVERS {
                known.remove(0);
            }
            known.push((cover.number, brush));
        }
        let Some((_, brush)) = known.iter().find(|(number, _)| *number == cover.number) else {
            return;
        };
        let to = Matrix3x2 { M11: whole.2 / cover.size.0 as f32, M22: whole.3 / cover.size.1 as f32, M31: whole.0, M32: whole.1, ..Default::default() };
        unsafe {
            brush.SetTransform(&to);
            brush.SetOpacity(self.fade.get());
            self.to.FillRoundedRectangle(&rounded(spot, radius), brush);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_start_at_the_top_and_go_with_the_clock() {
        let near = |one: Point, other: Point| (one.0 - other.0).abs() < 1e-3 && (one.1 - other.1).abs() < 1e-3;
        assert!(near(around((10.0, 10.0), 5.0, 0.0), (10.0, 5.0)));
        assert!(near(around((10.0, 10.0), 5.0, 0.25), (15.0, 10.0)));
        assert!(near(around((10.0, 10.0), 5.0, 1.5), (10.0, 15.0)));
    }
}
