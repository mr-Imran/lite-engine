//! The badges Windows puts on its program buttons: the number of unread messages, or a small symbol
//! of the program. Windows tells nobody about them, but it draws its buttons into any picture, and
//! what sticks out of an icon there is a badge.

use super::paint::{pixels_of, wipe, Area};
use super::raster::{quads, Canvas};
use crate::win::{is_light, scale};
use crate::surface::Surface;
use crate::layout::rect_of;
use crate::options::{button_list, named_buttons};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use windows::core::w;
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::UI::WindowsAndMessaging::FindWindowW;

/// Measures of a large button at 100 %: the icon, the field for a symbol, and the line below.
const ICON: (f32, f32) = (12.0, 36.0);
const FIELD: (f32, f32) = (22.0, 38.0);
const SYMBOL: f32 = 16.0;
/// Buttons with a name on them are wider; the name would be taken for a badge.
const WIDEST: f32 = 56.0;
const RED: u32 = 0xFF_3B30;

#[derive(Debug)]
pub(crate) struct Badge {
    pub(crate) id: u64,
    /// A number is drawn anew, a symbol is what the program made.
    pub(crate) number: bool,
    pub(crate) size: (usize, usize),
    pub(crate) pixels: Vec<u8>,
}

impl Badge {
    fn new(number: bool, size: (usize, usize), pixels: Vec<u8>) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self { id: NEXT.fetch_add(1, Ordering::Relaxed), number, size, pixels }
    }
}

/// The picture of all buttons.
struct Strip<'a> {
    pixels: &'a [[u8; 4]],
    wide: usize,
}

impl Strip<'_> {
    fn high(&self) -> usize {
        self.pixels.len() / self.wide
    }

    fn at(&self, x: usize, y: usize) -> [u8; 4] {
        if x < self.wide { self.pixels.get(y * self.wide + x).copied().unwrap_or_default() } else { [0; 4] }
    }
}

fn spread(pixel: [u8; 4], other: [u8; 4]) -> u8 {
    pixel.iter().zip(other).map(|(a, b)| a.abs_diff(b)).max().unwrap_or(0)
}

/// The badge on the button that begins at `left`.
fn cut(strip: &Strip, left: usize, scale: f32, light: bool) -> Option<Badge> {
    let px = |value: f32| (value * scale).round() as usize;
    let top = (strip.high() as f32 / scale - 40.0) / 2.0;
    let row = |value: f32| px((value + top).max(0.0));
    let icon = ((ICON.1 * scale).ceil() as usize, ((top + 32.0) * scale).ceil() as usize);
    // A button that is in use has a plate, which is the same from top to bottom.
    let plate = |x: usize| strip.at(left + x, row(3.0));
    let strange = |x: usize, y: usize| spread(strip.at(left + x, y), plate(x));

    let (mut count, mut grey, mut clear, mut reach) = (0, 0, 0, 0);
    for y in row(18.0)..row(36.0) {
        for x in px(FIELD.0)..px(48.0) {
            if (x < icon.0 && y < icon.1) || strange(x, y) < 24 {
                continue;
            }
            let [blue, green, red, alpha] = strip.at(left + x, y);
            count += 1;
            grey += usize::from(blue.max(green).max(red) - blue.min(green).min(red) <= 10);
            clear += usize::from(alpha < 245);
            reach = reach.max(x);
        }
    }
    if (count as f32) < 8.0 * scale * scale {
        return None;
    }
    if grey * 10 >= count * 8 && (clear * 2 > count || reach > px(FIELD.1 + 1.0)) {
        number(strip, left, (px(18.0), reach), (row(20.0), row(34.0)), scale, light)
    } else {
        Some(symbol(strip, left, (px(FIELD.0), row(18.0)), icon, px(SYMBOL), &plate))
    }
}

/// Only the figures are taken from Windows; the badge itself is one that suits a dock.
fn number(
    strip: &Strip,
    left: usize,
    columns: (usize, usize),
    rows: (usize, usize),
    scale: f32,
    light: bool,
) -> Option<Badge> {
    // Black figures on a light system, white ones on a dark one.
    let ink = |x: usize, y: usize| -> f32 {
        let [blue, green, red, alpha] = strip.at(left + x, y).map(f32::from);
        if light { alpha - blue.max(green).max(red) } else { blue.min(green).min(red) }
    };
    // How much of a pixel belongs to a figure, compared with what is around it.
    let part = |x: usize, y: usize| -> f32 {
        let by = (2.0 * scale).ceil() as usize;
        let around = (y.saturating_sub(by)..=y + by).flat_map(|y| (x.saturating_sub(by)..=x + by).map(move |x| (x, y)));
        let ground = around.map(|(x, y)| ink(x, y)).fold(255.0, f32::min);
        ((ink(x, y) - ground) / (255.0 - ground).max(40.0)).clamp(0.0, 1.0)
    };
    // Figures keep away from the upper and lower edge of the badge. Where something is there, the
    // badge has ended and the icon begun.
    let rim = (2.0 * scale).round() as usize;
    let written = |x: usize| (rows.0 + rim..rows.1 - rim).any(|y| part(x, y) >= 0.6);
    let beyond = |x: usize| (0..rim).any(|by| part(x, rows.0 + by) >= 0.6 || part(x, rows.1 - 1 - by) >= 0.6);
    let last = (columns.0..=columns.1).rev().find(|x| written(*x) && !beyond(*x))?;
    let (mut first, gap) = (last, (6.0 * scale) as usize);
    for x in (columns.0..last).rev() {
        if beyond(x) || first - x > gap {
            break;
        }
        if written(x) {
            first = x;
        }
    }
    let rows = (rows.0 + rim, rows.1 - rim);
    let (first, last) = (first.saturating_sub(1), last + 1);
    let filled = |y: &usize| (first..=last).any(|x| part(x, *y) >= 0.3);
    let (upper, lower) = ((rows.0..rows.1).find(filled)?, (rows.0..rows.1).rev().find(filled)?);
    let (wide, high) = (last - first + 1, lower - upper + 1);
    if high as f32 > 13.0 * scale || (high as f32) < 4.0 * scale {
        return None;
    }
    let text: Vec<u8> = (upper..=lower)
        .flat_map(|y| (first..=last).map(move |x| (x, y)))
        .flat_map(|(x, y)| [(part(x, y) * 255.0).round() as u8; 4])
        .collect();

    let tall = (17.0 * scale).round() as usize;
    let full = (wide + (6.0 * scale).round() as usize).max(tall);
    let mut pixels = vec![0u8; full * tall * 4];
    let mut canvas = Canvas::new(&mut pixels, full)?;
    canvas.fill(Area::new(0.0, 0.0, full as f32, tall as f32), tall as f32 / 2.0, RED, 1.0);
    let (x, y) = (((full - wide) / 2) as f32, ((tall - high) / 2) as f32);
    canvas.picture(&text, wide, Area::new(x, y, x + wide as f32, y + high as f32), 1.0);
    Some(Badge::new(true, (full, tall), pixels))
}

/// A symbol as it is. Its outline can only be seen where it sticks out of the icon, at the right and
/// below; the other sides are taken to be the same.
fn symbol(
    strip: &Strip,
    left: usize,
    from: (usize, usize),
    icon: (usize, usize),
    side: usize,
    plate: &impl Fn(usize) -> [u8; 4],
) -> Badge {
    let cover = |x: usize, y: usize| -> f32 {
        let (column, line) = (from.0 + x, from.1 + y);
        if column < icon.0 && line < icon.1 {
            return 1.0;
        }
        let (pixel, plate) = (strip.at(left + column, line), plate(column));
        if plate[3] == 0 { f32::from(pixel[3]) / 255.0 } else { (f32::from(spread(pixel, plate)) / 48.0).min(1.0) }
    };
    let mut pixels = Vec::with_capacity(side * side * 4);
    for y in 0..side {
        for x in 0..side {
            let (across, down) = (side - 1 - x, side - 1 - y);
            let seen = cover(x, y).min(cover(across, y)).min(cover(x, down)).min(cover(across, down));
            pixels.extend(strip.at(left + from.0 + x, from.1 + y).map(|part| (f32::from(part) * seen).round() as u8));
        }
    }
    Badge::new(false, (side, side), pixels)
}

/// The badges with the names of the buttons they are on.
#[derive(Default)]
pub(super) struct Badges {
    strip: Vec<u8>,
    dib: Option<(Surface, (i32, i32))>,
    found: Vec<(String, Arc<Badge>)>,
}

impl Badges {
    pub(super) fn look(&mut self) -> &[(String, Arc<Badge>)] {
        if self.read().is_none() {
            self.strip.clear();
            self.found.clear();
        }
        &self.found
    }

    fn read(&mut self) -> Option<()> {
        let bar = unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.ok()?;
        let list = button_list(bar)?;
        let area = rect_of(list);
        let size = (area.right - area.left, area.bottom - area.top);
        let scale = scale(bar);
        // Windows puts no badges on small buttons, and one above the other they lie differently.
        if size.0 < size.1 || (size.1 as f32) < 38.0 * scale {
            return None;
        }
        if self.dib.as_ref().is_none_or(|(_, known)| *known != size) {
            self.dib = Surface::new(size.0, size.1).map(|dib| (dib, size));
        }
        let (dib, _) = self.dib.as_ref()?;
        wipe(dib, size);
        if !unsafe { PrintWindow(list, dib.dc, PRINT_WINDOW_FLAGS(0)) }.as_bool() {
            return None;
        }
        let pixels = pixels_of(dib, size)?;
        if pixels == self.strip {
            return Some(());
        }
        let (strip, light) = (Strip { pixels: quads(&pixels), wide: size.0 as usize }, is_light());
        let mut found = Vec::new();
        for (button, name) in named_buttons(list) {
            let left = usize::try_from(button.left - area.left).ok().filter(|left| *left < strip.wide);
            let narrow = (button.right - button.left) as f32 <= WIDEST * scale;
            let Some(badge) = left.filter(|_| narrow).and_then(|left| cut(&strip, left, scale, light)) else {
                continue;
            };
            // The same badge as before need not be drawn again.
            let known = self.found.iter().find(|(_, known)| known.size == badge.size && known.pixels == badge.pixels);
            found.push((name, known.map_or_else(|| Arc::new(badge), |(_, known)| known.clone())));
        }
        self.found = found;
        self.strip = pixels;
        Some(())
    }
}

/// Which program a button belongs to. Windows names it after the program, or after its window if it
/// does not combine them. `None` if that fits several: a badge on the wrong icon is worse than none.
pub(super) fn owner<'a>(button: &str, programs: impl Iterator<Item = (&'a str, bool)>) -> Option<usize> {
    let fits = |name: &str| !name.is_empty() && button.strip_prefix(name).is_some_and(|rest| rest.is_empty() || rest.starts_with(" - "));
    let mut best: Option<(usize, usize, bool)> = None;
    for (index, (name, titled)) in programs.enumerate() {
        let length = if titled { button.len() } else if fits(name) { name.len() } else { continue };
        match &mut best {
            Some((_, known, _)) if *known > length => {}
            Some((_, known, twice)) if *known == length => *twice = true,
            _ => best = Some((index, length, false)),
        }
    }
    best.filter(|(_, _, twice)| !twice).map(|(index, ..)| index)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A button of 49 × 40 with an icon in one colour, and what `draw` puts on it.
    fn button(plate: Option<f32>, icon: u32, draw: impl Fn(&mut Canvas)) -> Vec<u8> {
        let mut pixels = vec![0u8; 49 * 40 * 4];
        let mut canvas = Canvas::new(&mut pixels, 49).unwrap();
        if let Some(alpha) = plate {
            canvas.fill(Area::new(0.0, 0.0, 48.0, 38.0), 0.0, 0xFFFFFF, alpha);
        }
        canvas.fill(Area::new(0.0, 38.0, 44.0, 40.0), 0.0, 0xCC4400, 1.0);
        canvas.fill(Area::new(12.0, 8.0, 36.0, 32.0), 2.0, icon, 1.0);
        draw(&mut canvas);
        pixels
    }

    fn badge(pixels: &[u8], light: bool) -> Option<Badge> {
        cut(&Strip { pixels: quads(pixels), wide: 49 }, 0, 1.0, light)
    }

    #[test]
    fn an_icon_alone_has_no_badge() {
        for plate in [None, Some(0.3), Some(0.6)] {
            for icon in [0x00D95F, 0x000000, 0xFFFFFF] {
                assert!(badge(&button(plate, icon, |_| {}), true).is_none(), "{plate:?} {icon:06x}");
            }
        }
    }

    #[test]
    fn a_symbol_is_cut_out_round() {
        for plate in [None, Some(0.6)] {
            let found = badge(&button(plate, 0x2060C0, |canvas| canvas.circle((30.0, 26.0), 8.0, 0xE02020, 1.0)), true).unwrap();
            assert!(!found.number && found.size == (16, 16));
            let at = |x: usize, y: usize| quads(&found.pixels)[y * 16 + x];
            assert_eq!(at(8, 8), [0x20, 0x20, 0xE0, 255]);
            // Of the icon below it nothing is left in the corners.
            for (x, y) in [(0, 0), (15, 0), (0, 15), (15, 15), (1, 0), (0, 1)] {
                assert!(at(x, y)[3] < 60, "{plate:?} {x} {y} {:?}", at(x, y));
            }
        }
    }

    #[test]
    fn a_number_becomes_a_red_badge() {
        for (light, icon) in [(true, 0x00D95F), (true, 0x000000), (true, 0xFFFFFF), (false, 0x00D95F), (false, 0xFFFFFF), (false, 0x000000)] {
            let (paper, figure) = if light { (0xCCCCCC, 0) } else { (0x333333, 0xFFFFFF) };
            let picture = button(None, icon, |canvas| {
                canvas.fill(Area::new(19.5, 19.0, 47.0, 35.5), 8.0, paper, 0.65);
                for x in [25.0, 31.0, 38.0] {
                    canvas.fill(Area::new(x, 22.0, x + 2.0, 31.0), 0.0, figure, 1.0);
                }
            });
            let found = badge(&picture, light).unwrap_or_else(|| panic!("{light} {icon:06x}"));
            assert!(found.number && found.size.1 == 17, "{:?}", found.size);
            assert!((21..=25).contains(&found.size.0), "{light} {icon:06x} {:?}", found.size);
            let row = &quads(&found.pixels)[8 * found.size.0..][..found.size.0];
            let white = row.iter().filter(|pixel| pixel.iter().all(|part| *part > 230)).count();
            assert_eq!(white, 6, "three figures, {light} {icon:06x}: {row:?}");
            assert_eq!(quads(&found.pixels)[0][3], 0, "round");
        }
    }

    /// Reads the badges of this PC. Run by hand with `--ignored`; needs `DOCK_PICTURES`.
    #[test]
    #[ignore]
    fn reads_the_badges_of_this_taskbar() {
        let target = std::env::var("DOCK_PICTURES").expect("a folder");
        let _com = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED) };
        if let Ok(button) = std::env::var("DOCK_BUTTON") {
            let found = badge(&std::fs::read(button).unwrap(), true).expect("a badge");
            println!("sample: number {} {:?}", found.number, found.size);
            std::fs::write(format!("{target}/badge-sample-{}x{}.bgra", found.size.0, found.size.1), &found.pixels).unwrap();
        }
        let mut badges = Badges::default();
        for _ in 0..2 {
            let begin = std::time::Instant::now();
            badges.look();
            println!("read in {:?}", begin.elapsed());
        }
        for (index, (_, badge)) in badges.look().iter().enumerate() {
            println!("badge {index}: number {} {:?}", badge.number, badge.size);
            std::fs::write(format!("{target}/badge{index}-{}x{}.bgra", badge.size.0, badge.size.1), &badge.pixels).unwrap();
        }
    }

    #[test]
    fn a_button_belongs_to_the_program_with_the_longest_name() {
        let owner_of = |button: &str, names: &[&str]| owner(button, names.iter().map(|name| (*name, *name == "Chat with Ann")));
        assert_eq!(owner_of("WhatsApp - 1 running window", &["What", "WhatsApp", "Outlook"]), Some(1));
        assert_eq!(owner_of("Word", &["Word", "WordPad"]), Some(0));
        assert_eq!(owner_of("WordPad - 2 running windows", &["Word", "WordPad"]), Some(1));
        assert_eq!(owner_of("Chrome - 1 running window", &["Chrome", "Chrome"]), None);
        assert_eq!(owner_of("Chat with Ann", &["Chat", "Chat with Ann"]), Some(1));
        assert_eq!(owner_of("Something else", &["Word", ""]), None);
    }
}
