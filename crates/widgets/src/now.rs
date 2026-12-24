//! What the widgets know at a moment.

use std::sync::Arc;
use windows::Win32::System::SystemInformation::GetLocalTime;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Time {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    /// 0 is Sunday.
    pub weekday: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
    pub milli: u16,
}

impl Time {
    pub fn here() -> Self {
        let now = unsafe { GetLocalTime() };
        Self {
            year: now.wYear,
            month: now.wMonth,
            day: now.wDay,
            weekday: now.wDayOfWeek,
            hour: now.wHour,
            minute: now.wMinute,
            second: now.wSecond,
            milli: now.wMilliseconds,
        }
    }

    /// How much of the day is over, from 0 to 1.
    pub(crate) fn of_day(&self) -> f32 {
        let seconds = f32::from(self.hour) * 3600.0 + f32::from(self.minute) * 60.0 + f32::from(self.second);
        seconds / 86_400.0
    }

    pub(crate) fn of_week(&self, monday_first: bool) -> f32 {
        let day = if monday_first { (self.weekday + 6) % 7 } else { self.weekday };
        (f32::from(day) + self.of_day()) / 7.0
    }

    pub(crate) fn of_year(&self) -> f32 {
        let before: u16 = (1..self.month).map(|month| days(self.year, month)).sum();
        let all: u16 = (1..=12).map(|month| days(self.year, month)).sum();
        (f32::from(before + self.day.max(1) - 1) + self.of_day()) / f32::from(all)
    }
}

pub(crate) fn days(year: u16, month: u16) -> u16 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// The small picture that comes with a song.
#[derive(Clone, Debug)]
pub struct Cover {
    pub number: u64,
    pub size: (u32, u32),
    /// BGRA with the colours already multiplied.
    pub pixels: Vec<u8>,
}

#[derive(Clone, Debug, Default)]
pub struct Song {
    pub title: String,
    pub artist: String,
    pub plays: bool,
    /// In seconds. The length is 0 if nobody knows.
    pub at: f64,
    pub length: f64,
    pub cover: Option<Arc<Cover>>,
}

pub(crate) const BANDS: usize = 28;
/// How many seconds the graph of the network goes back.
pub(crate) const PAST: usize = 60;

#[derive(Clone, Debug, Default)]
pub struct Now {
    pub time: Time,
    /// Seconds since some moment. Every movement is made from it, so it looks right at any frame rate.
    pub run: f64,
    /// How busy the processor, the memory and the graphics chip are, in percent.
    pub loads: [f32; 3],
    /// Bytes per second, received and sent, the newest at the end.
    pub net: Vec<(f32, f32)>,
    /// What can be heard, from low to high, each from 0 to 1.
    pub bands: [f32; BANDS],
    pub song: Song,
}

impl Now {
    /// Something to look at where a widget is only shown as an example.
    pub fn sample(run: f64) -> Self {
        let wave = |speed: f64, shift: f64| ((run * speed + shift).sin() * 0.5 + 0.5) as f32;
        let mut bands = [0.0; BANDS];
        for (index, band) in bands.iter_mut().enumerate() {
            let at = index as f64;
            *band = 0.12 + 0.8 * wave(3.1 + at * 0.17, at * 0.8) * wave(1.3, at * 0.25) * (1.0 - at as f32 / 48.0);
        }
        let past = |index: usize| {
            let at = (run.floor() as usize + index) as f64;
            let part = |speed: f64| (at * speed).sin() * 0.5 + 0.5;
            ((2.4e6 * part(0.31) * part(0.12) + 2e5) as f32, (5e5 * part(0.23) * part(0.4) + 5e4) as f32)
        };
        Self {
            time: Time::here(),
            run,
            loads: [34.0 + 14.0 * wave(0.4, 0.0), 58.0, 22.0 + 20.0 * wave(0.3, 1.0)],
            net: (0..PAST).map(past).collect(),
            bands,
            song: Song { title: "Your music".into(), artist: "Shows what is playing".into(), plays: true, at: (run % 200.0) + 40.0, length: 240.0, cover: None },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_year_begins_with_nothing_and_ends_full() {
        let at = |year, month, day, hour| Time { year, month, day, hour, ..Time::default() }.of_year();
        assert_eq!(at(2026, 1, 1, 0), 0.0);
        assert!(at(2026, 12, 31, 23) > 0.998 && at(2028, 12, 31, 23) < 1.0);
        assert!((at(2028, 3, 1, 0) * 366.0 - 60.0).abs() < 0.01);
    }

    #[test]
    fn weeks_can_begin_on_both_days() {
        let sunday = Time { weekday: 0, ..Time::default() };
        assert_eq!(sunday.of_week(false), 0.0);
        assert!((sunday.of_week(true) - 6.0 / 7.0).abs() < 1e-6);
    }
}
