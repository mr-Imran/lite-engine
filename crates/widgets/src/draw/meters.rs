//! How busy the computer is, and how full its batteries are.

use super::*;
use lite_draw::{sign, Graph, Point};
use lite_sources::power::{Battery, Device};
use lite_sources::{Ring, PAST};
use lite_style::motion::Timeline;
use lite_style::tokens::Metric;
use std::f32::consts::{PI, TAU};

/// So many seconds are seen on a graph.
const SEEN: usize = 60;

fn percent(value: f32) -> Short {
    Short::of(format_args!("{value:.0} %"))
}

/// The usual colour, or a warning.
fn busy(v: &View, load: f32, usual: Ink) -> Ink {
    if load >= 95.0 { v.palette.critical } else { usual }
}

/// The last minute, which wanders to the left all the time and not only when there is a new value.
#[allow(clippy::too_many_arguments)]
fn graph(on: &Canvas, v: &View, graph: &mut Graph, line: &Timeline, ring: &Ring, top: f32, spot: Spot, ink: Ink) {
    let step = spot.2 / SEEN as f32;
    let first = PAST - ring.count();
    // The picture of a graph also depends on which of the last seconds were measured.
    let number = v.now.number << 8 | ring.count() as u64;
    if graph.is_old(number, top, (spot.2, spot.3)) {
        graph.make(on, ring.iter().skip(first), number, top, step, (spot.2, spot.3));
    }
    let gone = if v.ticks && line.moves { v.now.at.map_or(1.0, |at| at.elapsed().as_secs_f32().min(1.0)) } else { 1.0 };
    on.graph(graph, spot, ((PAST - 2 - SEEN) as f32 + gone - first as f32) * step, ink);
}

pub(super) fn meter(on: &Canvas, v: &View, life: &mut Life) {
    v.card(on);
    let (sign, name, metric, ring) = match v.widget.measure {
        Measure::Processor => (sign::PROCESSOR, "Processor", Metric::Processor, &v.now.past[0]),
        Measure::Memory => (sign::MEMORY, "Memory", Metric::Memory, &v.now.past[1]),
        Measure::Graphics => (sign::GRAPHICS, "Graphics", Metric::Graphics, &v.now.past[2]),
        Measure::Disk => (sign::DRIVE, "Drives", Metric::Disk, &v.now.past[3]),
    };
    let load = ring.last();
    let shown = life.number(0, load);
    let (ink, line, light) = life.state(0, metric, load, &v.palette);
    v.sign(on, sign, 16.0, (PAD, 15.0, 16.0, 18.0), v.soft);
    v.text(on, name, left(LABEL), (PAD + 24.0, 14.0, v.inner() - 24.0, 20.0), v.soft);
    if light > 0.0 {
        on.glow((PAD + 40.0, 62.0), 54.0, ink.at(0.30 * light));
    }
    v.number(on, &percent(shown), left(letters(36.0, 600)), (PAD - 1.0, 40.0, v.inner(), 44.0), ink);
    graph(on, v, &mut life.graphs[0], &life.line, ring, 100.0, (PAD, 92.0, v.inner(), v.h - 92.0 - 14.0), line);
}

/// Three rings around each other.
pub(super) fn rings(on: &Canvas, v: &View, life: &mut Life) {
    v.card(on);
    let c = (UNIT / 2.0, UNIT / 2.0);
    let rows = [("Processor", Metric::Processor), ("Memory", Metric::Memory), ("Graphics", Metric::Graphics)];
    for (index, (name, metric)) in rows.into_iter().enumerate() {
        let load = v.now.past[index].last();
        let share = life.sweep(index, load);
        let (ink, line, _) = life.state(index, metric, load, &v.palette);
        let radius = 57.0 - 14.0 * index as f32;
        on.ring(c, radius, 9.0, v.palette.track);
        on.arc(c, radius, 0.0, (share / 100.0).clamp(0.008, 1.0), 9.0, line);
        if v.format == Format::Small {
            continue;
        }
        let (x, y) = (UNIT + 8.0, 22.0 + 40.0 * index as f32);
        on.dot((x + 4.0, y + 16.0), 4.0, line);
        v.text(on, name, left(BODY), (x + 18.0, y, 90.0, 32.0), v.soft);
        v.number(on, &percent(share), right(FIGURE), (x, y, v.w - x - PAD, 32.0), ink);
    }
}

/// Kilobytes and more, as the panel of the taskbar writes them.
fn speed(bytes: f32) -> Short {
    let (value, unit) = Short::bytes(f64::from(bytes));
    Short::of(format_args!("{} {unit}/s", &*value))
}

/// The next larger number that people like to read: 1, 2 or 5 with zeros.
fn round_up(value: f32) -> f32 {
    let ten = 10f32.powf(value.max(1.0).log10().floor());
    [1.0, 2.0, 5.0, 10.0].into_iter().map(|step| step * ten).find(|step| *step >= value).unwrap_or(value)
}

/// What came and went over the network in the last minute.
pub(super) fn network(on: &Canvas, v: &View, life: &mut Life) {
    v.card(on);
    let hue = v.palette.metric(Metric::Network);
    let [down, up] = &v.now.net;
    let top = round_up(down.top().max(up.top()).max(50e3));
    let half = v.inner() / 2.0;
    for (index, (sign, name, ring, ink)) in [(sign::DOWN, "Download", down, hue), (sign::UP, "Upload", up, v.soft)].into_iter().enumerate() {
        let x = PAD + half * index as f32;
        v.sign(on, sign, 11.0, (x, 15.0, 14.0, 18.0), ink);
        v.text(on, name, left(LABEL), (x + 20.0, 14.0, half - 20.0, 20.0), v.soft);
        v.number(on, &speed(ring.last()), left(FIGURE), (x, 35.0, half, 28.0), v.ink);
    }
    let spot = (PAD, 74.0, v.inner(), v.h - 74.0 - 14.0);
    let [first, second] = &mut life.graphs;
    graph(on, v, second, &life.line, up, top, spot, v.soft.at(0.8));
    graph(on, v, first, &life.line, down, top, spot, hue);
}

fn sign_of(device: Device) -> char {
    match device {
        Device::Computer => sign::COMPUTER,
        Device::Mouse => sign::MOUSE,
        Device::Keyboard => sign::KEYBOARD,
        Device::Headphones => sign::HEADPHONES,
        Device::Gamepad => sign::GAMEPAD,
        Device::Pen => sign::PEN,
        Device::Other => sign::BLUETOOTH,
    }
}

/// A ring for everything that has a battery.
pub(super) fn batteries(on: &Canvas, v: &View, life: &mut Life) {
    v.card(on);
    let all = &v.now.batteries;
    if all.is_empty() {
        let about = if v.format == Format::Small { "Bluetooth devices show up here once connected." } else { "This computer has none. Bluetooth devices show up here once they are connected and report their charge." };
        return v.hint(on, sign::BLUETOOTH, "No battery", about);
    }
    let small = v.format == Format::Small;
    let count = all.len().min(4);
    // Beside each other, or two by two.
    let columns = if small { count.min(2) } else { count };
    let one = (v.w - 16.0) / columns as f32;
    let rows = count.div_ceil(columns);
    let high = (v.h - 16.0) / rows as f32;
    for (index, Battery { name, device, level, charges }) in all.iter().take(count).enumerate() {
        let (x, y) = (8.0 + one * (index % columns) as f32, 8.0 + high * (index / columns) as f32);
        let radius = if small && count > 1 { 21.0 } else { 34.0 };
        let c = (x + one / 2.0, y + if small && rows > 1 { 27.0 } else if small { high / 2.0 - 10.0 } else { 48.0 });
        let share = life.sweep(index, f32::from(*level)) / 100.0;
        let ink = match level {
            _ if *charges => v.colour,
            0..=10 => v.palette.critical,
            11..=20 => v.palette.warning,
            _ => v.colour,
        };
        let wide = if radius > 30.0 { 6.0 } else { 4.5 };
        on.ring(c, radius, wide, v.palette.track);
        on.arc(c, radius, 0.0, share.clamp(0.01, 1.0), wide, ink);
        v.sign(on, sign_of(*device), radius * 0.72, (c.0 - radius, c.1 - radius, 2.0 * radius, 2.0 * radius), v.ink);
        let said = Short::of(format_args!("{level} %"));
        let below = c.1 + radius + if radius > 30.0 { 10.0 } else { 5.0 };
        let how = middle(if radius > 30.0 { STRONG } else { READING });
        v.number(on, &said, how, (x, below, one, 16.0), v.ink);
        if *charges {
            v.sign(on, sign::CHARGES, 11.0, (c.0 + on.number_wide(&said, how) / 2.0 + 2.0, below + 1.0, 13.0, 15.0), v.colour);
        }
        if !small {
            v.text(on, name, middle(LABEL), (x + 4.0, below + 18.0, one - 8.0, 16.0), v.soft);
        }
    }
}

/// Three bowls that are as full as the computer is busy.
pub(super) fn liquid(on: &Canvas, v: &View, _: &mut Life) {
    v.card(on);
    for (index, (name, load)) in ["Processor", "Memory", "Graphics"].into_iter().zip(v.now.loads).enumerate() {
        let c = (v.w * (1.0 + 2.0 * index as f32) / 6.0, 66.0);
        bowl(on, v, c, 43.0, load, busy(v, load, v.colour.turned(34.0 * index as f32)), index as u32 + 1);
        let spot = (c.0 - 38.0, c.1 - 13.0, 76.0, 26.0);
        on.number(&percent(load), middle(FIGURE), (spot.0, spot.1 + 1.0, spot.2, spot.3), BLACK.at(0.35));
        on.number(&percent(load), middle(FIGURE), spot, if v.light && load < 45.0 { v.ink } else { WHITE });
        v.text(on, name, middle(LABEL), (c.0 - 50.0, 121.0, 100.0, 18.0), v.soft);
    }
}

fn bowl(on: &Canvas, v: &View, c: Point, radius: f32, percent: f32, light: Ink, seed: u32) {
    let deep = if v.light { BLACK.at(0.07) } else { BLACK.at(0.30) };
    on.dot(c, radius, deep);
    let inner = radius - 3.0;
    let level = percent.clamp(0.0, 100.0) / 100.0;
    let surface = c.1 + inner - 2.0 * inner * level;
    // Calm when it is almost empty or full, so that the water never leaves the bowl.
    let height = 3.4 * (level * (1.0 - level) * 4.0).clamp(0.25, 1.0);
    let shift = f64::from(seed) * 0.31;
    const STEPS: i32 = 28;
    for (moved, solid) in [(-v.phase(3.4, shift), 0.42), (v.phase(2.6, shift), 0.88)] {
        let column = |step: i32| {
            let x = c.0 - inner + 2.0 * inner * step as f32 / STEPS as f32;
            (x, (inner * inner - (x - c.0).powi(2)).max(0.0).sqrt())
        };
        let mut water: Vec<Point> = Vec::with_capacity(2 * STEPS as usize + 2);
        water.extend((0..=STEPS).map(|step| {
            let (x, half) = column(step);
            (x, (surface + height * ((x - c.0) / inner * 2.6 + moved * TAU).sin()).clamp(c.1 - half, c.1 + half))
        }));
        water.extend((0..=STEPS).rev().map(|step| {
            let (x, half) = column(step);
            (x, c.1 + half)
        }));
        on.area(&water, light.at(solid));
    }
    for bubble in 0..4 {
        let rise = v.phase(2.4 + 1.5 * f64::from(chance(bubble, seed)), f64::from(chance(bubble, seed + 7)));
        let x = c.0 + (chance(bubble, seed + 3) - 0.5) * inner;
        let floor = c.1 + (inner * inner - (x - c.0).powi(2)).sqrt() - 4.0;
        if floor > surface + 8.0 {
            let y = floor + (surface + 5.0 - floor) * rise;
            on.dot((x, y), 1.0 + 0.9 * chance(bubble, seed + 5), WHITE.at(0.55 * (rise * PI).sin()));
        }
    }
    on.ring(c, radius, 1.6, light.at(0.85));
    on.arc(c, radius - 5.0, 0.83, 0.12, 2.2, WHITE.at(0.36));
}

/// Height of a heartbeat, for a beat from 0 to 1.
fn heartbeat(beat: f32) -> f32 {
    const PARTS: [(f32, f32, f32); 5] = [(0.17, 0.030, 0.12), (0.295, 0.014, -0.13), (0.34, 0.017, 1.0), (0.39, 0.016, -0.30), (0.58, 0.045, 0.24)];
    PARTS.iter().map(|(at, wide, high)| high * (-((beat - at) / wide).powi(2) / 2.0).exp()).sum()
}

/// The heart of the computer.
pub(super) fn pulse(on: &Canvas, v: &View, _: &mut Life) {
    v.card(on);
    let load = v.now.loads[0];
    let light = busy(v, load, v.colour);
    let (from, to, base) = (18.0, v.w - 122.0, v.h * 0.64);
    for step in 0..=8 {
        let x = from + (to - from) * step as f32 / 8.0;
        on.line((x, 20.0), (x, v.h - 18.0), 1.0, v.ink.at(0.055));
    }
    for step in 0..=3 {
        let y = 20.0 + (v.h - 38.0) * step as f32 / 3.0;
        on.line((from, y), (to, y), 1.0, v.ink.at(0.055));
    }
    let high = 0.44 * v.h * (0.62 + 0.38 * load / 100.0);
    let beat = v.now.run / 1.1;
    let trace = |x: f32| (x, base - high * heartbeat((beat - f64::from(to - x) / 92.0).rem_euclid(1.0) as f32));
    const PIECES: i32 = 8;
    let wide = (to - from) / PIECES as f32;
    for piece in 0..PIECES {
        let start = from + wide * piece as f32;
        let part: Vec<Point> = (0..=14).map(|step| trace(start + wide * step as f32 / 14.0)).collect();
        let share = (piece + 1) as f32 / PIECES as f32;
        on.path(&part, 6.0, light.at(0.16 * share));
        on.path(&part, 2.0, light.at(share * share));
    }
    let head = trace(to);
    on.glow(head, 13.0, light.at(0.6));
    on.dot(head, 3.0, WHITE);
    let side = |y: f32, high: f32| (v.w - 100.0, y, 100.0 - PAD, high);
    v.text(on, "Processor", right(LABEL), side(18.0, 17.0), v.soft);
    v.number(on, &percent(load), right(VALUE), side(35.0, 36.0), v.ink);
    for (name, load, y) in [("Memory", v.now.loads[1], 86.0), ("Graphics", v.now.loads[2], 112.0)] {
        v.text(on, name, left(LABEL), side(y, 18.0), v.soft);
        v.number(on, &percent(load), right(READING), side(y, 18.0), v.ink);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_are_round() {
        assert_eq!([0.0, 1.0, 1100.0, 50e3, 50.1e3, 7.2e6].map(round_up), [1.0, 1.0, 2000.0, 50e3, 100e3, 10e6]);
    }

    #[test]
    fn a_heart_beats_once() {
        let highest = (0..1000).map(|step| heartbeat(step as f32 / 1000.0)).fold(0.0, f32::max);
        assert!((0.9..1.1).contains(&highest));
        assert!(heartbeat(0.0).abs() < 0.01 && heartbeat(1.0).abs() < 0.01);
    }
}
