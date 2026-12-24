//! How the widgets look. Every movement is made from [`Now::run`] alone.

mod clocks;
mod meters;
mod music;
mod scenery;

use crate::canvas::{Canvas, Ink, Side, Spot, Type, BLACK, WHITE};
use crate::now::Now;
use lite_core::settings::{Card, Widget, WidgetKind};

/// All kinds in the order in which they are offered.
pub const KINDS: [WidgetKind; 14] = [
    WidgetKind::AuroraClock,
    WidgetKind::OrbitClock,
    WidgetKind::StarClock,
    WidgetKind::Clock,
    WidgetKind::Sky,
    WidgetKind::Calendar,
    WidgetKind::Day,
    WidgetKind::Liquid,
    WidgetKind::Rings,
    WidgetKind::Pulse,
    WidgetKind::Network,
    WidgetKind::Spectrum,
    WidgetKind::Playing,
    WidgetKind::Note,
];

/// How often something new is to be seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Pace {
    /// Moves, and needs this many pictures in a second to look smooth.
    Moves(u8),
    Second,
    Minute,
    Never,
}

/// What a widget has to know besides the time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Needs {
    pub(crate) loads: bool,
    pub(crate) net: bool,
    pub(crate) sound: bool,
    pub(crate) song: bool,
}

struct About {
    name: &'static str,
    size: (f32, f32),
    pace: Pace,
    /// The same if nothing is to move.
    calm: Pace,
    needs: Needs,
    colour: u32,
    draw: fn(&Canvas, &View),
}

/// The one table in which every kind has its line.
fn about(kind: WidgetKind) -> About {
    use Pace::{Minute, Moves, Never, Second};
    let none = Needs::default();
    let loads = Needs { loads: true, ..none };
    let line = |name, size, pace, calm, needs, colour, draw| About { name, size, pace, calm, needs, colour, draw };
    match kind {
        WidgetKind::AuroraClock => line("Aurora clock", (320.0, 124.0), Moves(20), Minute, none, 0x3D_8B_FF, clocks::aurora),
        WidgetKind::OrbitClock => line("Orbit clock", (220.0, 220.0), Moves(20), Second, none, 0x4C_C9_F0, clocks::orbit),
        WidgetKind::StarClock => line("Star clock", (320.0, 176.0), Moves(30), Minute, none, 0x7B_8C_FF, clocks::stars),
        WidgetKind::Clock => line("Large clock", (380.0, 140.0), Minute, Minute, none, 0xFF_FF_FF, clocks::plain),
        WidgetKind::Calendar => line("Calendar", (252.0, 252.0), Minute, Minute, none, 0xFF_5A_5F, clocks::calendar),
        WidgetKind::Sky => line("Sky", (320.0, 160.0), Moves(15), Minute, none, 0xFF_D3_4E, scenery::sky),
        WidgetKind::Day => line("Day and year", (372.0, 112.0), Moves(20), Minute, none, 0xFF_9F_43, scenery::day),
        WidgetKind::Liquid => line("Liquid meters", (300.0, 132.0), Moves(24), Second, loads, 0x2E_C4_B6, meters::liquid),
        WidgetKind::Rings => line("Neon rings", (268.0, 124.0), Moves(20), Second, loads, 0xFF_4D_8D, meters::rings),
        WidgetKind::Pulse => line("Pulse", (340.0, 124.0), Moves(30), Second, loads, 0x32_D7_4B, meters::pulse),
        WidgetKind::Network => line("Network", (300.0, 128.0), Second, Second, Needs { net: true, ..none }, 0x5E_A0_FF, meters::network),
        WidgetKind::Spectrum => line("Spectrum", (380.0, 124.0), Moves(30), Never, Needs { sound: true, ..none }, 0x9B_5D_E5, music::spectrum),
        WidgetKind::Playing => line("Now playing", (340.0, 112.0), Second, Second, Needs { song: true, ..none }, 0x1D_B9_54, music::playing),
        WidgetKind::Note => line("Note", (260.0, 150.0), Never, Never, none, 0xFF_D1_66, scenery::note),
    }
}

pub fn name(kind: WidgetKind) -> &'static str {
    about(kind).name
}

/// Width and height at 100 %.
pub fn size(kind: WidgetKind) -> (f32, f32) {
    about(kind).size
}

pub fn uses_text(kind: WidgetKind) -> bool {
    kind == WidgetKind::Note
}

pub(crate) fn pace(kind: WidgetKind, moving: bool) -> Pace {
    let about = about(kind);
    if moving { about.pace } else { about.calm }
}

pub(crate) fn needs(kind: WidgetKind) -> Needs {
    about(kind).needs
}

/// Paints the widget with its corner at 0, 0 in its size at 100 %.
pub fn draw(on: &Canvas, widget: &Widget, now: &Now) {
    let about = about(widget.kind);
    let colour = widget.colour.map_or(Ink::hex(about.colour), |rgb| Ink(rgb.map(|part| f32::from(part) / 255.0), 1.0));
    let ink = if widget.card == Card::Light { Ink::hex(0x16_18_1D) } else { WHITE };
    let view = View { w: about.size.0, h: about.size.1, ink, soft: ink.at(0.72), colour, widget, now };
    (about.draw)(on, &view);
}

struct View<'a> {
    w: f32,
    h: f32,
    ink: Ink,
    soft: Ink,
    colour: Ink,
    widget: &'a Widget,
    now: &'a Now,
}

impl View<'_> {
    fn all(&self) -> Spot {
        (1.0, 1.0, self.w - 2.0, self.h - 2.0)
    }

    fn has_card(&self) -> bool {
        self.widget.card != Card::Nothing
    }

    /// The card behind everything else.
    fn card(&self, on: &Canvas, radius: f32) {
        let solid = f32::from(self.widget.solid) / 100.0;
        match self.widget.card {
            Card::Glass => {
                on.fall(self.all(), radius, Ink::hex(0x20_26_33).at(0.50 * solid), Ink::hex(0x0C_10_18).at(0.62 * solid));
                on.fall(self.all(), radius, WHITE.at(0.14 * solid), WHITE.at(0.02 * solid));
                on.frame((1.5, 1.5, self.w - 3.0, self.h - 3.0), radius - 0.5, 1.0, WHITE.at(0.20 * solid));
            }
            Card::Dark => on.fill(self.all(), radius, Ink::hex(0x0F_12_19).at(0.90 * solid)),
            Card::Light => on.fill(self.all(), radius, Ink::hex(0xF7_F8_FB).at(0.93 * solid)),
            Card::Nothing => {}
        }
    }

    /// Words that can be read on every wallpaper, also without a card.
    fn text(&self, on: &Canvas, text: &str, how: Type, spot: Spot, ink: Ink) {
        if !self.has_card() {
            let by = (how.0 / 34.0).clamp(0.7, 1.8);
            for (x, y, solid) in [(0.0, by, 0.42), (by, 0.0, 0.16), (-by, 0.0, 0.16), (0.0, 2.0 * by, 0.16)] {
                on.text(text, how, (spot.0 + x, spot.1 + y, spot.2, spot.3), BLACK.at(solid * ink.1));
            }
        }
        on.text(text, how, spot, ink);
    }

    /// Where a movement is that takes `seconds`, from 0 to 1. Counted in 64 bits, so that it is still
    /// smooth after weeks.
    fn phase(&self, seconds: f64, shift: f64) -> f32 {
        (self.now.run / seconds + shift).rem_euclid(1.0) as f32
    }

    /// Goes to and fro between -1 and 1.
    fn swing(&self, seconds: f64, shift: f64) -> f32 {
        (self.phase(seconds, shift) * std::f32::consts::TAU).sin()
    }

    /// The time, and `AM` or `PM` if that is needed to understand it.
    fn clock(&self) -> (String, &'static str) {
        let time = &self.now.time;
        if self.widget.twelve_hours {
            let hour = if time.hour % 12 == 0 { 12 } else { time.hour % 12 };
            (format!("{hour}:{:02}", time.minute), if time.hour < 12 { "AM" } else { "PM" })
        } else {
            (format!("{:02}:{:02}", time.hour, time.minute), "")
        }
    }
}

const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS: [&str; 12] =
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

impl View<'_> {
    fn weekday(&self) -> &'static str {
        DAYS[usize::from(self.now.time.weekday) % 7]
    }

    fn month(&self) -> &'static str {
        MONTHS[usize::from(self.now.time.month + 11) % 12]
    }

    /// Such as `Friday, 3 July`.
    fn date(&self) -> String {
        format!("{}, {} {}", self.weekday(), self.now.time.day, self.month())
    }
}

/// A number from 0 to 1 that looks like chance but is always the same for a star or a flake.
fn chance(which: u32, what: u32) -> f32 {
    let mut mixed = which.wrapping_mul(0x9E37_79B1) ^ what.wrapping_mul(0x85EB_CA77);
    mixed = (mixed ^ (mixed >> 15)).wrapping_mul(0xC2B2_AE3D);
    mixed ^= mixed >> 13;
    (mixed & 0xFFFF) as f32 / 65535.0
}

const fn middle(size: f32, weight: u16) -> Type {
    Type(size, weight, Side::Middle)
}

const fn left(size: f32, weight: u16) -> Type {
    Type(size, weight, Side::Left)
}

const fn right(size: f32, weight: u16) -> Type {
    Type(size, weight, Side::Right)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn every_kind_is_offered_once() {
        let names: BTreeSet<&str> = KINDS.iter().map(|kind| name(*kind)).collect();
        assert_eq!(names.len(), KINDS.len());
        assert!(KINDS.iter().all(|kind| !matches!(pace(*kind, false), Pace::Moves(_))), "nothing moves if it should not");
    }

    #[test]
    fn hours_are_written_both_ways() {
        let said = |hour, twelve_hours| {
            let widget = Widget { twelve_hours, ..Widget::default() };
            let mut now = Now::default();
            (now.time.hour, now.time.minute) = (hour, 5);
            View { w: 1.0, h: 1.0, ink: WHITE, soft: WHITE, colour: WHITE, widget: &widget, now: &now }.clock()
        };
        assert_eq!(said(0, true), ("12:05".into(), "AM"));
        assert_eq!(said(13, true), ("1:05".into(), "PM"));
        assert_eq!(said(9, false), ("09:05".into(), ""));
    }

    #[test]
    fn chance_covers_everything() {
        let all: Vec<f32> = (0..300).map(|which| chance(which, 2)).collect();
        assert!(all.iter().all(|value| (0.0..=1.0).contains(value)));
        assert!(all.iter().any(|value| *value < 0.05) && all.iter().any(|value| *value > 0.95));
    }
}
