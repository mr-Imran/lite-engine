//! What the weather is like, with signs of its own.

use super::scenery::cloud;
use super::*;
use lite_draw::{around, sign, Point};
use lite_sources::weather::{Day, Forecast, Hour, Place, Sky};
use std::f32::consts::PI;

const SUN: Ink = Ink::hex(0xFF_C2_3C);
const MOON: Ink = Ink::hex(0xD8_DE_F5);
const DROP: Ink = Ink::hex(0x5A_B4_FF);

fn sun(on: &Canvas, c: Point, size: f32) {
    on.dot(c, size * 0.26, SUN);
    for ray in 0..8 {
        let turn = ray as f32 / 8.0;
        on.line(around(c, size * 0.36, turn), around(c, size * 0.45, turn), size * 0.065, SUN);
    }
}

/// A disc without the part that another one covers.
fn moon(on: &Canvas, (x, y): Point, size: f32, ink: Ink) {
    const STEPS: usize = 16;
    /// Half of the opening, and how far the circle that is cut out lies on the right.
    const OPEN: f32 = 0.87;
    const ASIDE: f32 = 0.55;
    let radius = size * 0.34;
    let (high, wide) = OPEN.sin_cos();
    let (inner, turn) = ((wide - ASIDE).hypot(high), high.atan2(wide - ASIDE));
    let mut edge = [(0.0, 0.0); 2 * STEPS + 2];
    for step in 0..=STEPS {
        let share = step as f32 / STEPS as f32;
        // Along the outside from the lower end to the upper one, and back on the inside.
        let (sin, cos) = (OPEN + (2.0 * PI - 2.0 * OPEN) * share).sin_cos();
        edge[step] = (x + radius * cos, y + radius * sin);
        let (sin, cos) = (turn + (2.0 * PI - 2.0 * turn) * share).sin_cos();
        edge[2 * STEPS + 1 - step] = (x + radius * (ASIDE + inner * cos), y + radius * inner * sin);
    }
    on.area(&edge, ink);
}

/// A sign for the sky in a square of `size` around `c`.
fn draw_sky(on: &Canvas, v: &View, c: Point, size: f32, sky: Sky, is_day: bool) {
    let white = if v.light { Ink::hex(0x8E_9A_AE) } else { Ink::hex(0xE4_E9_F2) };
    let light = |at: Point, size: f32| if is_day { sun(on, at, size) } else { moon(on, at, size, if v.light { Ink::hex(0x6E_78_A8) } else { MOON }) };
    // How wide a cloud is, and where it lies with something under it.
    let (wide, high) = (size * 0.23, (c.0, c.1 + size * 0.06));
    // Lines that fall from the cloud, beginning at its base.
    let falling = |count: usize, long: f32, ink: Ink| {
        for drop in 0..count {
            let x = c.0 + size * 0.22 * (drop as f32 - (count - 1) as f32 / 2.0) + size * 0.05;
            let y = c.1 + size * 0.24;
            on.line((x, y), (x - long * 0.4, y + long), size * 0.06, ink);
        }
    };
    match sky {
        Sky::Clear => light(c, size),
        Sky::Partly => {
            light((c.0 + size * 0.14, c.1 - size * 0.12), size * 0.78);
            cloud(on, (c.0 - size * 0.06, c.1 + size * 0.26), wide * 0.95, white);
        }
        Sky::Cloudy => {
            cloud(on, (c.0 + size * 0.10, c.1 + size * 0.06), wide * 0.8, white.at(0.55));
            cloud(on, (c.0 - size * 0.04, c.1 + size * 0.24), wide, white);
        }
        Sky::Fog => {
            cloud(on, high, wide, white);
            for line in 0..2 {
                let (y, by) = (c.1 + size * (0.27 + 0.13 * line as f32), size * (0.30 - 0.08 * line as f32));
                on.line((c.0 - by, y), (c.0 + by, y), size * 0.06, white.at(0.6));
            }
        }
        Sky::Drizzle | Sky::Rain | Sky::Thunder => {
            cloud(on, high, wide, white);
            match sky {
                Sky::Drizzle => falling(2, size * 0.10, DROP),
                Sky::Rain => falling(3, size * 0.18, DROP),
                _ => {
                    let at = |x: f32, y: f32| (c.0 + size * x, c.1 + size * y);
                    on.area(&[at(0.06, 0.10), at(-0.12, 0.30), at(-0.01, 0.30), at(-0.07, 0.47), at(0.14, 0.24), at(0.02, 0.24)], SUN);
                }
            }
        }
        Sky::Snow => {
            cloud(on, high, wide, white);
            for flake in 0..3 {
                on.dot((c.0 + size * 0.2 * (flake as f32 - 1.0), c.1 + size * if flake == 1 { 0.40 } else { 0.31 }), size * 0.05, if v.light { DROP } else { WHITE });
            }
        }
    }
}

/// Grey places for what is still on its way. Only seen until the first answer comes.
fn waiting(on: &Canvas, v: &View, life: &mut Life) {
    let light = if life.line.moves {
        life.line.keep_going();
        1.0 + 0.45 * v.swing(1.4, 0.0)
    } else {
        1.0
    };
    let block = |x: f32, y: f32, w: f32, h: f32| on.fill((x, y, w, h), 6.0, v.palette.track.at((0.7 * light).min(1.0)));
    block(PAD, 42.0, 72.0, 36.0);
    block(PAD, v.h.min(UNIT) - 40.0, 96.0, 12.0);
    if v.format != Format::Small {
        (0..5).for_each(|hour| block(v.w - PAD - 150.0 + 30.0 * hour as f32, 100.0, 20.0, 36.0));
    }
}

fn low_and_high(v: &View, day: &Day) -> Short {
    Short::of(format_args!("{} to {}", &*v.degrees(day.low), &*v.degrees(day.high)))
}

/// The next hours beside each other.
fn hours(on: &Canvas, v: &View, hours: &[Hour], x: f32, y: f32, wide: f32, count: usize) {
    let one = wide / count as f32;
    for (index, hour) in hours.iter().take(count).enumerate() {
        let x = x + one * index as f32;
        let (said, half) = v.hour(u16::from(hour.hour));
        v.number(on, &Short::of(format_args!("{}{}", &*said, half.to_lowercase())), middle(LABEL), (x, y, one, 16.0), v.soft);
        draw_sky(on, v, (x + one / 2.0, y + 29.0), 22.0, hour.sky, hour.is_day);
        v.number(on, &v.degrees(hour.heat), middle(READING), (x, y + 42.0, one, 18.0), v.ink);
    }
}

/// The next days below each other. The lines show at one look which day is the warmest.
fn days(on: &Canvas, v: &View, days: &[Day], top: f32) {
    let least = days.iter().map(|day| day.low).fold(f32::MAX, f32::min);
    let most = days.iter().map(|day| day.high).fold(f32::MIN, f32::max);
    let (from, wide) = (150.0, v.w - 150.0 - PAD - 40.0);
    let at = |heat: f32| from + wide * (heat - least) / (most - least).max(1.0);
    let line = (v.h - top - 10.0) / days.len().max(1) as f32;
    for (index, day) in days.iter().enumerate() {
        let y = top + line * index as f32;
        let name = if index == 0 { "Today" } else { &DAYS[usize::from(day.weekday) % 7][..3] };
        v.text(on, name, left(BODY), (PAD, y, 60.0, line), if index == 0 { v.ink } else { v.soft });
        draw_sky(on, v, (86.0, y + line / 2.0), 22.0, day.sky, true);
        v.number(on, &v.degrees(day.low), right(BODY), (100.0, y, 40.0, line), v.soft);
        on.fill((from, y + line / 2.0 - 2.0, wide, 4.0), 2.0, v.palette.track);
        let (cold, warm) = (at(day.low), at(day.high));
        on.fill((cold, y + line / 2.0 - 2.0, (warm - cold).max(4.0), 4.0), 2.0, v.colour);
        v.number(on, &v.degrees(day.high), right(STRONG), (v.w - PAD - 36.0, y, 36.0, line), v.ink);
    }
}

pub(super) fn weather(on: &Canvas, v: &View, life: &mut Life) {
    v.card(on);
    let sample = v.now.sample.is_some();
    let Some(town) = v.widget.town.as_ref().filter(|town| !town.name.is_empty()) else {
        // Where widgets are chosen there is an example instead.
        return match &v.now.sample {
            Some(forecast) => paint(on, v, "Your town", forecast),
            None => v.hint(on, sign::NETWORK, "Which town?", "Choose it in Lite Engine, under Widgets."),
        };
    };
    let place = Place { latitude: town.latitude, longitude: town.longitude };
    match v.now.forecast(place) {
        Some(forecast) => paint(on, v, &town.name, &forecast),
        None if v.now.weather.has_failed(place) && !sample => v.hint(on, sign::NETWORK, &town.name, "Open-Meteo does not answer. It is asked again soon."),
        None => {
            v.text(on, &town.name, left(STRONG), (PAD, 14.0, v.inner(), 20.0), v.ink);
            waiting(on, v, life);
        }
    }
}

fn paint(on: &Canvas, v: &View, town: &str, forecast: &Forecast) {
    let small = v.format == Format::Small;
    let now = &forecast.now;
    let block = if small { v.inner() } else { 124.0 };
    v.text(on, town, left(STRONG), (PAD, 14.0, block - if small { 0.0 } else { 8.0 }, 20.0), v.ink);
    v.number(on, &v.degrees(now.heat), left(letters(46.0, 600)), (PAD - 2.0, 38.0, block, 54.0), v.ink);
    let below = UNIT - 52.0;
    v.text(on, now.sky.name(), left(LABEL), (PAD, below, block, 18.0), v.ink);
    if let Some(today) = forecast.days.first() {
        v.number(on, &low_and_high(v, today), left(LABEL), (PAD, below + 18.0, block, 18.0), v.soft);
    }
    if small {
        return draw_sky(on, v, (v.w - PAD - 18.0, 66.0), 40.0, now.sky, now.is_day);
    }
    // The sign stands over the hours, at the right edge.
    draw_sky(on, v, (v.w - PAD - 24.0, 46.0), 56.0, now.sky, now.is_day);
    hours(on, v, &forecast.hours, PAD + block, 82.0, v.w - 2.0 * PAD - block + 8.0, 5);
    if v.format == Format::Large {
        on.fill((PAD, UNIT, v.inner(), 1.0), 0.0, v.palette.edge);
        days(on, v, &forecast.days[..forecast.days.len().min(5)], UNIT + 8.0);
    }
}
