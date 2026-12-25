//! What was measured in the last minute. Everything has its place from the beginning, so nothing is
//! taken from memory while it goes on.

use lite_sources::machine::{Drives, Heat};
use lite_sources::{octets, Loads, Ring};
use lite_style::tokens::{Level, Metric};
use std::time::Instant;

#[derive(Clone, Copy, Debug, Default)]
pub struct Known {
    /// Counts the measurements. 0 means that there was none yet.
    pub number: u64,
    pub at: Option<Instant>,
    pub processor: Ring,
    pub memory: Ring,
    pub graphics: Ring,
    pub disk: Ring,
    pub read: Ring,
    pub write: Ring,
    pub down: Ring,
    pub up: Ring,
    pub heat: Ring,
    /// Whether any chip says how warm it is.
    pub has_heat: bool,
    pub levels: Levels,
}

impl Known {
    pub fn ring(&self, metric: Metric) -> &Ring {
        match metric {
            Metric::Processor => &self.processor,
            Metric::Memory => &self.memory,
            Metric::Graphics => &self.graphics,
            Metric::Disk => &self.disk,
            Metric::Network => &self.down,
            Metric::Heat => &self.heat,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Levels {
    pub processor: Level,
    pub memory: Level,
    pub disk: Level,
    pub heat: Level,
}

impl Levels {
    pub fn of(&self, metric: Metric) -> Level {
        match metric {
            Metric::Processor => self.processor,
            Metric::Memory => self.memory,
            Metric::Disk => self.disk,
            Metric::Heat => self.heat,
            Metric::Graphics | Metric::Network => Level::Fine,
        }
    }
}

/// Asks everything once in a second.
pub struct Feed {
    loads: Loads,
    drives: Drives,
    heat: Heat,
    net: Option<(u64, u64, Instant)>,
    pub known: Known,
}

impl Default for Feed {
    fn default() -> Self {
        let mut feed = Self { loads: Loads::new(), drives: Drives::default(), heat: Heat::default(), net: None, known: Known::default() };
        // Speeds are the difference between two moments, and this is the first one.
        feed.drives.look();
        feed.traffic(Instant::now());
        feed
    }
}

impl Feed {
    fn traffic(&mut self, at: Instant) -> Option<(f32, f32)> {
        let (down, up) = octets()?;
        let (old_down, old_up, before) = self.net.replace((down, up, at))?;
        let seconds = (at - before).as_secs_f32().max(0.1);
        let speed = |new: u64, old: u64| new.saturating_sub(old) as f32 / seconds;
        Some((speed(down, old_down), speed(up, old_up)))
    }

    pub fn look(&mut self) {
        let at = Instant::now();
        let [processor, memory, graphics] = self.loads.look();
        let work = self.drives.look();
        let heat = self.heat.look(false);
        let (down, up) = self.traffic(at).unwrap_or_default();
        let known = &mut self.known;
        known.processor.push(processor);
        known.memory.push(memory);
        known.graphics.push(graphics);
        known.disk.push(work.busy);
        known.read.push(work.read);
        known.write.push(work.write);
        known.down.push(down);
        known.up.push(up);
        known.heat.push(heat.unwrap_or(0.0));
        known.has_heat = heat.is_some();
        let before = known.levels;
        known.levels = Levels {
            processor: Level::of(Metric::Processor, processor, before.processor),
            memory: Level::of(Metric::Memory, memory, before.memory),
            disk: Level::of(Metric::Disk, work.busy, before.disk),
            heat: Level::of(Metric::Heat, heat.unwrap_or(0.0), before.heat),
        };
        known.number += 1;
        known.at = Some(at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_look_has_a_value_for_everything() {
        let mut feed = Feed::default();
        std::thread::sleep(std::time::Duration::from_millis(30));
        feed.look();
        assert_eq!(feed.known.number, 1);
        assert!(feed.known.memory.last() > 1.0);
    }
}
