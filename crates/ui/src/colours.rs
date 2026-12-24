//! The colours of the window.

use lite_core::settings::{Look, Theme};
use windows::core::w;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};

/// Red, green, blue and how solid it is, each from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colour(pub [f32; 4]);

impl Colour {
    pub const fn hex(rgb: u32) -> Self {
        let [_, r, g, b] = rgb.to_be_bytes();
        Self([r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0])
    }

    /// Less solid by this factor.
    pub fn at(self, solid: f32) -> Self {
        let [r, g, b, a] = self.0;
        Self([r, g, b, a * solid])
    }

    /// 0 is this one, 1 the other one.
    pub fn mix(self, other: Self, by: f32) -> Self {
        let by = by.clamp(0.0, 1.0);
        Self(std::array::from_fn(|index| self.0[index] + (other.0[index] - self.0[index]) * by))
    }

    /// How bright it looks, from 0 to 1.
    fn light(self) -> f32 {
        let line = |part: f32| if part <= 0.040_45 { part / 12.92 } else { ((part + 0.055) / 1.055).powf(2.4) };
        0.2126 * line(self.0[0]) + 0.7152 * line(self.0[1]) + 0.0722 * line(self.0[2])
    }

    /// From 1 for the same to 21 for black on white. Text needs 4.5.
    pub fn contrast(self, other: Self) -> f32 {
        let (one, two) = (self.light() + 0.05, other.light() + 0.05);
        one.max(two) / one.min(two)
    }
}

const WHITE: Colour = Colour::hex(0xFF_FF_FF);
const INK: Colour = Colour::hex(0x0E_12_1A);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colours {
    pub light: bool,
    pub back: Colour,
    /// Side bars and the title.
    pub panel: Colour,
    /// Cards, and what lies on top of the others.
    pub card: Colour,
    /// Buttons and fields.
    pub field: Colour,
    pub line: Colour,
    pub text: Colour,
    pub dim: Colour,
    pub accent: Colour,
    /// The accent, but readable as text.
    pub accent_text: Colour,
    pub on_accent: Colour,
    pub good: Colour,
    pub bad: Colour,
}

pub const ACCENTS: [(&str, [u8; 3]); 7] = [
    ("Ocean", [0x2F, 0x7D, 0xF6]),
    ("Violet", [0x7C, 0x5C, 0xF5]),
    ("Rose", [0xE0, 0x45, 0x7B]),
    ("Coral", [0xF0, 0x6A, 0x3C]),
    ("Amber", [0xE5, 0xA0, 0x1A]),
    ("Leaf", [0x2C, 0xA5, 0x5A]),
    ("Teal", [0x12, 0x9C, 0xA5]),
];

impl Colours {
    pub fn new(look: &Look) -> Self {
        let (light, accent) = (windows_says("AppsUseLightTheme").unwrap_or(1) != 0, windows_accent());
        Self::from(look, light, accent.unwrap_or(ACCENTS[0].1))
    }

    fn from(look: &Look, windows_is_light: bool, windows_accent: [u8; 3]) -> Self {
        let light = match look.theme {
            Theme::System => windows_is_light,
            Theme::Light => true,
            Theme::Dark | Theme::Black => false,
        };
        let hex = Colour::hex;
        let base = if light {
            Self {
                light,
                back: hex(0xF4_F6_FA),
                panel: hex(0xFF_FF_FF),
                card: hex(0xFF_FF_FF),
                field: hex(0xE9_ED_F4),
                line: hex(0xDC_E1_EA),
                text: hex(0x16_1B_26),
                dim: hex(0x59_63_75),
                good: hex(0x1B_7F_43),
                bad: hex(0xC2_2D_3A),
                accent: WHITE,
                accent_text: WHITE,
                on_accent: WHITE,
            }
        } else {
            Self {
                light,
                back: hex(0x16_1A_22),
                panel: hex(0x1C_21_2B),
                card: hex(0x22_28_34),
                field: hex(0x2D_34_42),
                line: hex(0x33_3B_4A),
                text: hex(0xF0_F3_F8),
                dim: hex(0xA3_AD_BE),
                good: hex(0x5B_D1_8B),
                bad: hex(0xFF_7B_84),
                accent: WHITE,
                accent_text: WHITE,
                on_accent: WHITE,
            }
        };
        let base = if look.theme == Theme::Black {
            Self { back: hex(0), panel: hex(0x08_0A_0D), card: hex(0x11_14_1A), field: hex(0x1E_23_2D), line: hex(0x25_2B_36), ..base }
        } else {
            base
        };
        let [r, g, b] = look.accent.unwrap_or(windows_accent).map(|part| f32::from(part) / 255.0);
        let accent = Colour([r, g, b, 1.0]);
        let towards = if light { INK } else { WHITE };
        // Text in the accent colour is moved away from the background until it can be read.
        let readable = (0..=10).map(|step| accent.mix(towards, step as f32 / 10.0)).find(|colour| colour.contrast(base.card) >= 4.5);
        let on_accent = if WHITE.contrast(accent) >= 3.0 { WHITE } else { INK };
        Self { accent, accent_text: readable.unwrap_or(base.text), on_accent, ..base }
    }
}

fn windows_says(name: &str) -> Option<u32> {
    let place = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    read(place, &name.into())
}

fn read(place: windows::core::PCWSTR, name: &windows::core::HSTRING) -> Option<u32> {
    let (mut value, mut size) = (0u32, 4u32);
    let into = Some((&raw mut value).cast());
    unsafe { RegGetValueW(HKEY_CURRENT_USER, place, name, RRF_RT_REG_DWORD, None, into, Some(&mut size)) }.is_ok().then_some(value)
}

fn windows_accent() -> Option<[u8; 3]> {
    let [r, g, b, _] = read(w!("Software\\Microsoft\\Windows\\DWM"), &"AccentColor".into())?.to_le_bytes();
    Some([r, g, b])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_can_be_read_in_every_theme() {
        let odd = [[0; 3], [255; 3], [255, 255, 0], [0, 0, 90]];
        for theme in [Theme::Light, Theme::Dark, Theme::Black] {
            for accent in ACCENTS.map(|(_, accent)| accent).into_iter().chain(odd) {
                let colours = Colours::from(&Look { theme, accent: Some(accent) }, true, [0; 3]);
                for back in [colours.back, colours.panel, colours.card] {
                    assert!(colours.text.contrast(back) >= 7.0 && colours.dim.contrast(back) >= 4.5, "{theme:?}");
                    assert!(colours.bad.contrast(back) >= 4.5 && colours.good.contrast(back) >= 4.5, "{theme:?}");
                }
                assert!(colours.accent_text.contrast(colours.card) >= 4.5, "{theme:?} {accent:?}");
                assert!(colours.on_accent.contrast(colours.accent) >= 3.0, "{theme:?} {accent:?}");
                assert!(colours.text.contrast(colours.field) >= 7.0 && colours.dim.contrast(colours.field) >= 4.5, "{theme:?}");
            }
        }
    }

    #[test]
    fn windows_is_followed_only_if_wanted() {
        let look = |theme, accent| Look { theme, accent };
        assert!(Colours::from(&look(Theme::System, None), true, [9; 3]).light);
        assert!(!Colours::from(&look(Theme::Dark, None), true, [9; 3]).light);
        assert_eq!(Colours::from(&look(Theme::Light, None), true, [255, 0, 0]).accent, Colour([1.0, 0.0, 0.0, 1.0]));
    }
}
