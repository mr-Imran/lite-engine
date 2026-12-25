//! How the numbers on the taskbar look: two rows of two, each with its sign, its name and its value.

use crate::feed::{Known, Levels};
use lite_core::settings::Readout;
use lite_draw::{left, right, sign, Canvas, Short, Spot};
use lite_style::tokens::{letters, radius, space, Metric, Palette};

/// A line of numbers, and what is between two of them.
const ROW: f32 = 17.0;
const SIGN: f32 = 12.0;
const NAME: f32 = 28.0;
const VALUE: f32 = 30.0;
const CELL: f32 = SIGN + space::XS + NAME + VALUE;

fn cells(wanted: &Readout) -> impl Iterator<Item = (Metric, char, &'static str)> {
    let all = [
        (wanted.processor, Metric::Processor, sign::PROCESSOR, "CPU"),
        (wanted.memory, Metric::Memory, sign::MEMORY, "RAM"),
        (wanted.graphics, Metric::Graphics, sign::GRAPHICS, "GPU"),
        (wanted.heat, Metric::Heat, sign::HEAT, "TEMP"),
    ];
    all.into_iter().filter(|cell| cell.0).map(|(_, metric, sign, name)| (metric, sign, name))
}

/// How much of the taskbar it needs, along the edge.
pub fn long(wanted: &Readout, upright: bool) -> f32 {
    let count = cells(wanted).count();
    if upright {
        count as f32 * ROW + 2.0 * space::S
    } else {
        let columns = count.div_ceil(2) as f32;
        columns * CELL + (columns - 1.0).max(0.0) * space::M + 2.0 * space::S + 2.0 * space::XS
    }
}

/// What is written, as it was drawn last. If it is the same, nothing has to be drawn.
pub fn said(known: &Known, metric: Metric, fahrenheit: bool) -> Short {
    let value = known.ring(metric).last();
    match metric {
        _ if known.number == 0 => Short::of(format_args!("–")),
        Metric::Heat if !known.has_heat => Short::of(format_args!("–")),
        Metric::Heat => heat(value, fahrenheit),
        _ => Short::of(format_args!("{value:.0}%")),
    }
}

pub fn heat(celsius: f32, fahrenheit: bool) -> Short {
    let value = if fahrenheit { celsius * 1.8 + 32.0 } else { celsius };
    Short::of(format_args!("{value:.0}°"))
}

/// Everything that can be told apart on it: the words, how urgent they are, and the pointer.
pub fn state(known: &Known, wanted: &Readout) -> [u64; 4] {
    let mut state = [0; 4];
    for ((metric, ..), into) in cells(wanted).zip(&mut state) {
        let words = said(known, metric, wanted.fahrenheit).bytes().fold(0, |sum: u64, letter| sum << 8 | u64::from(letter));
        *into = words << 2 | known.levels.of(metric) as u64;
    }
    state
}

/// Where the parts of a cell are.
struct Cell {
    metric: Metric,
    sign: char,
    name: &'static str,
    x: f32,
    top: f32,
    room: f32,
}

impl Cell {
    fn value(&self) -> Spot {
        (self.x + self.room - VALUE, self.top, VALUE, ROW)
    }
}

fn lay((wide, high): (f32, f32), upright: bool, wanted: &Readout) -> impl Iterator<Item = Cell> {
    let count = cells(wanted).count();
    cells(wanted).enumerate().map(move |(index, (metric, sign, name))| {
        let (column, row, rows) = if upright { (0, index, count) } else { (index / 2, index % 2, 2.min(count)) };
        let room = if upright { SIGN + space::XS + VALUE } else { CELL };
        let x = if upright { (wide - room) / 2.0 } else { space::S + space::XS + column as f32 * (CELL + space::M) };
        Cell { metric, sign, name, x, top: high / 2.0 + (row as f32 - rows as f32 / 2.0) * ROW, room }
    })
}

/// What everything looks like for as long as only digits change.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub size: (i32, i32),
    pub scale: f32,
    pub upright: bool,
    pub wanted: Readout,
    pub palette: Palette,
    pub levels: Levels,
}

/// The digits, then no digit at all, and then what stands for a value that nobody knows.
const PICTURES: usize = 12;
const NONE: usize = 10;
const UNKNOWN: usize = 11;
const DIGITS: usize = 3;

/// The readout with every digit in every place, painted once. After that a second only means to copy
/// the right ones, and nothing that can paint has to be kept.
pub struct Sheet {
    pub look: Look,
    pictures: Vec<Vec<u32>>,
    /// Of each cell, in pixels: its rows, where the value begins, and where every digit begins and the
    /// last one ends.
    places: Vec<(Metric, std::ops::Range<usize>, usize, [usize; DIGITS + 1])>,
}

impl Sheet {
    /// `paint` paints one picture and gives its pixels.
    pub fn new(look: Look, on: &Canvas, mut paint: impl FnMut(&dyn Fn(&Canvas)) -> Option<Vec<u32>>) -> Option<Self> {
        let size = (look.size.0 as f32 / look.scale, look.size.1 as f32 / look.scale);
        let unit = |metric| if metric == Metric::Heat { '°' } else { '%' };
        let mut pictures = Vec::with_capacity(PICTURES);
        for picture in 0..PICTURES {
            let words = |metric| match picture {
                UNKNOWN => Short::of(format_args!("–")),
                NONE => Short::of(format_args!("{}", unit(metric))),
                digit => Short::of(format_args!("{digit}{digit}{digit}{}", unit(metric))),
            };
            pictures.push(paint(&|on| draw(on, size, look.upright, &look.levels, &look.wanted, &look.palette, &words, 0.0, 0.0))?);
        }
        let pixel = |at: f32, most: i32| (at * look.scale).round().clamp(0.0, most as f32) as usize;
        let places = lay(size, look.upright, &look.wanted).map(|cell| {
            let how = right(letters::READING);
            let (x, top, wide, high) = cell.value();
            let (digit, end) = (on.number_wide("0", how), x + wide - on.number_wide(unit(cell.metric).encode_utf8(&mut [0; 4]), how));
            let digits = std::array::from_fn(|index| pixel(end - (DIGITS - index) as f32 * digit, look.size.0));
            (cell.metric, pixel(top, look.size.1)..pixel(top + high, look.size.1), pixel(x, look.size.0), digits)
        });
        let places = places.collect();
        Some(Self { look, pictures, places })
    }

    /// Puts the picture for these values together.
    pub fn show(&self, known: &Known, into: &mut [u32]) {
        let wide = self.look.size.0 as usize;
        into.copy_from_slice(&self.pictures[NONE]);
        let mut copy = |picture: usize, rows: &std::ops::Range<usize>, columns: std::ops::Range<usize>| {
            for row in rows.clone() {
                let part = row * wide + columns.start..row * wide + columns.end;
                into[part.clone()].copy_from_slice(&self.pictures[picture][part]);
            }
        };
        for (metric, rows, begin, digits) in &self.places {
            let said = said(known, *metric, self.look.wanted.fahrenheit);
            let count = said.bytes().filter(u8::is_ascii_digit).count().min(DIGITS);
            if count == 0 {
                copy(UNKNOWN, rows, *begin..wide.min(begin + ((VALUE * self.look.scale).round() as usize)));
            }
            for (letter, place) in said.bytes().filter(u8::is_ascii_digit).zip(DIGITS - count..) {
                copy(usize::from(letter - b'0'), rows, digits[place]..digits[place + 1]);
            }
        }
    }
}

/// `hover` and `press` are from 0 to 1.
#[allow(clippy::too_many_arguments)]
pub fn draw(on: &Canvas, size: (f32, f32), upright: bool, levels: &Levels, wanted: &Readout, palette: &Palette, words: &dyn Fn(Metric) -> Short, hover: f32, press: f32) {
    let (wide, high) = size;
    let middle = (wide / 2.0, high / 2.0);
    // As the buttons next to it: a light ground when the pointer comes, and smaller while it is pressed.
    let ground = (space::XS, space::XS, wide - 2.0 * space::XS, high - 2.0 * space::XS);
    if hover > 0.0 {
        on.fill(ground, radius::CONTROL, palette.card_hover.at(hover * (1.0 - 0.3 * press)));
        on.edge(ground, radius::CONTROL, palette.edge.at(hover));
    }
    on.moved(1.0, 1.0 - (1.0 - lite_style::motion::PRESSED) * press, middle, (0.0, 0.0), || {
        for cell in lay(size, upright, wanted) {
            on.sign(cell.sign, SIGN, (cell.x, cell.top, SIGN, ROW), palette.muted);
            if !upright {
                on.text(cell.name, left(letters::TINY), (cell.x + SIGN + space::XS, cell.top, NAME, ROW), palette.muted);
            }
            on.number(&words(cell.metric), right(letters::READING), cell.value(), palette.value(levels.of(cell.metric)));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_wanted_takes_room() {
        let all = Readout::default();
        let two = Readout { memory: false, heat: false, ..Readout::default() };
        assert!(long(&two, false) < long(&all, false) * 0.6);
        assert_eq!(long(&all, true), 4.0 * ROW + 16.0);
    }

    /// Pictures without a canvas: every pixel is the number of the picture it comes from.
    fn sheet(wanted: Readout, digits: [usize; 4]) -> Sheet {
        let look = Look { size: (60, 34), scale: 1.0, upright: true, wanted, palette: Palette::new(false, [0; 3], true), levels: Levels::default() };
        let pictures = (0..PICTURES as u32).map(|picture| vec![picture; 60 * 34]).collect();
        Sheet { look, pictures, places: vec![(Metric::Processor, 0..17, 10, digits), (Metric::Heat, 17..34, 10, digits)] }
    }

    #[test]
    fn every_digit_comes_to_its_place() {
        let (sheet, mut into) = (sheet(Readout::default(), [12, 19, 26, 33]), vec![0; 60 * 34]);
        let mut known = Known { number: 1, ..Known::default() };
        known.processor.push(47.0);
        sheet.show(&known, &mut into);
        let none = NONE as u32;
        assert_eq!([into[5], into[12], into[19], into[25], into[26], into[32], into[33]], [none, none, 4, 4, 7, 7, none], "47 has no hundreds");
        let below = 20 * 60;
        assert_eq!([into[below + 5], into[below + 10], into[below + 39], into[below + 45]], [none, UNKNOWN as u32, UNKNOWN as u32, none], "nobody knows how warm it is");
        known.processor.push(100.0);
        sheet.show(&known, &mut into);
        assert_eq!([into[12], into[19], into[26]], [1, 0, 0]);
    }

    #[test]
    fn nothing_is_drawn_again_unless_a_digit_changes() {
        let (mut known, wanted) = (Known { number: 1, has_heat: true, ..Known::default() }, Readout::default());
        known.processor.push(12.2);
        let before = state(&known, &wanted);
        known.processor.push(12.4);
        assert_eq!(state(&known, &wanted), before);
        known.processor.push(12.6);
        assert_ne!(state(&known, &wanted), before);
        assert_eq!(&*said(&known, Metric::Processor, false), "13%");
        assert_eq!(&*heat(41.7, true), "107°");
    }
}
