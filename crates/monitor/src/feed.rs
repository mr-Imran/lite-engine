//! What was measured in the last minute. Everything has its place from the beginning, so nothing is
//! taken from memory while it goes on.

use lite_sources::machine::{Drives, Heat};
use lite_sources::{octets, Loads};
use lite_style::tokens::{Level, Metric};
use std::time::Instant;

/// So many seconds are kept: a minute, and what a graph needs outside of its edges.
pub const PAST: usize = 64;

/// The last values, the oldest is forgotten first.
#[derive(Clone, Copy, Debug)]
pub struct Ring {
    values: [f32; PAST],
    next: usize,
    count: usize,
}

impl Default for Ring {
    fn default() -> Self {
        Self { values: [0.0; PAST], next: 0, count: 0 }
    }
}

impl Ring {
    pub fn push(&mut self, value: f32) {
        self.values[self.next] = value;
        self.next = (self.next + 1) % PAST;
        self.count = (self.count + 1).min(PAST);
    }

    /// How many of them were measured.
    pub fn count(&self) -> usize {
        self.count
    }

    pub fn last(&self) -> f32 {
        if self.count == 0 { 0.0 } else { self.values[(self.next + PAST - 1) % PAST] }
    }

    /// From the oldest to the newest. What was not measured yet is 0.
    pub fn iter(&self) -> impl Iterator<Item = f32> + '_ {
        (0..PAST).map(|index| self.values[(self.next + index) % PAST])
    }

    pub fn top(&self) -> f32 {
        self.values.iter().copied().fold(0.0, f32::max)
    }
}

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

/// Where a value becomes a warning, and where it is critical. The network has no such values, and a
/// graphics chip is meant to be busy.
fn limits(metric: Metric) -> Option<(f32, f32)> {
    match metric {
        Metric::Processor | Metric::Memory => Some((85.0, 95.0)),
        Metric::Disk => Some((90.0, 98.0)),
        Metric::Heat => Some((80.0, 90.0)),
        Metric::Graphics | Metric::Network => None,
    }
}

/// It has to fall this far below a limit again before the warning ends. Otherwise it would flicker.
const BACK: f32 = 4.0;

pub fn level(metric: Metric, value: f32, before: Level) -> Level {
    let Some((warning, critical)) = limits(metric) else {
        return Level::Fine;
    };
    let from = |limit: f32, own: Level| if before >= own { limit - BACK } else { limit };
    match value {
        _ if value >= from(critical, Level::Critical) => Level::Critical,
        _ if value >= from(warning, Level::Warning) => Level::Warning,
        _ => Level::Fine,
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
            processor: level(Metric::Processor, processor, before.processor),
            memory: level(Metric::Memory, memory, before.memory),
            disk: level(Metric::Disk, work.busy, before.disk),
            heat: level(Metric::Heat, heat.unwrap_or(0.0), before.heat),
        };
        known.number += 1;
        known.at = Some(at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_oldest_values_are_forgotten_first() {
        let mut ring = Ring::default();
        assert_eq!(ring.last(), 0.0);
        (1..=PAST + 3).for_each(|value| ring.push(value as f32));
        let all: Vec<f32> = ring.iter().collect();
        assert_eq!((all.len(), all[0], all[PAST - 1]), (PAST, 4.0, (PAST + 3) as f32));
        assert_eq!((ring.last(), ring.top()), ((PAST + 3) as f32, (PAST + 3) as f32));
    }

    #[test]
    fn a_warning_does_not_flicker() {
        let mut now = Level::Fine;
        let mut seen = Vec::new();
        for value in [80.0, 86.0, 84.0, 86.0, 82.0, 80.0, 84.0, 96.0, 92.0, 90.0, 10.0] {
            now = level(Metric::Processor, value, now);
            seen.push(now);
        }
        use Level::{Critical, Fine, Warning};
        assert_eq!(seen, [Fine, Warning, Warning, Warning, Warning, Fine, Fine, Critical, Critical, Warning, Fine]);
        assert_eq!(level(Metric::Graphics, 100.0, Fine), Fine, "a busy graphics chip is nothing to worry about");
    }

    #[test]
    fn the_first_look_has_a_value_for_everything() {
        let mut feed = Feed::default();
        std::thread::sleep(std::time::Duration::from_millis(30));
        feed.look();
        assert_eq!(feed.known.number, 1);
        assert!(feed.known.memory.last() > 1.0);
    }
}
