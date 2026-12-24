//! Which wallpaper comes next.

use crate::settings::Order;

/// Small and quick; nobody has to be unable to guess the next wallpaper.
#[derive(Clone, Debug)]
pub struct Dice(u64);

impl Dice {
    pub fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit.max(1) as u64) as usize
    }
}

/// The wallpapers in the order in which they are shown. Shuffled, each comes once before any comes
/// again, and never the same one twice in a row.
#[derive(Clone, Debug)]
pub struct Deck {
    cards: Vec<String>,
    order: Order,
    at: Option<usize>,
    dice: Dice,
}

impl Deck {
    pub fn new(items: &[String], order: Order, seed: u64) -> Self {
        let mut deck = Self { cards: items.to_vec(), order, at: None, dice: Dice::new(seed) };
        deck.shuffle(None);
        deck
    }

    pub fn now(&self) -> Option<&str> {
        self.at.and_then(|at| self.cards.get(at)).map(String::as_str)
    }

    /// Goes on from an item that is shown already, for example after a restart.
    pub fn resume(&mut self, item: &str) {
        self.at = self.cards.iter().position(|card| card == item);
    }

    pub fn forward(&mut self) -> Option<&str> {
        let next = self.at.map_or(0, |at| at + 1);
        if next < self.cards.len() {
            self.at = Some(next);
        } else if !self.cards.is_empty() {
            let last = self.now().map(str::to_owned);
            self.shuffle(last.as_deref());
            self.at = Some(0);
        }
        self.now()
    }

    pub fn back(&mut self) -> Option<&str> {
        let count = self.cards.len();
        self.at = (count > 0).then(|| (self.at.unwrap_or(0) + count - 1) % count);
        self.now()
    }

    fn shuffle(&mut self, last: Option<&str>) {
        if self.order != Order::Shuffled {
            return;
        }
        for end in (1..self.cards.len()).rev() {
            let other = self.dice.below(end + 1);
            self.cards.swap(end, other);
        }
        if self.cards.len() > 1 && self.cards.first().map(String::as_str) == last {
            let other = 1 + self.dice.below(self.cards.len() - 1);
            self.cards.swap(0, other);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(count: usize) -> Vec<String> {
        (0..count).map(|index| index.to_string()).collect()
    }

    #[test]
    fn in_turn_goes_round_both_ways() {
        let mut deck = Deck::new(&items(3), Order::InTurn, 1);
        let seen: Vec<String> = (0..4).map(|_| deck.forward().unwrap().to_owned()).collect();
        assert_eq!(seen, ["0", "1", "2", "0"]);
        assert_eq!(deck.back(), Some("2"));
        assert_eq!(deck.back(), Some("1"));
    }

    #[test]
    fn shuffled_shows_all_before_any_again() {
        for seed in 0..200 {
            let mut deck = Deck::new(&items(5), Order::Shuffled, seed);
            let mut last = String::new();
            for _ in 0..6 {
                let mut round: Vec<String> = (0..5).map(|_| deck.forward().unwrap().to_owned()).collect();
                assert_ne!(round[0], last, "seed {seed}");
                last = round[4].clone();
                round.sort();
                assert_eq!(round, items(5), "seed {seed}");
            }
        }
    }

    #[test]
    fn it_goes_on_where_it_was() {
        let mut deck = Deck::new(&items(4), Order::InTurn, 1);
        deck.resume("2");
        assert_eq!(deck.forward(), Some("3"));
        deck.resume("removed since");
        assert_eq!(deck.forward(), Some("0"));
    }

    #[test]
    fn few_or_no_items_are_no_problem() {
        let mut none = Deck::new(&[], Order::Shuffled, 7);
        assert_eq!(none.forward(), None);
        assert_eq!(none.back(), None);
        assert_eq!(none.now(), None);
        let mut one = Deck::new(&items(1), Order::Shuffled, 7);
        assert_eq!(one.forward(), Some("0"));
        assert_eq!(one.forward(), Some("0"));
    }
}
