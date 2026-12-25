//! How the widgets look.
//!
//! All of them are tiles of one grid, lie on the same glass, and use the same letters and colours. What
//! only decorates is made from [`Now::run`] alone; what shows a change is in the [`Life`] of the widget.

mod clocks;
mod days;
mod lists;
mod meters;
mod music;
mod scenery;
mod weather;

use crate::life::Life;
use lite_core::settings::{Card, Format, Measure, Widget, WidgetKind};
use lite_draw::{Canvas, Short, Side, Spot, Type};
use lite_sources::{Cover, Needs, Now};
use lite_style::tokens::{letters::*, radius, space, Colour as Ink, Letters, Palette};
use lite_style::tone::Tone;
use std::sync::Arc;

const WHITE: Ink = Ink::hex(0xFF_FF_FF);
const BLACK: Ink = Ink::hex(0x00_00_00);

/// The side of the smallest tile, and what is free between two of them.
pub const UNIT: f32 = 156.0;
pub const GAP: f32 = space::M;
/// What is free inside of a tile at its edges.
const PAD: f32 = space::L;
const ROUND: f32 = radius::PANEL;

pub const fn size_of(format: Format) -> (f32, f32) {
    const TWO: f32 = 2.0 * UNIT + GAP;
    match format {
        Format::Small => (UNIT, UNIT),
        Format::Wide => (TWO, UNIT),
        Format::Large => (TWO, TWO),
        Format::Huge => (2.0 * TWO + GAP, TWO),
    }
}

/// How often something new is to be seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Pace {
    /// Moves, and needs this many pictures in a second to look smooth.
    Moves(u8),
    /// A graph wanders by a quarter of a pixel.
    Glides,
    Second,
    Minute,
    Never,
}

/// What belongs together where widgets are chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Time,
    Day,
    Computer,
    Music,
    Words,
}

impl Family {
    pub const ALL: [Self; 5] = [Self::Time, Self::Day, Self::Computer, Self::Music, Self::Words];

    pub fn name(self) -> &'static str {
        match self {
            Self::Time => "Clocks",
            Self::Day => "Day and weather",
            Self::Computer => "Computer",
            Self::Music => "Music",
            Self::Words => "Notes",
        }
    }
}

struct About {
    family: Family,
    name: &'static str,
    /// The first one is the usual one.
    formats: &'static [Format],
    pace: Pace,
    /// The same if nothing is to move.
    calm: Pace,
    /// `None` is the colour that all widgets share.
    colour: Option<u32>,
    draw: fn(&Canvas, &View, &mut Life),
}

/// The one table in which every kind has its line.
fn about(kind: WidgetKind) -> About {
    use Family::*;
    use Format::{Huge, Large, Small, Wide};
    use Pace::{Glides, Minute, Moves, Never, Second};
    let line = |family, name, formats, pace, calm, colour, draw| About { family, name, formats, pace, calm, colour, draw };
    match kind {
        WidgetKind::Clock => line(Time, "Clock", &[Wide, Small, Large], Minute, Minute, None, clocks::plain),
        WidgetKind::Hands => line(Time, "Dial", &[Small, Large], Second, Minute, None, clocks::hands),
        WidgetKind::World => line(Time, "World clock", &[Wide, Small], Minute, Minute, None, clocks::world),
        WidgetKind::AuroraClock => line(Time, "Aurora clock", &[Wide], Moves(20), Minute, Some(0x3D_8B_FF), clocks::aurora),
        WidgetKind::OrbitClock => line(Time, "Orbit clock", &[Small, Large], Moves(20), Second, Some(0x4C_C9_F0), clocks::orbit),
        WidgetKind::StarClock => line(Time, "Star clock", &[Wide], Moves(30), Minute, Some(0x7B_8C_FF), clocks::stars),
        WidgetKind::Weather => line(Day, "Weather", &[Wide, Small, Large], Minute, Minute, None, weather::weather),
        WidgetKind::Today => line(Day, "Today", &[Small, Wide], Minute, Minute, None, days::today),
        WidgetKind::Calendar => line(Day, "Calendar", &[Large, Small], Minute, Minute, None, days::calendar),
        WidgetKind::Day => line(Day, "Progress", &[Wide], Minute, Minute, None, days::progress),
        WidgetKind::Sky => line(Day, "Sky", &[Wide, Large], Moves(15), Minute, Some(0xFF_D3_4E), scenery::sky),
        WidgetKind::Meter => line(Computer, "Meter", &[Small, Wide], Glides, Second, None, meters::meter),
        WidgetKind::Rings => line(Computer, "Rings", &[Wide, Small], Second, Second, None, meters::rings),
        WidgetKind::Network => line(Computer, "Network", &[Wide], Glides, Second, None, meters::network),
        WidgetKind::Batteries => line(Computer, "Batteries", &[Wide, Small], Minute, Minute, None, meters::batteries),
        WidgetKind::Liquid => line(Computer, "Liquid meters", &[Wide], Moves(24), Second, Some(0x2E_C4_B6), meters::liquid),
        WidgetKind::Pulse => line(Computer, "Pulse", &[Wide], Moves(30), Second, Some(0x32_D7_4B), meters::pulse),
        WidgetKind::Playing => line(Music, "Now playing", &[Wide, Small, Large], Second, Second, None, music::playing),
        WidgetKind::Spectrum => line(Music, "Spectrum", &[Wide, Huge], Moves(30), Never, Some(0x9B_5D_E5), music::spectrum),
        WidgetKind::Note => line(Words, "Note", &[Small, Wide, Large], Never, Never, None, lists::note),
        WidgetKind::Tasks => line(Words, "Tasks", &[Small, Wide, Large], Never, Never, None, lists::tasks),
    }
}

/// All kinds in the order in which they are offered.
pub const KINDS: [WidgetKind; 21] = [
    WidgetKind::Clock,
    WidgetKind::Hands,
    WidgetKind::World,
    WidgetKind::AuroraClock,
    WidgetKind::OrbitClock,
    WidgetKind::StarClock,
    WidgetKind::Weather,
    WidgetKind::Today,
    WidgetKind::Calendar,
    WidgetKind::Day,
    WidgetKind::Sky,
    WidgetKind::Meter,
    WidgetKind::Rings,
    WidgetKind::Network,
    WidgetKind::Batteries,
    WidgetKind::Liquid,
    WidgetKind::Pulse,
    WidgetKind::Playing,
    WidgetKind::Spectrum,
    WidgetKind::Note,
    WidgetKind::Tasks,
];

pub fn name(kind: WidgetKind) -> &'static str {
    about(kind).name
}

pub fn family(kind: WidgetKind) -> Family {
    about(kind).family
}

pub fn formats(kind: WidgetKind) -> &'static [Format] {
    about(kind).formats
}

/// The format of a widget, or the usual one if it has none that its kind can have.
pub fn format(widget: &Widget) -> Format {
    let formats = about(widget.kind).formats;
    widget.format.filter(|format| formats.contains(format)).unwrap_or(formats[0])
}

/// Width and height at 100 %.
pub fn size(widget: &Widget) -> (f32, f32) {
    size_of(format(widget))
}

pub(crate) fn pace(kind: WidgetKind, moving: bool) -> Pace {
    let about = about(kind);
    if moving { about.pace } else { about.calm }
}

pub(crate) fn needs(widget: &Widget) -> Needs {
    let none = Needs::default();
    match widget.kind {
        WidgetKind::Meter if widget.measure == Measure::Disk => Needs { drives: true, ..none },
        WidgetKind::Meter | WidgetKind::Rings | WidgetKind::Liquid | WidgetKind::Pulse => Needs { loads: true, ..none },
        WidgetKind::Network => Needs { net: true, ..none },
        WidgetKind::Batteries => Needs { batteries: true, ..none },
        WidgetKind::Playing => Needs { song: true, ..none },
        WidgetKind::Spectrum => Needs { sound: true, ..none },
        _ => none,
    }
}

/// What all widgets on a screen have in common.
#[derive(Clone, Debug)]
pub struct Look {
    pub light: bool,
    pub accent: [u8; 3],
    pub card: Card,
    /// How much of the colour of the glass there is, from 0 to 1.
    pub solid: f32,
    /// The soft wallpaper.
    pub ground: Option<Arc<Cover>>,
    /// They may move without anything having changed.
    pub moving: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self { light: false, accent: [0x4C, 0xA0, 0xFF], card: Card::Glass, solid: 0.55, ground: None, moving: true }
    }
}

/// As it can be seen on glass: many like dark colours for Windows.
fn readable(accent: [u8; 3], light: bool) -> Ink {
    let tone = Tone::of(Ink::from(accent).rgb());
    let [r, g, b] = tone.at(if light { tone.light.min(0.52) } else { tone.light.max(0.76) }).rgb();
    Ink([r, g, b, 1.0])
}

/// Paints the widget with its corner at 0, 0 in its size at 100 %. `screen` is where the whole screen is
/// then, to which the soft wallpaper belongs.
pub fn draw(on: &Canvas, widget: &Widget, look: &Look, screen: Spot, now: &Now, life: &mut Life) {
    let about = about(widget.kind);
    let card = widget.card.unwrap_or(look.card);
    // Without a card the wallpaper is behind the words, and white with a shadow can be read on it.
    let light = look.light && card != Card::Nothing;
    let accent = readable(widget.colour.unwrap_or(look.accent), light);
    let mut palette = Palette::new(light, accent.rgb().map(|part| (part * 255.0).round() as u8), true);
    if card == Card::Nothing {
        // Grey is lost on many wallpapers.
        (palette.muted, palette.track) = (WHITE.at(0.88), BLACK.at(0.38));
    }
    let own = widget.colour.map(Ink::from).or(about.colour.map(Ink::hex));
    let format = format(widget);
    let (w, h) = size_of(format);
    let view = View { light, w, h, format, ink: palette.text, soft: palette.muted, colour: own.unwrap_or(accent), palette, card, look, screen, widget, now, ticks: look.moving };
    (about.draw)(on, &view, life);
}

struct View<'a> {
    light: bool,
    w: f32,
    h: f32,
    format: Format,
    ink: Ink,
    soft: Ink,
    colour: Ink,
    palette: Palette,
    card: Card,
    look: &'a Look,
    screen: Spot,
    widget: &'a Widget,
    now: &'a Now,
    /// It is painted every second.
    ticks: bool,
}

impl View<'_> {
    fn all(&self) -> Spot {
        (0.0, 0.0, self.w, self.h)
    }

    /// Between the edges.
    fn inner(&self) -> f32 {
        self.w - 2.0 * PAD
    }

    fn has_card(&self) -> bool {
        self.card != Card::Nothing
    }

    /// The card behind everything else.
    fn card(&self, on: &Canvas) {
        let panel = Ink([self.palette.panel.0[0], self.palette.panel.0[1], self.palette.panel.0[2], 1.0]);
        match self.card {
            Card::Nothing => return,
            Card::Glass => match &self.look.ground {
                Some(ground) => {
                    on.through_hole(ground, self.screen, self.all(), ROUND);
                    on.fill(self.all(), ROUND, panel.at(0.8 * self.look.solid));
                }
                None => on.fill(self.all(), ROUND, panel.at(0.5 + 0.5 * self.look.solid)),
            },
            Card::Solid => on.fill(self.all(), ROUND, panel),
        }
        self.edge(on);
    }

    fn edge(&self, on: &Canvas) {
        if self.has_card() {
            on.edge(self.all(), ROUND, self.palette.edge);
        }
    }

    /// Without a card, words have a shadow, so that they can be read on every wallpaper.
    fn shaded(&self, how: Type, spot: Spot, ink: Ink, mut write: impl FnMut(Spot, Ink)) {
        if !self.has_card() {
            let by = (how.0 / 34.0).clamp(0.7, 1.8);
            for (x, y, solid) in [(0.0, by, 0.55), (by, 0.0, 0.32), (-by, 0.0, 0.32), (0.0, -by, 0.24), (0.0, 2.0 * by, 0.20)] {
                write((spot.0 + x, spot.1 + y, spot.2, spot.3), BLACK.at(solid * ink.0[3]));
            }
        }
        write(spot, ink);
    }

    fn text(&self, on: &Canvas, text: &str, how: Type, spot: Spot, ink: Ink) {
        self.shaded(how, spot, ink, |spot, ink| on.text(text, how, spot, ink));
    }

    /// For what changes often. Digits are all equally wide.
    fn number(&self, on: &Canvas, text: &str, how: Type, spot: Spot, ink: Ink) {
        self.shaded(how, spot, ink, |spot, ink| _ = on.number(text, how, spot, ink));
    }

    fn sign(&self, on: &Canvas, sign: char, size: f32, spot: Spot, ink: Ink) {
        self.shaded(Type(size, 400, Side::Middle), spot, ink, |spot, ink| on.sign(sign, size, spot, ink));
    }

    /// Says what is missing, and where to find it.
    fn hint(&self, on: &Canvas, sign: char, title: &str, about: &str) {
        self.sign(on, sign, 22.0, (PAD, PAD, 24.0, 24.0), self.soft);
        self.text(on, title, left(STRONG), (PAD, PAD + 32.0, self.inner(), 20.0), self.ink);
        self.shaded(left(LABEL), (PAD, PAD + 54.0, self.inner(), self.h - 2.0 * PAD - 54.0), self.soft, |spot, ink| on.words(about, left(LABEL), spot, ink));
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

    /// An hour of the day as this user reads it, and `AM` or `PM` if that is needed to understand it.
    fn hour(&self, hour: u16) -> (Short, &'static str) {
        if self.widget.twelve_hours {
            (Short::of(format_args!("{}", if hour % 12 == 0 { 12 } else { hour % 12 })), if hour < 12 { "AM" } else { "PM" })
        } else {
            (Short::of(format_args!("{hour:02}")), "")
        }
    }

    fn clock(&self) -> (Short, &'static str) {
        let (hour, half) = self.hour(self.now.time.hour);
        (Short::of(format_args!("{}:{:02}", &*hour, self.now.time.minute)), half)
    }

    fn weekday(&self) -> &'static str {
        DAYS[usize::from(self.now.time.weekday) % 7]
    }

    fn month(&self) -> &'static str {
        MONTHS[usize::from(self.now.time.month + 11) % 12]
    }

    /// Such as `Friday, 3 July`.
    fn date(&self) -> Short {
        Short::of(format_args!("{}, {} {}", self.weekday(), self.now.time.day, self.month()))
    }

    /// Degrees as this user reads them, from Celsius.
    fn degrees(&self, heat: f32) -> Short {
        let heat = if self.widget.fahrenheit { heat * 1.8 + 32.0 } else { heat };
        // There is no "-0".
        Short::of(format_args!("{}°", heat.round() as i32))
    }
}

const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS: [&str; 12] =
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// A number from 0 to 1 that looks like chance but is always the same for a star or a flake.
fn chance(which: u32, what: u32) -> f32 {
    let mut mixed = which.wrapping_mul(0x9E37_79B1) ^ what.wrapping_mul(0x85EB_CA77);
    mixed = (mixed ^ (mixed >> 15)).wrapping_mul(0xC2B2_AE3D);
    mixed ^= mixed >> 13;
    (mixed & 0xFFFF) as f32 / 65535.0
}

const fn middle(how: Letters) -> Type {
    Type(how.size, how.weight, Side::Middle)
}

const fn left(how: Letters) -> Type {
    Type(how.size, how.weight, Side::Left)
}

const fn right(how: Letters) -> Type {
    Type(how.size, how.weight, Side::Right)
}

/// For what is larger than all other words: the one thing that a widget is there for.
const fn letters(size: f32, weight: u16) -> Letters {
    Letters { size, weight }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lite_style::tone::contrast;
    use std::collections::BTreeSet;

    fn view<T>(widget: &Widget, now: &Now, see: impl FnOnce(&View) -> T) -> T {
        let look = Look::default();
        let palette = Palette::new(false, look.accent, true);
        see(&View { light: false, w: 1.0, h: 1.0, format: Format::Small, ink: WHITE, soft: WHITE, colour: WHITE, palette, card: Card::Glass, look: &look, screen: (0.0, 0.0, 1.0, 1.0), widget, now, ticks: true })
    }

    #[test]
    fn every_kind_is_offered_once() {
        let names: BTreeSet<&str> = KINDS.iter().map(|kind| name(*kind)).collect();
        assert_eq!(names.len(), KINDS.len());
        assert!(KINDS.iter().all(|kind| !matches!(pace(*kind, false), Pace::Moves(_) | Pace::Glides)), "nothing moves if it should not");
        let families: Vec<usize> = KINDS.iter().map(|kind| Family::ALL.iter().position(|one| *one == family(*kind)).unwrap()).collect();
        assert!(families.is_sorted(), "what belongs together stands together");
    }

    #[test]
    fn tiles_fit_together() {
        let (small, wide, large, huge) = (size_of(Format::Small), size_of(Format::Wide), size_of(Format::Large), size_of(Format::Huge));
        assert_eq!((2.0 * small.0 + GAP, small.1), wide);
        assert_eq!((wide.0, 2.0 * wide.1 + GAP), large);
        assert_eq!((2.0 * large.0 + GAP, large.1), huge);
        let odd = Widget { kind: WidgetKind::Network, format: Some(Format::Huge), ..Widget::default() };
        assert_eq!(format(&odd), Format::Wide, "a format that this kind does not have");
    }

    #[test]
    fn hours_are_written_both_ways() {
        let said = |hour, twelve_hours| {
            let mut now = Now::default();
            (now.time.hour, now.time.minute) = (hour, 5);
            view(&Widget { twelve_hours, ..Widget::default() }, &now, |view| {
                let (time, half) = view.clock();
                (time.to_string(), half)
            })
        };
        assert_eq!(said(0, true), ("12:05".into(), "AM"));
        assert_eq!(said(13, true), ("1:05".into(), "PM"));
        assert_eq!(said(9, false), ("09:05".into(), ""));
    }

    #[test]
    fn degrees_are_whole_and_never_less_than_nothing() {
        let said = |heat, fahrenheit| view(&Widget { fahrenheit, ..Widget::default() }, &Now::default(), |view| view.degrees(heat).to_string());
        assert_eq!([said(-0.3, false), said(21.6, false), said(-40.0, true), said(20.0, true)], ["0°", "22°", "-40°", "68°"]);
    }

    #[test]
    fn every_accent_can_be_seen_on_glass() {
        for accent in [[40, 0, 60], [0, 0, 0], [255, 255, 255], [255, 240, 0], [0, 120, 212], [0, 0, 255]] {
            assert!(contrast(readable(accent, false).rgb(), [0.12, 0.13, 0.15]) >= 4.5, "{accent:?} on dark glass");
            assert!(contrast(readable(accent, true).rgb(), [0.95, 0.96, 0.97]) >= 4.5, "{accent:?} on light glass");
        }
    }

    #[test]
    fn chance_covers_everything() {
        let all: Vec<f32> = (0..300).map(|which| chance(which, 2)).collect();
        assert!(all.iter().all(|value| (0.0..=1.0).contains(value)));
        assert!(all.iter().any(|value| *value < 0.05) && all.iter().any(|value| *value > 0.95));
    }
}
