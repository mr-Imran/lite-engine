//! The sky as it is at this hour.

use super::*;
use lite_draw::{around, Point};
use std::f32::consts::PI;

/// A cloud with a flat base; `size` is about a quarter of its width.
pub(super) fn cloud(on: &Canvas, (x, y): Point, size: f32, ink: Ink) {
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
    (Ink::hex(before.1).mix(Ink::hex(after.1), share), Ink::hex(before.2).mix(Ink::hex(after.2), share))
}

/// The sky as it is at this hour, with the sun or the moon where it belongs.
pub(super) fn sky(on: &Canvas, v: &View, _: &mut Life) {
    let hour = v.now.time.of_day() * 24.0;
    let (top, bottom) = sky_at(hour);
    let solid = if v.has_card() { 0.35 + 0.65 * v.look.solid } else { 0.0 };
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
    let white = WHITE.mix(bottom, 0.12 + 0.45 * night);
    cloud(on, (v.w * 0.80 + 10.0 * v.swing(23.0, 0.3), v.h * 0.56), 11.0, white.at(0.62));
    cloud(on, (v.w * 0.62 + 14.0 * v.swing(31.0, 0.0), v.h * 0.72), 15.0, white.at(0.88));
    let greeting = match hour {
        _ if (5.0..12.0).contains(&hour) => "Good morning",
        _ if (12.0..18.0).contains(&hour) => "Good afternoon",
        _ if (18.0..23.0).contains(&hour) => "Good evening",
        _ => "Good night",
    };
    v.edge(on);
    // The sky is light at noon, also with a card.
    let shade = |text: &str, how, spot: Spot, ink: Ink| {
        on.text(text, how, (spot.0, spot.1 + 1.0, spot.2, spot.3), BLACK.at(0.36));
        on.text(text, how, spot, ink);
    };
    let (time, half) = v.clock();
    let how = left(letters(44.0, 600));
    on.number(&time, how, (PAD - 2.0, 13.0, 180.0, 56.0), BLACK.at(0.30));
    let wide = on.number(&time, how, (PAD - 2.0, 12.0, 180.0, 56.0), WHITE);
    shade(half, left(STRONG), (PAD + wide + 6.0, 38.0, 60.0, 20.0), WHITE);
    shade(greeting, left(TITLE), (PAD, v.h - 54.0, v.inner(), 22.0), WHITE);
    shade(&v.date(), left(LABEL), (PAD, v.h - 33.0, v.inner(), 19.0), WHITE);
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
