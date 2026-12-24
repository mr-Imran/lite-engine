//! How busy the computer is.

use super::{chance, left, middle, right, View};
use crate::canvas::{Canvas, Ink, Point, BLACK, WHITE};
use crate::now::PAST;
use lite_core::settings::Card;
use std::f32::consts::{PI, TAU};

const LOADS: [&str; 3] = ["CPU", "Memory", "GPU"];

fn colour(light: Ink, percent: f32) -> Ink {
    if percent >= 90.0 { Ink::hex(0xF0_44_4C) } else { light }
}

/// Three bowls that are as full as the computer is busy.
pub(super) fn liquid(on: &Canvas, v: &View) {
    v.card(on, 24.0);
    for (index, (name, percent)) in LOADS.into_iter().zip(v.now.loads).enumerate() {
        let c = (v.w * (1.0 + 2.0 * index as f32) / 6.0, 58.0);
        bowl(on, v, c, 40.0, percent, colour(v.colour.turned(34.0 * index as f32), percent), index as u32 + 1);
        let shown = View { widget: v.widget, now: v.now, ..*v };
        on.text(&format!("{percent:.0} %"), middle(17.0, 600), (c.0 - 38.0, c.1 - 12.0 + 1.0, 76.0, 24.0), BLACK.at(0.35));
        on.text(&format!("{percent:.0} %"), middle(17.0, 600), (c.0 - 38.0, c.1 - 12.0, 76.0, 24.0), if v.widget.card == Card::Light && percent < 45.0 { v.ink } else { WHITE });
        shown.text(on, name, middle(12.0, 400), (c.0 - 44.0, 104.0, 88.0, 18.0), v.soft);
    }
}

fn bowl(on: &Canvas, v: &View, c: Point, radius: f32, percent: f32, light: Ink, seed: u32) {
    let deep = if v.widget.card == Card::Light { BLACK.at(0.07) } else { BLACK.at(0.30) };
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

/// Three rings around each other, with light running along them.
pub(super) fn rings(on: &Canvas, v: &View) {
    v.card(on, 26.0);
    let c = (v.h / 2.0, v.h / 2.0);
    for (index, (name, percent)) in LOADS.into_iter().zip(v.now.loads).enumerate() {
        let n = index as f32;
        let light = colour(v.colour.turned(80.0 * n), percent);
        let (radius, length) = (48.0 - 13.0 * n, (percent / 100.0).clamp(0.006, 1.0));
        on.ring(c, radius, 8.0, light.at(0.16));
        on.arc(c, radius, 0.0, length, 14.0, light.at(0.17 + 0.07 * v.swing(3.6, 0.17 * f64::from(n))));
        on.arc(c, radius, 0.0, length, 8.0, light);
        let run = v.phase(3.0 + 0.6 * f64::from(n), 0.0);
        if length > 0.08 {
            on.arc(c, radius, run * (length - 0.045), 0.045, 3.0, WHITE.at(0.62 * (run * PI).sin()));
        }
        let y = 25.0 + 27.0 * n;
        on.dot((v.h + 8.0, y + 10.0), 4.0, light);
        v.text(on, name, left(13.0, 400), (v.h + 20.0, y, 66.0, 20.0), v.soft);
        v.text(on, &format!("{percent:.0} %"), right(16.0, 600), (v.w - 78.0, y - 2.0, 60.0, 24.0), v.ink);
    }
}

/// Height of a heartbeat, for a beat from 0 to 1.
fn heartbeat(beat: f32) -> f32 {
    const PARTS: [(f32, f32, f32); 5] = [(0.17, 0.030, 0.12), (0.295, 0.014, -0.13), (0.34, 0.017, 1.0), (0.39, 0.016, -0.30), (0.58, 0.045, 0.24)];
    PARTS.iter().map(|(at, wide, high)| high * (-((beat - at) / wide).powi(2) / 2.0).exp()).sum()
}

/// The heart of the computer.
pub(super) fn pulse(on: &Canvas, v: &View) {
    v.card(on, 24.0);
    let load = v.now.loads[0];
    let light = colour(v.colour, load);
    let (from, to, base) = (18.0, v.w - 108.0, v.h * 0.60);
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
    let side = |y: f32, high: f32| (v.w - 98.0, y, 80.0, high);
    v.text(on, "CPU", right(12.0, 400), side(18.0, 17.0), v.soft);
    v.text(on, &format!("{load:.0} %"), right(27.0, 600), side(33.0, 36.0), v.ink);
    v.text(on, &format!("GPU {:.0} %", v.now.loads[2]), right(12.0, 400), side(74.0, 17.0), v.soft);
    v.text(on, &format!("Mem {:.0} %", v.now.loads[1]), right(12.0, 400), side(90.0, 17.0), v.soft);
}

fn speed(bytes: f32) -> String {
    match bytes {
        _ if bytes < 1e3 => format!("{bytes:.0} B/s"),
        _ if bytes < 1e6 => format!("{:.0} kB/s", bytes / 1e3),
        _ if bytes < 1e7 => format!("{:.1} MB/s", bytes / 1e6),
        _ => format!("{:.0} MB/s", bytes / 1e6),
    }
}

/// What came and went over the network in the last minute.
pub(super) fn network(on: &Canvas, v: &View) {
    v.card(on, 24.0);
    let (down, up) = (v.colour, v.colour.turned(150.0));
    let most = v.now.net.iter().map(|(down, up)| down.max(*up)).fold(2e4, f32::max);
    let (from, to, floor, high) = (18.0, v.w - 18.0, v.h - 16.0, 56.0);
    let line = |of: fn(&(f32, f32)) -> f32| -> Vec<Point> {
        let count = v.now.net.len();
        let x = |index: usize| to - (to - from) * (count - 1 - index) as f32 / (PAST - 1) as f32;
        v.now.net.iter().enumerate().map(|(index, value)| (x(index), floor - high * (of(value) / most).clamp(0.0, 1.0))).collect()
    };
    for (points, light) in [(line(|value| value.1), up), (line(|value| value.0), down)] {
        if let (Some(first), Some(last)) = (points.first(), points.last()) {
            let mut below = points.clone();
            below.extend([(last.0, floor), (first.0, floor)]);
            on.area(&below, light.at(0.18));
            on.path(&points, 2.0, light);
        }
    }
    on.line((from, floor), (to, floor), 1.0, v.ink.at(0.14));
    let (received, sent) = v.now.net.last().copied().unwrap_or_default();
    on.dot((from + 4.0, 26.0), 4.0, down);
    v.text(on, &format!("In  {}", speed(received)), left(14.0, 600), (from + 16.0, 14.0, 124.0, 24.0), v.ink);
    on.dot((v.w / 2.0 + 14.0, 26.0), 4.0, up);
    v.text(on, &format!("Out  {}", speed(sent)), left(14.0, 600), (v.w / 2.0 + 26.0, 14.0, 124.0, 24.0), v.ink);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speeds_are_short() {
        assert_eq!([0.0, 940.0, 45_300.0, 2_340_000.0, 118_000_000.0].map(speed), ["0 B/s", "940 B/s", "45 kB/s", "2.3 MB/s", "118 MB/s"]);
    }

    #[test]
    fn a_heart_beats_once() {
        let highest = (0..1000).map(|step| heartbeat(step as f32 / 1000.0)).fold(0.0, f32::max);
        assert!((0.9..1.1).contains(&highest));
        assert!(heartbeat(0.0).abs() < 0.01 && heartbeat(1.0).abs() < 0.01);
    }
}
