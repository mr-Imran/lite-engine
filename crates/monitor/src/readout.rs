//! How the numbers on the taskbar look: two rows of two, each with its sign, its name and its value.

use crate::feed::Known;
use lite_core::settings::Readout;
use lite_draw::{left, right, sign, Canvas, Short};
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

/// `hover` and `press` are from 0 to 1.
pub fn draw(on: &Canvas, size: (f32, f32), upright: bool, known: &Known, wanted: &Readout, palette: &Palette, hover: f32, press: f32) {
    let (wide, high) = size;
    let middle = (wide / 2.0, high / 2.0);
    // As the buttons next to it: a light ground when the pointer comes, and smaller while it is pressed.
    let ground = (space::XS, space::XS, wide - 2.0 * space::XS, high - 2.0 * space::XS);
    if hover > 0.0 {
        on.fill(ground, radius::CONTROL, palette.card_hover.at(hover * (1.0 - 0.3 * press)));
        on.edge(ground, radius::CONTROL, palette.edge.at(hover));
    }
    on.moved(1.0, 1.0 - (1.0 - lite_style::motion::PRESSED) * press, middle, (0.0, 0.0), || {
        let count = cells(wanted).count();
        for (index, (metric, sign, name)) in cells(wanted).enumerate() {
            let (column, row, rows) = if upright { (0, index, count) } else { (index / 2, index % 2, 2.min(count)) };
            let top = middle.1 + (row as f32 - rows as f32 / 2.0) * ROW;
            let room = if upright { SIGN + space::XS + VALUE } else { CELL };
            let x = if upright { (wide - room) / 2.0 } else { space::S + space::XS + column as f32 * (CELL + space::M) };
            on.sign(sign, SIGN, (x, top, SIGN, ROW), palette.muted);
            if !upright {
                on.text(name, left(letters::TINY), (x + SIGN + space::XS, top, NAME, ROW), palette.muted);
            }
            let ink = palette.value(known.levels.of(metric));
            on.number(&said(known, metric, wanted.fahrenheit), right(letters::READING), (x + room - VALUE, top, VALUE, ROW), ink);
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
