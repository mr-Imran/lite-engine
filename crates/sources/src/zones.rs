//! What time it is somewhere else. Windows knows the rules of every place, also for the summer.

use crate::now::Time;
use std::sync::OnceLock;
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::System::SystemInformation::GetSystemTime;
use windows::Win32::System::Time::{EnumDynamicTimeZoneInformation, SystemTimeToTzSpecificLocalTimeEx, DYNAMIC_TIME_ZONE_INFORMATION};

/// Cities to choose from, from west to east, and what Windows calls their time.
pub const CITIES: [(&str, &str); 46] = [
    ("Honolulu", "Hawaiian Standard Time"),
    ("Anchorage", "Alaskan Standard Time"),
    ("Los Angeles", "Pacific Standard Time"),
    ("Denver", "Mountain Standard Time"),
    ("Mexico City", "Central Standard Time (Mexico)"),
    ("Chicago", "Central Standard Time"),
    ("Bogotá", "SA Pacific Standard Time"),
    ("Toronto", "Eastern Standard Time"),
    ("New York", "Eastern Standard Time"),
    ("Santiago", "Pacific SA Standard Time"),
    ("Buenos Aires", "Argentina Standard Time"),
    ("São Paulo", "E. South America Standard Time"),
    ("Reykjavik", "Greenwich Standard Time"),
    ("Lisbon", "GMT Standard Time"),
    ("London", "GMT Standard Time"),
    ("Madrid", "Romance Standard Time"),
    ("Paris", "Romance Standard Time"),
    ("Berlin", "W. Europe Standard Time"),
    ("Rome", "W. Europe Standard Time"),
    ("Stockholm", "W. Europe Standard Time"),
    ("Warsaw", "Central European Standard Time"),
    ("Lagos", "W. Central Africa Standard Time"),
    ("Athens", "GTB Standard Time"),
    ("Helsinki", "FLE Standard Time"),
    ("Kyiv", "FLE Standard Time"),
    ("Cairo", "Egypt Standard Time"),
    ("Johannesburg", "South Africa Standard Time"),
    ("Istanbul", "Turkey Standard Time"),
    ("Moscow", "Russian Standard Time"),
    ("Nairobi", "E. Africa Standard Time"),
    ("Riyadh", "Arab Standard Time"),
    ("Tehran", "Iran Standard Time"),
    ("Dubai", "Arabian Standard Time"),
    ("Karachi", "Pakistan Standard Time"),
    ("Delhi", "India Standard Time"),
    ("Dhaka", "Bangladesh Standard Time"),
    ("Bangkok", "SE Asia Standard Time"),
    ("Jakarta", "SE Asia Standard Time"),
    ("Singapore", "Singapore Standard Time"),
    ("Hong Kong", "China Standard Time"),
    ("Shanghai", "China Standard Time"),
    ("Manila", "Singapore Standard Time"),
    ("Seoul", "Korea Standard Time"),
    ("Tokyo", "Tokyo Standard Time"),
    ("Sydney", "AUS Eastern Standard Time"),
    ("Auckland", "New Zealand Standard Time"),
];

fn zones() -> &'static [(String, DYNAMIC_TIME_ZONE_INFORMATION)] {
    static ZONES: OnceLock<Vec<(String, DYNAMIC_TIME_ZONE_INFORMATION)>> = OnceLock::new();
    ZONES.get_or_init(|| {
        let mut all = Vec::new();
        let mut zone = DYNAMIC_TIME_ZONE_INFORMATION::default();
        while unsafe { EnumDynamicTimeZoneInformation(all.len() as u32, &mut zone) } == 0 {
            let name = &zone.TimeZoneKeyName;
            let long = name.iter().position(|letter| *letter == 0).unwrap_or(name.len());
            all.push((String::from_utf16_lossy(&name[..long]), zone));
        }
        // Only those of our cities are needed.
        all.retain(|(name, _)| CITIES.iter().any(|(_, zone)| zone == name));
        all
    })
}

fn at(city: &str, moment: &SYSTEMTIME) -> Option<Time> {
    let zone = CITIES.iter().find(|(name, _)| *name == city)?.1;
    let (_, zone) = zones().iter().find(|(name, _)| name == zone)?;
    let mut there = SYSTEMTIME::default();
    unsafe { SystemTimeToTzSpecificLocalTimeEx(Some(zone), moment, &mut there) }.ok()?;
    Some(Time::of(&there))
}

/// The time in one of the [`CITIES`].
pub fn there(city: &str) -> Option<Time> {
    at(city, &unsafe { GetSystemTime() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_knows_every_city() {
        let unknown: Vec<&str> = CITIES.iter().map(|(city, _)| *city).filter(|city| there(city).is_none()).collect();
        assert!(unknown.is_empty(), "{unknown:?}");
        assert!(there("Atlantis").is_none());
    }

    #[test]
    fn summer_and_other_days_are_right() {
        let noon = |month| SYSTEMTIME { wYear: 2026, wMonth: month, wDay: 15, wHour: 12, ..Default::default() };
        let hour = |city, month| at(city, &noon(month)).map(|time| (time.day, time.hour, time.minute)).unwrap();
        assert_eq!((hour("Berlin", 1), hour("Berlin", 7)), ((15, 13, 0), (15, 14, 0)));
        assert_eq!((hour("Delhi", 1), hour("Auckland", 1), hour("Honolulu", 1)), ((15, 17, 30), (16, 1, 0), (15, 2, 0)));
        assert_eq!(at("Auckland", &noon(1)).unwrap().weekday, 5, "the 16th of January 2026 is a Friday");
    }
}
