//! The windows behind the icons and the players in them.
//!
//! These windows are inside of a window of the Explorer, so Windows lets the two wait for each
//! other. That is why nothing here ever waits: a player that is to go is told so, and its windows
//! are cleared away when it says that it has ended.

use crate::plan::{Scene, Spot};
use lite_core::rules::Run;
use lite_core::settings::Playback;
use lite_desktop::behind::Place;
use lite_player::{Player, Target, Tell};
use std::time::{Duration, Instant};
use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

pub(crate) const CLASS: PCWSTR = w!("LiteEngineWallpaper");

struct Wall {
    scene: Scene,
    // Before the windows, so that it is gone when they go.
    player: Player,
    windows: Vec<Pane>,
    /// When its first picture was there.
    since: Option<Instant>,
}

struct Pane(HWND);

impl Drop for Pane {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

#[derive(Default)]
pub(crate) struct Walls {
    walls: Vec<Wall>,
    /// Still to be seen until the new ones are there.
    before: Vec<Wall>,
    /// Told to end.
    leaving: Vec<Wall>,
}

/// What has become of the players since the last time.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct News {
    /// Wallpapers that do not play, and why.
    pub(crate) failed: Vec<(String, String)>,
    /// Look again after this time.
    pub(crate) again: Option<Duration>,
}

unsafe extern "system" fn answer(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        // The picture comes from elsewhere, and clicks belong to the desktop.
        WM_ERASEBKGND => LRESULT(1),
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        _ => DefWindowProcW(window, message, w, l),
    }
}

/// Has to be called once before there are walls.
pub(crate) fn register() -> Result<()> {
    let module = unsafe { GetModuleHandleW(None) }?.into();
    let class = WNDCLASSW { lpfnWndProc: Some(answer), hInstance: module, lpszClassName: CLASS, ..Default::default() };
    if unsafe { RegisterClassW(&class) } == 0 { Err(windows::core::Error::from_thread()) } else { Ok(()) }
}

fn pane(place: &Place, area: &RECT) -> Result<Pane> {
    let look = WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT;
    let module = unsafe { GetModuleHandleW(None) }?.into();
    let window = unsafe { CreateWindowExW(look, CLASS, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(module), None) }?;
    let pane = Pane(window);
    place.put(window.0 as isize, area)?;
    Ok(pane)
}

fn target(pane: &Pane, spot: &Spot) -> Target {
    let size = |area: &RECT| ((area.right - area.left) as u32, (area.bottom - area.top) as u32);
    let within = spot.whole.map(|whole| (size(&whole), (spot.area.left - whole.left, spot.area.top - whole.top)));
    Target { window: pane.0 .0 as isize, size: size(&spot.area), fit: spot.fit, within }
}

impl Wall {
    fn new(scene: Scene, place: &Place, playback: &Playback, fade: Duration, tell: Tell) -> Result<Self> {
        let windows = scene.spots.iter().map(|spot| pane(place, &spot.area)).collect::<Result<Vec<_>>>()?;
        let targets = windows.iter().zip(&scene.spots).map(|(pane, spot)| target(pane, spot)).collect();
        let player = Player::start(scene.file.clone(), targets, playback.clone(), fade, Some(tell))?;
        Ok(Self { scene, player, windows, since: None })
    }

    fn leave(self, to: &mut Vec<Self>) {
        self.player.end();
        to.push(self);
    }
}

impl Walls {
    /// Changes over to `scenes`. What is there already goes on. `others` says that something else is
    /// about to appear as well.
    pub(crate) fn show(&mut self, scenes: Vec<Scene>, others: bool, place: &Place, playback: &Playback, fade: Duration, tell: Tell) -> Result<()> {
        let mut old = std::mem::take(&mut self.walls);
        for scene in scenes {
            if let Some(index) = old.iter().position(|wall| wall.scene.goes_on(&scene)) {
                let mut wall = old.swap_remove(index);
                if wall.scene != scene {
                    let targets = wall.windows.iter().zip(&scene.spots).map(|(pane, spot)| target(pane, spot));
                    wall.player.set_targets(&targets.collect::<Vec<_>>());
                    wall.scene = scene;
                }
                self.walls.push(wall);
            } else {
                self.walls.push(Wall::new(scene, place, playback, fade, tell)?);
            }
        }
        if self.walls.is_empty() && !others {
            // There is nothing to wait for.
            old.append(&mut self.before);
            old.into_iter().for_each(|wall| wall.leave(&mut self.leaving));
        } else {
            self.before.append(&mut old);
        }
        Ok(())
    }

    /// The Explorer is a new one, and all windows are gone with the old one.
    pub(crate) fn lose(&mut self) {
        let all = self.walls.drain(..).chain(self.before.drain(..));
        all.for_each(|wall| wall.leave(&mut self.leaving));
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.walls.is_empty()
    }

    /// Everything new is there and everything old is gone.
    pub(crate) fn is_settled(&self) -> bool {
        self.before.is_empty() && self.walls.iter().all(|wall| wall.since.is_some())
    }

    /// True if one of them can be heard.
    pub(crate) fn run(&self, runs: &[Run], sound: bool) -> bool {
        let mut heard = false;
        for wall in &self.walls {
            let own: Vec<Run> = wall.scene.spots.iter().map(|spot| runs.get(spot.screen).copied().unwrap_or(Run::Rest)).collect();
            // Two videos at once would only be noise: the first one that moves is heard.
            let moves = own.iter().any(|run| matches!(run, Run::Play | Run::Slow));
            wall.player.set_sound(sound && moves && !heard);
            heard |= moves;
            wall.player.run(&own);
        }
        // What fades away does not need to move.
        self.before.iter().for_each(|wall| {
            wall.player.set_sound(false);
            wall.player.run(&vec![Run::Hold; wall.windows.len()]);
        });
        sound && heard
    }

    pub(crate) fn set_playback(&self, playback: &Playback) {
        self.walls.iter().for_each(|wall| wall.player.set_playback(playback));
    }

    /// To be called when a player has told something, and after the time in [`News::again`]. `others`
    /// is false as long as something else is still to appear.
    pub(crate) fn tidy(&mut self, fade: Duration, others: bool) -> News {
        self.leaving.retain(|wall| !wall.player.has_ended());
        let (mut news, now) = (News::default(), Instant::now());
        let mut settled = others;
        for index in (0..self.walls.len()).rev() {
            if let Some(why) = self.walls[index].player.state().failed {
                let wall = self.walls.swap_remove(index);
                news.failed.push((wall.scene.item.clone(), why));
                wall.leave(&mut self.leaving);
            }
        }
        if self.walls.is_empty() && !news.failed.is_empty() {
            // Rather the one from before than nothing.
            std::mem::swap(&mut self.walls, &mut self.before);
        }
        for wall in &mut self.walls {
            if wall.since.is_none() && wall.player.state().shows {
                wall.since = Some(now);
            }
            settled &= wall.since.is_some();
            let left = wall.since.map(|since| (since + fade).saturating_duration_since(now));
            news.again = news.again.max(left.filter(|left| !left.is_zero()));
        }
        if self.before.is_empty() {
            news.again = None;
        } else if settled && news.again.is_none() {
            self.before.drain(..).for_each(|wall| wall.leave(&mut self.leaving));
        }
        if !self.leaving.is_empty() {
            // They have said that they end, but need a moment for it.
            let soon = Duration::from_millis(60);
            news.again = Some(news.again.map_or(soon, |again| again.min(soon)));
        }
        news
    }
}
