//! What is on the panel, and how it moves. Nothing here knows about windows, so it can be tried out
//! without one.

use crate::feed::Known;
use crate::readout;
use lite_access::{Node, Role};
use lite_draw::{left, middle, right, sign, Canvas, Graph, Point, Short, Spot, Type};
use lite_sources::{Ring, PAST};
use lite_sources::machine::{Facts, Place};
use lite_style::frames::Watch;
use lite_style::motion::*;
use lite_style::tokens::{letters, radius, space, Colour, Letters, Level, Metric, Palette};
use std::time::{Duration, Instant};

pub const WIDE: f32 = 456.0;
pub const HIGH: f32 = 540.0;

/// Where the cards are.
const INNER: f32 = WIDE - 2.0 * space::M;
const TOP: f32 = 56.0;
const GAP: f32 = space::S;
/// So many seconds are seen on a graph.
const SEEN: f32 = 60.0;
const CADENCE: f32 = 1.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Summary,
    Processor,
    Memory,
    Disk,
    Graphics,
    Heat,
}

pub const TABS: [(Tab, &str); 6] = [
    (Tab::Summary, "Summary"),
    (Tab::Processor, "CPU"),
    (Tab::Memory, "Memory"),
    (Tab::Disk, "Disk"),
    (Tab::Graphics, "GPU"),
    (Tab::Heat, "Temperature"),
];

/// What a click does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Go(Tab),
    Settings,
}

#[derive(Clone, Copy, Debug)]
pub struct Control {
    pub area: Spot,
    pub act: Act,
    pub name: &'static str,
    /// One of the row at the top, of which one is chosen.
    pub is_tab: bool,
    own: usize,
}

/// The gear comes after the tabs, and the cards after that.
const GEAR: usize = TABS.len();
const CARDS: usize = GEAR + 1;
const MOST: usize = CARDS + 9;

/// Values that go from one number to the next.
#[derive(Clone, Copy)]
enum Value {
    Processor,
    Memory,
    Graphics,
    Disk,
    Heat,
    Down,
    Up,
    Read,
    Write,
}

const VALUES: usize = 9;
/// Graphs that share a scale: network and drives.
const NET: usize = 0;
const DRIVES: usize = 1;

pub struct Page {
    pub line: Timeline,
    pub watch: Watch,
    /// The colours between two looks of Windows.
    from: Palette,
    to: Palette,
    look: Tween,
    palette: Palette,
    pub tab: Tab,
    /// How much of every tab is seen, and how far it is from its place.
    seen: [Tween; TABS.len()],
    slide: [Tween; TABS.len()],
    tabs: [Spot; TABS.len()],
    pill: (Spring, Spring),
    cards: [Presence; 6],
    values: [Tween; VALUES],
    /// The colour of a value, and the soft light when it has become urgent.
    inks: [Blend; 4],
    pulses: [Tween; 4],
    levels: [Level; 4],
    tops: [Tween; 2],
    graphs: [Graph; 12],
    hover: [Tween; MOST],
    press: [Tween; MOST],
    controls: [Option<Control>; MOST],
    count: usize,
    /// Only the tab that is chosen can be used.
    live: bool,
    pub focus: Option<usize>,
    /// The focus is only seen after the keyboard was used.
    pub by_key: bool,
    /// Facts fade in where grey bars have been.
    told: Tween,
    pub fahrenheit: bool,
    arrived: Option<Instant>,
    gliding: [Option<Glide>; 5],
    /// Numbers are on their way to other ones.
    counts: bool,
    /// The colour of the card that is being painted, and where it is.
    ground: Colour,
    card_at: Point,
}

const URGENT: [Metric; 4] = [Metric::Processor, Metric::Memory, Metric::Disk, Metric::Heat];

fn urgent(metric: Metric) -> Option<usize> {
    URGENT.iter().position(|one| *one == metric)
}

fn has((x, y, w, h): Spot, at: Point) -> bool {
    at.0 >= x && at.0 < x + w && at.1 >= y && at.1 < y + h
}

/// How often a number is written while it is on its way.
const COUNTING: Duration = Duration::from_millis(33);

/// A graph that glides, for the frames in which nothing else changes.
#[derive(Clone, Copy)]
struct Glide {
    which: usize,
    /// In the card, and where that is.
    spot: Spot,
    card: Point,
    pixels: [i32; 4],
    ink: Colour,
    /// The colour of the card under it, and whether there are lines to read the value from.
    ground: Colour,
    lines: bool,
}

/// The next larger number of bytes that is easy to read: 1, 2 or 5 with zeros, in the unit in which it
/// is written.
fn round_up(bytes: f32) -> f32 {
    let mut unit = 1024.0;
    while bytes > 500.0 * unit {
        unit *= 1024.0;
    }
    let steps = [1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0];
    steps.into_iter().map(|step| step * unit).find(|step| *step >= bytes).unwrap_or(500.0 * unit)
}

fn all((_, _, w, h): Spot) -> Point {
    (w, h)
}

impl Page {
    pub fn new(palette: Palette, line: Timeline, fahrenheit: bool) -> Self {
        let mut page = Self {
            line,
            watch: Watch::default(),
            from: palette,
            to: palette,
            look: Tween::at(1.0),
            palette,
            tab: Tab::Summary,
            seen: [Tween::at(0.0); TABS.len()],
            slide: [Tween::at(0.0); TABS.len()],
            tabs: [(0.0, 0.0, 0.0, 0.0); TABS.len()],
            pill: (Spring::at(0.0), Spring::at(0.0)),
            cards: Default::default(),
            values: [Tween::at(0.0); VALUES],
            inks: [Blend::at(palette.text); 4],
            pulses: [Tween::at(1.0); 4],
            levels: [Level::Fine; 4],
            tops: [Tween::at(1.0); 2],
            graphs: Default::default(),
            hover: [Tween::at(0.0); MOST],
            press: [Tween::at(0.0); MOST],
            controls: [None; MOST],
            count: 0,
            live: true,
            focus: None,
            by_key: false,
            told: Tween::at(0.0),
            fahrenheit,
            arrived: None,
            gliding: [None; 5],
            counts: false,
            ground: palette.card,
            card_at: (0.0, 0.0),
        };
        page.seen[0].jump(1.0);
        for (index, card) in page.cards.iter_mut().enumerate() {
            card.enter(stagger(index), &page.line);
        }
        page
    }

    pub fn palette(&self) -> &Palette {
        &self.palette
    }

    /// Windows looks different now.
    pub fn set_look(&mut self, palette: Palette) {
        if palette != self.to {
            (self.from, self.to) = (self.palette, palette);
            self.look.jump(0.0);
            self.look.go(1.0, STATE, &self.line);
            self.colour_values();
        }
    }

    /// Something was measured. The first time everything is there at once.
    pub fn news(&mut self, known: &Known) {
        let first = self.arrived.is_none();
        self.arrived = known.at;
        let rings = [&known.processor, &known.memory, &known.graphics, &known.disk, &known.heat, &known.down, &known.up, &known.read, &known.write];
        for (index, (value, ring)) in self.values.iter_mut().zip(rings).enumerate() {
            let written = |value: f32| {
                let bytes = index >= Value::Down as usize;
                if bytes { Short::bytes(f64::from(value)) } else { (Short::of(format_args!("{value:.0}")), "") }
            };
            let ((before, unit), (after, other)) = (written(value.aim()), written(ring.last()));
            // A change that nobody can read is not worth a movement.
            if first {
                value.jump(ring.last());
            } else if *before != *after || unit != other {
                value.go(ring.last(), COUNT, &self.line);
            }
        }
        // Not less than what is always going on.
        let top = |one: &Ring, two: &Ring, least: f32| round_up(one.top().max(two.top()).max(least));
        let tops = [top(&known.down, &known.up, 1e5), top(&known.read, &known.write, 1e6)];
        for (now, top) in self.tops.iter_mut().zip(tops) {
            if first {
                now.jump(top);
            } else {
                now.go(top, COUNT, &self.line);
            }
        }
        for (index, metric) in URGENT.into_iter().enumerate() {
            let level = known.levels.of(metric);
            if level > std::mem::replace(&mut self.levels[index], level) && !first {
                self.pulses[index].jump(0.0);
                self.pulses[index].go(1.0, STATE, &self.line);
            }
        }
        self.colour_values();
    }

    fn colour_values(&mut self) {
        for (ink, level) in self.inks.iter_mut().zip(self.levels) {
            ink.go(self.to.value(level), STATE, &self.line);
        }
    }

    pub fn go(&mut self, tab: Tab) {
        if tab == self.tab {
            return;
        }
        let forward = if tab as usize > self.tab as usize { 1.0 } else { -1.0 };
        self.tab = tab;
        for index in 0..TABS.len() {
            if index == tab as usize {
                if self.seen[index].get(&mut self.line.clone()) == 0.0 {
                    self.slide[index].jump(forward * space::S);
                }
                self.seen[index].go(1.0, SWAP, &self.line);
                self.slide[index].go(0.0, MOVE_CONTENT, &self.line);
            } else {
                self.seen[index].go(0.0, SWAP, &self.line);
                self.slide[index].go(-forward * space::S, MOVE_CONTENT, &self.line);
            }
        }
        self.pill_to(tab);
        for index in CARDS..MOST {
            self.hover[index].jump(0.0);
            self.press[index].jump(0.0);
        }
    }

    fn pill_to(&mut self, tab: Tab) {
        let area = self.tabs[tab as usize];
        self.pill.0.go(area.0, &self.line);
        self.pill.1.go(area.2, &self.line);
    }

    /// The control at a point.
    pub fn at(&self, point: Point) -> Option<&Control> {
        self.controls().find(|control| has(control.area, point))
    }

    pub fn controls(&self) -> impl DoubleEndedIterator<Item = &Control> {
        self.controls[..self.count].iter().flatten()
    }

    /// Where the pointer is, and whether its button is down.
    pub fn point(&mut self, point: Option<Point>, down: bool) {
        let on = point.and_then(|point| self.at(point)).map(|control| control.own);
        for index in 0..MOST {
            let is = |yes: bool| f32::from(u8::from(yes));
            self.hover[index].go(is(on == Some(index)), HOVER, &self.line);
            self.press[index].go(is(down && on == Some(index)), PRESS, &self.line);
        }
    }

    /// To the next control, or to the one before.
    pub fn step(&mut self, back: bool) {
        let count = self.controls().count();
        if count == 0 {
            return;
        }
        let place = self.focus.and_then(|focus| self.controls().position(|control| control.own == focus));
        // The row of tabs is one stop, as everywhere in Windows. Inside of it one uses the arrows.
        let stops = |own: usize| own >= GEAR || own == self.tab as usize;
        let mut next = place;
        for _ in 0..count {
            let at = match (next, back) {
                (None, false) => 0,
                (None, true) => count - 1,
                (Some(at), false) => (at + 1) % count,
                (Some(at), true) => (at + count - 1) % count,
            };
            next = Some(at);
            if self.controls().nth(at).is_some_and(|control| stops(control.own)) {
                break;
            }
        }
        self.focus = next.and_then(|at| self.controls().nth(at)).map(|control| control.own);
        self.by_key = true;
    }

    /// To a tab beside the one that is chosen, while the focus is on them.
    pub fn neighbour(&mut self, back: bool) {
        let (now, count) = (self.tab as usize, TABS.len());
        let next = if back { (now + count - 1) % count } else { (now + 1) % count };
        self.go(TABS[next].0);
        (self.focus, self.by_key) = (Some(next), true);
    }

    pub fn focused(&self) -> Option<&Control> {
        self.controls().find(|control| Some(control.own) == self.focus)
    }

    /// What the panel shows, in words, for those who cannot see it.
    pub fn nodes(&self, known: &Known, scale: f32, corner: Point) -> Vec<Node> {
        let percent = |ring: &Ring| format!("{:.0} percent", ring.last());
        let speed = |ring: &Ring| {
            let (value, unit) = Short::bytes(f64::from(ring.last()));
            format!("{} {unit} per second", &*value)
        };
        let controls = self.controls().map(|control| {
            let (x, y, w, h) = control.area;
            let value = match control.act {
                _ if control.is_tab => String::new(),
                Act::Go(Tab::Processor) => percent(&known.processor),
                Act::Go(Tab::Memory) => percent(&known.memory),
                Act::Go(Tab::Graphics) => percent(&known.graphics),
                Act::Go(Tab::Disk) => format!("Read {}, write {}", speed(&known.read), speed(&known.write)),
                _ => String::new(),
            };
            Node {
                id: control.own as i32 + 1,
                area: [(corner.0 + x) * scale, (corner.1 + y) * scale, w * scale, h * scale],
                role: if control.is_tab { Role::Tab } else { Role::Button },
                name: control.name.into(),
                value,
                chosen: control.is_tab && control.act == Act::Go(self.tab),
                focus: self.focus == Some(control.own),
            }
        });
        let mut nodes: Vec<Node> = controls.collect();
        let mut text = |name: &str, value: String| {
            let id = 100 + nodes.len() as i32;
            let area = [(corner.0 + space::M) * scale, (corner.1 + TOP) * scale, INNER * scale, (HIGH - TOP - space::M) * scale];
            nodes.push(Node { id, area, role: Role::Text, name: format!("{name}: {value}"), value, chosen: false, focus: false });
        };
        match self.tab {
            Tab::Summary => text("Network", format!("Download {}, upload {}", speed(&known.down), speed(&known.up))),
            Tab::Processor => text("Processor", percent(&known.processor)),
            Tab::Memory => text("Memory in use", percent(&known.memory)),
            Tab::Disk => text("Busiest drive", percent(&known.disk)),
            Tab::Graphics => text("Graphics", percent(&known.graphics)),
            Tab::Heat if known.has_heat => text("Warmest chip", readout::heat(known.heat.last(), self.fahrenheit).to_string()),
            Tab::Heat => text("Temperature", "not known".into()),
        }
        nodes
    }

    /// Somebody uses a control from outside.
    pub fn by_id(&self, id: i32) -> Option<&Control> {
        self.controls().find(|control| control.own as i32 + 1 == id)
    }

    pub fn focus_on(&mut self, id: i32) {
        (self.focus, self.by_key) = (self.by_id(id).map(|control| control.own), true);
    }

    /// The facts are there for the first time.
    pub fn tell(&mut self) {
        self.told.go(1.0, SWAP, &self.line);
    }

    /// For how long the picture is still right if nothing else happens: a graph that moves by less
    /// than a quarter of a pixel looks the same. `None` if it stands still.
    pub fn glides(&self, scale: f32) -> Option<Duration> {
        let arrived = self.arrived.filter(|_| self.gliding[0].is_some() && self.line.moves)?;
        (arrived.elapsed().as_secs_f32() < CADENCE).then(|| Duration::from_secs_f32((0.25 * SEEN / (INNER * scale)).min(0.1)))
    }

    fn value(&mut self, value: Value) -> f32 {
        let value = &self.values[value as usize];
        self.counts |= !value.is_done(&self.line);
        value.peek(&self.line)
    }

    /// Digits that change more often than this cannot be told apart, so numbers do not need every frame
    /// of the screen.
    pub fn counts(&self) -> Option<Duration> {
        self.counts.then_some(COUNTING)
    }

    fn ink(&mut self, metric: Metric) -> Colour {
        urgent(metric).map_or(self.palette.text, |index| self.inks[index].get(&mut self.line))
    }

    /// The hue of a metric, and only if it is urgent the colour for that.
    fn hue(&mut self, metric: Metric) -> Colour {
        match urgent(metric) {
            Some(index) if self.levels[index] != Level::Fine => self.inks[index].get(&mut self.line),
            _ => self.palette.metric(metric),
        }
    }

    pub fn frame(&mut self, on: &Canvas, known: &Known, facts: Option<&Facts>) {
        let by = self.look.get(&mut self.line);
        self.palette = self.from.mix(&self.to, by);
        (self.count, self.gliding, self.counts) = (0, [None; 5], false);
        if self.tabs[0].2 == 0.0 {
            self.lay_tabs(on);
        }
        self.header(on);
        for (index, (tab, _)) in TABS.into_iter().enumerate() {
            let (seen, slide) = (self.seen[index].get(&mut self.line), self.slide[index].get(&mut self.line));
            self.live = tab == self.tab;
            if seen > 0.0 {
                on.moved(seen, 1.0, (0.0, 0.0), (slide, 0.0), || self.body(on, tab, known, facts));
            }
        }
        self.live = true;
        if self.focus.is_some() && self.focused().is_none() {
            self.focus = None;
        }
        if let Some(control) = self.focused().copied().filter(|_| self.by_key) {
            let (x, y, w, h) = control.area;
            let round = if control.own <= GEAR { radius::PILL } else { radius::CARD };
            on.frame((x + 1.0, y + 1.0, w - 2.0, h - 2.0), round.min(h / 2.0), 2.0, self.palette.text);
        }
        if self.watch.shown {
            self.overlay(on);
        }
    }

    fn control(&mut self, own: usize, area: Spot, act: Act, name: &'static str) {
        if self.live && self.count < MOST {
            self.controls[self.count] = Some(Control { area, act, name, is_tab: own < GEAR, own });
            self.count += 1;
        }
    }

    fn lay_tabs(&mut self, on: &Canvas) {
        let mut x = space::M;
        for (index, (_, name)) in TABS.iter().enumerate() {
            let wide = (on.wide(name, left(letters::TAB)) + 20.0).ceil();
            self.tabs[index] = (x, space::M, wide, 32.0);
            x += wide;
        }
        let area = self.tabs[self.tab as usize];
        self.pill.0.jump(area.0);
        self.pill.1.jump(area.2);
    }

    fn header(&mut self, on: &Canvas) {
        let (x, w) = (self.pill.0.get(0.2, &mut self.line), self.pill.1.get(0.2, &mut self.line));
        let c = self.palette;
        on.fill((x, space::M, w, 32.0), radius::PILL, c.accent);
        for (index, (tab, name)) in TABS.into_iter().enumerate() {
            let area = self.tabs[index];
            let hover = self.hover[index].get(&mut self.line);
            let press = self.press[index].get(&mut self.line);
            // How much of the pill is behind it already.
            let under = ((x + w).min(area.0 + area.2) - x.max(area.0)).max(0.0) / area.2.max(1.0);
            if hover > 0.0 && under < 1.0 {
                on.fill(area, radius::PILL, c.card_hover.at(hover * (1.0 - under)));
            }
            let ink = c.muted.mix(c.text, hover).mix(c.on_accent, under);
            on.moved(1.0, 1.0 - (1.0 - PRESSED) * press, (area.0 + area.2 / 2.0, area.1 + 16.0), (0.0, 0.0), || {
                on.text(name, middle(letters::TAB), area, ink);
            });
            self.control(index, area, Act::Go(tab), name);
        }
        let area = (WIDE - space::M - 32.0, space::M, 32.0, 32.0);
        let (hover, press) = (self.hover[GEAR].get(&mut self.line), self.press[GEAR].get(&mut self.line));
        on.fill(area, radius::PILL, c.card_hover.at(hover));
        on.moved(1.0, 1.0 - (1.0 - PRESSED) * press, (area.0 + 16.0, area.1 + 16.0), (0.0, 0.0), || {
            on.sign(sign::SETTINGS, 14.0, area, c.muted.mix(c.text, hover));
        });
        self.control(GEAR, area, Act::Settings, "Settings");
    }

    /// A layer on the panel. `order` is when it comes after the panel has opened. What is drawn inside
    /// has its corner at 0, 0.
    fn card(&mut self, on: &Canvas, order: usize, spot: Spot, link: Option<(Act, &'static str)>, pulse: Option<Metric>, draw: impl FnOnce(&mut Self, &Canvas, Point)) {
        let presence = self.cards[order.min(5)];
        let (fade, below) = (presence.get(&mut self.line), presence.below(RISE_CARD, &self.line));
        let own = CARDS + order;
        let (hover, press) = match link {
            Some((act, name)) => {
                self.control(own, spot, act, name);
                (self.hover[own].get(&mut self.line), self.press[own].get(&mut self.line))
            }
            None => (0.0, 0.0),
        };
        if fade <= 0.0 {
            return;
        }
        let c = self.palette;
        let light = pulse.and_then(urgent).map(|index| {
            let part = self.pulses[index].get(&mut self.line);
            (self.inks[index].get(&mut self.line), (part * std::f32::consts::PI).sin())
        });
        let middle = (spot.0 + spot.2 / 2.0, spot.1 + spot.3 / 2.0);
        on.moved(fade, 1.0 - (1.0 - PRESSED) * press, middle, (0.0, below), || {
            on.fill(spot, radius::CARD, c.card.mix(c.card_hover, hover));
            on.edge(spot, radius::CARD, c.edge.mix(c.edge_hover, hover));
            if let Some((ink, strong)) = light.filter(|light| light.1 > 0.01) {
                on.fill(spot, radius::CARD, ink.at(0.12 * strong));
                on.edge(spot, radius::CARD, ink.at(0.8 * strong));
            }
            (self.ground, self.card_at) = (c.card.mix(c.card_hover, hover), (spot.0, spot.1));
            on.moved(1.0, 1.0, (0.0, 0.0), (spot.0, spot.1), || draw(self, on, all(spot)));
        });
    }

    /// A number and its unit, which is smaller and stands on the same line. Says how wide it is.
    fn figure(&self, on: &Canvas, value: &str, unit: &str, how: Letters, (x, y, w, h): Spot, ink: Colour) -> f32 {
        let wide = on.number(value, left(how), (x, y, w, h), ink);
        let small = if how.size > 24.0 { letters::TITLE } else { letters::LABEL };
        // Both have their middle in the same place, and this is what one is higher than the other.
        let down = (how.size - small.size) * 0.35;
        let gap = if unit == "%" || unit == "°" { 1.0 } else { space::XS };
        wide + gap + on.number(unit, Type(small.size, 400, lite_draw::Side::Left), (x + wide + gap, y + down, w, h), self.palette.muted)
    }

    fn percent(&mut self, on: &Canvas, value: Value, how: Letters, spot: Spot, ink: Colour) {
        let value = Short::of(format_args!("{:.0}", self.value(value)));
        self.figure(on, &value, "%", how, spot, ink);
    }

    fn speed(&mut self, on: &Canvas, value: Value, how: Letters, spot: Spot) {
        let (value, unit) = Short::bytes(f64::from(self.value(value)));
        let unit = Short::of(format_args!("{unit}/s"));
        self.figure(on, &value, &unit, how, spot, self.palette.text);
    }

    /// The last minute of `ring`, gliding to the left until the next value comes.
    #[allow(clippy::too_many_arguments)]
    fn graph(&mut self, on: &Canvas, which: usize, known: &Known, ring: &Ring, top: f32, spot: Spot, ink: Colour, lines: bool) {
        let size = all(spot);
        let step = size.0 / SEEN;
        let first = PAST - (known.number as usize).min(PAST);
        let graph = &mut self.graphs[which];
        if graph.is_old(known.number, top, size) {
            graph.make(on, ring.iter().skip(first), known.number, top, step, size);
        }
        let glide = Glide { which, spot, card: self.card_at, pixels: on.pixels(spot), ink, ground: self.ground, lines };
        if let Some(free) = self.gliding.iter_mut().find(|glide| glide.is_none()) {
            *free = Some(glide);
        }
        self.glide(on, &glide, known);
    }

    fn glide(&self, on: &Canvas, glide: &Glide, known: &Known) {
        let Glide { which, spot, ink, .. } = *glide;
        if glide.lines {
            let pixel = 1.0 / on.scale();
            for part in [0.0, 0.5, 1.0] {
                on.fill((spot.0, spot.1 + part * (spot.3 - pixel), spot.2, pixel), 0.0, self.palette.edge);
            }
        }
        let past = self.arrived.map_or(CADENCE, |arrived| arrived.elapsed().as_secs_f32());
        let gone = if self.line.moves { (past / CADENCE).min(1.0) } else { 1.0 };
        let first = PAST - (known.number as usize).min(PAST);
        // The newest value comes in from the right, so two more are kept on the left.
        let before = (PAST - 1) as f32 - SEEN;
        on.graph(&self.graphs[which], spot, (before - 1.0 + gone - first as f32) * (spot.2 / SEEN), ink);
    }

    /// The parts of the panel in which graphs glide, in pixels. Two can be in the same.
    pub fn moving_parts(&self) -> impl Iterator<Item = [i32; 4]> + '_ {
        let all = || self.gliding.iter().flatten().map(|glide| glide.pixels);
        all().enumerate().filter(move |(index, part)| !all().take(*index).any(|before| before == *part)).map(|(_, part)| part)
    }

    /// Paints one of these parts again, on the bare ground of the panel. Everything else is as it was.
    pub fn move_part(&self, on: &Canvas, part: [i32; 4], known: &Known) {
        let mut is_first = true;
        for glide in self.gliding.iter().flatten().filter(|glide| glide.pixels == part) {
            on.moved(1.0, 1.0, (0.0, 0.0), glide.card, || {
                if std::mem::take(&mut is_first) {
                    let (x, y, w, h) = glide.spot;
                    on.fill((x - 2.0, y - 2.0, w + 4.0, h + 4.0), 0.0, glide.ground);
                }
                self.glide(on, glide, known);
            });
        }
    }

    /// Stands where something will be written in a moment.
    fn bone(&mut self, on: &Canvas, spot: Spot) {
        let ink = self.palette.track;
        on.fill(spot, radius::CONTROL, ink);
        if self.line.moves {
            self.line.keep_going();
            let at = (self.line.now() / 1.2).fract() as f32 * (INNER + 240.0) - 120.0;
            on.within(spot, || on.light((at - 120.0, spot.1, 240.0, spot.3), 0.0, (at, spot.1), (120.0, 400.0), ink));
        }
    }

    fn body(&mut self, on: &Canvas, tab: Tab, known: &Known, facts: Option<&Facts>) {
        let x = space::M;
        match tab {
            Tab::Summary => self.summary(on, known, facts),
            Tab::Processor => {
                self.large(on, known, Metric::Processor, Value::Processor, 7);
                self.card(on, 1, (x, TOP + 236.0, INNER, 236.0), None, None, |page, on, size| page.about_processor(on, size, facts));
            }
            Tab::Memory => {
                self.large(on, known, Metric::Memory, Value::Memory, 8);
                self.card(on, 1, (x, TOP + 236.0, INNER, 236.0), None, None, |page, on, size| page.about_memory(on, size, facts));
            }
            Tab::Disk => {
                self.large(on, known, Metric::Disk, Value::Disk, 9);
                self.card(on, 1, (x, TOP + 236.0, INNER, 236.0), None, None, |page, on, size| page.volumes(on, size, facts));
            }
            Tab::Graphics => {
                self.large(on, known, Metric::Graphics, Value::Graphics, 10);
                self.card(on, 1, (x, TOP + 236.0, INNER, 236.0), None, None, |page, on, size| page.chips(on, size, facts));
            }
            Tab::Heat => {
                self.large(on, known, Metric::Heat, Value::Heat, 11);
                self.card(on, 1, (x, TOP + 236.0, INNER, 236.0), None, None, |page, on, size| page.sensors(on, size, facts));
            }
        }
    }

    fn summary(&mut self, on: &Canvas, known: &Known, facts: Option<&Facts>) {
        let (x, pad) = (space::M, space::M);
        let third = (INNER - 2.0 * GAP) / 3.0;
        let loads = [
            (Metric::Processor, Value::Processor, Tab::Processor, "CPU"),
            (Metric::Memory, Value::Memory, Tab::Memory, "Memory"),
            (Metric::Graphics, Value::Graphics, Tab::Graphics, "GPU"),
        ];
        for (index, (metric, value, tab, name)) in loads.into_iter().enumerate() {
            let spot = (x + index as f32 * (third + GAP), TOP, third, 112.0);
            self.card(on, index, spot, Some((Act::Go(tab), name)), Some(metric), |page, on, (w, _)| {
                on.text(name, left(letters::LABEL), (pad, space::S, w - 2.0 * pad, 16.0), page.palette.muted);
                let (ink, hue) = (page.ink(metric), page.hue(metric));
                page.percent(on, value, letters::VALUE, (pad, 26.0, w, 32.0), ink);
                page.graph(on, index, known, known.ring(metric), 100.0, (pad, 64.0, w - 2.0 * pad, 40.0), hue, false);
            });
        }
        self.traffic(on, 3, (x, TOP + 120.0, INNER, 128.0), None, known, "Network", Metric::Network, NET, [(Value::Down, "Download"), (Value::Up, "Upload")]);
        self.traffic(on, 4, (x, TOP + 256.0, INNER, 120.0), Some((Act::Go(Tab::Disk), "Storage")), known, "Storage", Metric::Disk, DRIVES, [(Value::Read, "Read"), (Value::Write, "Write")]);
        let speed = facts.map(|facts| Short::of(format_args!("{:.2} GHz", facts.speed)));
        // The graphics chip that does the most is not known, but the one with the most memory is it.
        let card = facts.and_then(|facts| facts.cards.iter().max_by_key(|card| (!card.in_processor, card.all)));
        let warmth = facts.zip(card).and_then(|(facts, card)| facts.sensors.iter().find(|sensor| sensor.name == card.name)?.heat);
        let warmth = warmth.map(|heat| readout::heat(heat, self.fahrenheit));
        let top = TOP + 384.0;
        let rows = [
            (sign::PROCESSOR, "Processor", facts.map(|facts| facts.processor.as_str()), speed, Tab::Processor),
            (sign::GRAPHICS, "Graphics", facts.map(|_| card.map_or("No graphics chip", |card| card.name.as_str())), warmth, Tab::Graphics),
        ];
        let half = (INNER - GAP) / 2.0;
        for (index, (sign, name, about, value, tab)) in rows.into_iter().enumerate() {
            let spot = (x + index as f32 * (half + GAP), top, half, 88.0);
            self.card(on, 5 + index, spot, Some((Act::Go(tab), name)), None, |page, on, (w, _)| {
                let c = page.palette;
                on.sign(sign, 14.0, (pad, space::S, 14.0, 16.0), c.muted);
                on.text(name, left(letters::LABEL), (pad + 22.0, space::S, w, 16.0), c.muted);
                let Some(about) = about else {
                    page.bone(on, (pad, 32.0, w - 48.0, 14.0));
                    page.bone(on, (pad, 54.0, 90.0, 14.0));
                    return;
                };
                let told = page.told.get(&mut page.line);
                if let Some(value) = &value {
                    on.moved(told, 1.0, (0.0, 0.0), (0.0, 0.0), || on.number(value, right(letters::STRONG), (0.0, space::S, w - pad, 16.0), c.text));
                }
                on.moved(told, 1.0, (0.0, 0.0), (0.0, 0.0), || on.words(about, left(letters::BODY), (pad, 32.0, w - 2.0 * pad, 40.0), c.text));
            });
        }
    }

    /// Two speeds in one card with one graph: what comes is strong, what goes is weaker.
    #[allow(clippy::too_many_arguments)]
    fn traffic(&mut self, on: &Canvas, order: usize, spot: Spot, link: Option<(Act, &'static str)>, known: &Known, name: &'static str, metric: Metric, scale: usize, both: [(Value, &'static str); 2]) {
        let pad = space::M;
        self.card(on, order, spot, link, None, |page, on, (w, h)| {
            let c = page.palette;
            on.text(name, left(letters::LABEL), (pad, space::S, 200.0, 16.0), c.muted);
            let hue = c.metric(metric);
            let top = page.tops[scale].get(&mut page.line);
            let (value, unit) = Short::bytes(f64::from(page.tops[scale].aim()));
            on.number(&Short::of(format_args!("{} {unit}/s", &*value)), right(letters::LABEL), (0.0, space::S, w - pad, 16.0), c.muted);
            let rings = if scale == NET { [&known.down, &known.up] } else { [&known.read, &known.write] };
            let place = (148.0, 30.0, w - 148.0 - pad, h - 30.0 - pad);
            for (index, ring) in rings.into_iter().enumerate().rev() {
                page.graph(on, 3 + 2 * scale + index, known, ring, top, place, hue.at(if index == 0 { 1.0 } else { 0.5 }), false);
            }
            let row = (h - 32.0) / 2.0;
            for (index, (value, name)) in both.into_iter().enumerate() {
                let y = 28.0 + index as f32 * row;
                // The same strength as its line, so one can tell which is which.
                on.dot((pad + 3.0, y + 8.0), 3.0, hue.at(if index == 0 { 1.0 } else { 0.5 }));
                on.text(name, left(letters::LABEL), (pad + 12.0, y, 120.0, 16.0), c.muted);
                page.speed(on, value, letters::FIGURE, (pad, y + 17.0, 130.0, 22.0));
            }
        });
    }

    /// The card at the top of a tab: one value and its last minute.
    fn large(&mut self, on: &Canvas, known: &Known, metric: Metric, value: Value, which: usize) {
        let spot = (space::M, TOP, INNER, 228.0);
        let pad = space::M;
        self.card(on, 0, spot, None, Some(metric), |page, on, (w, _)| {
            let (c, ink, hue) = (page.palette, page.ink(metric), page.hue(metric));
            let place = (pad, 60.0, w - 2.0 * pad, 136.0);
            let end = match metric {
                Metric::Heat if !known.has_heat => {
                    on.words("No chip in this computer tells its temperature.", left(letters::BODY), (pad, pad, w - 2.0 * pad, 40.0), c.muted);
                    return;
                }
                Metric::Heat => {
                    let warm = page.value(value);
                    on.number(&readout::heat(warm, page.fahrenheit), left(letters::VALUE), (pad, space::S, 200.0, 40.0), ink);
                    readout::heat(100.0, page.fahrenheit)
                }
                _ => {
                    page.percent(on, value, letters::VALUE, (pad, space::S, 200.0, 40.0), ink);
                    Short::of(format_args!("100%"))
                }
            };
            if metric == Metric::Disk {
                for (index, (value, name)) in [(Value::Read, "Read"), (Value::Write, "Write")].into_iter().enumerate() {
                    let x = 100.0 + index as f32 * 88.0;
                    on.text(name, left(letters::LABEL), (x, 8.0, 80.0, 16.0), c.muted);
                    page.speed(on, value, letters::STRONG, (x, 24.0, 86.0, 20.0));
                }
            }
            let caption = match metric {
                Metric::Processor => "All threads together",
                Metric::Memory => "In use",
                Metric::Disk => "The busiest drive",
                Metric::Heat => "The warmest chip",
                _ => "The busiest part of the chip",
            };
            on.text(caption, right(letters::LABEL), (pad, 12.0, w - 2.0 * pad, 16.0), c.muted);
            on.number(&end, right(letters::LABEL), (pad, 40.0, w - 2.0 * pad, 16.0), c.muted);
            page.graph(on, which, known, known.ring(metric), 100.0, place, hue, true);
            on.text("A minute ago", left(letters::LABEL), (pad, 202.0, 200.0, 16.0), c.muted);
            on.text("Now", right(letters::LABEL), (pad, 202.0, w - 2.0 * pad, 16.0), c.muted);
        });
    }

    /// Up to six facts with their names, two in a row.
    fn grid(&mut self, on: &Canvas, wide: f32, top: f32, facts: &[(&str, Short)]) {
        let half = (wide - 2.0 * space::M) / 2.0;
        let (c, told) = (self.palette, self.told.get(&mut self.line));
        on.moved(told, 1.0, (0.0, 0.0), (0.0, 0.0), || {
            for (index, (name, value)) in facts.iter().enumerate() {
                let (x, y) = (space::M + (index % 2) as f32 * half, top + (index / 2) as f32 * 56.0);
                on.text(name, left(letters::LABEL), (x, y, half, 16.0), c.muted);
                on.number(value, left(letters::TITLE), (x, y + 18.0, half, 22.0), c.text);
            }
        });
    }

    /// Grey bars where [`Page::grid`] will be.
    fn bones(&mut self, on: &Canvas, count: usize) {
        for index in 0..count {
            let (x, y) = (space::M + (index % 2) as f32 * 204.0, 16.0 + (index / 2) as f32 * 56.0);
            self.bone(on, (x, y, 72.0, 12.0));
            self.bone(on, (x, y + 20.0, 116.0, 16.0));
        }
    }

    fn about_processor(&mut self, on: &Canvas, (w, _): Point, facts: Option<&Facts>) {
        let Some(facts) = facts else {
            return self.bones(on, 8);
        };
        on.text(&facts.processor, left(letters::STRONG), (space::M, space::M, w - 2.0 * space::M, 20.0), self.palette.text);
        let hours = facts.since.as_secs() / 3600;
        let up = match hours {
            0..48 => Short::of(format_args!("{hours} h {} min", facts.since.as_secs() / 60 % 60)),
            _ => Short::of(format_args!("{} days {} h", hours / 24, hours % 24)),
        };
        let count = |count: u32| Short::of(format_args!("{count}"));
        self.grid(on, w, 52.0, &[
            ("Speed", Short::of(format_args!("{:.2} GHz", facts.speed))),
            ("Logical processors", Short::of(format_args!("{}", facts.threads))),
            ("Processes", count(facts.processes)),
            ("Threads", count(facts.strands)),
            ("Handles", count(facts.handles)),
            ("Running for", up),
        ]);
    }

    fn about_memory(&mut self, on: &Canvas, (w, _): Point, facts: Option<&Facts>) {
        let Some(memory) = facts.map(|facts| facts.memory) else {
            return self.bones(on, 6);
        };
        let giga = |bytes: u64| bytes as f64 / 1073741824.0;
        let one = |bytes: u64| Short::of(format_args!("{:.1} GB", giga(bytes)));
        self.grid(on, w, 16.0, &[
            ("In use", one(memory.used)),
            ("Available", one(memory.all - memory.used)),
            ("Usable", one(memory.all)),
            ("Cached", one(memory.cached)),
            ("Committed", one(memory.committed)),
            ("Commit limit", one(memory.limit)),
        ]);
    }

    /// Rows with a name, how much is used, and a bar.
    fn bars<'a>(&mut self, on: &Canvas, wide: f32, high: f32, hue: Colour, rows: impl Iterator<Item = (Short, &'a str, Short, f32)>) {
        let (c, told) = (self.palette, self.told.get(&mut self.line));
        let inner = wide - 2.0 * space::M;
        on.moved(told, 1.0, (0.0, 0.0), (0.0, 0.0), || {
            for (index, (short, name, value, share)) in rows.enumerate() {
                let y = space::M + index as f32 * high;
                let taken = if short.is_empty() { 0.0 } else { on.number(&short, left(letters::STRONG), (space::M, y, 60.0, 20.0), c.text) + space::S };
                let end = on.number(&value, right(letters::LABEL), (space::M, y, inner, 20.0), c.muted);
                on.text(name, left(letters::BODY), (space::M + taken, y, inner - taken - end - space::M, 20.0), c.text);
                on.fill((space::M, y + 25.0, inner, 4.0), 2.0, c.track);
                if share > 0.0 {
                    on.fill((space::M, y + 25.0, (inner * share.min(1.0)).max(4.0), 4.0), 2.0, hue);
                }
            }
        });
    }

    fn volumes(&mut self, on: &Canvas, (w, _): Point, facts: Option<&Facts>) {
        let Some(facts) = facts else {
            return self.bones(on, 6);
        };
        let giga = |bytes: u64| bytes as f64 / 1073741824.0;
        let rows = facts.volumes.iter().take(5).map(|volume| {
            let free = Short::of(format_args!("{:.0} of {:.0} GB free", giga(volume.all - volume.used), giga(volume.all)));
            let name = if volume.name.is_empty() { "Drive" } else { &volume.name };
            (Short::of(format_args!("{}:", volume.letter)), name, free, volume.used as f32 / volume.all.max(1) as f32)
        });
        let hue = self.palette.metric(Metric::Disk);
        self.bars(on, w, 43.0, hue, rows);
    }

    fn chips(&mut self, on: &Canvas, (w, _): Point, facts: Option<&Facts>) {
        let Some(facts) = facts else {
            return self.bones(on, 4);
        };
        let giga = |bytes: u64| bytes as f64 / 1073741824.0;
        let rows = facts.cards.iter().take(4).map(|card| {
            let used = Short::of(format_args!("{:.1} of {:.1} GB", giga(card.used), giga(card.all)));
            (Short::new(), card.name.as_str(), used, card.used as f32 / card.all.max(1) as f32)
        });
        let hue = self.palette.metric(Metric::Graphics);
        self.bars(on, w, 52.0, hue, rows);
    }

    fn sensors(&mut self, on: &Canvas, (w, h): Point, facts: Option<&Facts>) {
        let Some(facts) = facts else {
            return self.bones(on, 6);
        };
        let (c, told, fahrenheit) = (self.palette, self.told.get(&mut self.line), self.fahrenheit);
        let inner = w - 2.0 * space::M;
        on.moved(told, 1.0, (0.0, 0.0), (0.0, 0.0), || {
            for (index, sensor) in facts.sensors.iter().take(5).enumerate() {
                let y = space::S + index as f32 * 38.0;
                let place = match sensor.place {
                    Place::Processor => "Processor, measured at its graphics part",
                    Place::Graphics => "Graphics",
                    Place::Drive => "Drive",
                };
                on.text(&sensor.name, left(letters::BODY), (space::M, y, inner - 60.0, 19.0), c.text);
                on.text(place, left(letters::LABEL), (space::M, y + 18.0, inner - 60.0, 16.0), c.muted);
                let warm = sensor.heat.map_or(Short::of(format_args!("–")), |heat| readout::heat(heat, fahrenheit));
                on.number(&warm, right(letters::TITLE), (space::M, y, inner, 36.0), c.text);
            }
            on.text("Windows gives the processor's own sensor only to drivers.", left(letters::LABEL), (space::M, h - 26.0, inner, 16.0), c.muted);
        });
    }

    /// What it costs, for whoever works on it: F12 shows it, and F11 makes everything ten times slower.
    fn overlay(&mut self, on: &Canvas) {
        let now = self.line.now();
        let ((last, longest), frames) = (self.watch.took(now), self.watch.in_last_second(now));
        let slow = if self.line.slow { "10x slower" } else { "" };
        let spot = (space::M, HIGH - 36.0, INNER, 24.0);
        on.fill(spot, radius::CONTROL, Colour::hex(0x00_00_00).at(0.82));
        let text = Short::of(format_args!("{last:.2} ms, {longest:.2} at most"));
        let white = Colour::hex(0xFF_FF_FF);
        on.number(&text, left(letters::LABEL), (spot.0 + 8.0, spot.1, 160.0, spot.3), white);
        on.number(&Short::of(format_args!("{frames} frames/s")), left(letters::LABEL), (spot.0 + 176.0, spot.1, 90.0, spot.3), white);
        on.number(&Short::of(format_args!("{} moving", self.line.running())), left(letters::LABEL), (spot.0 + 270.0, spot.1, 80.0, spot.3), white);
        on.number(slow, right(letters::LABEL), (spot.0, spot.1, spot.2 - 8.0, spot.3), white);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;
    use windows::core::Interface;
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::Graphics::Direct2D::Common::*;
    use windows::Win32::Graphics::Direct2D::*;
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;
    use windows::Win32::Graphics::Direct3D11::*;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
    use windows::Win32::Graphics::Dxgi::IDXGIDevice;

    #[test]
    fn scales_are_easy_to_read() {
        let said = |kilo: f32| {
            let (value, unit) = Short::bytes(f64::from(round_up(kilo * 1024.0)));
            format!("{} {unit}", &*value)
        };
        assert_eq!([0.0, 3.0, 480.0, 501.0, 1500.0, 9000.0, 700_000.0].map(said), ["1 KB", "5 KB", "500 KB", "1.0 MB", "2.0 MB", "10 MB", "1.0 GB"]);
    }

    /// Counts what the thread of a test takes from memory.
    struct Counting;

    thread_local!(static TAKEN: Cell<usize> = const { Cell::new(0) });

    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, about: Layout) -> *mut u8 {
            let _ = TAKEN.try_with(|taken| taken.set(taken.get() + 1));
            System.alloc(about)
        }

        unsafe fn dealloc(&self, what: *mut u8, about: Layout) {
            System.dealloc(what, about);
        }
    }

    #[global_allocator]
    static COUNTING: Counting = Counting;

    /// Something to draw on that nobody sees, painted by the processor.
    fn hidden() -> (ID2D1DeviceContext, Canvas) {
        unsafe {
            let mut device = None;
            D3D11CreateDevice(None, D3D_DRIVER_TYPE_WARP, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, None).unwrap();
            let dxgi: IDXGIDevice = device.unwrap().cast().unwrap();
            let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).unwrap();
            let to = factory.CreateDevice(&dxgi).unwrap().CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE).unwrap();
            let kind = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
                ..Default::default()
            };
            let onto = to.CreateBitmap(D2D_SIZE_U { width: WIDE as u32, height: HIGH as u32 }, None, 0, &kind).unwrap();
            to.SetTarget(&onto);
            let canvas = Canvas::new(&to.cast().unwrap()).unwrap();
            (to, canvas)
        }
    }

    #[test]
    fn a_frame_takes_nothing_from_memory() {
        let (to, on) = hidden();
        let mut page = page();
        let mut known = Known { number: 1, at: Some(Instant::now()), ..Known::default() };
        let facts = lite_sources::machine::Survey::new().facts;
        let frame = |page: &mut Page, known: &Known| {
            page.line.frame(1.0 / 60.0);
            let before = TAKEN.get();
            unsafe { to.BeginDraw() };
            page.frame(&on, known, Some(&facts));
            unsafe { to.EndDraw(None, None).unwrap() };
            TAKEN.get() - before
        };
        page.news(&known);
        page.tell();
        for (tab, _) in TABS {
            page.go(tab);
            // The first frames lay out the words, and the last one of a movement may be a new one.
            (0..40).for_each(|_| _ = frame(&mut page, &known));
            assert_eq!((0..100).map(|_| frame(&mut page, &known)).sum::<usize>(), 0, "{tab:?} stands still");
        }
        // Numbers that count, a light that shines and a graph that is made again.
        for round in 0..5 {
            known.number += 1;
            known.processor.push(20.0 + 15.0 * round as f32);
            known.levels.processor = if round % 2 == 0 { Level::Warning } else { Level::Fine };
            page.news(&known);
            let taken: usize = (0..30).map(|_| frame(&mut page, &known)).sum();
            assert!(round == 0 || taken == 0, "{taken} times in 30 frames");
        }
    }

    fn page() -> Page {
        Page::new(Palette::new(false, [0, 120, 212], false), Timeline::default(), false)
    }

    #[test]
    fn another_tab_in_the_middle_of_a_change_starts_from_what_is_seen() {
        let mut page = page();
        page.go(Tab::Disk);
        page.line.frame(0.09);
        let half = page.seen[Tab::Disk as usize].get(&mut page.line.clone());
        assert!(half > 0.1 && half < 1.0);
        page.go(Tab::Processor);
        let still = page.seen[Tab::Disk as usize].get(&mut page.line.clone());
        assert!((still - half).abs() < 1e-3, "it does not jump");
        page.line.frame(1.0);
        let seen: Vec<f32> = page.seen.iter().map(|seen| seen.get(&mut page.line.clone())).collect();
        assert_eq!(seen, [0.0, 1.0, 0.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn a_warning_shines_once_and_the_first_look_does_not() {
        let mut page = page();
        let mut known = Known { number: 1, at: Some(Instant::now()), ..Known::default() };
        known.levels.processor = Level::Warning;
        page.news(&known);
        assert!(page.pulses[0].is_done(&page.line));
        known.levels.memory = Level::Critical;
        page.news(&known);
        assert!(!page.pulses[1].is_done(&page.line));
        page.line.frame(0.5);
        page.news(&known);
        assert!(page.pulses[1].is_done(&page.line));
    }
}
