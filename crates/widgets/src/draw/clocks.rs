//! What time it is.

use super::*;
use lite_draw::{around, Point};
use lite_sources::{zones, Time};
use std::f32::consts::{PI, TAU};

/// The date, and which half of the day it is if the hours do not say it.
fn below(v: &View, half: &str) -> Short {
    if half.is_empty() { v.date() } else { Short::of(format_args!("{half}, {}", &*v.date())) }
}

pub(super) fn plain(on: &Canvas, v: &View, life: &mut Life) {
    v.card(on);
    let (hour, half) = v.hour(v.now.time.hour);
    let minute = Short::of(format_args!("{:02}", v.now.time.minute));
    let mut write = |first: usize, text: &str, how: Type, spot: Spot, ink: Ink| {
        life.digits(on, first, text, how, spot, |text, spot, solid| v.number(on, text, how, spot, ink.at(solid)));
    };
    if v.format == Format::Wide {
        // A shorter hour must not take the place of another digit.
        let hour = Short::of(format_args!("{:>2}:", &*hour));
        let how = left(letters(80.0, 600));
        let wide = on.number_wide(&hour, how);
        let x = PAD - 4.0 - if hour.starts_with(' ') { on.number_wide(" ", how) } else { 0.0 };
        write(0, &hour, how, (x, 14.0, wide, 88.0), v.ink);
        write(3, &minute, how, (x + wide, 14.0, v.w, 88.0), v.ink);
        v.text(on, &below(v, half), left(letters(16.0, 400)), (PAD, v.h - 42.0, v.inner(), 24.0), v.soft);
        return;
    }
    // Hours above minutes: so they can be twice as large.
    let large = v.h / UNIT;
    let how = left(letters(66.0 * large, 600));
    let line = 58.0 * large;
    let x = PAD - 2.0;
    write(0, &Short::of(format_args!("{:>2}", &*hour)), how, (x, 14.0 * large, v.w, line), v.ink);
    write(3, &minute, how, (x, 14.0 * large + line + 6.0, v.w, line), v.colour);
    let wide = on.number_wide("00", how);
    let side = (x + wide + 8.0, v.w - x - wide - 8.0 - 12.0);
    if v.format == Format::Large {
        v.text(on, half, right(BODY), (PAD, 18.0, v.inner(), 20.0), v.soft);
        v.text(on, v.weekday(), left(BODY), (PAD, v.h - 38.0, v.inner(), 22.0), v.soft);
        v.text(on, &Short::of(format_args!("{} {}", v.now.time.day, v.month())), right(BODY), (PAD, v.h - 38.0, v.inner(), 22.0), v.soft);
    } else {
        v.text(on, half, right(LABEL), (side.0, 18.0, side.1, 18.0), v.soft);
        v.text(on, &v.weekday()[..3], right(LABEL), (side.0, v.h - 52.0, side.1, 18.0), v.soft);
        v.number(on, &Short::of(format_args!("{}", v.now.time.day)), right(STRONG), (side.0, v.h - 35.0, side.1, 20.0), v.ink);
    }
}

/// Which turn the hour hand and the minute hand have.
fn turns(time: &Time) -> (f32, f32) {
    let minutes = f32::from(time.minute) + f32::from(time.second) / 60.0;
    ((f32::from(time.hour % 12) + minutes / 60.0) / 12.0, minutes / 60.0)
}

pub(super) fn hands(on: &Canvas, v: &View, life: &mut Life) {
    v.card(on);
    let c = (v.w / 2.0, v.h / 2.0);
    let s = if v.format == Format::Large { 1.9 } else { 1.0 };
    let radius = v.h / 2.0 - 12.0;
    let large = v.format == Format::Large;
    for mark in 0..60 {
        let hour = mark % 5 == 0;
        // The small one has no place for minutes.
        if hour || large {
            let turn = mark as f32 / 60.0;
            on.line(around(c, radius, turn), around(c, radius - if hour { 7.0 * s } else { 4.0 }, turn), if hour { 1.5 * s.sqrt() } else { 1.0 }, if hour { v.soft } else { v.palette.track });
        }
    }
    if large {
        for hour in 1..=12 {
            let at = around(c, radius - 32.0, hour as f32 / 12.0);
            v.number(on, &Short::of(format_args!("{hour}")), middle(letters(20.0, 600)), (at.0 - 20.0, at.1 - 14.0, 40.0, 28.0), v.ink);
        }
    }
    let (hour, minute) = turns(&v.now.time);
    let hand = |turn: f32, long: f32, wide: f32, ink: Ink| on.line(c, around(c, long, turn), wide, ink);
    hand(hour, radius * 0.52, 5.0 * s, v.ink);
    hand(minute, radius * 0.80, 3.5 * s, v.ink);
    // While nothing is to move it is painted once in a minute, and a second hand would be wrong.
    if v.ticks {
        let seconds = f32::from(v.now.time.minute) * 60.0 + f32::from(v.now.time.second);
        let turn = life.hand(seconds) / 60.0;
        on.line(around(c, 12.0 * s, turn + 0.5), around(c, radius * 0.88, turn), 1.5 * s.sqrt(), v.colour);
        on.dot(c, 3.5 * s, v.colour);
    } else {
        on.dot(c, 3.5 * s, v.ink);
    }
}

/// What the world clock shows if nothing was chosen.
const USUAL: [&str; 4] = ["New York", "London", "Dubai", "Tokyo"];

pub(super) fn world(on: &Canvas, v: &View, _: &mut Life) {
    v.card(on);
    let mut cities = USUAL;
    let mut count = USUAL.len();
    if !v.widget.cities.is_empty() {
        count = v.widget.cities.len().min(cities.len());
        cities.iter_mut().zip(&v.widget.cities).for_each(|(to, from)| *to = from);
    }
    if v.format == Format::Small {
        count = 1;
    }
    let wide = (v.w - 16.0) / count as f32;
    for (index, city) in cities.into_iter().take(count).enumerate() {
        let Some(time) = zones::there(city) else {
            continue;
        };
        let x = 8.0 + wide * index as f32;
        let (c, radius) = ((x + wide / 2.0, 50.0), 32.0);
        // A light face by day and a dark one by night.
        let (face, ink) = if (7..19).contains(&time.hour) { (Ink::hex(0xF4_F5_F8), Ink::hex(0x1B_1E_26)) } else { (Ink::hex(0x11_14_1C), Ink::hex(0xE9_EC_F3)) };
        on.dot(c, radius, face);
        on.ring(c, radius - 0.5, 1.0, v.palette.edge_hover);
        for hour in 0..12 {
            on.dot(around(c, radius - 5.0, hour as f32 / 12.0), if hour % 3 == 0 { 1.3 } else { 0.7 }, ink.at(0.55));
        }
        let (hour, minute) = turns(&time);
        on.line(c, around(c, radius * 0.48, hour), 3.0, ink);
        on.line(c, around(c, radius * 0.76, minute), 2.0, ink);
        on.dot(c, 2.4, v.colour);
        let (hour, half) = v.hour(time.hour);
        let said = Short::of(format_args!("{}:{:02}{}{half}", &*hour, time.minute, if half.is_empty() { "" } else { " " }));
        v.text(on, city, middle(LABEL), (x, 92.0, wide, 18.0), v.soft);
        v.number(on, &said, middle(STRONG), (x, 110.0, wide, 20.0), v.ink);
        let other = match (i32::from(time.weekday) - i32::from(v.now.time.weekday)).rem_euclid(7) {
            1 => "Tomorrow",
            6 => "Yesterday",
            _ => "",
        };
        v.text(on, other, middle(TINY), (x, 130.0, wide, 14.0), v.soft);
    }
}

/// Coloured light wanders behind the time.
pub(super) fn aurora(on: &Canvas, v: &View, _: &mut Life) {
    v.card(on);
    let lights = [0.0, 58.0, -62.0, 118.0].map(|by| v.colour.turned(by));
    if v.has_card() {
        let strength = if v.light { 0.42 } else { 0.60 };
        for (index, light) in lights.into_iter().enumerate() {
            let n = index as f64;
            let x = v.w * (0.14 + 0.24 * index as f32 + 0.15 * v.swing(11.0 + 3.0 * n, 0.21 * n));
            let y = v.h * (0.52 + 0.46 * v.swing(8.0 + 2.5 * n, 0.3 + 0.37 * n));
            let reach = (v.w * (0.33 + 0.06 * v.swing(7.0 + n, 0.4 * n)), v.h * 0.98);
            on.light(v.all(), ROUND, (x, y), reach, light.at(strength));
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
    v.edge(on);
    v.number(on, &time, middle(letters(64.0, 600)), (0.0, 26.0, v.w, 74.0), v.ink);
    v.text(on, &below(v, half), middle(BODY), (0.0, 104.0, v.w, 22.0), v.ink.at(0.86));
}

/// Hours, minutes and seconds are planets with a tail.
pub(super) fn orbit(on: &Canvas, v: &View, _: &mut Life) {
    v.card(on);
    // Made for a side of 220.
    on.moved(1.0, v.h / 220.0, (0.0, 0.0), (0.0, 0.0), || planets(on, v));
}

fn planets(on: &Canvas, v: &View) {
    let c = (110.0, 110.0);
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
    v.number(on, &time, middle(letters(27.0, 600)), (c.0 - 44.0, c.1 - 22.0, 88.0, 32.0), v.ink);
    let below = if half.is_empty() { Short::of(format_args!("{} {}", &v.weekday()[..3], v.now.time.day)) } else { Short::of(format_args!("{half}")) };
    v.text(on, &below, middle(letters(13.0, 400)), (c.0 - 40.0, c.1 + 8.0, 80.0, 17.0), v.soft);
}

/// A flight through the stars.
pub(super) fn stars(on: &Canvas, v: &View, _: &mut Life) {
    v.card(on);
    let c = (v.w / 2.0, v.h / 2.0);
    if v.has_card() {
        on.light(v.all(), ROUND, c, (v.w * 0.62, v.h * 0.95), v.colour.at(0.34));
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
    if v.has_card() && !v.light {
        on.light(v.all(), ROUND, c, (v.w * 0.36, v.h * 0.42), Ink::hex(0x05_06_0C).at(0.6));
    }
    let (time, half) = v.clock();
    v.edge(on);
    v.number(on, &time, middle(letters(58.0, 600)), (0.0, c.1 - 46.0, v.w, 66.0), v.ink);
    v.text(on, &below(v, half), middle(BODY), (0.0, c.1 + 21.0, v.w, 22.0), v.ink.at(0.88));
}
