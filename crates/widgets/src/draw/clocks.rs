//! What time and what day it is.

use super::{chance, middle, right, View};
use crate::canvas::{around, Canvas, Ink, Point, BLACK, WHITE};
use crate::now::days;
use lite_core::settings::Card;
use std::f32::consts::{PI, TAU};

fn below(v: &View, half: &str) -> String {
    if half.is_empty() { v.date() } else { format!("{}  ·  {half}", v.date()) }
}

/// Coloured light wanders behind the time.
pub(super) fn aurora(on: &Canvas, v: &View) {
    const ROUND: f32 = 24.0;
    v.card(on, ROUND);
    let lights = [0.0, 58.0, -62.0, 118.0].map(|by| v.colour.turned(by));
    if v.has_card() {
        let strength = if v.widget.card == Card::Light { 0.42 } else { 0.60 };
        for (index, light) in lights.into_iter().enumerate() {
            let n = index as f64;
            let x = v.w * (0.14 + 0.24 * index as f32 + 0.15 * v.swing(11.0 + 3.0 * n, 0.21 * n));
            let y = v.h * (0.52 + 0.46 * v.swing(8.0 + 2.5 * n, 0.3 + 0.37 * n));
            let reach = (v.w * (0.33 + 0.06 * v.swing(7.0 + n, 0.4 * n)), v.h * 0.98);
            on.light(v.all(), ROUND - 1.0, (x, y), reach, light.at(strength));
        }
    } else {
        // Without a card it becomes ribbons below the time.
        for (index, light) in lights.into_iter().take(3).enumerate() {
            let n = index as f64;
            let ribbon: Vec<Point> = (0..=48)
                .map(|step| {
                    let along = step as f32 / 48.0;
                    let bend = (along * TAU * 1.4 + v.phase(5.0 + n, 0.2 * n) * TAU).sin();
                    (26.0 + along * (v.w - 52.0), v.h - 9.0 + bend * 5.0 * (along * PI).sin())
                })
                .collect();
            on.path(&ribbon, 2.0, light.at(0.85));
        }
    }
    let (time, half) = v.clock();
    v.text(on, &time, middle(60.0, 300), (0.0, 10.0, v.w, 74.0), v.ink);
    v.text(on, &below(v, half), middle(14.0, 400), (0.0, 82.0, v.w, 22.0), v.ink.at(0.86));
}

/// Hours, minutes and seconds are planets with a tail.
pub(super) fn orbit(on: &Canvas, v: &View) {
    v.card(on, 32.0);
    let c = (v.w / 2.0, v.h / 2.0);
    let time = &v.now.time;
    let seconds = f32::from(time.second) + f32::from(time.milli) / 1000.0;
    let minutes = f32::from(time.minute) + seconds / 60.0;
    let hours = f32::from(time.hour % 12) + minutes / 60.0;
    for hour in 0..12 {
        let turn = hour as f32 / 12.0;
        on.line(around(c, 97.0, turn), around(c, if hour % 3 == 0 { 92.0 } else { 95.0 }, turn), 1.4, v.ink.at(0.35));
    }
    let planets = [(84.0, seconds / 60.0, 0.0, 4.2, 0.20), (67.0, minutes / 60.0, 48.0, 5.4, 0.16), (50.0, hours / 12.0, 96.0, 6.6, 0.12)];
    for (radius, turn, by, size, tail) in planets {
        let light = v.colour.turned(by);
        on.ring(c, radius, 1.0, v.ink.at(0.12));
        // Several arcs of different length on top of each other get brighter towards the planet.
        for layer in 0..10 {
            let length = tail * (1.0 - layer as f32 / 10.0);
            on.arc(c, radius, turn - length, length, 1.4 + size * 0.04 * layer as f32, light.at(0.12));
        }
        let at = around(c, radius, turn);
        on.glow(at, size * 2.8, light.at(0.55));
        on.dot(at, size, light);
        on.dot((at.0 - size * 0.28, at.1 - size * 0.28), size * 0.34, WHITE.at(0.75));
    }
    let (time, half) = v.clock();
    v.text(on, &time, middle(25.0, 600), (c.0 - 44.0, c.1 - 22.0, 88.0, 32.0), v.ink);
    let below = if half.is_empty() { format!("{} {}", &v.weekday()[..3], v.now.time.day) } else { half.into() };
    v.text(on, &below, middle(12.0, 400), (c.0 - 40.0, c.1 + 8.0, 80.0, 17.0), v.soft);
}

/// A flight through the stars.
pub(super) fn stars(on: &Canvas, v: &View) {
    const ROUND: f32 = 26.0;
    v.card(on, ROUND);
    let c = (v.w / 2.0, v.h / 2.0);
    if v.has_card() {
        on.light(v.all(), ROUND - 1.0, c, (v.w * 0.62, v.h * 0.95), v.colour.at(0.34));
    }
    let inside = |(x, y): Point| x > 8.0 && x < v.w - 8.0 && y > 8.0 && y < v.h - 8.0;
    for star in 0..90 {
        let depth = v.phase(7.0 + 6.0 * f64::from(chance(star, 31)), f64::from(chance(star, 32)));
        let (near, far) = (depth * depth, (depth - 0.045).max(0.0).powi(2));
        let place = |depth: f32| around(c, 14.0 + depth * v.w * 0.66, chance(star, 33));
        let (from, to) = (place(far), place(near));
        if inside(from) && inside(to) {
            let light = if star % 5 == 0 { v.colour } else { v.ink };
            on.line(from, to, 0.7 + 1.5 * near, light.at((depth * 1.5).min(0.92)));
        }
    }
    if v.has_card() && v.widget.card != Card::Light {
        on.light(v.all(), ROUND - 1.0, c, (v.w * 0.36, v.h * 0.42), Ink::hex(0x05_06_0C).at(0.6));
    }
    let (time, half) = v.clock();
    v.text(on, &time, middle(54.0, 600), (0.0, c.1 - 46.0, v.w, 66.0), v.ink);
    v.text(on, &below(v, half), middle(14.0, 400), (0.0, c.1 + 19.0, v.w, 22.0), v.ink.at(0.88));
}

pub(super) fn plain(on: &Canvas, v: &View) {
    v.card(on, 26.0);
    let (time, half) = v.clock();
    v.text(on, &time, middle(88.0, 200), (0.0, 6.0, v.w, 98.0), v.colour_or_ink());
    v.text(on, &below(v, half), middle(17.0, 400), (0.0, 101.0, v.w, 26.0), v.ink.at(0.90));
}

impl View<'_> {
    /// White would not be seen on a light card.
    fn colour_or_ink(&self) -> Ink {
        if self.widget.colour.is_some() { self.colour } else { self.ink }
    }
}

pub(super) fn calendar(on: &Canvas, v: &View) {
    v.card(on, 24.0);
    let time = &v.now.time;
    v.text(on, v.month(), super::left(17.0, 600), (20.0, 14.0, 150.0, 26.0), v.ink);
    v.text(on, &time.year.to_string(), right(14.0, 400), (v.w - 90.0, 14.0, 70.0, 26.0), v.soft);
    let one = (v.w - 28.0) / 7.0;
    let place = |column: usize, row: usize| (14.0 + column as f32 * one, 46.0 + row as f32 * 27.5, one, 26.0);
    for (column, day) in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"].into_iter().enumerate() {
        v.text(on, day, middle(11.5, 600), place(column, 0), v.ink.at(0.55));
    }
    // On which weekday the month begins, counted from Monday.
    let today = usize::from(time.day.max(1));
    let begins = (usize::from(time.weekday) + 6 + 35 - (today - 1)) % 7;
    for day in 1..=usize::from(days(time.year, time.month)) {
        let at = begins + day - 1;
        let spot = place(at % 7, 1 + at / 7);
        let is_today = day == today;
        if is_today {
            on.dot((spot.0 + one / 2.0, spot.1 + 13.0), 13.0, v.colour);
        }
        let ink = match () {
            () if is_today && v.colour.0.iter().sum::<f32>() > 2.1 => BLACK.at(0.85),
            () if is_today => WHITE,
            () if at % 7 > 4 => v.ink.at(0.62),
            () => v.ink.at(0.92),
        };
        v.text(on, &day.to_string(), middle(13.0, if is_today { 700 } else { 400 }), spot, ink);
    }
}
