//! Which day it is.

use super::*;
use lite_sources::{days, first_weekday};

/// The first letters of the days, from the one with which the week begins.
fn heads(begins: usize) -> [&'static str; 7] {
    std::array::from_fn(|column| &DAYS[(begins + column) % 7][..1])
}

pub(super) fn today(on: &Canvas, v: &View, _: &mut Life) {
    v.card(on);
    let time = &v.now.time;
    let wide = UNIT - 2.0 * PAD;
    v.text(on, v.weekday(), left(STRONG), (PAD, 14.0, wide, 20.0), v.colour);
    v.number(on, &Short::of(format_args!("{}", time.day)), left(letters(68.0, 600)), (PAD - 2.0, 36.0, wide, 76.0), v.ink);
    v.text(on, v.month(), left(BODY), (PAD, UNIT - 36.0, wide, 20.0), v.soft);
    if v.format == Format::Small {
        return;
    }
    // The week around this day.
    let begins = first_weekday();
    let at = (time.weekday + 7 - begins) % 7;
    let one = (v.w - UNIT - PAD) / 7.0;
    for (column, head) in heads(usize::from(begins)).into_iter().enumerate() {
        let by = column as i32 - i32::from(at);
        let x = UNIT + one * column as f32;
        // Days of the month before and after are left out.
        let day = i32::from(time.day) + by;
        let is_today = by == 0;
        if is_today {
            on.fill((x + one / 2.0 - 12.0, 46.0, 24.0, 64.0), 12.0, v.colour);
        }
        let ink = |usual: Ink| if is_today { v.palette.on_accent } else { usual };
        v.text(on, head, middle(LABEL), (x, 52.0, one, 18.0), ink(v.soft));
        if (1..=i32::from(days(time.year, time.month))).contains(&day) {
            v.number(on, &Short::of(format_args!("{day}")), middle(if is_today { STRONG } else { BODY }), (x, 80.0, one, 20.0), ink(v.ink));
        }
    }
}

pub(super) fn calendar(on: &Canvas, v: &View, _: &mut Life) {
    v.card(on);
    let time = &v.now.time;
    let small = v.format == Format::Small;
    // How high the name of the month and a line of days are, and how large their letters.
    let (pad, top, line, title, label, number) =
        if small { (10.0, 28.0, 17.0, READING, TINY, letters(10.5, 400)) } else { (PAD, 58.0, 35.0, TITLE, LABEL, BODY) };
    v.text(on, v.month(), left(title), (pad + 4.0, if small { 7.0 } else { 16.0 }, v.inner(), 24.0), if small { v.colour } else { v.ink });
    if !small {
        v.number(on, &Short::of(format_args!("{}", time.year)), right(BODY), (pad, 16.0, v.inner() - 4.0, 24.0), v.soft);
    }
    let one = (v.w - 2.0 * pad) / 7.0;
    let place = |column: usize, row: usize| (pad + column as f32 * one, top + row as f32 * line, one, line);
    let first = usize::from(first_weekday());
    for (column, head) in heads(first).into_iter().enumerate() {
        v.text(on, head, middle(label), place(column, 0), v.soft);
    }
    let today = usize::from(time.day.max(1));
    // In which column the month begins.
    let begins = (usize::from(time.weekday) + 7 - first + 35 - (today - 1)) % 7;
    for day in 1..=usize::from(days(time.year, time.month)) {
        let at = begins + day - 1;
        let spot = place(at % 7, 1 + at / 7);
        let is_today = day == today;
        if is_today {
            on.dot((spot.0 + one / 2.0, spot.1 + line / 2.0), if small { 8.5 } else { 15.0 }, v.colour);
        }
        let weekend = [0, 6].contains(&((at + first) % 7));
        let ink = if is_today { v.palette.on_accent } else if weekend { v.soft } else { v.ink };
        v.number(on, &Short::of(format_args!("{day}")), middle(Letters { weight: if is_today { 600 } else { 400 }, ..number }), spot, ink);
    }
}

/// How much of the day, the week and the year is over.
pub(super) fn progress(on: &Canvas, v: &View, _: &mut Life) {
    v.card(on);
    let time = &v.now.time;
    let rows = [("Today", time.of_day()), ("This week", time.of_week(first_weekday() == 1)), ("This year", time.of_year())];
    for (index, (name, share)) in rows.into_iter().enumerate() {
        let y = 14.0 + 44.0 * index as f32;
        v.text(on, name, left(LABEL), (PAD, y, v.inner(), 20.0), v.soft);
        v.number(on, &Short::of(format_args!("{:.0} %", (share * 100.0).floor())), right(STRONG), (PAD, y, v.inner(), 20.0), v.ink);
        on.fill((PAD, y + 24.0, v.inner(), 6.0), 3.0, v.palette.track);
        on.fill((PAD, y + 24.0, (v.inner() * share.clamp(0.0, 1.0)).max(6.0), 6.0), 3.0, v.colour);
    }
}
