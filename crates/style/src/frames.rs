//! Watches how much is drawn, for looking at the program from the inside.

/// The time that the last frames took, and how many there were in the last second.
#[derive(Clone, Debug)]
pub struct Watch {
    /// When each was drawn, and how long it took, both in seconds.
    frames: [(f64, f32); 256],
    next: usize,
    /// Whether the user looks at it.
    pub shown: bool,
}

impl Default for Watch {
    fn default() -> Self {
        Self { frames: [(f64::MIN, 0.0); 256], next: 0, shown: false }
    }
}

impl Watch {
    pub fn frame(&mut self, at: f64, took: f32) {
        self.frames[self.next] = (at, took);
        self.next = (self.next + 1) % self.frames.len();
    }

    pub fn in_last_second(&self, now: f64) -> usize {
        self.frames.iter().filter(|(at, _)| now - at < 1.0).count()
    }

    /// The last one and the longest one of the last second, in milliseconds.
    pub fn took(&self, now: f64) -> (f32, f32) {
        let last = self.frames[(self.next + self.frames.len() - 1) % self.frames.len()].1;
        let longest = self.frames.iter().filter(|(at, _)| now - at < 1.0).map(|frame| frame.1).fold(0.0, f32::max);
        (last * 1e3, longest * 1e3)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_last_second_counts() {
        let mut watch = Watch::default();
        assert_eq!(watch.in_last_second(5.0), 0);
        (0..120).for_each(|index| watch.frame(f64::from(index) / 60.0, 0.002));
        watch.frame(2.0, 0.004);
        assert_eq!(watch.in_last_second(2.0), 60);
        let (last, longest) = watch.took(2.0);
        assert!((last - 4.0).abs() < 1e-3 && (longest - 4.0).abs() < 1e-3);
    }
}
