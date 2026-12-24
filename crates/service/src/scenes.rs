//! What the program for scenes and web pages is to do. Only thinking, no windows.

use crate::plan::Scene;
use lite_core::library::Kind;
use lite_core::rules::Run;
use lite_core::settings::{Fit, Playback, Scenes};
use lite_desktop::screens::Screen;
use lite_scenes::engine::{Output, Plan};
use std::path::{Path, PathBuf};

/// If the user wants no other limit.
const USUAL: u16 = 60;

pub(crate) struct About<'a> {
    pub(crate) screens: &'a [Screen],
    pub(crate) runs: &'a [Run],
    pub(crate) playback: &'a Playback,
    pub(crate) wishes: &'a Scenes,
    /// Nothing else plays that is to be heard.
    pub(crate) sound: bool,
    pub(crate) assets: Option<PathBuf>,
    pub(crate) desktop: isize,
}

pub(crate) fn plan(scenes: &[Scene], about: About) -> Plan {
    let play = about.playback;
    let mut heard = !about.sound;
    let mut outputs = Vec::new();
    for (scene, spot) in scenes.iter().flat_map(|scene| scene.spots.iter().map(move |spot| (scene, spot))) {
        let Some(screen) = about.screens.get(spot.screen) else {
            continue;
        };
        let run = about.runs.get(spot.screen).copied().unwrap_or(Run::Rest);
        let paused = run >= Run::Hold;
        let limit = if play.frame_limit == 0 { USUAL } else { play.frame_limit };
        outputs.push(Output {
            name: screen.output.clone(),
            folder: scene.file.parent().unwrap_or(Path::new("")).to_owned(),
            paused,
            muted: heard || paused,
            volume: play.volume,
            speed: play.speed,
            fps: if run == Run::Slow { limit.div_ceil(2) } else { limit },
            fit: match spot.fit {
                Fit::Fill => "cover",
                Fit::Whole => "fit",
                Fit::Stretch => "stretch",
                Fit::Middle => "center",
            },
            values: scene.values.clone(),
        });
        heard |= !paused;
    }
    let needs_assets = scenes.iter().any(|scene| scene.kind == Kind::Scene);
    Plan { outputs, needs_assets, assets: about.assets, interactive: about.wishes.interactive, hears: about.wishes.hears, desktop: about.desktop }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::Spot;
    use std::collections::BTreeMap;
    use windows::Win32::Foundation::RECT;

    #[test]
    fn only_the_first_one_that_moves_is_heard() {
        let area = RECT::default();
        let screen = |output: &str| Screen { name: output.into(), title: output.into(), handle: 0, output: output.into(), area, work: area, main: false, scale: 1.0 };
        let scene = |screen| Scene {
            item: "w1".into(),
            kind: Kind::Scene,
            file: PathBuf::from(r"C:\w\1\project.json"),
            spots: vec![Spot { screen, area, fit: Fit::Whole, whole: None }],
            values: BTreeMap::new(),
        };
        let (playback, wishes) = (Playback { muted: false, ..Playback::default() }, Scenes::default());
        let about = |runs| About { screens: &[screen("A"), screen("B"), screen("C")], runs, playback: &playback, wishes: &wishes, sound: true, assets: None, desktop: 1 }.into_plan(&[scene(0), scene(1), scene(2)]);
        let made = about(&[Run::Hold, Run::Slow, Run::Play]);
        let seen: Vec<_> = made.outputs.iter().map(|output| (output.name.as_str(), output.paused, output.muted, output.fps)).collect();
        assert_eq!(seen, [("A", true, true, 60), ("B", false, false, 30), ("C", false, true, 60)]);
        assert_eq!((made.outputs[0].fit, made.outputs[0].folder.as_path()), ("fit", Path::new(r"C:\w\1")));
    }

    impl About<'_> {
        fn into_plan(self, scenes: &[Scene]) -> Plan {
            plan(scenes, self)
        }
    }
}
