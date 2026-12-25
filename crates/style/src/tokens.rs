//! The numbers behind the look. Lengths are in units that are a pixel at 100 % scaling.

/// Red, green, blue and how solid it is, each from 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Colour(pub [f32; 4]);

impl Colour {
    pub const fn hex(rgb: u32) -> Self {
        let [_, r, g, b] = rgb.to_be_bytes();
        Self([r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0])
    }

    /// Less solid by this factor.
    pub const fn at(self, solid: f32) -> Self {
        let [r, g, b, a] = self.0;
        Self([r, g, b, a * solid.clamp(0.0, 1.0)])
    }

    /// Turns it around the colour wheel. Greys stay grey.
    pub fn turned(self, degrees: f32) -> Self {
        let [r, g, b, a] = self.0;
        let (sin, cos) = degrees.to_radians().sin_cos();
        let (k, s) = ((1.0 - cos) / 3.0, sin / 3.0f32.sqrt());
        let mixed = [r * (cos + k) + g * (k - s) + b * (k + s), r * (k + s) + g * (cos + k) + b * (k - s), r * (k - s) + g * (k + s) + b * (cos + k)];
        let [r, g, b] = mixed.map(|part| part.clamp(0.0, 1.0));
        Self([r, g, b, a])
    }

    /// 0 is this one, 1 the other one.
    pub fn mix(self, other: Self, by: f32) -> Self {
        Self(std::array::from_fn(|index| self.0[index] + (other.0[index] - self.0[index]) * by))
    }

    pub fn rgb(self) -> [f32; 3] {
        [self.0[0], self.0[1], self.0[2]]
    }

    /// What is seen if this lies on something solid.
    pub fn over(self, ground: Self) -> Self {
        let mixed = ground.mix(self, self.0[3]);
        Self([mixed.0[0], mixed.0[1], mixed.0[2], 1.0])
    }
}

impl From<[u8; 3]> for Colour {
    fn from([r, g, b]: [u8; 3]) -> Self {
        Self::hex(u32::from_be_bytes([0, r, g, b]))
    }
}

/// Everything keeps to steps of four.
pub mod space {
    pub const XS: f32 = 4.0;
    pub const S: f32 = 8.0;
    pub const M: f32 = 12.0;
    pub const L: f32 = 16.0;
    pub const XL: f32 = 24.0;
}

pub mod radius {
    pub const PANEL: f32 = 12.0;
    pub const CARD: f32 = 8.0;
    /// Buttons and fields inside of cards.
    pub const CONTROL: f32 = 4.0;
    /// Shorter sides are round as a whole.
    pub const PILL: f32 = 1e3;
}

/// Size and weight of letters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Letters {
    pub size: f32,
    pub weight: u16,
}

/// The scale of letters: values are large and heavy, their names small.
pub mod letters {
    use super::Letters;

    const fn new(size: f32, weight: u16) -> Letters {
        Letters { size, weight }
    }

    /// The one number a card is there for.
    pub const VALUE: Letters = new(28.0, 600);
    /// Numbers that share a card with others.
    pub const FIGURE: Letters = new(20.0, 600);
    pub const TITLE: Letters = new(16.0, 600);
    pub const BODY: Letters = new(14.0, 400);
    pub const STRONG: Letters = new(14.0, 600);
    pub const TAB: Letters = new(13.0, 400);
    pub const LABEL: Letters = new(12.0, 400);
    /// On the taskbar, where there is no more room.
    pub const TINY: Letters = new(10.0, 400);
    pub const READING: Letters = new(12.0, 600);
}

/// What is measured. Each has one hue that is used for its graph and for nothing else.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Metric {
    Processor,
    Memory,
    Graphics,
    Disk,
    Network,
    Heat,
}

/// How urgent a value is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    #[default]
    Fine,
    Warning,
    Critical,
}

/// How something lies on the wallpaper or in a window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub light: bool,
    /// A panel. It is see-through if something soft is behind it, and solid otherwise.
    pub panel: Colour,
    /// A layer on the panel, and its edge of one pixel.
    pub card: Colour,
    pub edge: Colour,
    /// What a card gets when the pointer is on it.
    pub card_hover: Colour,
    pub edge_hover: Colour,
    /// The part of a track or a ring that is not filled.
    pub track: Colour,
    pub text: Colour,
    pub muted: Colour,
    pub accent: Colour,
    /// On a ground in the accent colour.
    pub on_accent: Colour,
    pub warning: Colour,
    pub critical: Colour,
}

const WHITE: Colour = Colour::hex(0xFF_FF_FF);
const BLACK: Colour = Colour::hex(0x00_00_00);

/// How solid a panel is that has a soft picture behind it.
const GLASS: f32 = 0.78;

/// Where a value becomes a warning, and where it is critical. The network has no such values, and a
/// graphics chip is meant to be busy.
fn limits(metric: Metric) -> Option<(f32, f32)> {
    match metric {
        Metric::Processor | Metric::Memory => Some((85.0, 95.0)),
        Metric::Disk => Some((90.0, 98.0)),
        Metric::Heat => Some((80.0, 90.0)),
        Metric::Graphics | Metric::Network => None,
    }
}

impl Level {
    /// It has to fall some way below a limit again before a warning ends. Otherwise it would flicker.
    pub fn of(metric: Metric, value: f32, before: Self) -> Self {
        const BACK: f32 = 4.0;
        let Some((warning, critical)) = limits(metric) else {
            return Self::Fine;
        };
        let from = |limit: f32, own: Self| if before >= own { limit - BACK } else { limit };
        match value {
            _ if value >= from(critical, Self::Critical) => Self::Critical,
            _ if value >= from(warning, Self::Warning) => Self::Warning,
            _ => Self::Fine,
        }
    }
}

impl Palette {
    /// `clear` is whether what is behind may shine through.
    pub fn new(light: bool, accent: [u8; 3], clear: bool) -> Self {
        let accent = Colour::from(accent);
        let on_accent = if crate::tone::contrast(accent.rgb(), WHITE.rgb()) >= 3.0 { WHITE } else { BLACK };
        // What cannot be seen through gets a touch of the accent instead.
        let ground = |colour: u32| {
            let colour = Colour::hex(colour);
            if clear { colour.at(GLASS) } else { colour.mix(accent, 0.05) }
        };
        if light {
            Self {
                light,
                panel: ground(0xF3_F4_F7),
                card: WHITE.at(0.72),
                edge: BLACK.at(0.08),
                card_hover: WHITE.at(0.95),
                edge_hover: BLACK.at(0.16),
                track: BLACK.at(0.09),
                text: Colour::hex(0x17_1A_21),
                muted: Colour::hex(0x55_5C_69),
                accent,
                on_accent,
                warning: Colour::hex(0xA8_4E_00),
                critical: Colour::hex(0xC4_26_2E),
            }
        } else {
            Self {
                light,
                panel: ground(0x1E_20_26),
                card: WHITE.at(0.055),
                edge: WHITE.at(0.08),
                card_hover: WHITE.at(0.105),
                edge_hover: WHITE.at(0.17),
                track: WHITE.at(0.12),
                text: Colour::hex(0xF5_F6_F8),
                muted: Colour::hex(0xAE_B4_C0),
                accent,
                on_accent,
                warning: Colour::hex(0xFF_9A_3D),
                critical: Colour::hex(0xFF_7E_82),
            }
        }
    }

    /// On the way from one to the other, when the user changes how Windows looks.
    pub fn mix(&self, other: &Self, by: f32) -> Self {
        let mix = |one: Colour, two: Colour| one.mix(two, by);
        Self {
            light: other.light,
            panel: mix(self.panel, other.panel),
            card: mix(self.card, other.card),
            edge: mix(self.edge, other.edge),
            card_hover: mix(self.card_hover, other.card_hover),
            edge_hover: mix(self.edge_hover, other.edge_hover),
            track: mix(self.track, other.track),
            text: mix(self.text, other.text),
            muted: mix(self.muted, other.muted),
            accent: mix(self.accent, other.accent),
            on_accent: mix(self.on_accent, other.on_accent),
            warning: mix(self.warning, other.warning),
            critical: mix(self.critical, other.critical),
        }
    }

    pub fn metric(&self, metric: Metric) -> Colour {
        let (dark, light) = match metric {
            Metric::Processor => (0x4F_A8_FF, 0x1F_6F_E0),
            Metric::Memory => (0xA9_8B_FF, 0x77_4B_E0),
            Metric::Graphics => (0x47_D1_7C, 0x15_85_48),
            Metric::Disk => (0xFF_C1_45, 0xA8_69_00),
            Metric::Network => (0x2F_D3_C5, 0x0B_85_80),
            Metric::Heat => (0xFF_8A_7A, 0xC4_4A_3A),
        };
        Colour::hex(if self.light { light } else { dark })
    }

    /// The colour of a value: as all text, unless it has crossed a threshold.
    pub fn value(&self, level: Level) -> Colour {
        match level {
            Level::Fine => self.text,
            Level::Warning => self.warning,
            Level::Critical => self.critical,
        }
    }

    pub fn graph(&self, metric: Metric, level: Level) -> Colour {
        if level == Level::Fine { self.metric(metric) } else { self.value(level) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tone::contrast;

    const METRICS: [Metric; 6] = [Metric::Processor, Metric::Memory, Metric::Graphics, Metric::Disk, Metric::Network, Metric::Heat];

    #[test]
    fn everything_can_be_read_on_cards_and_panels() {
        for light in [false, true] {
            let palette = Palette::new(light, [0x2F, 0x7D, 0xF6], false);
            let card = palette.card.over(palette.panel);
            for ground in [palette.panel, card, palette.card_hover.over(palette.panel)] {
                let good = |colour: Colour| contrast(colour.rgb(), ground.rgb());
                assert!(good(palette.text) >= 7.0 && good(palette.muted) >= 4.5, "light: {light}");
                assert!(good(palette.warning) >= 4.5 && good(palette.critical) >= 4.5, "light: {light}");
                assert!(METRICS.iter().all(|metric| good(palette.metric(*metric)) >= 3.0), "light: {light}");
            }
        }
    }

    #[test]
    fn what_stands_on_the_accent_can_be_read_whatever_it_is() {
        for accent in [[0; 3], [255; 3], [255, 255, 0], [0, 120, 212], [120, 120, 120]] {
            let palette = Palette::new(false, accent, true);
            assert!(contrast(palette.accent.rgb(), palette.on_accent.rgb()) >= 3.0, "{accent:?}");
        }
    }

    #[test]
    fn colours_turn_around_the_wheel_and_greys_stay_grey() {
        let near = |one: Colour, other: Colour| one.0.iter().zip(other.0).all(|(one, other)| (one - other).abs() < 0.01);
        assert!(near(Colour::hex(0xFF_00_00).turned(120.0), Colour::hex(0x00_FF_00)));
        assert!(near(Colour::hex(0x80_80_80).turned(77.0), Colour::hex(0x80_80_80)));
        assert!(near(Colour::hex(0x33_66_CC).turned(360.0), Colour::hex(0x33_66_CC)));
    }

    #[test]
    fn a_metric_only_changes_its_colour_when_it_is_urgent() {
        let palette = Palette::new(false, [0; 3], true);
        assert_eq!(palette.graph(Metric::Disk, Level::Fine), palette.metric(Metric::Disk));
        assert_eq!(palette.graph(Metric::Disk, Level::Critical), palette.critical);
        assert_eq!(palette.value(Level::Fine), palette.text);
    }

    #[test]
    fn a_warning_does_not_flicker() {
        let mut now = Level::Fine;
        let mut seen = Vec::new();
        for value in [80.0, 86.0, 84.0, 86.0, 82.0, 80.0, 84.0, 96.0, 92.0, 90.0, 10.0] {
            now = Level::of(Metric::Processor, value, now);
            seen.push(now);
        }
        use Level::{Critical, Fine, Warning};
        assert_eq!(seen, [Fine, Warning, Warning, Warning, Warning, Fine, Fine, Critical, Critical, Warning, Fine]);
        assert_eq!(Level::of(Metric::Graphics, 100.0, Fine), Fine, "a busy graphics chip is nothing to worry about");
    }
}
