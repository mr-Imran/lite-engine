//! What a widget remembers from one picture to the next: numbers on their way to a new value, digits
//! that make room for others, rings, colours and graphs.

use lite_draw::{Canvas, Graph, Short, Spot, Type};
use lite_sources::Cover;
use lite_style::motion::{stagger, Blend, Pace, Spring, Timeline, Tween, COUNT, STATE, SWAP, SWEEP, TICK, TINT};
use lite_style::tokens::{Colour, Level, Metric, Palette};
use std::sync::Arc;

/// So many numbers, colours and digits a widget has at most.
const MOST: usize = 6;

#[derive(Clone, Copy)]
struct Digit {
    now: char,
    before: char,
    by: Tween,
}

#[derive(Default)]
pub struct Life {
    pub line: Timeline,
    /// A number is on its way. It does not need as many pictures as something that moves.
    pub(crate) counts: bool,
    numbers: [Option<Tween>; MOST],
    levels: [Level; MOST],
    inks: [Option<Blend>; MOST],
    pulses: [Option<Tween>; MOST],
    digits: [Option<Digit>; MOST],
    hand: Option<Spring>,
    pub(crate) graphs: [Graph; 2],
    /// The picture of a song, the one before, and how far it is from one to the other.
    covers: (Option<Arc<Cover>>, Option<Arc<Cover>>, Option<Tween>),
    tint: Option<Blend>,
    plays: Option<Tween>,
}

impl Life {
    /// For a picture that is only looked at once: everything is where it is to be.
    pub fn still() -> Self {
        let mut life = Self::default();
        life.line.moves = false;
        life
    }

    /// Begins a picture so many seconds after the one before.
    pub fn frame(&mut self, past: f64) {
        // Nothing went on while nothing was painted.
        let went_on = self.line.running() > 0 || self.counts;
        self.line.frame(if went_on { past } else { 0.0 });
        self.counts = false;
    }

    fn count(&mut self, index: usize, to: f32, first: f32, wait: f32, pace: Pace) -> f32 {
        let line = &mut self.line;
        let fresh = self.numbers[index].is_none();
        let number = self.numbers[index].get_or_insert(Tween::at(if line.moves { first } else { to }));
        // A change that nobody can read is not worth a movement.
        if number.aim().round() != to.round() || fresh {
            number.go_later(to, if fresh { pace } else { COUNT }, wait, line);
        }
        if fresh || pace == SWEEP && line.now() < f64::from(SWEEP.seconds + wait) {
            return number.get(line);
        }
        self.counts |= !number.is_done(line);
        number.peek(line)
    }

    /// A number in percent goes to its next value.
    pub(crate) fn number(&mut self, index: usize, to: f32) -> f32 {
        self.count(index, to, to, 0.0, COUNT)
    }

    /// The same for a ring. The first time, it is filled from the beginning.
    pub(crate) fn sweep(&mut self, index: usize, to: f32) -> f32 {
        self.count(index, to, 0.0, stagger(index), SWEEP)
    }

    /// The colours of a value and its graph, and how strong the light behind it is: when it becomes a
    /// warning, it lights up softly, once.
    pub(crate) fn state(&mut self, index: usize, metric: Metric, value: f32, palette: &Palette) -> (Colour, Colour, f32) {
        let before = self.levels[index];
        let level = Level::of(metric, value, before);
        self.levels[index] = level;
        // From 0 as usual to 1 in the colour of the warning, so both colours need only one movement.
        let line = &mut self.line;
        let ink = self.inks[index].get_or_insert(Blend::at(palette.value(level)));
        ink.go(palette.value(level), STATE, line);
        let ink = ink.get(line);
        let pulse = self.pulses[index].get_or_insert(Tween::at(0.0));
        if level > before && line.moves {
            pulse.jump(1.0);
            pulse.go(0.0, STATE, line);
        }
        let light = pulse.get(line);
        (ink, if level == Level::Fine { palette.metric(metric) } else { ink }, (light * std::f32::consts::PI).sin())
    }

    /// Writes the time. A digit that changes makes room upwards for the next one.
    pub(crate) fn digits(&mut self, on: &Canvas, first: usize, text: &str, how: Type, spot: Spot, mut write: impl FnMut(&str, Spot, f32)) {
        let mut x = match how.2 {
            lite_draw::Side::Left => spot.0,
            lite_draw::Side::Middle => spot.0 + (spot.2 - on.number_wide(text, how)) / 2.0,
            lite_draw::Side::Right => spot.0 + spot.2 - on.number_wide(text, how),
        };
        for (letter, place) in text.chars().zip(first..MOST) {
            let line = &mut self.line;
            let digit = self.digits[place].get_or_insert(Digit { now: letter, before: letter, by: Tween::at(1.0) });
            if digit.now != letter {
                *digit = Digit { now: letter, before: digit.now, by: Tween::at(0.0) };
                digit.by.go(1.0, SWAP, line);
            }
            let by = digit.by.get(line).clamp(0.0, 1.0);
            let written = |letter: char| Short::of(format_args!("{letter}"));
            let far = if line.moves { how.0 * 0.28 } else { 0.0 };
            let wide = on.number_wide(&written(letter), how);
            if by < 1.0 {
                write(&written(digit.before), (x, spot.1 - far * by, wide, spot.3), 1.0 - by);
            }
            write(&written(letter), (x, spot.1 + far * (1.0 - by), wide, spot.3), by);
            x += wide;
        }
    }

    /// Where the second hand is, in seconds of this hour. It goes a little too far with each tick.
    pub(crate) fn hand(&mut self, seconds: f32) -> f32 {
        let hand = self.hand.get_or_insert(Spring::at(seconds).with(TICK));
        let by = seconds - hand.aim();
        if by != 0.0 && by != 1.0 {
            // A new hour begins, or the widget was not seen for a while.
            hand.jump(seconds - 1.0);
        }
        hand.go(seconds, &self.line);
        hand.get(0.02, &mut self.line)
    }

    /// The picture that goes, the one that comes, and how far that is.
    pub(crate) fn covers(&mut self, cover: Option<&Arc<Cover>>) -> (Option<Arc<Cover>>, Option<Arc<Cover>>, f32) {
        let number = |cover: Option<&Arc<Cover>>| cover.map(|cover| cover.number);
        let (now, before, by) = &mut self.covers;
        let first = by.is_none();
        let by = by.get_or_insert(Tween::at(1.0));
        if number(now.as_ref()) != number(cover) {
            (*before, *now) = (now.take(), cover.cloned());
            if !first {
                *by = Tween::at(0.0);
                by.go(1.0, TINT, &self.line);
            }
        }
        let by = by.get(&mut self.line);
        if by >= 1.0 {
            *before = None;
        }
        (before.clone(), now.clone(), by)
    }

    /// The colour behind a song follows its picture.
    pub(crate) fn tint(&mut self, to: Colour) -> Colour {
        let tint = self.tint.get_or_insert(Blend::at(to));
        tint.go(to, TINT, &self.line);
        tint.get(&mut self.line)
    }

    /// From 0 for a song that waits to 1 for one that plays.
    pub(crate) fn plays(&mut self, plays: bool) -> f32 {
        let to = f32::from(u8::from(plays));
        let by = self.plays.get_or_insert(Tween::at(to));
        by.go(to, SWAP, &self.line);
        by.get(&mut self.line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Paints until nothing moves any more, and says how many pictures that took.
    fn rest(life: &mut Life, mut paint: impl FnMut(&mut Life)) -> usize {
        for count in 1..2000 {
            life.frame(0.01);
            paint(life);
            if life.line.running() == 0 && !life.counts {
                return count;
            }
        }
        panic!("it never comes to rest");
    }

    #[test]
    fn a_ring_is_filled_once_and_then_only_goes_to_its_next_value() {
        let mut life = Life::default();
        life.frame(0.0);
        assert_eq!(life.sweep(0, 60.0), 0.0);
        assert!((55..75).contains(&rest(&mut life, |life| _ = life.sweep(0, 60.0))));
        assert!((25..40).contains(&rest(&mut life, |life| assert!(life.sweep(0, 80.0) >= 60.0))));
        assert_eq!(rest(&mut life, |life| _ = life.sweep(0, 80.2)), 1, "nobody could read that change");
        assert_eq!(Life::still().sweep(0, 60.0), 60.0);
    }

    #[test]
    fn the_second_hand_ticks_past_its_place_and_comes_back() {
        let mut life = Life::default();
        life.frame(0.0);
        assert_eq!(life.hand(3598.0), 3598.0);
        let mut most = 0.0f32;
        rest(&mut life, |life| most = most.max(life.hand(3599.0)));
        assert!((3599.05..3599.3).contains(&most), "{most}");
        // Over the hour it goes on in the same direction.
        life.frame(0.01);
        assert!((-1.0..0.0).contains(&life.hand(0.0)));
        rest(&mut life, |life| _ = life.hand(0.0));
    }

    #[test]
    fn a_warning_lights_up_once() {
        let palette = Palette::new(false, [0, 120, 212], true);
        let mut life = Life::default();
        life.frame(0.0);
        assert_eq!(life.state(0, Metric::Processor, 50.0, &palette), (palette.text, palette.metric(Metric::Processor), 0.0));
        let mut most = 0.0f32;
        let took = rest(&mut life, |life| most = most.max(life.state(0, Metric::Processor, 97.0, &palette).2));
        assert!(most > 0.9 && (35..50).contains(&took), "{most} in {took}");
        assert_eq!(life.state(0, Metric::Processor, 97.0, &palette).0, palette.critical);
        assert_eq!(rest(&mut life, |life| _ = life.state(0, Metric::Processor, 98.0, &palette)), 1, "and never again");
    }

    #[test]
    fn the_first_picture_of_a_song_is_there_at_once_and_the_next_one_fades_in() {
        let cover = |number| Arc::new(Cover { number, size: (1, 1), pixels: vec![0; 4] });
        let mut life = Life::default();
        life.frame(0.0);
        assert_eq!(life.covers(Some(&cover(1))).2, 1.0);
        life.frame(0.0);
        let (before, now, by) = life.covers(Some(&cover(2)));
        assert_eq!((before.unwrap().number, now.unwrap().number, by), (1, 2, 0.0));
        rest(&mut life, |life| _ = life.covers(Some(&cover(2))));
        assert!(life.covers(Some(&cover(2))).0.is_none(), "the old one is let go");
    }
}
