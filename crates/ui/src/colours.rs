//! The colours of the window.

use lite_core::settings::{Follow, Look, Theme};
use lite_style::system::System;
pub use lite_style::tokens::Colour;
use lite_style::tokens::Palette;

fn contrast(one: Colour, other: Colour) -> f32 {
    lite_style::tone::contrast(one.rgb(), other.rgb())
}

const WHITE: Colour = Colour::hex(0xFF_FF_FF);
const INK: Colour = Colour::hex(0x17_1A_21);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colours {
    /// What the user has set in Windows.
    pub system: System,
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
        Self::from(look, System::now())
    }

    fn from(look: &Look, system: System) -> Self {
        let light = match look.theme {
            Theme::System => system.light,
            Theme::Light => true,
            Theme::Dark | Theme::Black => false,
        };
        let hex = Colour::hex;
        // The same words and warnings as on the panel and the widgets.
        let Palette { text, muted: dim, critical: bad, .. } = Palette::new(light, system.accent, true);
        let same = Self { system, light, text, dim, bad, back: WHITE, panel: WHITE, card: WHITE, field: WHITE, line: WHITE, good: WHITE, accent: WHITE, accent_text: WHITE, on_accent: WHITE };
        let base = if light {
            Self { back: hex(0xF3_F4_F7), panel: hex(0xFB_FC_FD), card: hex(0xFF_FF_FF), field: hex(0xE9_EB_F0), line: hex(0xDC_DF_E6), good: hex(0x15_75_3E), ..same }
        } else {
            Self { back: hex(0x1A_1C_21), panel: hex(0x1F_21_27), card: hex(0x27_2A_31), field: hex(0x32_35_3D), line: hex(0x38_3B_45), good: hex(0x5B_D1_8B), ..same }
        };
        let base = if look.theme == Theme::Black {
            Self { back: hex(0), panel: hex(0x08_0A_0D), card: hex(0x11_14_1A), field: hex(0x1E_23_2D), line: hex(0x25_2B_36), ..base }
        } else {
            base
        };
        let [r, g, b] = look.accent.or(look.seen.filter(|_| look.follow == Follow::Wallpaper)).unwrap_or(system.accent).map(|part| f32::from(part) / 255.0);
        let towards = if light { INK } else { WHITE };
        // The colour is moved away from the background until it can be told from it, or read as text.
        // Windows does the same with a dark accent on dark windows.
        let accent = Colour([r, g, b, 1.0]);
        let away = |least: f32| (0..=20).map(|step| accent.mix(towards, step as f32 / 20.0)).find(|colour| contrast(*colour, base.card) >= least);
        let (accent, readable) = (away(2.0).unwrap_or(accent), away(4.5));
        let on_accent = if contrast(WHITE, accent) >= 3.0 { WHITE } else { INK };
        Self { accent, accent_text: readable.unwrap_or(base.text), on_accent, ..base }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn windows(light: bool, accent: [u8; 3]) -> System {
        System { light, accent, light_taskbar: light, moves: true, clear: true, saves_battery: false }
    }

    #[test]
    fn everything_can_be_read_in_every_theme() {
        let odd = [[0; 3], [255; 3], [255, 255, 0], [0, 0, 90]];
        for theme in [Theme::Light, Theme::Dark, Theme::Black] {
            for accent in ACCENTS.map(|(_, accent)| accent).into_iter().chain(odd) {
                let colours = Colours::from(&Look { theme, accent: Some(accent), ..Look::default() }, windows(true, [0; 3]));
                for back in [colours.back, colours.panel, colours.card] {
                    assert!(contrast(colours.text, back) >= 7.0 && contrast(colours.dim, back) >= 4.5, "{theme:?}");
                    assert!(contrast(colours.bad, back) >= 4.5 && contrast(colours.good, back) >= 4.5, "{theme:?}");
                }
                assert!(contrast(colours.accent_text, colours.card) >= 4.5, "{theme:?} {accent:?}");
                assert!(contrast(colours.accent, colours.card) >= 2.0, "{theme:?} {accent:?}");
                assert!(contrast(colours.on_accent, colours.accent) >= 3.0, "{theme:?} {accent:?}");
                assert!(contrast(colours.text, colours.field) >= 7.0 && contrast(colours.dim, colours.field) >= 4.5, "{theme:?}");
            }
        }
    }

    #[test]
    fn windows_is_followed_only_if_wanted() {
        let look = |theme, accent| Look { theme, accent, ..Look::default() };
        assert!(Colours::from(&look(Theme::System, None), windows(true, [9; 3])).light);
        assert!(!Colours::from(&look(Theme::Dark, None), windows(true, [9; 3])).light);
        let wallpaper = Look { follow: Follow::Wallpaper, seen: Some([0, 0, 255]), ..Look::default() };
        assert_eq!(Colours::from(&wallpaper, windows(true, [255, 0, 0])).accent, Colour([0.0, 0.0, 1.0, 1.0]));
        assert_eq!(Colours::from(&look(Theme::Light, None), windows(true, [255, 0, 0])).accent, Colour([1.0, 0.0, 0.0, 1.0]));
    }
}
