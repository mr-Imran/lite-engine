//! A line through measured points. It is smooth, and it never goes higher or lower than what was
//! measured: between two points it stays between their values.

use crate::canvas::{Canvas, Point};
use windows::core::{Interface, Result};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows_numerics::Vector2;

/// How steep the line is at every point (after Fritsch and Carlson). Points are `step` apart.
fn slopes(values: &[f32], step: f32, slopes: &mut Vec<f32>) {
    slopes.clear();
    let between = |index: usize| (values[index + 1] - values[index]) / step;
    for index in 0..values.len() {
        slopes.push(match index {
            _ if values.len() < 2 => 0.0,
            0 => between(0),
            _ if index + 1 == values.len() => between(index - 1),
            _ => {
                let (before, after) = (between(index - 1), between(index));
                // At a peak it is level, and nowhere steeper than three times the flatter side.
                if before * after <= 0.0 { 0.0 } else { (2.0 * before * after / (before + after)).clamp(-3.0 * before.abs().min(after.abs()), 3.0 * before.abs().min(after.abs())) }
            }
        });
    }
}

/// A graph as it was drawn last. It is only made anew when there is something new in it; when it
/// glides, the graphics chip moves what it has already.
#[derive(Default)]
pub struct Graph {
    line: Option<ID2D1GeometryRealization>,
    under: Option<ID2D1GeometryRealization>,
    made_of: Option<(u64, u32, u32, u32)>,
    slopes: Vec<f32>,
    values: Vec<f32>,
}

impl Graph {
    /// Whether it has to be made again. `number` stands for the values.
    pub fn is_old(&self, number: u64, top: f32, size: (f32, f32)) -> bool {
        self.made_of != Some((number, top.to_bits(), size.0.to_bits(), size.1.to_bits()))
    }

    /// `values` are `step` apart, the first one is at x = 0. A value of `top` reaches the upper edge.
    pub fn make(&mut self, on: &Canvas, values: impl Iterator<Item = f32>, number: u64, top: f32, step: f32, size: (f32, f32)) {
        self.made_of = Some((number, top.to_bits(), size.0.to_bits(), size.1.to_bits()));
        self.values.clear();
        // The line is not cut off where it is at the edge.
        let (floor, high) = (size.1 - 1.0, size.1 - 2.0);
        self.values.extend(values.map(|value| floor - high * (value / top.max(1e-6)).clamp(0.0, 1.0)));
        slopes(&self.values, step, &mut self.slopes);
        (self.line, self.under) = match self.shapes(on, step, size.1) {
            Ok((line, under)) => (Some(line), Some(under)),
            Err(_) => (None, None),
        };
    }

    fn shapes(&self, on: &Canvas, step: f32, bottom: f32) -> Result<(ID2D1GeometryRealization, ID2D1GeometryRealization)> {
        let device: ID2D1DeviceContext1 = on.target().cast()?;
        let factory = on.factory();
        let at = |x: f32, y: f32| Vector2 { X: x, Y: y };
        let end = self.values.len().saturating_sub(1) as f32 * step;
        let trace = |sink: &ID2D1GeometrySink| {
            for index in 1..self.values.len() {
                let (from, to) = ((index - 1) as f32 * step, index as f32 * step);
                let (a, b) = (self.values[index - 1], self.values[index]);
                let third = step / 3.0;
                let curve = D2D1_BEZIER_SEGMENT { point1: at(from + third, a + self.slopes[index - 1] * third), point2: at(to - third, b - self.slopes[index] * third), point3: at(to, b) };
                unsafe { sink.AddBezier(&curve) };
            }
        };
        unsafe {
            let first = self.values.first().copied().unwrap_or(bottom);
            let line = factory.CreatePathGeometry()?;
            let sink = line.Open()?;
            sink.BeginFigure(at(0.0, first), D2D1_FIGURE_BEGIN_HOLLOW);
            trace(&sink);
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close()?;
            let under = factory.CreatePathGeometry()?;
            let sink = under.Open()?;
            sink.BeginFigure(at(0.0, bottom), D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(at(0.0, first));
            trace(&sink);
            sink.AddLine(at(end, bottom));
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            let close = 0.1 / on.scale();
            let line = device.CreateStrokedGeometryRealization(&line, close, 1.5, on.round())?;
            Ok((line, device.CreateFilledGeometryRealization(&under, close)?))
        }
    }

    pub(crate) fn parts(&self) -> Option<(&ID2D1GeometryRealization, &ID2D1GeometryRealization)> {
        self.line.as_ref().zip(self.under.as_ref())
    }

    /// The points as they were laid out, for a test or a mark at the end of the line.
    pub fn point(&self, index: usize, step: f32) -> Option<Point> {
        self.values.get(index).map(|y| (index as f32 * step, *y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The value of the curve at `part` between two points.
    fn between(values: &[f32], slopes: &[f32], index: usize, part: f32) -> f32 {
        let (a, b) = (values[index], values[index + 1]);
        let (c, d) = (a + slopes[index] / 3.0, b - slopes[index + 1] / 3.0);
        let left = 1.0 - part;
        a * left.powi(3) + 3.0 * c * left * left * part + 3.0 * d * left * part * part + b * part.powi(3)
    }

    #[test]
    fn the_line_never_leaves_what_was_measured() {
        let mut wild = vec![0.0, 100.0, 100.0, 0.0, 0.0, 3.0, 97.0, 98.0, 2.0, 50.0, 50.5, 50.0, 0.0, 100.0];
        wild.extend((0..200).map(|index| ((index * 7919) % 101) as f32));
        let mut steep = Vec::new();
        slopes(&wild, 1.0, &mut steep);
        for index in 0..wild.len() - 1 {
            let (low, high) = (wild[index].min(wild[index + 1]), wild[index].max(wild[index + 1]));
            for part in 0..=50 {
                let value = between(&wild, &steep, index, part as f32 / 50.0);
                assert!(value >= low - 1e-3 && value <= high + 1e-3, "{value} is not between {low} and {high}");
            }
        }
    }

    #[test]
    fn it_goes_through_every_point_without_a_kink() {
        let values = [10.0, 20.0, 45.0, 60.0, 70.0];
        let mut steep = Vec::new();
        slopes(&values, 1.0, &mut steep);
        for index in 1..values.len() - 1 {
            let before = (between(&values, &steep, index - 1, 1.0) - between(&values, &steep, index - 1, 0.999)) / 0.001;
            let after = (between(&values, &steep, index, 0.001) - between(&values, &steep, index, 0.0)) / 0.001;
            assert!((before - after).abs() < 0.5, "{before} {after}");
        }
        slopes(&[], 1.0, &mut steep);
        slopes(&[5.0], 1.0, &mut steep);
        assert_eq!(steep, [0.0]);
    }
}
