//! How things move. There are four kinds of movement, and all are calculated from the time and not from
//! frame to frame, so they look the same at any refresh rate:
//!
//! - [`Tween`] takes a certain time, for fading, colours and numbers,
//! - [`Spring`] is for what moves from one place to another,
//! - [`stagger`] lets several things begin one after the other,
//! - [`Presence`] is for what appears and goes again.
//!
//! Each can get another aim at any time and goes on from where it is, as fast as it is. A [`Timeline`]
//! counts what is still moving. If that is nothing, nobody has to draw.

use crate::tokens::Colour;

/// Seconds since some moment, as a [`Timeline`] counts them.
pub type Time = f64;

/// How long something takes, and how it does that.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pace {
    pub seconds: f32,
    pub curve: Curve,
    /// Whether something changes its place or its size. That is left out if the user does not want it.
    pub travels: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Curve {
    /// Begins fast and becomes slower: for what comes.
    Decelerate,
    /// Begins slowly and becomes faster: for what goes.
    Accelerate,
    /// Slow at both ends: for what changes where it is.
    Smooth,
}

impl Curve {
    /// How far it is, and how fast, at `part` of the time.
    fn at(self, part: f32) -> (f32, f32) {
        let left = 1.0 - part;
        match self {
            Self::Decelerate => (1.0 - left.powi(3), 3.0 * left * left),
            Self::Accelerate => (part.powi(3), 3.0 * part * part),
            Self::Smooth => (part * part * (3.0 - 2.0 * part), 6.0 * part * left),
        }
    }
}

const fn fades(milli: u16, curve: Curve) -> Pace {
    Pace { seconds: milli as f32 / 1000.0, curve, travels: false }
}

const fn travels(milli: u16, curve: Curve) -> Pace {
    Pace { seconds: milli as f32 / 1000.0, curve, travels: true }
}

pub const PRESS: Pace = travels(80, Curve::Decelerate);
pub const HOVER: Pace = fades(120, Curve::Decelerate);
/// The content of a page makes room for another one.
pub const SWAP: Pace = fades(180, Curve::Decelerate);
/// The same content comes from the side.
pub const MOVE_CONTENT: Pace = travels(180, Curve::Decelerate);
pub const ENTER: Pace = fades(250, Curve::Decelerate);
pub const EXIT: Pace = fades(150, Curve::Accelerate);
/// A number goes to its next value.
pub const COUNT: Pace = travels(300, Curve::Decelerate);
/// Another state, and so another colour.
pub const STATE: Pace = fades(400, Curve::Smooth);
/// The colours of a song follow its picture.
pub const TINT: Pace = fades(500, Curve::Smooth);
/// Rings, when they are seen for the first time.
pub const SWEEP: Pace = travels(600, Curve::Decelerate);
/// All that is left of a movement if the user does not want any.
const STILL: Pace = fades(80, Curve::Decelerate);

/// Between two things that begin one after the other, and after how many it is enough.
const STAGGER: (f32, usize) = (0.030, 6);

/// How far things rise when they appear.
pub const RISE_PANEL: f32 = 24.0;
pub const RISE_CARD: f32 = 8.0;
/// How much smaller something is while it is pressed, and larger while it is carried.
pub const PRESSED: f32 = 0.98;
pub const LIFTED: f32 = 1.02;

/// How long something waits that is number `index` of several.
pub fn stagger(index: usize) -> f32 {
    STAGGER.0 * index.min(STAGGER.1 - 1) as f32
}

/// The time of a window, and what goes on in it. It stands still while nothing is drawn.
#[derive(Clone, Debug)]
pub struct Timeline {
    now: Time,
    /// What still moves in the frame that is being drawn.
    running: u32,
    /// The user wants to see things move.
    pub moves: bool,
    /// Ten times slower, to look at it closely.
    pub slow: bool,
}

impl Default for Timeline {
    fn default() -> Self {
        Self { now: 0.0, running: 0, moves: true, slow: false }
    }
}

impl Timeline {
    /// Begins a frame so many seconds after the one before.
    pub fn frame(&mut self, past: f64) {
        self.now += past * if self.slow { 0.1 } else { 1.0 };
        self.running = 0;
    }

    pub fn now(&self) -> Time {
        self.now
    }

    /// How many things were still moving in this frame. With 0 there is no need for another one.
    pub fn running(&self) -> u32 {
        self.running
    }

    /// For something that moves in a way of its own, such as a graph that glides.
    pub fn keep_going(&mut self) {
        self.running += 1;
    }

    fn pace(&self, pace: Pace) -> Pace {
        match pace {
            _ if self.moves => pace,
            Pace { travels: true, .. } => Pace { seconds: 0.0, ..pace },
            _ if pace.seconds > STILL.seconds => STILL,
            _ => pace,
        }
    }
}

/// Goes to a value in a certain time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tween {
    from: f32,
    to: f32,
    began: Time,
    seconds: f32,
    curve: Curve,
    /// How much faster than its curve it was at the beginning, because it came from another movement.
    /// That fades away until it arrives.
    extra: f32,
}

impl Tween {
    pub const fn at(value: f32) -> Self {
        Self { from: value, to: value, began: 0.0, seconds: 0.0, curve: Curve::Decelerate, extra: 0.0 }
    }

    /// Value and speed.
    fn state(&self, now: Time) -> (f32, f32) {
        let past = (now - self.began) as f32;
        if past >= self.seconds {
            return (self.to, 0.0);
        }
        // It may have to wait for its turn.
        let part = (past / self.seconds).max(0.0);
        if past < 0.0 {
            return (self.from, 0.0);
        }
        let ((far, speed), way) = (self.curve.at(part), self.to - self.from);
        let left = 1.0 - part;
        let value = self.from + way * far + self.extra * self.seconds * part * left * left;
        (value, way * speed / self.seconds + self.extra * left * (1.0 - 3.0 * part))
    }

    /// Goes to `to` from wherever it is now. Nothing happens if it is on its way there already.
    pub fn go(&mut self, to: f32, pace: Pace, line: &Timeline) {
        self.go_later(to, pace, 0.0, line);
    }

    /// The same, but it waits for some seconds before.
    pub fn go_later(&mut self, to: f32, pace: Pace, wait: f32, line: &Timeline) {
        if to == self.to {
            return;
        }
        let pace = line.pace(pace);
        let (from, speed) = self.state(line.now);
        if pace.seconds <= 0.0 || !from.is_finite() {
            *self = Self::at(to);
            return;
        }
        // From rest it follows its curve. Otherwise it keeps the speed that it has.
        let extra = if speed == 0.0 { 0.0 } else { speed - pace.curve.at(0.0).1 * (to - from) / pace.seconds };
        let wait = if speed == 0.0 && line.moves { f64::from(wait) } else { 0.0 };
        *self = Self { from, to, began: line.now + wait, seconds: pace.seconds, curve: pace.curve, extra };
    }

    /// Is there at once.
    pub fn jump(&mut self, to: f32) {
        *self = Self::at(to);
    }

    pub fn aim(&self) -> f32 {
        self.to
    }

    /// The value for this frame.
    pub fn get(&self, line: &mut Timeline) -> f32 {
        if line.now - self.began < f64::from(self.seconds) {
            line.running += 1;
        }
        self.state(line.now).0
    }

    /// The value for this frame, for something that does not need every frame that a screen can show.
    pub fn peek(&self, line: &Timeline) -> f32 {
        self.state(line.now).0
    }

    pub fn is_done(&self, line: &Timeline) -> bool {
        line.now - self.began >= f64::from(self.seconds)
    }
}

/// How a [`Spring`] pulls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pull {
    /// The larger, the faster.
    strong: f32,
    /// 1 comes to rest without going too far. Less swings a little.
    damping: f32,
}

/// For everything that goes from one place to another. It is there after about a quarter of a second.
pub const MOVE: Pull = Pull { strong: 26.0, damping: 1.0 };
/// The second hand goes a little too far with each tick.
pub const TICK: Pull = Pull { strong: 42.0, damping: 0.5 };

/// Is pulled to a value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    to: f32,
    pull: Pull,
    /// How far away it was at `began`, and how fast.
    away: f32,
    speed: f32,
    began: Time,
    rests: bool,
}

impl Default for Spring {
    fn default() -> Self {
        Self::at(0.0)
    }
}

impl Spring {
    pub const fn at(value: f32) -> Self {
        Self { to: value, pull: MOVE, away: 0.0, speed: 0.0, began: 0.0, rests: true }
    }

    pub const fn with(self, pull: Pull) -> Self {
        Self { pull, ..self }
    }

    /// How far from its aim, and how fast.
    fn state(&self, now: Time) -> (f32, f32) {
        if self.rests {
            return (0.0, 0.0);
        }
        let (past, strong) = ((now - self.began).max(0.0) as f32, self.pull.strong);
        let slow = self.pull.damping * strong;
        let fade = (-slow * past).exp();
        if self.pull.damping >= 1.0 {
            let by = self.speed + strong * self.away;
            ((self.away + by * past) * fade, (self.speed - strong * by * past) * fade)
        } else {
            let turns = strong * (1.0 - self.pull.damping * self.pull.damping).sqrt();
            let by = (self.speed + slow * self.away) / turns;
            let (sin, cos) = (turns * past).sin_cos();
            let away = fade * (self.away * cos + by * sin);
            (away, fade * (by * turns * cos - self.away * turns * sin) - slow * away)
        }
    }

    pub fn go(&mut self, to: f32, line: &Timeline) {
        if to == self.to {
            return;
        }
        let (away, speed) = self.state(line.now);
        if !line.moves {
            *self = Self { to, away: 0.0, speed: 0.0, rests: true, ..*self };
            return;
        }
        *self = Self { to, away: away + self.to - to, speed, began: line.now, rests: false, ..*self };
    }

    /// Is there at once, as when something is pulled by the pointer.
    pub fn jump(&mut self, to: f32) {
        *self = Self { to, away: 0.0, speed: 0.0, rests: true, ..*self };
    }

    pub fn aim(&self) -> f32 {
        self.to
    }

    /// The value for this frame. `close` is a distance that nobody can see.
    pub fn get(&mut self, close: f32, line: &mut Timeline) -> f32 {
        let (away, speed) = self.state(line.now);
        if self.rests || away.abs() < close && speed.abs() < close * self.pull.strong {
            self.rests = true;
            return self.to;
        }
        line.running += 1;
        self.to + away
    }
}

/// A colour on its way to another one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blend {
    from: Colour,
    to: Colour,
    by: Tween,
}

impl Blend {
    pub const fn at(colour: Colour) -> Self {
        Self { from: colour, to: colour, by: Tween::at(1.0) }
    }

    pub fn go(&mut self, to: Colour, pace: Pace, line: &Timeline) {
        if to != self.to {
            let from = self.from.mix(self.to, self.by.state(line.now).0);
            *self = Self { from, to, by: Tween::at(0.0) };
            self.by.go(1.0, pace, line);
        }
    }

    pub fn get(&self, line: &mut Timeline) -> Colour {
        self.from.mix(self.to, self.by.get(line))
    }
}

/// Appears and goes again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Presence {
    there: Tween,
}

impl Default for Presence {
    fn default() -> Self {
        Self { there: Tween::at(0.0) }
    }
}

impl Presence {
    /// `wait` is from [`stagger`].
    pub fn enter(&mut self, wait: f32, line: &Timeline) {
        self.there.go_later(1.0, ENTER, wait, line);
    }

    /// Everything goes at the same time.
    pub fn exit(&mut self, line: &Timeline) {
        self.there.go(0.0, EXIT, line);
    }

    /// How solid it is, from 0 to 1.
    pub fn get(&self, line: &mut Timeline) -> f32 {
        self.there.get(line).clamp(0.0, 1.0)
    }

    /// How far it still has to rise. Without movements it is in its place from the beginning.
    pub fn below(&self, far: f32, line: &Timeline) -> f32 {
        if line.moves { far * (1.0 - self.there.state(line.now).0.clamp(0.0, 1.0)) } else { 0.0 }
    }

    pub fn is_wanted(&self) -> bool {
        self.there.aim() > 0.0
    }

    /// Nothing of it can be seen any more.
    pub fn is_gone(&self, line: &Timeline) -> bool {
        !self.is_wanted() && self.there.is_done(line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(now: Time) -> Timeline {
        Timeline { now, ..Timeline::default() }
    }

    /// Values and speeds in small steps, and the largest jump in the speed.
    fn largest_jump(value: impl Fn(Time) -> f32, from: Time, to: Time) -> f32 {
        let step = 0.0005;
        let count = ((to - from) / step) as usize;
        let speed = |index: usize| (value(from + (index + 1) as f64 * step) - value(from + index as f64 * step)) / step as f32;
        (1..count).map(|index| (speed(index) - speed(index - 1)).abs()).fold(0.0, f32::max)
    }

    #[test]
    fn a_tween_arrives_in_time_and_then_rests() {
        let mut tween = Tween::at(10.0);
        tween.go(20.0, ENTER, &at(1.0));
        let mut line = at(1.1);
        assert!((10.0..20.0).contains(&tween.get(&mut line)) && line.running() == 1);
        let mut line = at(1.25);
        assert_eq!((tween.get(&mut line), line.running(), tween.is_done(&line)), (20.0, 0, true));
    }

    #[test]
    fn another_aim_keeps_the_place_and_the_speed() {
        for curve in [Curve::Decelerate, Curve::Accelerate, Curve::Smooth] {
            let mut tween = Tween::at(0.0);
            tween.go(100.0, Pace { curve, ..ENTER }, &at(0.0));
            let before = tween;
            tween.go(-50.0, Pace { curve, ..ENTER }, &at(0.12));
            let (one, two) = (before.state(0.12), tween.state(0.12));
            assert!((one.0 - two.0).abs() < 1e-3 && (one.1 - two.1).abs() < 0.5, "{curve:?}: {one:?} {two:?}");
            assert_eq!(tween.state(0.37), (-50.0, 0.0));
        }
        let mut spring = Spring::at(0.0);
        spring.go(100.0, &at(0.0));
        let before = spring;
        spring.go(30.0, &at(0.05));
        assert!((before.to + before.state(0.05).0 - spring.to - spring.state(0.05).0).abs() < 1e-3);
        assert!((before.state(0.05).1 - spring.state(0.05).1).abs() < 0.1);
        let both = |now: Time| if now < 0.05 { before.to + before.state(now).0 } else { spring.to + spring.state(now).0 };
        assert!(largest_jump(both, 0.01, 0.4) < 60.0, "no kink where it got another aim");
    }

    #[test]
    fn the_same_aim_again_changes_nothing() {
        let (mut tween, mut spring) = (Tween::at(0.0), Spring::at(0.0));
        tween.go(1.0, SWAP, &at(0.0));
        spring.go(1.0, &at(0.0));
        let before = (tween, spring);
        tween.go(1.0, SWAP, &at(0.1));
        spring.go(1.0, &at(0.1));
        assert_eq!((tween, spring), before);
    }

    #[test]
    fn a_spring_does_not_go_too_far_unless_it_should() {
        let furthest = |pull: Pull| {
            let mut spring = Spring::at(0.0).with(pull);
            spring.go(1.0, &at(0.0));
            (0..1000).map(|step| spring.get(1e-4, &mut at(f64::from(step) / 1000.0))).fold(0.0, f32::max)
        };
        assert!(furthest(MOVE) <= 1.0001);
        assert!((1.05..1.25).contains(&furthest(TICK)));
    }

    #[test]
    fn nothing_a_user_does_takes_longer_than_400_milliseconds() {
        for pace in [PRESS, HOVER, SWAP, ENTER, EXIT, COUNT, STATE] {
            assert!(pace.seconds <= 0.4);
        }
        assert!(ENTER.seconds + stagger(99) <= 0.4 + 1e-6);
        let mut spring = Spring::at(0.0);
        // As far as the row of tabs is long, until less than half a pixel is left.
        spring.go(400.0, &at(0.0));
        let mut line = at(0.4);
        assert_eq!((spring.get(0.5, &mut line), line.running()), (400.0, 0));
    }

    #[test]
    fn those_that_come_one_after_the_other_wait_and_go_together() {
        let mut second = Presence::default();
        second.enter(stagger(1), &at(0.0));
        assert_eq!(second.get(&mut at(0.02)), 0.0);
        let mut line = at(0.02);
        second.get(&mut line);
        assert_eq!(line.running(), 1, "it waits, so there have to be more frames");
        assert_eq!(second.get(&mut at(0.281)), 1.0);
        assert!(stagger(6) == stagger(5) && stagger(5) > stagger(4));
        // Gone again in the middle of appearing.
        second.exit(&at(0.1));
        assert!(!second.is_gone(&at(0.2)) && second.is_gone(&at(0.2501)));
    }

    #[test]
    fn who_wants_no_movement_gets_none() {
        let still = Timeline { moves: false, ..at(1.0) };
        let (mut number, mut colour, mut spring, mut panel) = (Tween::at(0.0), Tween::at(0.0), Spring::at(0.0), Presence::default());
        number.go(5.0, COUNT, &still);
        colour.go(1.0, STATE, &still);
        spring.go(9.0, &still);
        panel.enter(stagger(3), &still);
        assert_eq!((number.state(1.0).0, spring.get(0.1, &mut still.clone()), panel.below(24.0, &still)), (5.0, 9.0, 0.0));
        assert!(colour.is_done(&at(1.081)) && !colour.is_done(&at(1.05)) && panel.there.is_done(&at(1.081)));
    }

    #[test]
    fn slow_motion_is_ten_times_slower() {
        let mut line = Timeline { slow: true, ..Timeline::default() };
        line.frame(1.0);
        assert!((line.now() - 0.1).abs() < 1e-9);
    }
}
