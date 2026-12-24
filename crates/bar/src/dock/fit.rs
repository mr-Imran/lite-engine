//! Geometry and memory of the dock: how icons grow around the pointer, how everything fits on the
//! screen, and which programs the user keeps in it. Nothing here touches Windows.

use serde::{Deserialize, Serialize};

pub const ICONS: std::ops::RangeInclusive<u16> = 24..=64;
/// Size of the icon under the pointer, in percent of the others.
pub const ZOOM: std::ops::RangeInclusive<u16> = 100..=220;

/// A cell is this much wider than the icon in it.
pub const CELL: f32 = 1.24;
/// Height of the shelf, in icons, and the part of it below the icons, where the dots are.
pub const SHELF: f32 = 1.36;
pub const FOOT: f32 = 0.21;
/// How far the wave reaches to each side, in icons.
const REACH: f32 = 3.2;

/// Stretches the dock around the pointer. A cell grows by the average of the wave over it, so the
/// point under the pointer never moves and neighbours always touch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wave {
    pub pointer: f32,
    /// 0 is flat; 1 doubles the size right at the pointer.
    pub gain: f32,
    pub reach: f32,
}

impl Wave {
    /// `strength` goes from 0 while the pointer is away to 1.
    pub fn new(pointer: f32, icon: f32, big: f32, strength: f32) -> Self {
        let gain = (big / icon.max(1.0) - 1.0).max(0.0) * strength.clamp(0.0, 1.0);
        Self { pointer, gain, reach: (icon * REACH).max(1.0) }
    }

    /// Where a point of the resting dock is now: the integral of `1 + gain * cos²`.
    pub fn at(&self, x: f32) -> f32 {
        use std::f32::consts::PI;
        let away = (x - self.pointer).clamp(-self.reach, self.reach);
        x + self.gain * (away / 2.0 + self.reach / (2.0 * PI) * (PI * away / self.reach).sin())
    }

    /// The most that the wave moves anything to one side.
    pub fn stretch(&self) -> f32 {
        self.gain * self.reach / 2.0
    }
}

/// Left and right edge of every cell of the resting dock.
pub fn cells(widths: &[f32], centre: f32) -> Vec<(f32, f32)> {
    let mut left = centre - widths.iter().sum::<f32>() / 2.0;
    widths
        .iter()
        .map(|wide| {
            let cell = (left, left + wide);
            left = cell.1;
            cell
        })
        .collect()
}

/// Icon size and centre for `units` cells between `left` and `right`, as near to `wanted` and
/// `centre` as possible. `big` is the size of the icon under the pointer.
pub fn fit(units: f32, wanted: f32, big: f32, centre: f32, left: f32, right: f32) -> (f32, f32) {
    let half = |icon: f32| {
        units * icon * CELL / 2.0 + icon * (SHELF - 1.0) / 2.0 + Wave::new(0.0, icon, big, 1.0).stretch()
    };
    let room = (right - left).max(0.0) / 2.0;
    let mut icon = wanted;
    while icon > 12.0 && half(icon) > room {
        icon -= 0.5;
    }
    let half = half(icon).min(room);
    (icon, centre.clamp(left + half, right - half))
}

/// A program the user put into the dock that Windows does not have on its taskbar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    pub id: String,
    pub name: String,
    /// What to open: a file, or a name in the list of programs.
    pub open: String,
}

/// What the user changed about the dock. The programs pinned to the Windows taskbar are in it
/// anyway and are not repeated here.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    pub kept: Vec<Kept>,
    /// Pinned in Windows, but not wanted in the dock.
    pub removed: Vec<String>,
    /// The order after something was dragged.
    pub order: Vec<String>,
}

const MOST: usize = 128;
const LONGEST: usize = 1024;

impl Choice {
    /// Puts `ids`, which come in the order of Windows, into the order of the user. What the user
    /// never moved stays behind its neighbour.
    pub fn sort(&self, ids: &[String]) -> Vec<String> {
        let mut sorted: Vec<String> = self.order.iter().filter(|id| ids.contains(id)).cloned().collect();
        for (index, id) in ids.iter().enumerate() {
            if !sorted.contains(id) {
                let before = ids[..index].iter().rev().find_map(|other| sorted.iter().position(|known| known == other));
                sorted.insert(before.map_or(0, |at| at + 1), id.clone());
            }
        }
        sorted
    }

    pub fn keep(&mut self, program: Kept, pinned_in_windows: bool) {
        self.removed.retain(|id| *id != program.id);
        if !pinned_in_windows && !self.kept.iter().any(|kept| kept.id == program.id) && self.kept.len() < MOST {
            self.kept.push(program);
        }
    }

    pub fn remove(&mut self, id: &str, pinned_in_windows: bool) {
        self.kept.retain(|kept| kept.id != id);
        if pinned_in_windows && !self.removed.iter().any(|known| known == id) && self.removed.len() < MOST {
            self.removed.push(id.into());
        }
    }

    pub fn text(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// What was written down. Entries that cannot be right are left out.
    pub fn parse(text: &str) -> Option<Self> {
        let mut choice: Self = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
        let fine = |text: &String| !text.is_empty() && text.len() <= LONGEST && !text.contains('\0');
        choice.kept.retain(|kept| fine(&kept.id) && fine(&kept.name) && fine(&kept.open));
        choice.kept.truncate(MOST);
        for list in [&mut choice.removed, &mut choice.order] {
            list.retain(fine);
            list.truncate(MOST * 4);
        }
        Some(choice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_under_the_pointer_stays_there_while_it_grows() {
        let widths = vec![40.0f32; 20];
        let resting = cells(&widths, 960.0);
        assert_eq!((resting[0].0, resting[19].1), (560.0, 1360.0));
        for step in 0..=400 {
            let pointer = 560.0 + step as f32 * 2.0;
            for strength in [0.0, 0.3, 1.0] {
                let wave = Wave::new(pointer, 32.0, 64.0, strength);
                assert!((wave.at(pointer) - pointer).abs() < 0.001);
                let mut last = f32::MIN;
                for (index, (left, right)) in resting.iter().enumerate() {
                    let (from, to) = (wave.at(*left), wave.at(*right));
                    assert!(from >= last - 0.001, "cells never overlap");
                    last = to;
                    let grown = (to - from) / 40.0;
                    assert!((0.999..=1.0 + strength + 0.001).contains(&grown), "{index}: {grown}");
                    if *left <= pointer && pointer <= *right {
                        assert!(from <= pointer + 0.001 && pointer <= to + 0.001);
                        if strength == 1.0 {
                            assert!(grown > 1.75, "the one under the pointer is big: {grown}");
                        }
                    }
                }
                // Nothing leaves the space that is kept free for it.
                assert!(560.0 - wave.at(560.0) <= wave.stretch() + 0.001);
                assert!(wave.at(1360.0) - 1360.0 <= wave.stretch() + 0.001);
            }
        }
    }

    #[test]
    fn neighbours_grow_less_the_further_away_they_are() {
        let wave = Wave::new(100.0, 32.0, 64.0, 1.0);
        let size = |from: f32| (wave.at(from + 40.0) - wave.at(from)) / 40.0;
        let sizes: Vec<f32> = (0..5).map(|index| size(80.0 + index as f32 * 40.0)).collect();
        assert!(sizes.windows(2).all(|pair| pair[0] >= pair[1]), "{sizes:?}");
        assert!((sizes[4] - 1.0).abs() < 0.001, "far away nothing changes");
    }

    #[test]
    fn a_full_dock_moves_aside_and_then_shrinks() {
        // Room on both sides: as asked, in the middle.
        assert_eq!(fit(12.0, 40.0, 72.0, 960.0, 8.0, 1660.0), (40.0, 960.0));
        // The clock is in the way: same size, further left.
        let (icon, centre) = fit(26.0, 40.0, 72.0, 960.0, 8.0, 1660.0);
        assert!(icon == 40.0 && centre < 960.0);
        // Too many: smaller, and still inside.
        for units in [36.0, 45.0, 60.0] {
            let (icon, centre) = fit(units, 40.0, 72.0, 960.0, 8.0, 1660.0);
            assert!((12.0..40.0).contains(&icon));
            let half = units * icon * CELL / 2.0;
            assert!(centre - half >= 8.0 && centre + half <= 1660.0, "{units}");
        }
        // Even without any sensible room there is an answer.
        assert!(fit(500.0, 40.0, 72.0, 960.0, 8.0, 100.0).0 >= 12.0);
    }

    #[test]
    fn the_order_of_the_user_survives_new_pins() {
        let ids = |text: &str| text.split_whitespace().map(String::from).collect::<Vec<_>>();
        let mut choice = Choice::default();
        assert_eq!(choice.sort(&ids("a b c")), ids("a b c"));
        choice.order = ids("c gone a b");
        assert_eq!(choice.sort(&ids("a b c")), ids("c a b"));
        // A new one appears behind the one it follows in Windows, or in front.
        assert_eq!(choice.sort(&ids("a x b c")), ids("c a x b"));
        assert_eq!(choice.sort(&ids("x a b c")), ids("x c a b"));
    }

    #[test]
    fn keeping_and_removing_are_remembered() {
        let program = Kept { id: "tool".into(), name: "Tool".into(), open: r"C:\tool.exe".into() };
        let mut choice = Choice::default();
        choice.keep(program.clone(), false);
        choice.keep(program.clone(), false);
        choice.remove("pinned", true);
        choice.order = vec!["tool".into(), "pinned".into()];
        assert_eq!((choice.kept.len(), choice.removed.len()), (1, 1));
        assert_eq!(Choice::parse(&choice.text()).unwrap(), choice);

        choice.keep(Kept { id: "pinned".into(), ..program }, true);
        choice.remove("tool", false);
        assert!(choice.kept.is_empty() && choice.removed.is_empty());

        assert_eq!(Choice::parse("{}"), Some(Choice::default()));
        assert_eq!(Choice::parse(r#"{"order":"tool"}"#), None);
        let odd = r#"{"kept":[{"id":"","name":"No id","open":"x"},{"id":"a","name":"A","open":"a.exe"}]}"#;
        assert_eq!(Choice::parse(odd).unwrap().kept.len(), 1);
    }
}
