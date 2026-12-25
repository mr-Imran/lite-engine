//! What the widgets know at a moment.

use crate::power::{Battery, Device};
use crate::ring::{Ring, PAST};
use crate::weather::{Day, Forecast, Hour, Place, Sky, Weather};
use std::sync::Arc;
use std::time::Instant;
use windows::core::PCWSTR;
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_IFIRSTDAYOFWEEK, LOCALE_RETURN_NUMBER};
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
        Self::of(&unsafe { GetLocalTime() })
    }

    pub(crate) fn of(now: &SYSTEMTIME) -> Self {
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
    pub fn of_day(&self) -> f32 {
        let seconds = f32::from(self.hour) * 3600.0 + f32::from(self.minute) * 60.0 + f32::from(self.second);
        seconds / 86_400.0
    }

    pub fn of_week(&self, monday_first: bool) -> f32 {
        let day = if monday_first { (self.weekday + 6) % 7 } else { self.weekday };
        (f32::from(day) + self.of_day()) / 7.0
    }

    pub fn of_year(&self) -> f32 {
        let before: u16 = (1..self.month).map(|month| days(self.year, month)).sum();
        let all: u16 = (1..=12).map(|month| days(self.year, month)).sum();
        (f32::from(before + self.day.max(1) - 1) + self.of_day()) / f32::from(all)
    }
}

/// The day with which a week begins where the user lives. 0 is Sunday.
pub fn first_weekday() -> u16 {
    let mut number = [0u16; 2];
    // For Windows, 0 is Monday.
    let said = unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_IFIRSTDAYOFWEEK | LOCALE_RETURN_NUMBER, Some(&mut number)) };
    if said > 0 { (number[0] + 1) % 7 } else { 1 }
}

pub fn days(year: u16, month: u16) -> u16 {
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

pub const BANDS: usize = 28;

#[derive(Clone, Debug, Default)]
pub struct Now {
    pub time: Time,
    /// Seconds since some moment. Every movement is made from it, so it looks right at any frame rate.
    pub run: f64,
    /// How busy the processor, the memory and the graphics chip are, in percent. They follow what was
    /// measured softly.
    pub loads: [f32; 3],
    /// What was measured, once in a second: how often, when, and what. The fourth one is the drives.
    pub number: u64,
    pub at: Option<Instant>,
    pub past: [Ring; 4],
    /// Bytes per second, received and sent.
    pub net: [Ring; 2],
    pub batteries: Vec<Battery>,
    pub weather: Weather,
    /// Shown for a place that nobody has asked for yet.
    pub sample: Option<Arc<Forecast>>,
    /// What can be heard, from low to high, each from 0 to 1.
    pub bands: [f32; BANDS],
    pub song: Song,
}

impl Now {
    pub fn forecast(&self, place: Place) -> Option<Arc<Forecast>> {
        self.weather.at(place).or_else(|| self.sample.clone())
    }

    /// Something to look at where a widget is only shown as an example.
    pub fn sample(run: f64) -> Self {
        let wave = |speed: f64, shift: f64| ((run * speed + shift).sin() * 0.5 + 0.5) as f32;
        let mut bands = [0.0; BANDS];
        for (index, band) in bands.iter_mut().enumerate() {
            let at = index as f64;
            *band = 0.12 + 0.8 * wave(3.1 + at * 0.17, at * 0.8) * wave(1.3, at * 0.25) * (1.0 - at as f32 / 48.0);
        }
        let part = |index: usize, speed: f64| ((run.floor() + index as f64) * speed).sin() * 0.5 + 0.5;
        let ring = |value: &dyn Fn(usize) -> f64| {
            let mut ring = Ring::default();
            (0..PAST).for_each(|index| ring.push(value(index) as f32));
            ring
        };
        let hour = |hour, heat, sky| Hour { hour, heat, sky, is_day: (7..19).contains(&hour) };
        let day = |weekday, low, high, sky| Day { weekday, low, high, sky };
        let forecast = Forecast {
            now: hour(14, 21.0, Sky::Partly),
            hours: vec![hour(15, 22.0, Sky::Partly), hour(16, 21.0, Sky::Clear), hour(17, 20.0, Sky::Clear), hour(18, 18.0, Sky::Cloudy), hour(19, 16.0, Sky::Rain), hour(20, 15.0, Sky::Rain), hour(21, 14.0, Sky::Clear)],
            days: vec![day(1, 12.0, 22.0, Sky::Partly), day(2, 13.0, 19.0, Sky::Rain), day(3, 11.0, 20.0, Sky::Clear), day(4, 14.0, 24.0, Sky::Clear), day(5, 15.0, 21.0, Sky::Thunder)],
        };
        let battery = |name: &str, device, level, charges| Battery { name: name.into(), device, level, charges };
        Self {
            time: Time::here(),
            run,
            loads: [34.0 + 14.0 * wave(0.4, 0.0), 58.0, 22.0 + 20.0 * wave(0.3, 1.0)],
            number: run.floor() as u64 + PAST as u64,
            at: None,
            past: [
                ring(&|index| 26.0 + 30.0 * part(index, 0.31) * part(index, 0.12)),
                ring(&|index| 58.0 + 3.0 * part(index, 0.1)),
                ring(&|index| 14.0 + 40.0 * part(index, 0.17) * part(index, 0.23)),
                ring(&|index| 60.0 * part(index, 0.6) * part(index, 0.21)),
            ],
            net: [ring(&|index| 2.4e6 * part(index, 0.31) * part(index, 0.12) + 2e5), ring(&|index| 5e5 * part(index, 0.23) * part(index, 0.4) + 5e4)],
            batteries: vec![battery("This computer", Device::Computer, 82, true), battery("Headphones", Device::Headphones, 64, false), battery("Mouse", Device::Mouse, 23, false)],
            weather: Weather::default(),
            sample: Some(Arc::new(forecast)),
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
