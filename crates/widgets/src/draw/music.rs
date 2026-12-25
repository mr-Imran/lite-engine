//! What can be heard.

use super::*;
use lite_draw::{sign, Point};
use lite_sources::{Song, BANDS};
use lite_style::tone::mood;

/// Bars from low to high, with their reflection.
pub(super) fn spectrum(on: &Canvas, v: &View, _: &mut Life) {
    v.card(on);
    let (from, to, base) = (20.0, v.w - 20.0, v.h * 0.70);
    let one = (to - from) / BANDS as f32;
    for (index, high) in v.now.bands.into_iter().enumerate() {
        let light = v.colour.turned(110.0 * index as f32 / BANDS as f32);
        let x = from + one * index as f32 + 1.5;
        let high = 4.0 + high.clamp(0.0, 1.0) * (base - 20.0);
        if !v.has_card() {
            on.fill((x - 1.0, base - high - 1.0, one - 1.0, high + 2.0), 4.0, BLACK.at(0.22));
        }
        on.fall((x, base - high, one - 3.0, high), 3.0, light, light.mix(v.colour, 0.6).at(0.80));
        on.fall((x, base + 3.0, one - 3.0, high * 0.28), 3.0, light.at(0.32), light.at(0.0));
    }
}

fn minutes(seconds: f64) -> Short {
    let seconds = seconds.max(0.0) as u64;
    if seconds >= 3600 {
        Short::of(format_args!("{}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60))
    } else {
        Short::of(format_args!("{}:{:02}", seconds / 60, seconds % 60))
    }
}

/// The picture of the song, and the one before while it fades away.
fn cover(on: &Canvas, v: &View, life: &mut Life, spot: Spot, radius: f32) {
    let (before, now, by) = life.covers(v.now.song.cover.as_ref());
    let paint = |cover: Option<&Cover>, solid: f32| {
        on.moved(solid, 1.0, (0.0, 0.0), (0.0, 0.0), || match cover {
            Some(cover) => on.cover(cover, spot, radius),
            None => {
                on.fill(spot, radius, v.palette.track);
                // A note: two heads, two stems and a beam.
                // Where words are below it, it is smaller and higher.
                let framed = radius == ROUND;
                let (x, y, s) = (spot.0 + spot.2 / 2.0, spot.1 + spot.3 * if framed { 0.36 } else { 0.5 }, spot.3 / if framed { 130.0 } else { 84.0 });
                let at = |by: f32, down: f32| (x + by * s, y + down * s);
                let ink = v.soft;
                on.dot(at(-11.0, 12.0), 5.5 * s, ink);
                on.dot(at(9.0, 8.0), 5.5 * s, ink);
                on.line(at(-7.0, 12.0), at(-7.0, -12.0), 3.0 * s, ink);
                on.line(at(13.0, 8.0), at(13.0, -16.0), 3.0 * s, ink);
                on.line(at(-7.0, -12.0), at(13.0, -16.0), 5.0 * s, ink);
            }
        });
    };
    if by < 1.0 {
        paint(before.as_deref(), 1.0);
    }
    paint(now.as_deref(), by);
}

/// What the picture of the song does to the glass: its colour, dark or light enough for words.
fn tint(v: &View) -> Ink {
    let song = &v.now.song;
    let tone = song.cover.as_ref().and_then(|cover| mood(&cover.pixels).colour);
    tone.map_or(v.palette.panel.at(0.0), |tone| {
        let [r, g, b] = tone.calmer(0.11).at(if v.light { 0.88 } else { 0.32 }).rgb();
        Ink([r, g, b, 0.72])
    })
}

/// A triangle for a song that plays and two bars for one that waits, and everything between them.
fn state(on: &Canvas, (x, y): Point, size: f32, plays: f32, ink: Ink) {
    let mix = |bars: Point, triangle: Point| (x + size * (bars.0 + (triangle.0 - bars.0) * plays), y + size * (bars.1 + (triangle.1 - bars.1) * plays));
    // Each bar becomes one half of the triangle.
    let left = [mix((-0.38, -0.45), (-0.34, -0.45)), mix((-0.10, -0.45), (0.05, -0.225)), mix((-0.10, 0.45), (0.05, 0.225)), mix((-0.38, 0.45), (-0.34, 0.45))];
    let right = [mix((0.10, -0.45), (0.05, -0.225)), mix((0.38, -0.45), (0.44, 0.0)), mix((0.38, 0.45), (0.44, 0.0)), mix((0.10, 0.45), (0.05, 0.225))];
    on.area(&left, ink);
    on.area(&right, ink);
}

fn how_far(song: &Song) -> f32 {
    if song.length > 0.0 { (song.at / song.length).clamp(0.0, 1.0) as f32 } else { 0.0 }
}

pub(super) fn playing(on: &Canvas, v: &View, life: &mut Life) {
    v.card(on);
    let song = &v.now.song;
    let silent = song.title.is_empty();
    if v.has_card() {
        on.fill(v.all(), ROUND, life.tint(tint(v)));
    }
    let title = if silent { "Nothing is playing" } else { &song.title };
    if v.format != Format::Wide {
        if silent {
            v.edge(on);
            return v.hint(on, sign::MUSIC, title, "Music from any player is shown here.");
        }
        return framed(on, v, life, title);
    }
    v.edge(on);
    let side = v.h - 2.0 * PAD;
    cover(on, v, life, (PAD, PAD, side, side), radius::CARD);
    let x = PAD + side + PAD;
    let wide = v.w - x - PAD;
    v.shaded(left(STRONG), (x, 14.0, wide, 40.0), v.ink, |spot, ink| on.words(title, left(STRONG), spot, ink));
    // A long title has two lines.
    let two = on.wide(title, left(STRONG)) > wide;
    let about = if silent { "Music from any player is shown here." } else { &song.artist };
    v.shaded(left(LABEL), (x, if two { 54.0 } else { 36.0 }, wide, 34.0), v.soft, |spot, ink| on.words(about, left(LABEL), spot, ink));
    if silent {
        return;
    }
    let plays = life.plays(song.plays);
    state(on, (x + 7.0, 104.0), 16.0, plays, v.ink);
    v.number(on, &minutes(song.at), right(LABEL), (x, 95.0, wide, 18.0), v.soft);
    on.fill((x, v.h - PAD - 14.0, wide, 4.0), 2.0, v.palette.track);
    on.fill((x, v.h - PAD - 14.0, (wide * how_far(song)).max(4.0), 4.0), 2.0, v.ink);
}

/// The picture as large as the tile, with the words on it.
fn framed(on: &Canvas, v: &View, life: &mut Life, title: &str) {
    let song = &v.now.song;
    cover(on, v, life, v.all(), ROUND);
    let large = v.format == Format::Large;
    let pad = if large { PAD } else { 12.0 };
    let has_cover = song.cover.is_some();
    if has_cover {
        // Darker from the top to the bottom, so that white words can be read on every picture.
        on.fall(v.all(), ROUND, BLACK.at(0.0), BLACK.at(0.92));
    }
    v.edge(on);
    let (ink, soft) = if has_cover { (WHITE, WHITE.at(0.82)) } else { (v.ink, v.soft) };
    let wide = v.w - 2.0 * pad;
    let (first, second) = if large { (TITLE, BODY) } else { (STRONG, LABEL) };
    v.text(on, title, left(first), (pad, v.h - if large { 74.0 } else { 58.0 }, wide, 22.0), ink);
    v.text(on, &song.artist, left(second), (pad, v.h - if large { 52.0 } else { 38.0 }, wide - 20.0, 20.0), soft);
    let plays = life.plays(song.plays);
    state(on, (v.w - pad - 6.0, v.h - if large { 42.0 } else { 28.0 }), if large { 16.0 } else { 12.0 }, plays, ink);
    on.fill((pad, v.h - 14.0, wide, 3.0), 1.5, ink.at(0.30));
    on.fill((pad, v.h - 14.0, (wide * how_far(song)).max(3.0), 3.0), 1.5, ink);
}

#[cfg(test)]
mod tests {
    use super::minutes;

    #[test]
    fn times_are_short() {
        assert_eq!([0.0, 65.4, 3725.0, -3.0].map(|seconds| minutes(seconds).to_string()), ["0:00", "1:05", "1:02:05", "0:00"]);
    }
}
