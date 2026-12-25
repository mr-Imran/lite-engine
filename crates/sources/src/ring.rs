//! The last minute of something that is measured once in a second.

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
}
