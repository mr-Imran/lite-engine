//! The wallpaper behind the widgets, as if through frosted glass.
//!
//! It is made once for a wallpaper, from the small picture that Windows has of it: so few pixels that
//! the graphics chip makes a soft picture from them all by itself. The colours are moved into a narrow
//! range, so words can be read on every wallpaper.

use lite_desktop::small::{still, Still};
use lite_sources::Cover;
use lite_style::tone::{mood, Tone};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::SystemTime;

const WIDE: usize = 64;
/// How far the colour of a pixel spreads, and how often. Three times is as good as a real blur.
const REACH: usize = 3;
const TIMES: usize = 3;

/// The soft picture, and what the wallpaper is like.
#[derive(Clone, Debug)]
pub struct Ground {
    pub picture: Arc<Cover>,
    /// The colour that stands out.
    pub colour: Option<[u8; 3]>,
}

type Rgb = [f32; 3];

/// The part of the picture that fills a screen of this shape, with only a few pixels.
fn shrunk(still: &Still, high: usize) -> Vec<Rgb> {
    let (w, h) = (still.size.0 as f32, still.size.1 as f32);
    let scale = (w / WIDE as f32).min(h / high as f32);
    let corner = ((w - WIDE as f32 * scale) / 2.0, (h - high as f32 * scale) / 2.0);
    let at = |start: f32, index: usize, most: f32| ((start + (index as f32 + 0.5) * scale) as usize).min(most as usize - 1);
    let mut all = Vec::with_capacity(WIDE * high);
    for y in 0..high {
        for x in 0..WIDE {
            let from = (at(corner.1, y, h) * still.size.0 as usize + at(corner.0, x, w)) * 4;
            all.push([2, 1, 0].map(|part| f32::from(still.pixels[from + part]) / 255.0));
        }
    }
    all
}

/// Every pixel becomes the middle of its neighbours in a line. `next` is how far the next one is.
fn soften(all: &mut [Rgb], line: &mut Vec<Rgb>, start: usize, next: usize, long: usize) {
    line.clear();
    line.extend((0..long).map(|index| all[start + index * next]));
    for index in 0..long {
        let mut sum = [0.0; 3];
        for by in 0..=2 * REACH {
            let one = line[(index + by).saturating_sub(REACH).min(long - 1)];
            sum.iter_mut().zip(one).for_each(|(sum, part)| *sum += part);
        }
        all[start + index * next] = sum.map(|part| part / (2 * REACH + 1) as f32);
    }
}

/// Dark glass stays dark on snow, and light glass stays light at night.
fn glass(rgb: Rgb, light: bool) -> Rgb {
    let tone = Tone::of(rgb);
    if light { tone.calmer(0.07).at(0.86 + 0.11 * tone.light).rgb() } else { tone.calmer(0.12).at(0.18 + 0.26 * tone.light).rgb() }
}

fn made(still: &Still, shape: (u32, u32), light: bool) -> Ground {
    static NUMBER: AtomicU64 = AtomicU64::new(1 << 40);
    let high = ((WIDE as f32 * shape.1 as f32 / shape.0.max(1) as f32) as usize).clamp(8, 160);
    // First the colours and then the softness, or the edges between colours would come back.
    let mut all: Vec<Rgb> = shrunk(still, high).into_iter().map(|rgb| glass(rgb, light)).collect();
    let mut line = Vec::with_capacity(WIDE.max(high));
    for _ in 0..TIMES {
        (0..high).for_each(|y| soften(&mut all, &mut line, y * WIDE, 1, WIDE));
        (0..WIDE).for_each(|x| soften(&mut all, &mut line, x, WIDE, high));
    }
    let byte = |part: f32| (part.clamp(0.0, 1.0) * 255.0).round() as u8;
    let pixels = all.iter().flat_map(|rgb| [byte(rgb[2]), byte(rgb[1]), byte(rgb[0]), 255]).collect();
    Ground {
        // Songs count their pictures from the beginning, so these begin far away.
        picture: Arc::new(Cover { number: NUMBER.fetch_add(1, Ordering::Relaxed), size: (WIDE as u32, high as u32), pixels }),
        colour: mood(&still.pixels).colour.map(|tone| tone.rgb().map(byte)),
    }
}

/// The file and how old it is, since Windows keeps its wallpaper under the same name; the shape of the
/// screen; and whether the glass is light.
type Key = (PathBuf, Option<SystemTime>, (u32, u32), bool);

/// Those that were made last, since it takes some milliseconds.
#[derive(Default)]
pub struct Grounds {
    known: Vec<(Key, Option<Ground>)>,
}

impl Grounds {
    pub fn of(&mut self, file: &Path, shape: (u32, u32), light: bool) -> Option<Ground> {
        let key = (file.to_owned(), file.metadata().and_then(|about| about.modified()).ok(), shape, light);
        if let Some((_, ground)) = self.known.iter().find(|one| one.0 == key) {
            return ground.clone();
        }
        let ground = still(file, 128).ok().map(|still| made(&still, shape, light));
        if self.known.len() >= 6 {
            self.known.remove(0);
        }
        self.known.push((key, ground.clone()));
        ground
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lite_style::tone::contrast;

    fn picture(colour: impl Fn(usize, usize) -> [u8; 3]) -> Still {
        let pixels = (0..72).flat_map(|y| (0..128).map(move |x| (x, y))).flat_map(|(x, y)| {
            let [r, g, b] = colour(x, y);
            [b, g, r, 255]
        });
        Still { size: (128, 72), pixels: pixels.collect() }
    }

    #[test]
    fn words_can_be_read_on_every_wallpaper() {
        let hard = |x: usize, y: usize| if (x / 8 + y / 8) % 2 == 0 { [255; 3] } else { [0; 3] };
        for still in [picture(|_, _| [255; 3]), picture(|_, _| [0; 3]), picture(|_, _| [255, 230, 0]), picture(|_, _| [0, 40, 255]), picture(hard)] {
            for (light, ink) in [(false, [1.0f32; 3]), (true, [0.09, 0.10, 0.13])] {
                let ground = made(&still, (1920, 1080), light);
                let least = ground.picture.pixels.chunks_exact(4).map(|pixel| contrast(ink, [2, 1, 0].map(|part| f32::from(pixel[part]) / 255.0))).fold(21.0, f32::min);
                assert!(least >= 7.0, "{least} with light {light}");
            }
        }
    }

    #[test]
    fn hard_edges_become_soft_and_places_stay_where_they_are() {
        let ground = made(&picture(|x, _| if x < 64 { [200, 0, 0] } else { [0, 0, 200] }), (1920, 1080), false);
        let (wide, pixels) = (ground.picture.size.0 as usize, &ground.picture.pixels);
        let red = |x: usize| i32::from(pixels[x * 4 + 2]) - i32::from(pixels[x * 4]);
        assert!(red(2) > 20 && red(wide - 3) < -20);
        let steepest = (1..wide).map(|x| (red(x) - red(x - 1)).abs()).max().unwrap_or(0);
        // From one side to the other it takes the width of many pixels.
        let whole = red(2) - red(wide - 3);
        assert!(steepest * 8 < whole, "an edge of {steepest} in {whole} is left");
        assert!(ground.colour.is_some());
    }

    #[test]
    fn a_high_screen_gets_a_high_picture() {
        assert_eq!(made(&picture(|_, _| [9; 3]), (1080, 1920), false).picture.size, (64, 113));
    }
}
