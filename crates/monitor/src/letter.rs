//! What the numbers on the taskbar tell the panel once in a second. The panel is a program of its own,
//! so everything has to go from one to the other as plain numbers.

use crate::feed::{Known, Levels};
use lite_bar::seat::Seat;
use lite_bar::Edge;
use lite_sources::{Ring, PAST};
use lite_style::tokens::Level;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::RECT;

/// Changes when the order of the numbers does. An older panel must not misread a newer service.
const KIND: u32 = 0x4C_45_00_01;
const EDGES: [Edge; 4] = [Edge::Left, Edge::Top, Edge::Right, Edge::Bottom];
const LEVELS: [Level; 3] = [Level::Fine, Level::Warning, Level::Critical];

#[derive(Clone, Copy, Debug)]
pub struct Letter {
    pub known: Known,
    /// Where the numbers are, so that the panel can open beside them.
    pub seat: Seat,
    pub fahrenheit: bool,
}

fn rings(known: &mut Known) -> [&mut Ring; 9] {
    let Known { processor, memory, graphics, disk, read, write, down, up, heat, .. } = known;
    [processor, memory, graphics, disk, read, write, down, up, heat]
}

fn levels(levels: &mut Levels) -> [&mut Level; 4] {
    let Levels { processor, memory, disk, heat } = levels;
    [processor, memory, disk, heat]
}

fn sides(area: &mut RECT) -> [&mut i32; 4] {
    let RECT { left, top, right, bottom } = area;
    [left, top, right, bottom]
}

impl Letter {
    pub fn write(mut self) -> Vec<u32> {
        let known = &mut self.known;
        let age = known.at.map_or(0.0, |at| at.elapsed().as_secs_f32());
        let mut all = vec![KIND, known.number as u32, age.to_bits(), u32::from(known.has_heat), u32::from(self.fahrenheit), u32::from(self.seat.light), self.seat.scale.to_bits()];
        all.push(EDGES.iter().position(|edge| *edge == self.seat.edge).unwrap_or(3) as u32);
        for area in [&mut self.seat.area, &mut self.seat.screen] {
            all.extend(sides(area).map(|side| *side as u32));
        }
        all.extend(levels(&mut known.levels).map(|level| *level as u32));
        for ring in rings(known) {
            all.push(ring.count() as u32);
            all.extend(ring.iter().map(f32::to_bits));
        }
        all
    }

    pub fn read(all: &[u32]) -> Option<Self> {
        let mut all = all.iter().copied();
        let mut next = || all.next();
        if next()? != KIND {
            return None;
        }
        let mut known = Known { number: u64::from(next()?), ..Known::default() };
        let age = f32::from_bits(next()?).clamp(0.0, 60.0);
        known.at = (known.number > 0).then(|| Instant::now().checked_sub(Duration::from_secs_f32(age))).flatten();
        known.has_heat = next()? == 1;
        let (fahrenheit, light, scale) = (next()? == 1, next()? == 1, f32::from_bits(next()?).clamp(0.5, 8.0));
        let edge = *EDGES.get(next()? as usize)?;
        let mut seat = Seat { bar: 0, area: RECT::default(), screen: RECT::default(), edge, scale, light };
        for area in [&mut seat.area, &mut seat.screen] {
            for side in sides(area) {
                *side = next()? as i32;
            }
        }
        for level in levels(&mut known.levels) {
            *level = *LEVELS.get(next()? as usize)?;
        }
        for ring in rings(&mut known) {
            let count = next()? as usize;
            for index in 0..PAST {
                let value = f32::from_bits(next()?);
                // The first ones are nothing yet, if it was not a whole minute.
                if index + count >= PAST && value.is_finite() {
                    ring.push(value);
                }
            }
        }
        Some(Self { known, seat, fahrenheit })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn letter() -> Letter {
        let mut known = Known { number: 70, at: Some(Instant::now() - Duration::from_millis(400)), has_heat: true, ..Known::default() };
        (0..70).for_each(|value| known.processor.push(value as f32));
        (0..3).for_each(|value| known.up.push(value as f32 * 1e6));
        known.levels.heat = Level::Critical;
        let seat = Seat { bar: 5, area: RECT { left: -300, top: 0, right: -100, bottom: 40 }, screen: RECT { left: -1920, top: 0, right: 0, bottom: 1080 }, edge: Edge::Top, scale: 1.5, light: true };
        Letter { known, seat, fahrenheit: true }
    }

    #[test]
    fn everything_arrives_as_it_was() {
        let (one, two) = (letter(), Letter::read(&letter().write()).unwrap());
        assert_eq!(Seat { bar: 0, ..one.seat }, two.seat);
        assert!(two.fahrenheit && two.known.has_heat && two.known.number == 70 && two.known.levels == one.known.levels);
        let values = |ring: &Ring| (ring.count(), ring.iter().collect::<Vec<f32>>());
        assert_eq!(values(&one.known.processor), values(&two.known.processor));
        assert_eq!(values(&one.known.up), values(&two.known.up));
        let age = two.known.at.unwrap().elapsed().as_secs_f32();
        assert!((0.39..0.6).contains(&age), "{age}");
    }

    #[test]
    fn what_is_not_a_letter_is_not_read() {
        let good = letter().write();
        assert!(Letter::read(&[]).is_none() && Letter::read(&good[1..]).is_none() && Letter::read(&good[..good.len() - 1]).is_none());
        let mut bad = good.clone();
        bad[7] = 9;
        assert!(Letter::read(&bad).is_none(), "there is no such edge");
    }
}
