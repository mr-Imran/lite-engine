//! Draws the moving parts of the dock straight into its bitmap.
//!
//! Direct2D without a graphics card wakes a thread on every core for each picture. The dock is a
//! strip of a few shapes that changes sixty times a second while the pointer is on it, and one
//! thread is done with that in less time than the others need to get going.

use super::paint::Area;

/// A picture of BGRA pixels with the colours multiplied by their alpha.
pub(super) struct Canvas<'a> {
    pixels: &'a mut [[u8; 4]],
    wide: usize,
}

/// The whole pixels in a row of bytes.
pub(super) fn quads(bytes: &[u8]) -> &[[u8; 4]] {
    // Four bytes need no more alignment than one.
    unsafe { std::slice::from_raw_parts(bytes.as_ptr().cast(), bytes.len() / 4) }
}

fn quads_mut(bytes: &mut [u8]) -> &mut [[u8; 4]] {
    unsafe { std::slice::from_raw_parts_mut(bytes.as_mut_ptr().cast(), bytes.len() / 4) }
}

/// A colour as it is added to a pixel, and how much of the pixel stays, of 256.
#[derive(Clone, Copy)]
struct Ink {
    add: [u8; 4],
    stays: u32,
}

impl Ink {
    /// `parts` are blue, green, red and alpha from 0 to 255, already multiplied.
    fn new(parts: [f32; 4], cover: f32) -> Self {
        let add = parts.map(|part| (part * cover + 0.5) as u8);
        Self { add, stays: 256 - (parts[3] * cover * 256.0 / 255.0 + 0.5) as u32 }
    }

    fn on(self, pixel: &mut [u8; 4]) {
        for (part, add) in pixel.iter_mut().zip(self.add) {
            *part = add.saturating_add(((u32::from(*part) * self.stays + 128) >> 8) as u8);
        }
    }
}

fn parts(rgb: u32, alpha: f32) -> [f32; 4] {
    let alpha = alpha.clamp(0.0, 1.0);
    let part = |shift: u32| ((rgb >> shift) & 0xFF) as f32 * alpha;
    [part(0), part(8), part(16), 255.0 * alpha]
}

/// The whole pixels from `from` to `to`, inside a picture of the given length.
fn span(from: f32, to: f32, length: usize) -> std::ops::Range<usize> {
    let from = (from.floor().max(0.0) as usize).min(length);
    from..(to.ceil().max(0.0) as usize).clamp(from, length)
}

impl<'a> Canvas<'a> {
    /// `None` if the pixels are not whole rows.
    pub(super) fn new(pixels: &'a mut [u8], wide: usize) -> Option<Self> {
        (wide > 0 && pixels.len() % (wide * 4) == 0).then(|| Self { pixels: quads_mut(pixels), wide })
    }

    fn high(&self) -> usize {
        self.pixels.len() / self.wide
    }

    fn row(&mut self, y: usize) -> &mut [[u8; 4]] {
        &mut self.pixels[y * self.wide..][..self.wide]
    }

    pub(super) fn clear(&mut self) {
        self.pixels.fill([0; 4]);
    }

    /// Makes the empty pixels of `area` belong to the window without being seen.
    pub(super) fn strip(&mut self, area: Area) {
        let columns = span(area.left.round(), area.right.round(), self.wide);
        for y in span(area.top.round(), area.bottom.round(), self.high()) {
            self.row(y)[columns.clone()].fill([0, 0, 0, 2]);
        }
    }

    pub(super) fn fill(&mut self, area: Area, radius: f32, rgb: u32, alpha: f32) {
        let parts = parts(rgb, alpha);
        self.shape(area, radius, 0.0, |far| (0.5 - far).clamp(0.0, 1.0), |_| parts);
    }

    /// Fills with one colour that is `top` strong above and `bottom` strong below.
    pub(super) fn shade(&mut self, area: Area, radius: f32, rgb: u32, top: f32, bottom: f32) {
        let high = (area.bottom - area.top).max(1.0);
        let strength = |y: f32| top + (bottom - top) * ((y - area.top) / high).clamp(0.0, 1.0);
        self.shape(area, radius, 0.0, |far| (0.5 - far).clamp(0.0, 1.0), |y| parts(rgb, strength(y)));
    }

    /// A line of the given width along the edge, half of it inside.
    pub(super) fn outline(&mut self, area: Area, radius: f32, wide: f32, rgb: u32, alpha: f32) {
        let (parts, half) = (parts(rgb, alpha), wide / 2.0);
        let cover = |far: f32| (0.5 + half - far).clamp(0.0, 1.0) - (0.5 - half - far).clamp(0.0, 1.0);
        self.shape(area, radius, half, cover, |_| parts);
    }

    pub(super) fn circle(&mut self, (x, y): (f32, f32), radius: f32, rgb: u32, alpha: f32) {
        self.fill(Area::new(x - radius, y - radius, x + radius, y + radius), radius, rgb, alpha);
    }

    /// `cover` says how much of a pixel is covered whose middle is so far outside the edge, inside
    /// being negative; nothing is drawn further out than `reach`. `colour` belongs to a row.
    fn shape(
        &mut self,
        area: Area,
        radius: f32,
        reach: f32,
        cover: impl Fn(f32) -> f32,
        colour: impl Fn(f32) -> [f32; 4],
    ) {
        let half = ((area.right - area.left) / 2.0, (area.bottom - area.top) / 2.0);
        if half.0 <= 0.0 || half.1 <= 0.0 {
            return;
        }
        let radius = radius.clamp(0.0, half.0.min(half.1));
        let middle = ((area.left + area.right) / 2.0, (area.top + area.bottom) / 2.0);
        let out = reach + 0.5;
        let columns = span(area.left - out, area.right + out, self.wide);
        // Between the corners only the distance to the upper and lower edge counts.
        let band = radius.max(reach + 1.0);
        let inner = if area.right - area.left > 2.0 * band + 2.0 {
            let first = ((area.left + band).ceil().max(0.0) as usize).clamp(columns.start, columns.end);
            first..((area.right - band).floor().max(0.0) as usize).clamp(first, columns.end)
        } else {
            columns.end..columns.end
        };
        for y in span(area.top - out, area.bottom + out, self.high()) {
            let centre = y as f32 + 0.5;
            let parts = colour(centre);
            let down = (centre - middle.1).abs() - half.1;
            let row = self.row(y);
            for x in (columns.start..inner.start).chain(inner.end..columns.end) {
                let across = (x as f32 + 0.5 - middle.0).abs() - half.0;
                let (a, b) = (across + radius, down + radius);
                let far = if a > 0.0 && b > 0.0 { a.hypot(b) - radius } else { across.max(down) };
                let covered = cover(far);
                if covered > 0.0 {
                    Ink::new(parts, covered).on(&mut row[x]);
                }
            }
            let covered = cover(down);
            if covered > 0.0 {
                let ink = Ink::new(parts, covered);
                row[inner.clone()].iter_mut().for_each(|pixel| ink.on(pixel));
            }
        }
    }

    /// Draws a picture that is `side` pixels wide into `area`, smoothly if the size differs.
    pub(super) fn picture(&mut self, picture: &[u8], side: usize, area: Area, alpha: f32) {
        let texels = quads(picture);
        let strength = (alpha.clamp(0.0, 1.0) * 256.0 + 0.5) as u32;
        let size = (area.right - area.left, area.bottom - area.top);
        if side == 0 || texels.len() % side != 0 || size.0 < 1.0 || size.1 < 1.0 || strength == 0 {
            return;
        }
        let high = texels.len() / side;
        let step = (side as f32 / size.0, high as f32 / size.1);
        // Where a pixel lies in the picture: the texel and how far on to the next one, of 256.
        let place = |at: usize, from: f32, step: f32| {
            let exact = (((at as f32 + 0.5 - from) * step - 0.5) * 256.0).round() as i32;
            (exact >> 8, (exact & 0xFF) as u32)
        };
        // Outside the picture there is nothing, which also makes its edges smooth.
        let line = |y: i32| usize::try_from(y).ok().filter(|y| *y < high).map_or(&[][..], |y| &texels[y * side..][..side]);
        let texel = |line: &[[u8; 4]], x: i32| line.get(x as usize).copied().unwrap_or_default();
        let columns = span(area.left - 0.5, area.right + 0.5, self.wide);
        let places: Vec<(i32, u32)> = columns.clone().map(|x| place(x, area.left, step.0)).collect();
        for y in span(area.top - 0.5, area.bottom + 0.5, self.high()) {
            let (v, down) = place(y, area.top, step.1);
            let (above, below) = (line(v), line(v + 1));
            for (pixel, &(h, across)) in self.row(y)[columns.clone()].iter_mut().zip(&places) {
                let near = [texel(above, h), texel(above, h + 1), texel(below, h), texel(below, h + 1)];
                if near.iter().all(|texel| texel[3] == 0) {
                    continue;
                }
                let weights = [(256 - across) * (256 - down), across * (256 - down), (256 - across) * down, across * down];
                let mixed: [u32; 4] = std::array::from_fn(|part| {
                    let sum: u32 = near.iter().zip(weights).map(|(texel, weight)| u32::from(texel[part]) * weight).sum();
                    ((sum >> 8) * strength + 0x8000) >> 16
                });
                let ink = Ink { add: mixed.map(|part| part.min(255) as u8), stays: 256 - (mixed[3] * 256 + 127) / 255 };
                ink.on(pixel);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(size: (usize, usize), draw: impl Fn(&mut Canvas)) -> Vec<[u8; 4]> {
        let mut pixels = vec![0u8; size.0 * size.1 * 4];
        draw(&mut Canvas::new(&mut pixels, size.0).unwrap());
        quads(&pixels).to_vec()
    }

    fn covered(pixels: &[[u8; 4]]) -> f32 {
        pixels.iter().map(|pixel| f32::from(pixel[3]) / 255.0).sum()
    }

    #[test]
    fn shapes_cover_what_they_should() {
        let circle = drawn((40, 40), |canvas| canvas.circle((20.3, 19.6), 12.0, 0xFFFFFF, 1.0));
        assert!((covered(&circle) - 452.4).abs() < 3.0, "{}", covered(&circle));
        let area = Area::new(3.25, 4.5, 90.75, 30.5);
        let filled = drawn((100, 40), |canvas| canvas.fill(area, 8.0, 0, 1.0));
        let wanted = 87.5 * 26.0 - (4.0 - std::f32::consts::PI) * 64.0;
        assert!((covered(&filled) - wanted).abs() < 5.0, "{} {wanted}", covered(&filled));
        let line = drawn((100, 40), |canvas| canvas.outline(area, 8.0, 1.0, 0, 1.0));
        let round = 2.0 * (87.5 + 26.0) - 8.0 * 8.0 + 2.0 * std::f32::consts::PI * 8.0;
        assert!((covered(&line) - round).abs() < 5.0, "{} {round}", covered(&line));
    }

    #[test]
    fn colours_mix_and_never_exceed_their_alpha() {
        let mixed = drawn((8, 8), |canvas| {
            let all = Area::new(0.0, 0.0, 8.0, 8.0);
            canvas.fill(all, 0.0, 0xFF0000, 1.0);
            canvas.fill(all, 0.0, 0x0000FF, 0.5);
        });
        let [blue, green, red, alpha] = mixed[27];
        assert!((127..=129).contains(&blue) && green == 0 && (126..=128).contains(&red) && alpha == 255);
        let many = drawn((64, 32), |canvas| {
            for step in 0..12 {
                let at = step as f32 * 0.37;
                canvas.fill(Area::new(at, at, 60.0 - at, 30.0 - at), 7.0, 0xFFFFFF, 0.07 * step as f32);
                canvas.shade(Area::new(at, at, 60.0, 30.0), 5.0, 0xFFFFFF, 0.4, 0.02);
            }
        });
        assert!(many.iter().all(|pixel| pixel[..3].iter().all(|part| *part <= pixel[3])));
    }

    #[test]
    fn a_picture_in_its_own_size_stays_as_it_is() {
        let picture: Vec<u8> = (0..16 * 16).flat_map(|index| [index as u8 / 2, 9, 0, 255 - index as u8 / 4]).collect();
        let same = drawn((20, 20), |canvas| canvas.picture(&picture, 16, Area::new(2.0, 3.0, 18.0, 19.0), 1.0));
        for (index, texel) in quads(&picture).iter().enumerate() {
            assert_eq!(same[(index / 16 + 3) * 20 + index % 16 + 2], *texel);
        }
        assert!(same[..60].iter().all(|pixel| *pixel == [0; 4]), "nothing beside it");
        // Larger, between the pixels and half as strong.
        let full = [200u8, 200, 200, 255].repeat(16 * 16);
        let larger = drawn((40, 40), |canvas| canvas.picture(&full, 16, Area::new(4.4, 4.4, 34.4, 34.4), 0.5));
        assert!((covered(&larger) - 450.0).abs() < 5.0, "{}", covered(&larger));
    }

    #[test]
    fn nothing_is_drawn_outside_the_canvas() {
        for area in [Area::new(-50.0, -50.0, -10.0, -10.0), Area::new(90.0, 90.0, 140.0, 140.0), Area::new(5.0, 5.0, 5.0, 9.0)] {
            let pixels = drawn((60, 60), |canvas| {
                canvas.fill(area, 4.0, 0xFFFFFF, 1.0);
                canvas.outline(area, 4.0, 2.0, 0xFFFFFF, 1.0);
                canvas.picture(&[255; 16 * 16 * 4], 16, area, 1.0);
            });
            assert_eq!(covered(&pixels), 0.0, "{area:?}");
        }
        let across = drawn((30, 30), |canvas| canvas.fill(Area::new(-9.0, -9.0, 99.0, 99.0), 5.0, 0, 1.0));
        assert_eq!(covered(&across), 900.0);
        assert!(Canvas::new(&mut [0; 30], 4).is_none());
    }
}
