//! Which file plays on which screens. Only thinking, no windows.

use lite_core::library::{Item, Kind, Library};
use lite_core::settings::{Fit, Settings, Shown, Spread};
use lite_desktop::screens::Screen;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;
use windows::Win32::Foundation::RECT;

/// One wallpaper with all the places it is shown at. It is decoded once, however many there are.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Scene {
    pub(crate) item: String,
    pub(crate) kind: Kind,
    pub(crate) file: PathBuf,
    pub(crate) spots: Vec<Spot>,
    /// What the user has changed about a scene.
    pub(crate) values: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Spot {
    /// Which of the screens.
    pub(crate) screen: usize,
    pub(crate) area: RECT,
    pub(crate) fit: Fit,
    /// The area of all screens together, if the picture goes across them.
    pub(crate) whole: Option<RECT>,
}

impl Scene {
    /// Whether what is running now can go on, if at most the fit is another one.
    pub(crate) fn goes_on(&self, next: &Self) -> bool {
        let places = |scene: &Self| -> Vec<(RECT, Option<RECT>)> {
            scene.spots.iter().map(|spot| (spot.area, spot.whole)).collect()
        };
        self.file == next.file && places(self) == places(next)
    }
}

/// `instead` is shown on every screen in place of what was chosen for it: the turn of the rotation,
/// or the wallpaper for this time of the day.
pub(crate) fn plan(settings: &Settings, library: &Library, screens: &[Screen], instead: Option<&str>) -> Vec<Scene> {
    let wallpaper = &settings.wallpaper;
    if !wallpaper.running {
        return Vec::new();
    }
    let instead = instead.filter(|id| library.find(id).is_some());
    let across = wallpaper.spread == Spread::Across && screens.len() > 1;
    let whole = screens.iter().map(|screen| screen.area).reduce(around).filter(|_| across);
    let mut scenes: Vec<Scene> = Vec::new();
    for (index, screen) in screens.iter().enumerate() {
        let Shown { item, fit } = wallpaper.on(&screen.name);
        let item = instead.map(str::to_owned).or(item);
        let Some(item) = item.and_then(|id| library.find(&id)) else {
            continue;
        };
        let spot = Spot { screen: index, area: screen.area, fit, whole };
        match scenes.iter_mut().find(|scene| scene.item == item.id && shares(item)) {
            Some(scene) => scene.spots.push(spot),
            None => scenes.push(Scene {
                item: item.id.clone(),
                kind: item.kind,
                file: item.plays().to_owned(),
                spots: vec![spot],
                values: item.values.clone(),
            }),
        }
    }
    scenes
}

/// Scenes and web pages are drawn for one screen each.
fn shares(item: &Item) -> bool {
    !item.kind.needs_engine()
}

fn around(one: RECT, other: RECT) -> RECT {
    RECT {
        left: one.left.min(other.left),
        top: one.top.min(other.top),
        right: one.right.max(other.right),
        bottom: one.bottom.max(other.bottom),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn screen(name: &str, left: i32, top: i32) -> Screen {
        let area = RECT { left, top, right: left + 100, bottom: top + 50 };
        Screen { name: name.into(), title: name.into(), handle: 0, output: name.into(), area, work: area, main: left == 0, scale: 1.0 }
    }

    fn start(spread: Spread) -> (Settings, Library, Vec<Screen>) {
        let mut library = Library::default();
        for file in ["one.mp4", "two.gif"] {
            library.add(Path::new(file), None).unwrap();
        }
        library.put(Item::new("Three", Kind::Scene, Path::new("3/project.json")));
        let mut settings = Settings::default();
        settings.wallpaper.running = true;
        settings.wallpaper.spread = spread;
        choose(&mut settings, "", "w1");
        (settings, library, vec![screen("a", 0, 0), screen("b", 100, -20)])
    }

    fn choose(settings: &mut Settings, screen: &str, item: &str) {
        settings.wallpaper.screens.insert(screen.into(), Shown { item: Some(item.into()), fit: Fit::Fill });
    }

    fn seen(scenes: &[Scene]) -> Vec<(&str, Vec<usize>)> {
        scenes.iter().map(|scene| (scene.item.as_str(), scene.spots.iter().map(|spot| spot.screen).collect())).collect()
    }

    #[test]
    fn the_same_video_is_only_played_once() {
        let (mut settings, library, screens) = start(Spread::Each);
        assert_eq!(seen(&plan(&settings, &library, &screens, None)), [("w1", vec![0, 1])]);
        choose(&mut settings, "b", "w2");
        assert_eq!(seen(&plan(&settings, &library, &screens, None)), [("w1", vec![0]), ("w2", vec![1])]);
        assert_eq!(seen(&plan(&settings, &library, &screens, Some("w2"))), [("w2", vec![0, 1])]);
    }

    #[test]
    fn engine_wallpapers_get_a_scene_for_each_screen() {
        let (mut settings, library, screens) = start(Spread::Same);
        choose(&mut settings, "", "w3");
        assert_eq!(seen(&plan(&settings, &library, &screens, None)), [("w3", vec![0]), ("w3", vec![1])]);
    }

    #[test]
    fn one_picture_across_knows_about_all_screens() {
        let (settings, library, screens) = start(Spread::Across);
        let scenes = plan(&settings, &library, &screens, None);
        let whole = Some(RECT { left: 0, top: -20, right: 200, bottom: 50 });
        assert!(scenes[0].spots.iter().all(|spot| spot.whole == whole));
        assert_eq!(plan(&settings, &library, &screens[..1], None)[0].spots[0].whole, None);
    }

    #[test]
    fn nothing_is_shown_for_what_is_gone_or_off() {
        let (mut settings, library, screens) = start(Spread::Each);
        choose(&mut settings, "a", "w9");
        assert_eq!(seen(&plan(&settings, &library, &screens, Some("w8"))), [("w1", vec![1])]);
        settings.wallpaper.running = false;
        assert!(plan(&settings, &library, &screens, None).is_empty());
    }

    #[test]
    fn another_fit_does_not_start_the_video_again() {
        let (mut settings, library, screens) = start(Spread::Same);
        let before = plan(&settings, &library, &screens, None);
        settings.wallpaper.screens.get_mut("").unwrap().fit = Fit::Whole;
        let after = plan(&settings, &library, &screens, None);
        assert!(before != after && before[0].goes_on(&after[0]));
        assert!(!before[0].goes_on(&plan(&settings, &library, &screens, Some("w2"))[0]));
    }
}
