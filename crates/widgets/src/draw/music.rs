//! What can be heard.

use super::{left, right, View};
use crate::canvas::{Canvas, BLACK};
use crate::now::BANDS;

/// Bars from low to high, with their reflection.
pub(super) fn spectrum(on: &Canvas, v: &View) {
    v.card(on, 24.0);
    let (from, to, base) = (20.0, v.w - 20.0, v.h * 0.70);
    let one = (to - from) / BANDS as f32;
    for (index, high) in v.now.bands.into_iter().enumerate() {
        let light = v.colour.turned(110.0 * index as f32 / BANDS as f32);
        let x = from + one * index as f32 + 1.5;
        let high = 4.0 + high.clamp(0.0, 1.0) * (base - 20.0);
        if !v.has_card() {
            on.fill((x - 1.0, base - high - 1.0, one - 1.0, high + 2.0), 4.0, BLACK.at(0.22));
        }
        on.fall((x, base - high, one - 3.0, high), 3.0, light, light.mixed(v.colour, 0.6).at(0.80));
        on.fall((x, base + 3.0, one - 3.0, high * 0.28), 3.0, light.at(0.32), light.at(0.0));
    }
}

fn minutes(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as u64;
    if seconds >= 3600 {
        format!("{}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60)
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}

pub(super) fn playing(on: &Canvas, v: &View) {
    v.card(on, 24.0);
    let song = &v.now.song;
    let picture = (14.0, 14.0, v.h - 28.0, v.h - 28.0);
    match &song.cover {
        Some(cover) => on.cover(cover, picture, 14.0),
        None => {
            on.fall(picture, 14.0, v.colour, v.colour.turned(50.0).mixed(BLACK, 0.3));
            // A note: two heads, two stems and a beam.
            let (x, y) = (picture.0 + picture.2 / 2.0, picture.1 + picture.3 / 2.0);
            let ink = crate::canvas::WHITE.at(0.92);
            on.dot((x - 11.0, y + 12.0), 5.5, ink);
            on.dot((x + 9.0, y + 8.0), 5.5, ink);
            on.line((x - 7.0, y + 12.0), (x - 7.0, y - 12.0), 3.0, ink);
            on.line((x + 13.0, y + 8.0), (x + 13.0, y - 16.0), 3.0, ink);
            on.line((x - 7.0, y - 12.0), (x + 13.0, y - 16.0), 5.0, ink);
        }
    }
    let x = picture.0 + picture.2 + 16.0;
    let wide = v.w - x - 18.0;
    let silent = song.title.is_empty();
    let title = if silent { "Nothing is playing" } else { &song.title };
    v.text(on, title, left(16.0, 600), (x, 14.0, wide, 26.0), v.ink);
    v.text(on, &song.artist, left(13.0, 400), (x, 38.0, wide, 20.0), v.soft);
    if silent {
        return;
    }
    let share = if song.length > 0.0 { (song.at / song.length).clamp(0.0, 1.0) as f32 } else { 0.0 };
    on.fill((x, 70.0, wide, 4.0), 2.0, v.ink.at(0.18));
    on.fill((x, 70.0, (wide * share).max(4.0), 4.0), 2.0, v.colour);
    on.dot((x + wide * share, 72.0), 4.5, if song.plays { v.colour } else { v.ink.at(0.8) });
    let state = if song.plays { minutes(song.at) } else { format!("{} · paused", minutes(song.at)) };
    v.text(on, &state, left(11.5, 400), (x, 78.0, wide, 18.0), v.soft);
    if song.length > 0.0 {
        v.text(on, &minutes(song.length), right(11.5, 400), (x, 78.0, wide, 18.0), v.soft);
    }
}

#[cfg(test)]
mod tests {
    use super::minutes;

    #[test]
    fn times_are_short() {
        assert_eq!([0.0, 65.4, 3725.0, -3.0].map(minutes), ["0:00", "1:05", "1:02:05", "0:00"]);
    }
}
