//! When a wallpaper runs. One function decides it from what is going on, for every screen and for
//! the sound, so there is only one place where the answer can come from.

use crate::settings::{OnBattery, PauseRules, Playback};

/// What is going on at this moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct World {
    /// Nobody can see the desktop: locked, asleep, or used from another computer.
    pub away: bool,
    pub battery_saver: bool,
    /// File name of the program in front, in lower case.
    pub front: String,
    pub others_make_sound: bool,
    pub screens: Vec<View>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct View {
    /// Windows leave nothing of the desktop to be seen.
    pub covered: bool,
    pub full_screen: bool,
}

/// From the most to the least work.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Run {
    Play,
    /// At half the frame rate.
    Slow,
    /// Stands still, but can go on at once.
    Hold,
    /// Gives its memory back as well.
    Rest,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Decision {
    pub screens: Vec<Run>,
    pub sound: bool,
}

pub fn decide(world: &World, rules: &PauseRules, playback: &Playback) -> Decision {
    let program = !world.front.is_empty() && rules.programs.contains(&world.front);
    let everywhere = match (world.battery_saver, rules.on_battery) {
        _ if world.away => Run::Rest,
        _ if program => Run::Hold,
        (true, OnBattery::Pause) => Run::Hold,
        (true, OnBattery::Slow) => Run::Slow,
        _ => Run::Play,
    };
    let screens: Vec<Run> = world
        .screens
        .iter()
        .map(|view| {
            let hidden = (view.covered && rules.when_covered) || (view.full_screen && rules.in_full_screen);
            if hidden && matches!(everywhere, Run::Play | Run::Slow) { Run::Hold } else { everywhere }
        })
        .collect();
    let quiet = playback.muted
        || playback.volume == 0
        || (playback.quiet_for_others && world.others_make_sound)
        || (playback.quiet_in_full_screen && world.screens.iter().any(|view| view.full_screen));
    let sound = !quiet && screens.iter().any(|run| matches!(run, Run::Play | Run::Slow));
    Decision { screens, sound }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FREE: View = View { covered: false, full_screen: false };
    const COVERED: View = View { covered: true, full_screen: false };
    const FULL: View = View { covered: true, full_screen: true };

    fn world(screens: &[View]) -> World {
        World { screens: screens.to_vec(), ..World::default() }
    }

    fn loud() -> Playback {
        Playback { muted: false, ..Playback::default() }
    }

    #[test]
    fn every_screen_is_judged_for_itself() {
        let decision = decide(&world(&[FREE, COVERED]), &PauseRules::default(), &loud());
        assert_eq!(decision, Decision { screens: vec![Run::Play, Run::Hold], sound: true });
    }

    #[test]
    fn rules_that_are_off_do_nothing() {
        let rules = PauseRules { when_covered: false, in_full_screen: false, on_battery: OnBattery::Play, ..Default::default() };
        let world = World { battery_saver: true, front: "game.exe".into(), ..world(&[COVERED, FULL]) };
        assert_eq!(decide(&world, &rules, &loud()).screens, [Run::Play, Run::Play]);
    }

    #[test]
    fn an_empty_room_wins_over_everything() {
        let rules = PauseRules { programs: vec!["game.exe".into()], ..Default::default() };
        let world = World { away: true, front: "game.exe".into(), battery_saver: true, ..world(&[FREE, FULL]) };
        assert_eq!(decide(&world, &rules, &loud()), Decision { screens: vec![Run::Rest, Run::Rest], sound: false });
    }

    #[test]
    fn programs_and_the_battery_count_on_every_screen() {
        let mut rules = PauseRules { programs: vec!["game.exe".into()], ..Default::default() };
        let mut now = World { front: "game.exe".into(), ..world(&[FREE, FREE]) };
        assert_eq!(decide(&now, &rules, &loud()).screens, [Run::Hold, Run::Hold]);
        (now.front, now.battery_saver) = ("word.exe".into(), true);
        assert_eq!(decide(&now, &rules, &loud()).screens, [Run::Slow, Run::Slow]);
        rules.on_battery = OnBattery::Pause;
        assert_eq!(decide(&now, &rules, &loud()).screens, [Run::Hold, Run::Hold]);
    }

    #[test]
    fn sound_only_comes_from_something_that_moves_and_disturbs_nobody() {
        let sound = |world: &World, playback: &Playback| decide(world, &PauseRules::default(), playback).sound;
        assert!(sound(&world(&[FREE]), &loud()));
        assert!(!sound(&world(&[FREE]), &Playback::default()));
        assert!(!sound(&world(&[COVERED]), &loud()));
        assert!(!sound(&world(&[FREE, FULL]), &loud()));
        assert!(!sound(&World { others_make_sound: true, ..world(&[FREE]) }, &loud()));
        assert!(!sound(&world(&[]), &loud()));
    }
}
