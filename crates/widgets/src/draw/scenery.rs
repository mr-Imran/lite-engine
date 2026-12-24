//! The sky, how far the day is, and notes.

use super::{chance, left, middle, right, View};
use crate::canvas::{around, Canvas, Ink, Point, BLACK, WHITE};
use std::f32::consts::PI;

/// A cloud with a flat base; `size` is about a quarter of its width.
fn cloud(on: &Canvas, (x, y): Point, size: f32, ink: Ink) {
    on.dot((x - size * 1.05, y - size * 0.36), size * 0.72, ink);
    on.dot((x - size * 0.15, y - size * 0.86), size * 1.02, ink);
    on.dot((x + size * 0.98, y - size * 0.46), size * 0.80, ink);
    on.fill((x - size * 1.78, y - size * 0.72, size * 3.58, size * 1.06), size * 0.53, ink);
}

/// Colours of the sky from top to bottom through the day.
const SKIES: [(f32, u32, u32); 9] = [
    (0.0, 0x07_0C_24, 0x24_2C_62),
    (4.5, 0x0C_14_38, 0x3C_38_78),
    (6.5, 0x3B_4A_8C, 0xF5_9A_6C),
    (8.5, 0x3F_8E_E0, 0xBF_DF_F6),
    (13.0, 0x25_7C_DE, 0x86_C4_F5),
    (17.0, 0x3D_7F_CE, 0xF6_D1_9A),
    (19.5, 0x3A_31_70, 0xF2_7B_5B),
    (21.5, 0x10_16_3C, 0x46_3C_7C),
    (24.0, 0x07_0C_24, 0x24_2C_62),
];

fn sky_at(hour: f32) -> (Ink, Ink) {
    let next = SKIES.iter().position(|(at, ..)| *at > hour).unwrap_or(SKIES.len() - 1).max(1);
    let (before, after) = (SKIES[next - 1], SKIES[next]);
    let share = (hour - before.0) / (after.0 - before.0);
    (Ink::hex(before.1).mixed(Ink::hex(after.1), share), Ink::hex(before.2).mixed(Ink::hex(after.2), share))
}

/// The sky as it is at this hour, with the sun or the moon where it belongs.
pub(super) fn sky(on: &Canvas, v: &View) {
    const ROUND: f32 = 26.0;
    let hour = v.now.time.of_day() * 24.0;
    let (top, bottom) = sky_at(hour);
    let solid = if v.has_card() { 0.35 + 0.65 * f32::from(v.widget.solid) / 100.0 } else { 0.0 };
    if v.has_card() {
        on.fall(v.all(), ROUND, top.at(solid), bottom.at(solid));
    }
    let dark = (1.0 - ((hour - 13.0).abs() - 5.5).clamp(0.0, 2.0) / 2.0).clamp(0.0, 1.0);
    let night = 1.0 - dark;
    for star in 0..34 {
        let twinkle = 0.5 + 0.45 * v.swing(2.2 + 2.6 * f64::from(chance(star, 4)), f64::from(chance(star, 5)));
        let at = (14.0 + chance(star, 1) * (v.w - 28.0), 12.0 + chance(star, 2) * (v.h * 0.62));
        on.dot(at, 0.7 + 0.8 * chance(star, 3), WHITE.at(twinkle * night));
    }
    // From the left to the right in twelve hours, highest in the middle.
    let day = (6.5..19.5).contains(&hour);
    let way = if day { (hour - 6.5) / 13.0 } else { (hour + if hour < 12.0 { 24.0 } else { 0.0 } - 19.5) / 11.0 };
    let at = (v.w * (0.42 + 0.50 * way), v.h * 0.62 - v.h * 0.36 * (way * PI).sin());
    if day {
        on.glow(at, 52.0, v.colour.at(0.55 + 0.08 * v.swing(4.0, 0.0)));
        for ray in 0..12 {
            let turn = v.phase(40.0, 0.0) + ray as f32 / 12.0;
            let far = 30.0 + 2.5 * v.swing(3.0, if ray % 2 == 0 { 0.0 } else { 0.5 });
            on.line(around(at, 23.0, turn), around(at, far, turn), 2.4, v.colour.at(0.95));
        }
        on.dot(at, 17.5, v.colour);
    } else {
        on.glow(at, 46.0, Ink::hex(0xC9_D4_FF).at(0.36));
        on.dot(at, 17.0, Ink::hex(0xF4_F1_DE));
        for (x, y, size) in [(5.0, -4.0, 3.2), (-6.0, 4.0, 2.4), (3.0, 7.0, 1.7)] {
            on.dot((at.0 + x, at.1 + y), size, Ink::hex(0xD5_D0_B8));
        }
    }
    let white = WHITE.mixed(bottom, 0.12 + 0.45 * night);
    cloud(on, (v.w * 0.80 + 10.0 * v.swing(23.0, 0.3), v.h * 0.56), 11.0, white.at(0.62));
    cloud(on, (v.w * 0.62 + 14.0 * v.swing(31.0, 0.0), v.h * 0.72), 15.0, white.at(0.88));
    let greeting = match hour {
        _ if (5.0..12.0).contains(&hour) => "Good morning",
        _ if (12.0..18.0).contains(&hour) => "Good afternoon",
        _ if (18.0..23.0).contains(&hour) => "Good evening",
        _ => "Good night",
    };
    let shade = |text: &str, how, spot: (f32, f32, f32, f32), ink: Ink| {
        on.text(text, how, (spot.0, spot.1 + 1.2, spot.2, spot.3), BLACK.at(0.34));
        on.text(text, how, spot, ink);
    };
    let (time, half) = v.clock();
    shade(&time, left(44.0, 300), (20.0, 12.0, 180.0, 56.0), WHITE);
    shade(half, left(13.0, 600), (22.0, 64.0, 60.0, 18.0), WHITE.at(0.9));
    shade(greeting, left(16.0, 600), (21.0, v.h - 54.0, v.w - 42.0, 22.0), WHITE);
    shade(&v.date(), left(12.5, 400), (21.0, v.h - 33.0, v.w - 42.0, 19.0), WHITE.at(0.92));
}

/// How much of the day, the week and the year is over.
pub(super) fn day(on: &Canvas, v: &View) {
    v.card(on, 24.0);
    let time = &v.now.time;
    let today = time.of_day();
    let c = (106.0, 84.0);
    let at = |share: f32| (c.0 - 78.0 * (PI * share).cos(), c.1 - 58.0 * (PI * share).sin());
    let part = |from: f32, to: f32| -> Vec<Point> { (0..=36).map(|step| at(from + (to - from) * step as f32 / 36.0)).collect() };
    on.path(&part(today, 1.0), 3.0, v.ink.at(0.16));
    on.path(&part(0.0, today), 9.0, v.colour.at(0.20));
    on.path(&part(0.0, today), 3.4, v.colour);
    on.line((c.0 - 86.0, c.1), (c.0 + 86.0, c.1), 1.0, v.ink.at(0.16));
    let run = v.phase(3.2, 0.0);
    on.glow(at(run * today), 8.0, WHITE.at(0.75 * (run * PI).sin()));
    let light = Ink::hex(if (6..19).contains(&time.hour) { 0xFF_C8_3D } else { 0xC6_CF_FF });
    on.glow(at(today), 21.0 + 2.5 * v.swing(3.0, 0.0), light.at(0.6));
    on.dot(at(today), 7.5, light);
    v.text(on, &format!("{:.0} %", (today * 100.0).floor()), middle(23.0, 600), (c.0 - 45.0, c.1 - 37.0, 90.0, 32.0), v.ink);

    let rows = [("Today", today, 0.0), ("This week", time.of_week(true), 26.0), ("This year", time.of_year(), 52.0)];
    let (x, wide) = (214.0, v.w - 234.0);
    for (index, (name, share, by)) in rows.into_iter().enumerate() {
        let y = 14.0 + 28.0 * index as f32;
        v.text(on, name, left(12.0, 400), (x, y, wide, 16.0), v.soft);
        v.text(on, &format!("{:.0} %", (share * 100.0).floor()), right(12.0, 600), (x, y, wide, 16.0), v.ink);
        on.fill((x, y + 18.0, wide, 5.0), 2.5, v.ink.at(0.14));
        let full = (wide * share.clamp(0.0, 1.0)).max(5.0);
        on.fill((x, y + 18.0, full, 5.0), 2.5, v.colour.turned(by));
        if full > 24.0 {
            let run = v.phase(2.8, 0.2 * index as f64);
            on.fill((x + run * (full - 16.0), y + 19.0, 16.0, 3.0), 1.5, WHITE.at(0.6 * (run * PI).sin()));
        }
    }
}

pub(super) fn note(on: &Canvas, v: &View) {
    v.card(on, 18.0);
    if v.has_card() {
        on.fill((16.0, 18.0, 4.0, v.h - 36.0), 2.0, v.colour);
    }
    let text = if v.widget.text.trim().is_empty() { "Write something here in the window of Lite Engine." } else { v.widget.text.as_str() };
    let spot = (32.0, 15.0, v.w - 48.0, v.h - 30.0);
    if !v.has_card() {
        on.words(text, left(16.0, 400), (spot.0, spot.1 + 1.2, spot.2, spot.3), BLACK.at(0.5));
    }
    on.words(text, left(16.0, 400), spot, v.ink);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sky_has_no_jumps() {
        let bright = |ink: Ink| ink.0.iter().sum::<f32>();
        for step in 0..240 {
            let (one, two) = (sky_at(step as f32 / 10.0), sky_at((step + 1) as f32 / 10.0));
            assert!((bright(one.0) - bright(two.0)).abs() < 0.12 && (bright(one.1) - bright(two.1)).abs() < 0.16, "at {step}");
        }
        assert!(bright(sky_at(13.0).0) > 2.0 * bright(sky_at(0.5).0));
    }
}
