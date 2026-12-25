//! The weather, from Open-Meteo. It is asked only for a town that the user has chosen, only while
//! somebody can see the answer, and it learns nothing but where that town is.
//!
//! Their data may be used by everyone who says where it comes from: <https://open-meteo.com>, CC BY 4.0.

use serde_json::Value;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

const FORECAST: &str = "https://api.open-meteo.com/v1/forecast";
const SEARCH: &str = "https://geocoding-api.open-meteo.com/v1/search";
/// The weather does not change faster, and after a mistake it is tried again sooner.
const FRESH: Duration = Duration::from_secs(30 * 60);
const AGAIN: Duration = Duration::from_secs(3 * 60);
const MOST: usize = 256 << 10;

/// What the sky looks like.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sky {
    #[default]
    Clear,
    Partly,
    Cloudy,
    Fog,
    Drizzle,
    Rain,
    Snow,
    Thunder,
}

impl Sky {
    /// From the numbers that all weather services have agreed on.
    fn of(code: i64) -> Self {
        match code {
            0 | 1 => Self::Clear,
            2 => Self::Partly,
            45 | 48 => Self::Fog,
            51..=57 => Self::Drizzle,
            61..=67 | 80..=82 => Self::Rain,
            71..=77 | 85 | 86 => Self::Snow,
            95..=99 => Self::Thunder,
            _ => Self::Cloudy,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Clear => "Clear",
            Self::Partly => "Partly cloudy",
            Self::Cloudy => "Cloudy",
            Self::Fog => "Fog",
            Self::Drizzle => "Drizzle",
            Self::Rain => "Rain",
            Self::Snow => "Snow",
            Self::Thunder => "Thunderstorm",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hour {
    pub hour: u8,
    /// In degrees Celsius, as all temperatures here.
    pub heat: f32,
    pub sky: Sky,
    pub is_day: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Day {
    /// 0 is Sunday.
    pub weekday: u8,
    pub low: f32,
    pub high: f32,
    pub sky: Sky,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Forecast {
    pub now: Hour,
    /// The next hours, beginning with the one after this.
    pub hours: Vec<Hour>,
    /// Beginning with today.
    pub days: Vec<Day>,
}

/// A place on earth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub latitude: f32,
    pub longitude: f32,
}

/// A town that was found by its name.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub name: String,
    /// The region and the country, to tell apart towns of the same name.
    pub about: String,
    pub place: Place,
}

/// The day of the week of a date such as `2026-01-16`.
fn weekday(date: &str) -> Option<u8> {
    let mut parts = date.split('-').map(|part| part.parse::<i64>().ok());
    let (year, month, day) = (parts.next()??, parts.next()??, parts.next()??);
    // After Sakamoto.
    let shift = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4].get(usize::try_from(month - 1).ok()?)?;
    let year = if month < 3 { year - 1 } else { year };
    Some((year + year / 4 - year / 100 + year / 400 + shift + day).rem_euclid(7) as u8)
}

/// The hour of a time such as `2026-01-16T09:00`.
fn hour(time: &str) -> Option<u8> {
    time.split_once('T')?.1.get(..2)?.parse().ok()
}

fn read(answer: &Value) -> Option<Forecast> {
    let part = |of: &Value, name: &str, index: usize| of.get(name)?.get(index)?.as_f64().map(|value| value as f32);
    let (current, hourly, daily) = (answer.get("current")?, answer.get("hourly")?, answer.get("daily")?);
    let number = |name: &str| current.get(name)?.as_f64();
    let now = Hour {
        hour: hour(current.get("time")?.as_str()?)?,
        heat: number("temperature_2m")? as f32,
        sky: Sky::of(number("weather_code")? as i64),
        is_day: number("is_day") != Some(0.0),
    };
    let hours = hourly.get("time")?.as_array()?.iter().enumerate().filter_map(|(index, time)| {
        let sky = Sky::of(part(hourly, "weather_code", index)? as i64);
        Some(Hour { hour: hour(time.as_str()?)?, heat: part(hourly, "temperature_2m", index)?, sky, is_day: part(hourly, "is_day", index) != Some(0.0) })
    });
    let days = daily.get("time")?.as_array()?.iter().enumerate().filter_map(|(index, date)| {
        let (low, high) = (part(daily, "temperature_2m_min", index)?, part(daily, "temperature_2m_max", index)?);
        Some(Day { weekday: weekday(date.as_str()?)?, low, high, sky: Sky::of(part(daily, "weather_code", index)? as i64) })
    });
    let (hours, days): (Vec<Hour>, Vec<Day>) = (hours.skip_while(|one| one.hour == now.hour).collect(), days.collect());
    (!days.is_empty()).then_some(Forecast { now, hours, days })
}

/// Asks for the weather, which takes a moment.
pub fn ask(place: Place) -> Option<Forecast> {
    let address = format!(
        "{FORECAST}?latitude={:.2}&longitude={:.2}&current=temperature_2m,weather_code,is_day&hourly=temperature_2m,weather_code,is_day&daily=weather_code,temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=6&forecast_hours=14",
        place.latitude, place.longitude
    );
    read(&serde_json::from_slice(&lite_net::get(&address, MOST).ok()?).ok()?)
}

/// Letters that have a meaning in an address, and those that not every server understands.
fn escaped(text: &str) -> String {
    text.bytes().map(|byte| if byte.is_ascii_alphanumeric() { char::from(byte).to_string() } else { format!("%{byte:02X}") }).collect()
}

/// Towns with this name. `None` if the internet does not answer.
pub fn search(name: &str) -> Option<Vec<Found>> {
    let answer: Value = serde_json::from_slice(&lite_net::get(&format!("{SEARCH}?name={}&count=6&language=en", escaped(name.trim())), MOST).ok()?).ok()?;
    Some(towns(&answer))
}

fn towns(answer: &Value) -> Vec<Found> {
    let all = answer.get("results").and_then(Value::as_array).into_iter().flatten().filter_map(|one| {
        let word = |name: &str| one.get(name).and_then(Value::as_str).unwrap_or_default();
        let number = |name: &str| one.get(name).and_then(Value::as_f64).map(|value| value as f32);
        let name = word("name").to_owned();
        let about: Vec<&str> = [word("admin1"), word("country")].into_iter().filter(|part| !part.is_empty() && *part != name).collect();
        Some(Found { place: Place { latitude: number("latitude")?, longitude: number("longitude")? }, about: about.join(", "), name })
    });
    all.filter(|one| !one.name.is_empty()).collect()
}

#[derive(Debug)]
struct Known {
    place: Place,
    forecast: Option<Arc<Forecast>>,
    /// When it was asked for, and whether that is still going on.
    asked: Option<Instant>,
    busy: bool,
    failed: bool,
}

/// Knows the weather in several places, and asks again when it is old. That happens on threads that
/// end when they have the answer.
#[derive(Clone, Debug, Default)]
pub struct Weather {
    known: Arc<Mutex<Vec<Known>>>,
}

impl Weather {
    /// `wake` is called when there is something new. Places that nobody wants any more are forgotten.
    pub fn want(&self, places: &[Place], wake: &Arc<dyn Fn() + Send + Sync>) {
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        known.retain(|one| places.contains(&one.place));
        for place in places {
            let index = known.iter().position(|one| one.place == *place).unwrap_or_else(|| {
                known.push(Known { place: *place, forecast: None, asked: None, busy: false, failed: false });
                known.len() - 1
            });
            let one = &mut known[index];
            let lasts = if one.failed { AGAIN } else { FRESH };
            if one.busy || one.asked.is_some_and(|asked| asked.elapsed() < lasts) {
                continue;
            }
            (one.busy, one.asked) = (true, Some(Instant::now()));
            let (place, all, wake) = (*place, self.known.clone(), wake.clone());
            let _ = std::thread::Builder::new().name("weather".into()).spawn(move || {
                let forecast = ask(place).map(Arc::new);
                let mut all = all.lock().unwrap_or_else(PoisonError::into_inner);
                if let Some(one) = all.iter_mut().find(|one| one.place == place) {
                    (one.busy, one.failed) = (false, forecast.is_none());
                    // What was known before is better than nothing.
                    one.forecast = forecast.or(one.forecast.take());
                }
                drop(all);
                wake();
            });
        }
    }

    pub fn at(&self, place: Place) -> Option<Arc<Forecast>> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner).iter().find(|one| one.place == place)?.forecast.clone()
    }

    /// Nobody has answered yet, or the internet is not there.
    pub fn has_failed(&self, place: Place) -> bool {
        self.known.lock().unwrap_or_else(PoisonError::into_inner).iter().any(|one| one.place == place && one.failed && !one.busy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_understood() {
        let answer = serde_json::json!({
            "current": { "time": "2026-01-16T09:15", "temperature_2m": -2.4, "weather_code": 73, "is_day": 1 },
            "hourly": { "time": ["2026-01-16T09:00", "2026-01-16T10:00", "2026-01-16T17:00"], "temperature_2m": [-2.4, -1.9, 0.5], "weather_code": [73, 3, 0], "is_day": [1, 1, 0] },
            "daily": { "time": ["2026-01-16", "2026-01-17"], "weather_code": [73, 95], "temperature_2m_max": [1.0, 4.0], "temperature_2m_min": [-5.0, null] }
        });
        let forecast = read(&answer).unwrap();
        assert_eq!(forecast.now, Hour { hour: 9, heat: -2.4, sky: Sky::Snow, is_day: true });
        assert_eq!(forecast.hours.iter().map(|one| (one.hour, one.sky, one.is_day)).collect::<Vec<_>>(), [(10, Sky::Cloudy, true), (17, Sky::Clear, false)]);
        assert_eq!(forecast.days, [Day { weekday: 5, low: -5.0, high: 1.0, sky: Sky::Snow }], "a day without a value is left out");
        assert!(read(&serde_json::json!({ "error": true, "reason": "too many" })).is_none());
    }

    #[test]
    fn towns_of_the_same_name_can_be_told_apart() {
        let answer = serde_json::json!({ "results": [
            { "name": "Springfield", "latitude": 39.8, "longitude": -89.6, "admin1": "Illinois", "country": "United States" },
            { "name": "Singapore", "latitude": 1.28, "longitude": 103.85, "country": "Singapore" },
            { "name": "Nowhere" }
        ] });
        let found = towns(&answer);
        assert_eq!(found.iter().map(|one| one.about.as_str()).collect::<Vec<_>>(), ["Illinois, United States", ""]);
        assert!(towns(&serde_json::json!({})).is_empty());
        assert_eq!(escaped("São Paulo & more"), "S%C3%A3o%20Paulo%20%26%20more");
    }

    #[test]
    fn days_of_the_week_are_right() {
        assert_eq!(["2026-01-16", "2024-02-29", "2000-01-01"].map(weekday), [Some(5), Some(4), Some(6)]);
        assert_eq!(["", "2026-13-01", "x-y-z"].map(weekday), [None; 3]);
    }

    /// Needs the internet, so only somebody who wants to know runs it.
    #[test]
    #[ignore]
    fn the_real_one_answers() {
        let town = search("Berlin").unwrap().remove(0);
        println!("{town:?}\n{:?}", ask(town.place).unwrap());
    }
}
