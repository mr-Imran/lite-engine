//! Simple shapes and words for Direct2D, on whatever it draws.

use crate::now::Cover;
use std::cell::RefCell;
use std::collections::HashMap;
use windows::core::{w, Interface, Result};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows_numerics::Vector2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Side {
    Left,
    Middle,
    Right,
}

/// Red, green, blue and how solid it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Ink(pub(crate) [f32; 3], pub(crate) f32);

pub(crate) const WHITE: Ink = Ink([1.0; 3], 1.0);
pub(crate) const BLACK: Ink = Ink([0.0; 3], 1.0);

impl Ink {
    pub(crate) fn hex(rgb: u32) -> Self {
        Self([16, 8, 0].map(|shift| (rgb >> shift & 0xFF) as f32 / 255.0), 1.0)
    }

    /// The same colour, less solid.
    pub(crate) fn at(self, solid: f32) -> Self {
        Self(self.0, self.1 * solid.clamp(0.0, 1.0))
    }

    /// Turns it around the colour wheel. Greys stay grey.
    pub(crate) fn turned(self, degrees: f32) -> Self {
        let [r, g, b] = self.0;
        let (sin, cos) = degrees.to_radians().sin_cos();
        let (k, s) = ((1.0 - cos) / 3.0, sin / 3.0f32.sqrt());
        let mixed = [r * (cos + k) + g * (k - s) + b * (k + s), r * (k + s) + g * (cos + k) + b * (k - s), r * (k - s) + g * (k + s) + b * (cos + k)];
        Self(mixed.map(|part| part.clamp(0.0, 1.0)), self.1)
    }

    pub(crate) fn mixed(self, other: Self, share: f32) -> Self {
        let part = |index: usize| self.0[index] + (other.0[index] - self.0[index]) * share;
        Self([part(0), part(1), part(2)], self.1 + (other.1 - self.1) * share)
    }

    fn d2d(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F { r: self.0[0], g: self.0[1], b: self.0[2], a: self.1 }
    }
}

/// Left, top, width and height.
pub(crate) type Spot = (f32, f32, f32, f32);
pub(crate) type Point = (f32, f32);

fn vector((x, y): Point) -> Vector2 {
    Vector2 { X: x, Y: y }
}

fn rounded((x, y, w, h): Spot, radius: f32) -> D2D1_ROUNDED_RECT {
    let radius = radius.min(w / 2.0).min(h / 2.0);
    D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }, radiusX: radius, radiusY: radius }
}

/// A point on a circle; a turn starts at the top and goes with the clock.
pub(crate) fn around((x, y): Point, radius: f32, turn: f32) -> Point {
    let (sin, cos) = ((turn - 0.25) * std::f32::consts::TAU).sin_cos();
    (x + radius * cos, y + radius * sin)
}

/// How words look: size, weight and where they stand in their place.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Type(pub(crate) f32, pub(crate) u16, pub(crate) Side);

pub struct Canvas {
    to: ID2D1RenderTarget,
    factory: ID2D1Factory,
    brush: ID2D1SolidColorBrush,
    round: ID2D1StrokeStyle,
    write: IDWriteFactory,
    fonts: RefCell<HashMap<(u32, u16, Side), IDWriteTextFormat>>,
    /// The picture of the song, by its number.
    cover: RefCell<Option<(u64, ID2D1Bitmap)>>,
}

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
                write: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
                fonts: RefCell::default(),
                cover: RefCell::default(),
                to: to.clone(),
                factory,
            })
        }
    }

    fn with(&self, ink: Ink) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&ink.d2d()) };
        &self.brush
    }

    pub(crate) fn fill(&self, spot: Spot, radius: f32, ink: Ink) {
        unsafe { self.to.FillRoundedRectangle(&rounded(spot, radius), self.with(ink)) }
    }

    pub(crate) fn frame(&self, spot: Spot, radius: f32, wide: f32, ink: Ink) {
        unsafe { self.to.DrawRoundedRectangle(&rounded(spot, radius), self.with(ink), wide, None) }
    }

    fn stops(&self, from: Ink, to: Ink) -> Result<ID2D1GradientStopCollection> {
        let stops = [D2D1_GRADIENT_STOP { position: 0.0, color: from.d2d() }, D2D1_GRADIENT_STOP { position: 1.0, color: to.d2d() }];
        unsafe { self.to.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) }
    }

    /// Filled from one colour at the top to another one at the bottom.
    pub(crate) fn fall(&self, spot: Spot, radius: f32, top: Ink, bottom: Ink) {
        let line = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: vector((spot.0, spot.1)), endPoint: vector((spot.0 + spot.2 * 0.15, spot.1 + spot.3)) };
        let _ = self.stops(top, bottom).and_then(|stops| unsafe {
            let brush = self.to.CreateLinearGradientBrush(&line, None, &stops)?;
            self.to.FillRoundedRectangle(&rounded(spot, radius), &brush);
            Ok(())
        });
    }

    /// Light that gets weaker away from its middle, as far as `spot` reaches.
    pub(crate) fn light(&self, spot: Spot, radius: f32, middle: Point, reach: Point, ink: Ink) {
        let about = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: vector(middle), radiusX: reach.0, radiusY: reach.1, ..Default::default() };
        let _ = self.stops(ink, ink.at(0.0)).and_then(|stops| unsafe {
            let brush = self.to.CreateRadialGradientBrush(&about, None, &stops)?;
            self.to.FillRoundedRectangle(&rounded(spot, radius), &brush);
            Ok(())
        });
    }

    pub(crate) fn glow(&self, middle: Point, radius: f32, ink: Ink) {
        self.light((middle.0 - radius, middle.1 - radius, 2.0 * radius, 2.0 * radius), radius, middle, (radius, radius), ink);
    }

    pub(crate) fn dot(&self, middle: Point, radius: f32, ink: Ink) {
        let shape = D2D1_ELLIPSE { point: vector(middle), radiusX: radius, radiusY: radius };
        unsafe { self.to.FillEllipse(&shape, self.with(ink)) }
    }

    pub(crate) fn ring(&self, middle: Point, radius: f32, wide: f32, ink: Ink) {
        let shape = D2D1_ELLIPSE { point: vector(middle), radiusX: radius, radiusY: radius };
        unsafe { self.to.DrawEllipse(&shape, self.with(ink), wide, None) }
    }

    pub(crate) fn line(&self, from: Point, to: Point, wide: f32, ink: Ink) {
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
    pub(crate) fn arc(&self, middle: Point, radius: f32, start: f32, length: f32, wide: f32, ink: Ink) {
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

    pub(crate) fn path(&self, points: &[Point], wide: f32, ink: Ink) {
        // Direct2D does not check whether there are any points to go to.
        let [first, rest @ ..] = points else {
            return;
        };
        if rest.is_empty() {
            return;
        }
        let rest: Vec<Vector2> = rest.iter().copied().map(vector).collect();
        let shape = self.shape(*first, false, |sink| unsafe { sink.AddLines(&rest) });
        let _ = shape.map(|shape| unsafe { self.to.DrawGeometry(&shape, self.with(ink), wide, &self.round) });
    }

    pub(crate) fn area(&self, points: &[Point], ink: Ink) {
        // Direct2D does not check whether there are any points to go to.
        let [first, rest @ ..] = points else {
            return;
        };
        if rest.is_empty() {
            return;
        }
        let rest: Vec<Vector2> = rest.iter().copied().map(vector).collect();
        let shape = self.shape(*first, true, |sink| unsafe { sink.AddLines(&rest) });
        let _ = shape.map(|shape| unsafe { self.to.FillGeometry(&shape, self.with(ink), None) });
    }

    fn font(&self, Type(size, weight, side): Type) -> Result<IDWriteTextFormat> {
        let key = ((size * 10.0) as u32, weight, side);
        if let Some(font) = self.fonts.borrow().get(&key) {
            return Ok(font.clone());
        }
        let make = |name| unsafe {
            let weight = DWRITE_FONT_WEIGHT(i32::from(weight));
            self.write.CreateTextFormat(name, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("en-us"))
        };
        let font = make(w!("Segoe UI"))?;
        unsafe {
            font.SetTextAlignment(match side {
                Side::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Side::Middle => DWRITE_TEXT_ALIGNMENT_CENTER,
                Side::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            let dots = self.write.CreateEllipsisTrimmingSign(&font)?;
            font.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &dots)?;
        }
        self.fonts.borrow_mut().insert(key, font.clone());
        Ok(font)
    }

    /// One line in the middle of the height of `spot`.
    pub(crate) fn text(&self, text: &str, how: Type, spot: Spot, ink: Ink) {
        let _ = self.font(how).map(|font| unsafe {
            let _ = font.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            let _ = font.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            self.letters(text, &font, spot, ink);
        });
    }

    /// As many lines as there is place for.
    pub(crate) fn words(&self, text: &str, how: Type, spot: Spot, ink: Ink) {
        let _ = self.font(how).map(|font| unsafe {
            let _ = font.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
            let _ = font.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
            self.letters(text, &font, spot, ink);
        });
    }

    unsafe fn letters(&self, text: &str, font: &IDWriteTextFormat, (x, y, w, h): Spot, ink: Ink) {
        let text: Vec<u16> = text.encode_utf16().collect();
        let place = D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h };
        self.to.DrawText(&text, font, &place, self.with(ink), D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, DWRITE_MEASURING_MODE_NATURAL);
    }

    /// Draws the picture of a song so that it fills `spot`.
    pub(crate) fn cover(&self, cover: &Cover, spot: Spot, radius: f32) {
        let mut known = self.cover.borrow_mut();
        if known.as_ref().is_none_or(|(number, _)| *number != cover.number) {
            let about = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let size = D2D_SIZE_U { width: cover.size.0, height: cover.size.1 };
            let made = unsafe { self.to.CreateBitmap(size, Some(cover.pixels.as_ptr().cast()), cover.size.0 * 4, &about) };
            *known = made.ok().map(|bitmap| (cover.number, bitmap));
        }
        let Some((_, bitmap)) = &*known else {
            return;
        };
        let (w, h) = (cover.size.0 as f32, cover.size.1 as f32);
        let scale = (spot.2 / w).max(spot.3 / h);
        let to = windows_numerics::Matrix3x2 {
            M11: scale,
            M22: scale,
            M31: spot.0 + (spot.2 - w * scale) / 2.0,
            M32: spot.1 + (spot.3 - h * scale) / 2.0,
            ..Default::default()
        };
        let _ = unsafe { self.to.CreateBitmapBrush(bitmap, None, None) }.map(|brush| unsafe {
            brush.SetTransform(&to);
            self.to.FillRoundedRectangle(&rounded(spot, radius), &brush.cast::<ID2D1Brush>().unwrap_or(brush.into()));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_turn_around_the_wheel_and_greys_stay_grey() {
        let near = |one: Ink, other: Ink| one.0.iter().zip(other.0).all(|(one, other)| (one - other).abs() < 0.01);
        assert!(near(Ink::hex(0xFF_00_00).turned(120.0), Ink::hex(0x00_FF_00)));
        assert!(near(Ink::hex(0x80_80_80).turned(77.0), Ink::hex(0x80_80_80)));
        assert!(near(Ink::hex(0x33_66_CC).turned(360.0), Ink::hex(0x33_66_CC)));
    }

    #[test]
    fn turns_start_at_the_top_and_go_with_the_clock() {
        let near = |one: Point, other: Point| (one.0 - other.0).abs() < 1e-3 && (one.1 - other.1).abs() < 1e-3;
        assert!(near(around((10.0, 10.0), 5.0, 0.0), (10.0, 5.0)));
        assert!(near(around((10.0, 10.0), 5.0, 0.25), (15.0, 10.0)));
        assert!(near(around((10.0, 10.0), 5.0, 1.5), (10.0, 15.0)));
    }
}
