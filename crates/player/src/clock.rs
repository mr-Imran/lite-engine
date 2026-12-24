//! When a picture is due.

use std::time::{Duration, Instant};

/// Time inside the video, which may run faster or slower than ours and can stand still.
#[derive(Debug)]
pub(crate) struct Clock {
    /// This moment of the video belongs to that moment of ours.
    video: f64,
    ours: Instant,
    speed: f64,
}

/// Later than this and the clock waits for the video instead of rushing through it.
const PATIENCE: f64 = 0.25;

impl Clock {
    pub(crate) fn new(now: Instant, speed: f64) -> Self {
        Self { video: 0.0, ours: now, speed }
    }

    pub(crate) fn at(&self, now: Instant) -> f64 {
        self.video + now.saturating_duration_since(self.ours).as_secs_f64() * self.speed
    }

    pub(crate) fn set(&mut self, video: f64, now: Instant) {
        (self.video, self.ours) = (video, now);
    }

    pub(crate) fn set_speed(&mut self, speed: f64, now: Instant) {
        self.set(self.at(now), now);
        self.speed = speed;
    }

    /// How long until this moment of the video.
    pub(crate) fn until(&mut self, video: f64, now: Instant) -> Duration {
        let early = (video - self.at(now)) / self.speed;
        if early < -PATIENCE {
            self.set(video, now);
        }
        Duration::from_secs_f64(early.max(0.0))
    }
}

/// Leaves pictures out so that no more than so many are shown in a second.
#[derive(Debug, Default)]
pub(crate) struct Limit {
    next: f64,
}

impl Limit {
    /// `at` is when a picture is due, in seconds of real time.
    pub(crate) fn shows(&mut self, at: f64, per_second: Option<f64>) -> bool {
        let Some(gap) = per_second.map(|count| 1.0 / count) else {
            return true;
        };
        // Far from what was expected: the video has begun again, or stood still.
        if (at - self.next).abs() > 2.0 * gap {
            self.next = at;
        }
        // A little early is on time: 29.97 pictures are not more than 30.
        let shows = at + gap * 0.1 >= self.next;
        if shows {
            self.next += gap;
        }
        shows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_due_at_its_time_and_at_any_speed() {
        let start = Instant::now();
        let mut clock = Clock::new(start, 1.0);
        assert_eq!(clock.until(2.0, start), Duration::from_secs(2));
        let later = start + Duration::from_secs(1);
        clock.set_speed(2.0, later);
        assert!((clock.at(later) - 1.0).abs() < 1e-9);
        assert_eq!(clock.until(2.0, later), Duration::from_millis(500));
    }

    #[test]
    fn a_long_delay_is_not_made_up_for() {
        let start = Instant::now();
        let mut clock = Clock::new(start, 1.0);
        let late = start + Duration::from_millis(100);
        assert_eq!(clock.until(0.03, late), Duration::ZERO);
        assert!((clock.at(late) - 0.1).abs() < 1e-9, "a short one is");
        let later = start + Duration::from_secs(5);
        assert_eq!(clock.until(0.2, later), Duration::ZERO);
        assert!((clock.at(later) - 0.2).abs() < 1e-9);
    }

    #[test]
    fn no_more_pictures_than_wanted() {
        let shown = |rate: f64, most: Option<f64>| {
            let mut limit = Limit::default();
            (0..(rate * 10.0) as u32).filter(|index| limit.shows(100.0 + f64::from(*index) / rate, most)).count()
        };
        assert_eq!(shown(60.0, None), 600);
        assert_eq!(shown(60.0, Some(30.0)), 300);
        assert_eq!(shown(29.97, Some(30.0)), 299);
        assert!((238..=242).contains(&shown(60.0, Some(24.0))));
        assert_eq!(shown(24.0, Some(60.0)), 240);
    }

    #[test]
    fn a_limit_goes_on_after_the_video_starts_again() {
        let mut limit = Limit::default();
        assert!(limit.shows(50.0, Some(30.0)));
        assert!(limit.shows(0.0, Some(30.0)));
        assert!(!limit.shows(0.01, Some(30.0)));
    }
}
