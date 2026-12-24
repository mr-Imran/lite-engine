//! Everything the user can choose, as it is kept in `settings.json`.

use crate::store::Sections;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Declares a group of settings: missing values are filled in, so older files stay readable.
macro_rules! group {
    ($(#[$about:meta])* $name:ident { $($(#[$note:meta])* $field:ident: $kind:ty = $value:expr),* $(,)? }) => {
        $(#[$about])*
        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
        #[serde(default)]
        pub struct $name { $($(#[$note])* pub $field: $kind),* }

        impl Default for $name {
            fn default() -> Self {
                Self { $($field: $value),* }
            }
        }
    };
}

/// Declares a choice; the first one is used if nothing else is said.
macro_rules! choice {
    ($(#[$about:meta])* $name:ident { $first:ident $(, $other:ident)* $(,)? }) => {
        $(#[$about])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "kebab-case")]
        pub enum $name { #[default] $first $(, $other)* }
    };
}

choice!(Theme { System, Light, Dark, Black });
choice!(
    /// How the wallpaper is spread over several screens.
    Spread { Each, Same, Across }
);
choice!(Fit { Fill, Whole, Stretch, Middle });
choice!(OnBattery { Slow, Pause, Play });
choice!(Order { InTurn, Shuffled });
choice!(
    /// Where Start and the programs stand on the taskbar.
    Arrangement { Left, Programs, Centre, Dock }
);
choice!(BarStyle { Usual, Clear, Blur, Glass, Solid });
choice!(
    /// The taskbar as one piece from edge to edge, with round ends, or in pieces.
    BarShape { Whole, Rounded, Islands }
);
choice!(Tint { Theme, Accent, Own });
choice!(WidgetKind {
    Clock,
    AuroraClock,
    OrbitClock,
    StarClock,
    Calendar,
    Sky,
    Day,
    Liquid,
    Rings,
    Pulse,
    Network,
    Spectrum,
    Playing,
    Note,
});
choice!(
    /// What is behind a widget.
    Card { Glass, Dark, Light, Nothing }
);

group!(Look {
    theme: Theme = Theme::System,
    /// Red, green and blue; `None` follows Windows.
    accent: Option<[u8; 3]> = None,
});

group!(
    /// What one screen shows.
    Shown {
        item: Option<String> = None,
        fit: Fit = Fit::Fill,
    }
);

group!(Wallpaper {
    running: bool = false,
    spread: Spread = Spread::Each,
    /// By the lasting name of the screen. The empty name stands for every other screen.
    screens: BTreeMap<String, Shown> = BTreeMap::new(),
});

group!(
    /// In percent of the original, so 100 changes nothing.
    Picture {
        brightness: u16 = 100,
        contrast: u16 = 100,
        saturation: u16 = 100,
        /// In degrees.
        hue: i16 = 0,
    }
);

group!(Playback {
    speed: u16 = 100,
    /// Frames per second at most; 0 is what the video has.
    frame_limit: u16 = 0,
    picture: Picture = Picture::default(),
    muted: bool = true,
    volume: u8 = 50,
    quiet_for_others: bool = true,
    quiet_in_full_screen: bool = true,
});

group!(PauseRules {
    when_covered: bool = true,
    in_full_screen: bool = true,
    on_battery: OnBattery = OnBattery::Slow,
    /// Names of programs, such as `game.exe`, that pause everything while they are in front.
    programs: Vec<String> = Vec::new(),
});

group!(Rotation {
    active: bool = false,
    items: Vec<String> = Vec::new(),
    order: Order = Order::InTurn,
    /// Minutes until the next wallpaper; 0 never changes by time.
    every: u32 = 30,
    at_sign_in: bool = false,
});

group!(
    /// One wallpaper for the day and one for the night. Times are minutes since midnight.
    DayNight {
        active: bool = false,
        day: Option<String> = None,
        night: Option<String> = None,
        day_begins: u16 = 7 * 60,
        night_begins: u16 = 19 * 60,
    }
);

group!(Taskbar {
    active: bool = false,
    arrangement: Arrangement = Arrangement::Left,
    style: BarStyle = BarStyle::Usual,
    shape: BarShape = BarShape::Whole,
    tint: Tint = Tint::Theme,
    colour: [u8; 3] = [32, 80, 160],
    /// How much of the colour there is, in percent.
    strength: u8 = 55,
    /// Around the pieces, in pixels at 100 % scaling.
    gap: u8 = 3,
    roundness: u8 = 14,
    fill_when_maximised: bool = false,
    /// Size of the icons in the dock, and of the one under the pointer in percent of that.
    icons: u16 = 40,
    zoom: u16 = 170,
});

group!(
    /// For wallpapers that were made with Wallpaper Engine.
    Scenes {
        /// They may follow the pointer.
        interactive: bool = true,
        /// They may move to what can be heard. That means to listen all the time, so it costs a little.
        hears: bool = false,
    }
);

group!(Widget {
    kind: WidgetKind = WidgetKind::Clock,
    /// The lasting name of its screen. If that is not there, it is on the main one.
    screen: String = String::new(),
    /// Where its middle is, from 0 to 1 of the screen without the taskbar. So it is still in its place
    /// if the screen has another size one day.
    x: f32 = 0.5,
    y: f32 = 0.3,
    /// In percent.
    size: u16 = 100,
    card: Card = Card::Glass,
    /// How solid the card is, in percent.
    solid: u8 = 100,
    /// `None` is what suits this kind.
    colour: Option<[u8; 3]> = None,
    twelve_hours: bool = false,
    /// What a note says.
    text: String = String::new(),
});

group!(Widgets {
    active: bool = false,
    /// Without it they stand still, and need next to nothing.
    moving: bool = true,
    items: Vec<Widget> = Vec::new(),
});

impl Wallpaper {
    /// What a screen shows, which may be what is meant for every screen.
    pub fn on(&self, screen: &str) -> Shown {
        let own = if self.spread == Spread::Each { self.screens.get(screen) } else { None };
        own.or_else(|| self.screens.get("")).cloned().unwrap_or_default()
    }
}

impl DayNight {
    pub fn is_day(&self, minute: u16) -> bool {
        if self.day_begins <= self.night_begins {
            (self.day_begins..self.night_begins).contains(&minute)
        } else {
            !(self.night_begins..self.day_begins).contains(&minute)
        }
    }

    /// The wallpaper for this time, if one was chosen.
    pub fn item(&self, minute: u16) -> Option<&str> {
        let item = if self.is_day(minute) { &self.day } else { &self.night };
        item.as_deref().filter(|_| self.active)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Updates {
    /// Asks GitHub once a day, when the window is opened.
    pub look: bool,
}

impl Default for Updates {
    fn default() -> Self {
        Self { look: true }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    pub look: Look,
    pub wallpaper: Wallpaper,
    pub playback: Playback,
    pub pause: PauseRules,
    pub rotation: Rotation,
    pub day_night: DayNight,
    pub taskbar: Taskbar,
    pub scenes: Scenes,
    pub widgets: Widgets,
    pub updates: Updates,
}

impl Settings {
    /// Reads every group for itself: one that cannot be understood falls back to its defaults and
    /// leaves the others alone. The names of such groups are in `Sections::lost`.
    pub fn read(from: &mut Sections) -> Self {
        let mut settings = Self {
            look: from.take("look"),
            wallpaper: from.take("wallpaper"),
            playback: from.take("playback"),
            pause: from.take("pause"),
            rotation: from.take("rotation"),
            day_night: from.take("day-night"),
            taskbar: from.take("taskbar"),
            scenes: from.take("scenes"),
            widgets: from.take("widgets"),
            updates: from.take("updates"),
        };
        settings.tidy();
        settings
    }

    pub fn write(&self, to: &mut Sections) {
        to.put("look", &self.look);
        to.put("wallpaper", &self.wallpaper);
        to.put("playback", &self.playback);
        to.put("pause", &self.pause);
        to.put("rotation", &self.rotation);
        to.put("day-night", &self.day_night);
        to.put("taskbar", &self.taskbar);
        to.put("scenes", &self.scenes);
        to.put("widgets", &self.widgets);
        to.put("updates", &self.updates);
    }

    /// Brings values that were edited by hand back into their range.
    pub fn tidy(&mut self) {
        let bar = &mut self.taskbar;
        bar.strength = bar.strength.min(100);
        bar.gap = bar.gap.min(5);
        bar.roundness = bar.roundness.min(20);
        bar.icons = bar.icons.clamp(24, 64);
        bar.zoom = bar.zoom.clamp(100, 220);
        for widget in &mut self.widgets.items {
            let place = |value: f32| if value.is_finite() { value.clamp(0.0, 1.0) } else { 0.5 };
            (widget.x, widget.y) = (place(widget.x), place(widget.y));
            widget.size = widget.size.clamp(50, 250);
            widget.solid = widget.solid.min(100);
        }
        let play = &mut self.playback;
        play.speed = play.speed.clamp(10, 400);
        play.volume = play.volume.min(100);
        if play.frame_limit != 0 {
            play.frame_limit = play.frame_limit.clamp(5, 240);
        }
        let picture = &mut play.picture;
        for value in [&mut picture.brightness, &mut picture.contrast, &mut picture.saturation] {
            *value = (*value).min(200);
        }
        picture.hue = picture.hue.clamp(-180, 180);
        self.day_night.day_begins %= 24 * 60;
        self.day_night.night_begins %= 24 * 60;
        let programs = &mut self.pause.programs;
        for name in programs.iter_mut() {
            *name = program_name(name);
        }
        programs.retain(|name| !name.is_empty());
        programs.sort();
        programs.dedup();
    }
}

/// `C:\Games\Game.exe`, `Game` and `game.exe` all mean the same program.
pub fn program_name(typed: &str) -> String {
    let name = typed.rsplit(['\\', '/']).next().unwrap_or_default().trim().trim_matches('"').to_lowercase();
    if name.is_empty() || name.ends_with(".exe") { name } else { name + ".exe" }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> (Settings, Vec<String>) {
        let mut sections = Sections::parse(text).unwrap();
        (Settings::read(&mut sections), sections.lost)
    }

    #[test]
    fn everything_survives_a_round_trip() {
        let mut settings = Settings::default();
        settings.look.accent = Some([10, 20, 30]);
        settings.wallpaper.screens.insert("one".into(), Shown { item: Some("a".into()), fit: Fit::Whole });
        settings.playback.speed = 150;
        settings.pause.programs = vec!["game.exe".into()];
        settings.rotation = Rotation { active: true, items: vec!["a".into()], order: Order::Shuffled, every: 0, at_sign_in: true };
        let mut sections = Sections::default();
        settings.write(&mut sections);
        assert_eq!(read(&sections.text()), (settings, vec![]));
    }

    #[test]
    fn one_bad_group_does_not_cost_the_others() {
        let (settings, lost) = read(r#"{"look":{"theme":"purple"},"playback":{"volume":80},"pause":7}"#);
        assert_eq!(lost, ["look", "pause"]);
        assert_eq!((settings.look, settings.playback.volume), (Look::default(), 80));
    }

    #[test]
    fn missing_and_unknown_values_are_fine() {
        let (settings, lost) = read(r#"{"playback":{"speed":50,"from-the-future":1}}"#);
        assert!(lost.is_empty() && settings.playback.speed == 50 && settings.playback.muted);
    }

    #[test]
    fn values_come_back_into_their_range() {
        let (settings, _) = read(
            r#"{"playback":{"speed":9999,"frame_limit":1,"volume":250},"pause":{"programs":["C:\\G\\Game.EXE","game"," ",""]}}"#,
        );
        let play = &settings.playback;
        assert_eq!((play.speed, play.frame_limit, play.volume), (400, 5, 100));
        assert_eq!(settings.pause.programs, ["game.exe"]);
    }

    #[test]
    fn a_screen_without_a_choice_shows_the_common_one() {
        let shown = |item: &str| Shown { item: Some(item.into()), ..Default::default() };
        let mut wallpaper = Wallpaper::default();
        wallpaper.screens.insert(String::new(), shown("common"));
        wallpaper.screens.insert("left".into(), shown("own"));
        assert_eq!((wallpaper.on("left"), wallpaper.on("right")), (shown("own"), shown("common")));
        wallpaper.spread = Spread::Same;
        assert_eq!(wallpaper.on("left"), shown("common"));
    }

    #[test]
    fn the_night_may_go_past_midnight_and_so_may_the_day() {
        let mut both = DayNight { active: true, day: Some("d".into()), night: Some("n".into()), ..Default::default() };
        assert_eq!([0, 420, 1139, 1140].map(|minute| both.item(minute)), [Some("n"), Some("d"), Some("d"), Some("n")]);
        (both.day_begins, both.night_begins) = (20 * 60, 4 * 60);
        assert_eq!([0, 240, 1199, 1200].map(|minute| both.is_day(minute)), [true, false, false, true]);
        both.active = false;
        assert_eq!(both.item(0), None);
    }
}
