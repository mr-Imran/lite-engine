//! Which wallpaper it is now, if it changes by itself: by turns, or with day and night.

use lite_core::rotation::Deck;
use lite_core::settings::{DayNight, Rotation, Settings};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

/// What is remembered until the next start.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Memory {
    pub(crate) paused: bool,
    /// The wallpaper whose turn it is.
    pub(crate) turn: Option<String>,
}

pub(crate) struct Turn {
    rules: Rotation,
    day_night: DayNight,
    deck: Deck,
    since: Instant,
}

impl Turn {
    pub(crate) fn new(settings: &Settings, memory: &mut Memory, seed: u64, now: Instant) -> Self {
        let mut turn = Self {
            rules: settings.rotation.clone(),
            day_night: settings.day_night.clone(),
            deck: Deck::new(&settings.rotation.items, settings.rotation.order, seed),
            since: now,
        };
        if let Some(item) = &memory.turn {
            turn.deck.resume(item);
        }
        if turn.rules.active && (turn.deck.now().is_none() || turn.rules.at_sign_in) {
            turn.deck.forward();
        }
        turn.remember(memory);
        turn
    }

    /// Takes up new settings; the time that has passed already still counts.
    pub(crate) fn change(&mut self, settings: &Settings, memory: &mut Memory, seed: u64) {
        self.day_night = settings.day_night.clone();
        let before = std::mem::replace(&mut self.rules, settings.rotation.clone());
        if (&before.items, before.order) != (&self.rules.items, self.rules.order) {
            self.deck = Deck::new(&self.rules.items, self.rules.order, seed);
            if let Some(item) = &memory.turn {
                self.deck.resume(item);
            }
        }
        if self.rules.active && self.deck.now().is_none() {
            self.deck.forward();
        }
        self.remember(memory);
    }

    fn remember(&self, memory: &mut Memory) {
        if self.rules.active {
            memory.turn = self.deck.now().map(str::to_owned);
        }
    }

    /// The wallpaper that takes the place of what was chosen for the screens.
    pub(crate) fn item(&self, minute: u16) -> Option<&str> {
        self.day_night.item(minute).or_else(|| self.deck.now().filter(|_| self.rules.active))
    }

    pub(crate) fn step(&mut self, forward: bool, memory: &mut Memory, now: Instant) {
        if self.rules.active {
            if forward { self.deck.forward() } else { self.deck.back() };
            (memory.turn, self.since) = (self.deck.now().map(str::to_owned), now);
        }
    }

    /// How long until there is something to do; nothing left means now.
    pub(crate) fn left(&self, minute: u16, now: Instant) -> Option<Duration> {
        let turns = self.rules.active && self.rules.every > 0 && self.rules.items.len() > 1;
        let next = turns.then(|| {
            let every = Duration::from_secs(u64::from(self.rules.every) * 60);
            (self.since + every).saturating_duration_since(now)
        });
        let hands = [self.day_night.day_begins, self.day_night.night_begins];
        // The clock may be set, so it is asked again after an hour at the latest.
        let hand = hands.iter().map(|hand| (hand + 24 * 60 - minute - 1) % (24 * 60) + 1).min().unwrap_or(60).min(60);
        let hand = self.day_night.active.then(|| Duration::from_secs(u64::from(hand) * 60));
        next.into_iter().chain(hand).min()
    }

    pub(crate) fn is_due(&self, now: Instant) -> bool {
        let every = Duration::from_secs(u64::from(self.rules.every) * 60);
        self.rules.active && self.rules.every > 0 && self.rules.items.len() > 1 && now >= self.since + every
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(every: u32, at_sign_in: bool) -> Settings {
        let items = ["a", "b", "c"].map(String::from).to_vec();
        Settings { rotation: Rotation { active: true, items, every, at_sign_in, ..Default::default() }, ..Default::default() }
    }

    const MINUTE: Duration = Duration::from_secs(60);

    #[test]
    fn it_goes_on_where_it_was() {
        let (now, mut memory) = (Instant::now(), Memory { turn: Some("b".into()), ..Default::default() });
        assert_eq!(Turn::new(&settings(30, false), &mut memory, 1, now).item(0), Some("b"));
        assert_eq!(Turn::new(&settings(30, true), &mut memory, 1, now).item(0), Some("c"));
        assert_eq!(memory.turn.as_deref(), Some("c"));
    }

    #[test]
    fn the_time_is_kept() {
        let (now, mut memory) = (Instant::now(), Memory::default());
        let mut turn = Turn::new(&settings(30, false), &mut memory, 1, now);
        assert_eq!((turn.item(0), turn.left(0, now + 10 * MINUTE)), (Some("a"), Some(20 * MINUTE)));
        assert!(!turn.is_due(now + 29 * MINUTE) && turn.is_due(now + 31 * MINUTE));
        turn.step(true, &mut memory, now + 31 * MINUTE);
        assert_eq!((turn.item(0), turn.is_due(now + 32 * MINUTE)), (Some("b"), false));
        // Shorter from now on, and what has passed counts.
        turn.change(&settings(5, false), &mut memory, 1);
        assert!(turn.is_due(now + 36 * MINUTE));
    }

    #[test]
    fn day_and_night_come_first_and_wake_up_in_time() {
        let (now, mut memory) = (Instant::now(), Memory::default());
        let mut settings = settings(0, false);
        settings.day_night = DayNight { active: true, night: Some("n".into()), ..Default::default() };
        let turn = Turn::new(&settings, &mut memory, 1, now);
        assert_eq!((turn.item(12 * 60), turn.item(23 * 60)), (Some("a"), Some("n")));
        assert_eq!(turn.left(18 * 60 + 50, now), Some(10 * MINUTE));
        assert_eq!(turn.left(19 * 60, now), Some(60 * MINUTE));
        assert_eq!(turn.left(6 * 60 + 59, now), Some(MINUTE));
    }

    #[test]
    fn without_a_reason_nobody_wakes_up() {
        let (now, mut memory) = (Instant::now(), Memory::default());
        assert_eq!(Turn::new(&Settings::default(), &mut memory, 1, now).left(0, now), None);
        assert_eq!(Turn::new(&settings(0, false), &mut memory, 1, now).left(0, now), None);
    }
}
