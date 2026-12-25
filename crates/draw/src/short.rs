//! Words that are made for one frame.

use std::fmt::{self, Write};
use std::ops::Deref;

/// A few words without taking anything from memory. What does not fit is left out.
#[derive(Clone, Copy)]
pub struct Short {
    room: [u8; 48],
    long: usize,
}

impl Short {
    pub const fn new() -> Self {
        Self { room: [0; 48], long: 0 }
    }

    /// `Short::of(format_args!("{} %", 5))`
    pub fn of(what: fmt::Arguments) -> Self {
        let mut short = Self::new();
        let _ = short.write_fmt(what);
        short
    }

    /// A number of bytes, with three digits and its unit apart from it.
    pub fn bytes(bytes: f64) -> (Self, &'static str) {
        let (mut value, mut unit) = (bytes / 1024.0, "KB");
        for next in ["MB", "GB", "TB"] {
            // 999.5 would be written with four digits.
            if value < 999.5 {
                break;
            }
            (value, unit) = (value / 1024.0, next);
        }
        let written = match value {
            _ if value < 0.05 => Self::of(format_args!("0")),
            _ if value < 9.95 && unit != "KB" => Self::of(format_args!("{value:.1}")),
            _ => Self::of(format_args!("{value:.0}")),
        };
        (written, unit)
    }
}

impl Default for Short {
    fn default() -> Self {
        Self::new()
    }
}

impl Write for Short {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        for letter in text.chars() {
            let end = self.long + letter.len_utf8();
            if end > self.room.len() {
                return Err(fmt::Error);
            }
            letter.encode_utf8(&mut self.room[self.long..end]);
            self.long = end;
        }
        Ok(())
    }
}

impl Deref for Short {
    type Target = str;

    fn deref(&self) -> &str {
        std::str::from_utf8(&self.room[..self.long]).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_does_not_fit_is_left_out_without_breaking_a_letter() {
        let short = Short::of(format_args!("{}{}", "a".repeat(47), "°"));
        assert_eq!(short.len(), 47);
        assert_eq!(&*Short::of(format_args!("{:.0}°", 41.7)), "42°");
    }

    #[test]
    fn sizes_have_no_more_than_three_digits() {
        let said = |bytes: f64| {
            let (value, unit) = Short::bytes(bytes);
            format!("{} {unit}", &*value)
        };
        assert_eq!([said(0.0), said(12_900.0), said(1_023_900.0)], ["0 KB", "13 KB", "1.0 MB"]);
        assert_eq!([said(5.24 * 1048576.0), said(118.0 * 1048576.0), said(1.5e9)], ["5.2 MB", "118 MB", "1.4 GB"]);
    }
}
