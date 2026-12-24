//! The dock of one screen: its window, and where everything on it is at the moment.

use super::apps::App;
use super::icons::Icon;
use super::paint::{Area, Look, Painter, Scene, Thing, NAME};
use super::space::Space;
use super::Bar;
use crate::surface::Surface;
use super::fit::{cells, fit, Wave, CELL, FOOT, SHELF};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
use windows::Win32::Graphics::Gdi::{AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, GetWindowRect, SetWindowPos, ShowWindow, UpdateLayeredWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_SHOWWINDOW, SW_HIDE, ULW_ALPHA,
};

pub(super) enum What {
    Start,
    Search,
    TaskView,
    App(App),
    Line,
    Bin(App),
}

/// Hopping: while a program starts, or because it wants attention.
#[derive(Clone, Copy)]
pub(super) struct Hop {
    pub(super) since: Instant,
    pub(super) until: Instant,
}

const HOP: f32 = 0.62;

impl Hop {
    /// Height from 0 to 1; `None` once it is over. A hop always comes down first.
    fn height(&self, now: Instant) -> Option<f32> {
        let turns = now.saturating_duration_since(self.since).as_secs_f32() / HOP;
        let last = (self.until.saturating_duration_since(self.since).as_secs_f32() / HOP).ceil();
        (turns < last).then(|| (std::f32::consts::PI * turns.fract()).sin())
    }

    pub(super) fn over(&self, now: Instant) -> bool {
        self.height(now).is_none()
    }

    /// Ends it after the hop it is in.
    pub(super) fn finish(&mut self, now: Instant) {
        self.until = self.until.min(now);
    }
}

pub(super) struct Item {
    pub(super) id: String,
    pub(super) what: What,
    pub(super) icon: Option<Arc<Icon>>,
    /// 0 to 1 while it appears, back to 0 while it goes.
    pub(super) presence: f32,
    pub(super) gone: bool,
    /// How many cells it is away from its place, while others make room.
    pub(super) shift: f32,
    pub(super) hop: Option<Hop>,
    pub(super) alert: bool,
}

impl Item {
    pub(super) fn app(&self) -> Option<&App> {
        match &self.what {
            What::App(app) => Some(app),
            _ => None,
        }
    }

    pub(super) fn name(&self) -> &str {
        match &self.what {
            What::Start => "Start",
            What::Search => "Search",
            What::TaskView => "Task View",
            What::App(app) | What::Bin(app) => &app.name,
            What::Line => "",
        }
    }

    pub(super) fn units(&self) -> f32 {
        if matches!(self.what, What::Line) { 0.42 } else { 1.0 }
    }
}

/// The icon that is being dragged: which, and where the pointer is on the window.
pub(super) struct Dragged {
    pub(super) index: usize,
    pub(super) at: (f32, f32),
}

/// What all docks have in common while a picture is drawn.
pub(super) struct Stage<'a> {
    pub(super) items: &'a [Item],
    pub(super) look: Look,
    pub(super) icons: u16,
    pub(super) zoom: u16,
    pub(super) focus: Option<&'a str>,
    /// The program whose windows are shown; it needs no name then.
    pub(super) panel: Option<&'a str>,
    pub(super) now: Instant,
}

/// Moves `value` towards `target`, faster the further it is away; `true` while it still moves.
pub(super) fn approach(value: &mut f32, target: f32, passed: f32, pace: f32, close: f32) -> bool {
    if *value == target {
        return false;
    }
    *value += (target - *value) * (1.0 - (-passed / pace).exp());
    if (target - *value).abs() < close {
        *value = target;
    }
    true
}

/// How long a dock that hides stays after the pointer has left.
const STAY: Duration = Duration::from_millis(350);

/// Everything is worked out as if the dock stood at the bottom; `Edge` turns it to where it stands.
pub(super) struct Screen {
    pub(super) window: HWND,
    pub(super) bar: Bar,
    pub(super) space: Option<Space>,
    dib: Option<(Surface, (i32, i32))>,
    /// How far the icons have grown, 0 to 1.
    zoom: f32,
    pub(super) inside: bool,
    /// Where the wave is, and where the pointer is.
    pointer: f32,
    pub(super) aim: f32,
    /// How far it has come out of the edge, 0 to 1, and whether it should be out.
    out: f32,
    wanted_out: bool,
    pub(super) leaves: Option<Instant>,
    pub(super) hidden: bool,
    shown: bool,
    pub(super) dirty: bool,
    /// Left top corner on the screen, where the window begins along the edge and how deep it is.
    pub(super) origin: (i32, i32),
    start: i32,
    deep: i32,
    /// What is where on the window.
    pub(super) cells: Vec<Area>,
    pub(super) middles: Vec<f32>,
    pub(super) shelf: Area,
    big: f32,
    /// The item whose name is shown.
    pub(super) hot: Option<usize>,
}

/// Measures that follow from the bar, the settings and the number of programs.
struct Measures {
    icon: f32,
    big: f32,
    /// On the screen.
    centre: f32,
    half: f32,
    lift: f32,
}

impl Screen {
    pub(super) fn new(window: HWND, bar: Bar, space: Option<Space>) -> Self {
        Self {
            window,
            bar,
            space,
            dib: None,
            zoom: 0.0,
            inside: false,
            pointer: 0.0,
            aim: 0.0,
            out: f32::from(u8::from(!bar.hides)),
            wanted_out: !bar.hides,
            leaves: None,
            hidden: false,
            shown: false,
            dirty: true,
            origin: (0, 0),
            start: 0,
            deep: 0,
            cells: Vec::new(),
            middles: Vec::new(),
            shelf: Area::default(),
            big: 0.0,
            hot: None,
        }
    }

    fn measures(&self, stage: &Stage) -> Measures {
        let (bar, scale) = (&self.bar, self.bar.scale);
        let (start, end) = bar.edge.along(&bar.rect);
        let wanted = f32::from(stage.icons) * scale;
        let units: f32 = stage.items.iter().map(|item| item.units() * item.presence).sum();
        let (left, right) = (start as f32 + 8.0 * scale, bar.clock as f32 - 10.0 * scale);
        let grown = if stage.zoom <= 100 { wanted } else { wanted * f32::from(stage.zoom) / 100.0 };
        let (icon, centre) = fit(units, wanted, grown, (start + end) as f32 / 2.0, left, right);
        let big = if stage.zoom <= 100 { icon } else { grown.max(icon) };
        // It floats a little above the edge, or stands in the middle of a taskbar with room for it.
        let (high, air) = (bar.edge.depth(&bar.rect) as f32, 5.0 * scale);
        let lift = (((high - icon * SHELF) / 2.0).floor()).max(air.round());
        let half = units * icon * CELL / 2.0 + icon * (SHELF - 1.0) / 2.0;
        Measures { icon, big, centre, half, lift }
    }

    /// How deep the dock is with the air on both sides of it.
    fn whole(&self, measures: &Measures) -> i32 {
        (measures.icon * SHELF + 2.0 * measures.lift).ceil() as i32
    }

    /// Keeps the strip free that the dock needs besides the taskbar.
    pub(super) fn keep_space(&mut self, stage: &Stage) {
        // While icons come and go, the size is not final.
        if stage.items.is_empty() || stage.items.iter().any(|item| item.presence < 1.0) {
            return;
        }
        let more = self.whole(&self.measures(stage)) - self.bar.edge.depth(&self.bar.rect);
        let (edge, screen, hides) = (self.bar.edge, self.bar.screen, self.bar.hides);
        if let Some(space) = &mut self.space {
            space.hold(edge, screen, if hides { 0 } else { more });
        }
    }

    /// Where a menu begins that opens beside the dock: along the edge, and how far from it.
    pub(super) fn menu_place(&self, stage: &Stage) -> (i32, i32) {
        let measures = self.measures(stage);
        ((measures.centre - measures.half) as i32, self.whole(&measures))
    }

    /// Lets a dock that hides follow its taskbar; `held` while the user is busy with it.
    pub(super) fn follow(&mut self, held: bool, now: Instant) {
        if !self.bar.hides || held || self.bar_is_out() {
            (self.wanted_out, self.leaves) = (true, None);
        } else if self.wanted_out && now >= *self.leaves.get_or_insert(now + STAY) {
            (self.wanted_out, self.leaves) = (false, None);
        }
    }

    fn bar_is_out(&self) -> bool {
        let (mut now, bar) = (Default::default(), &self.bar);
        if unsafe { GetWindowRect(HWND(bar.window as *mut _), &mut now) }.is_err() {
            return true;
        }
        let half = bar.edge.depth(&bar.rect) / 2;
        (now.left - bar.rect.left).abs() < half && (now.top - bar.rect.top).abs() < half
    }

    /// Turns a point of the window to where it would be on a dock at the bottom.
    pub(super) fn back(&self, x: i32, y: i32) -> (i32, i32) {
        self.bar.edge.back((x, y), self.deep)
    }

    /// Moves everything on by `passed` seconds; `true` while something still moves.
    pub(super) fn step(&mut self, passed: f32) -> bool {
        let inside = self.inside && !self.hidden;
        if inside && self.zoom == 0.0 {
            self.pointer = self.aim;
        }
        let mut moving = approach(&mut self.zoom, f32::from(u8::from(inside)), passed, 0.075, 0.004);
        moving |= inside && approach(&mut self.pointer, self.aim, passed, 0.022, 0.2);
        moving |= approach(&mut self.out, f32::from(u8::from(self.wanted_out)), passed, 0.07, 0.004);
        self.dirty |= moving;
        moving
    }

    pub(super) fn draw(&mut self, stage: &Stage, dragged: Option<&Dragged>, painter: &mut Painter) {
        self.dirty = false;
        if self.hidden || (self.out == 0.0 && !self.wanted_out) {
            self.hide();
            return;
        }
        let scale = self.bar.scale;
        let measures = self.measures(stage);
        let Measures { icon, big, centre, half, lift } = measures;
        self.big = big;
        let full = Wave::new(0.0, icon, big, 1.0);
        // In steps, so that a new program does not need a new picture every time.
        let wide = (((half + full.stretch()) * 2.0 + 40.0 * scale) / 128.0).ceil() as i32 * 128;
        let name = if self.bar.edge.upright() { NAME + 16.0 } else { 46.0 };
        let high = (lift + icon * FOOT + big + icon * 0.5 + name * scale).ceil() as i32;
        let start = centre.round() as i32 - wide / 2;
        // The pointer is known on the window, which may just have moved.
        let moved = (self.start - start) as f32;
        if self.shown && moved != 0.0 {
            self.pointer += moved;
            self.aim += moved;
        }
        (self.start, self.deep) = (start, high);
        self.origin = self.bar.edge.corner(&self.bar.screen, start, high);
        let centre = centre - start as f32;

        let widths: Vec<f32> = stage.items.iter().map(|item| item.units() * item.presence * icon * CELL).collect();
        let resting = cells(&widths, centre);
        let (Some(first), Some(last)) = (resting.first(), resting.last()) else {
            self.hide();
            return;
        };
        let wave = Wave::new(self.pointer.clamp(first.0, last.1), icon, big, self.zoom);
        let pad = icon * (SHELF - 1.0) / 2.0;
        let away = (1.0 - self.out) * (lift + icon * SHELF + 4.0 * scale);
        let bottom = high as f32 - lift + away;
        let shelf = Area::new(wave.at(first.0) - pad, bottom - icon * SHELF, wave.at(last.1) + pad, bottom);
        let foot = bottom - icon * FOOT;

        let mut things = Vec::with_capacity(stage.items.len());
        self.cells.clear();
        self.middles.clear();
        for (index, (item, (left, right))) in stage.items.iter().zip(&resting).enumerate() {
            let (left, right) = (wave.at(*left), wave.at(*right));
            let grown = if widths[index] > 0.0 { (right - left) / widths[index] } else { 1.0 };
            let size = icon * grown * item.presence;
            let hop = item.hop.and_then(|hop| hop.height(stage.now)).unwrap_or(0.0);
            // The ends of the shelf belong to the outer icons.
            let from = if index == 0 { shelf.left } else { left };
            let to = if index + 1 == resting.len() { shelf.right } else { right };
            let cell = Area::new(from, shelf.top.min(foot - size), to, high as f32);
            self.cells.push(cell);
            self.middles.push((left + right) / 2.0);
            let mut thing = Thing {
                icon: item.icon.clone(),
                centre: (left + right) / 2.0 + item.shift * icon * CELL,
                bottom: foot - hop * icon * 0.5,
                size,
                alpha: item.presence,
                dots: item.app().map_or(0, |app| app.windows.len().min(3)),
                active: stage.focus.is_some_and(|focus| item.app().is_some_and(|app| app.id == focus)),
                alert: item.alert,
                badge: item.app().and_then(|app| app.badge.clone()),
                cell,
            };
            if let Some(dragged) = dragged.filter(|dragged| dragged.index == index) {
                thing.centre = dragged.at.0;
                thing.size = icon.max(size);
                thing.bottom = (dragged.at.1 + thing.size / 2.0).min(foot);
                thing.alpha = 0.92;
                thing.dots = 0;
            }
            things.push(thing);
        }
        // The dragged one lies over the others.
        if let Some(dragged) = dragged.filter(|dragged| dragged.index < things.len()) {
            let thing = things.remove(dragged.index);
            things.push(thing);
        }
        let bubble = match dragged {
            Some(dragged) => (self.pulled_out(dragged.at.1) && stage.items[dragged.index].app().is_some_and(|app| app.kept))
                .then(|| ("Remove".to_string(), dragged.at.0, dragged.at.1 - icon * 0.62, 1.0)),
            None => self.hot.filter(|index| *index < self.cells.len()).and_then(|index| {
                let (item, cell) = (&stage.items[index], self.cells[index]);
                let open = stage.panel.is_some_and(|panel| item.app().is_some_and(|app| app.id == panel));
                let hidden = item.name().is_empty() || open || self.zoom < 0.05;
                let middle = self.middles[index];
                // A hopping icon takes its name along.
                let hop = things.get(index).map_or(0.0, |thing: &Thing| foot - thing.bottom);
                let top = (cell.top - hop).min(shelf.top);
                (!hidden).then(|| (item.name().to_string(), middle, top - 8.0 * scale, self.zoom))
            }),
        };
        self.shelf = shelf;
        let radius = icon * SHELF * 0.36;
        let (edge, deep) = (self.bar.edge, high as f32);
        let scene = Scene { edge, deep, shelf, radius, scale, rest: icon, look: stage.look, things, bubble };
        self.present(edge.window((wide, high)), &scene, painter);
    }

    fn present(&mut self, size: (i32, i32), scene: &Scene, painter: &mut Painter) {
        if self.dib.as_ref().is_none_or(|(_, known)| *known != size) {
            self.dib = Surface::new(size.0, size.1).map(|dib| (dib, size));
        }
        let Some((dib, _)) = &self.dib else {
            return;
        };
        // After lost graphics the second try starts afresh.
        if !painter.dock(dib, size, scene) && !painter.dock(dib, size, scene) {
            return;
        }
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
            ..Default::default()
        };
        unsafe {
            let _ = UpdateLayeredWindow(
                self.window,
                None,
                Some(&POINT { x: self.origin.0, y: self.origin.1 }),
                Some(&SIZE { cx: size.0, cy: size.1 }),
                Some(dib.dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
        if !self.shown {
            self.raise();
            self.shown = true;
        }
    }

    pub(super) fn raise(&self) {
        let flags = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW;
        unsafe {
            let _ = SetWindowPos(self.window, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
        }
    }

    fn hide(&mut self) {
        if std::mem::take(&mut self.shown) {
            unsafe {
                let _ = ShowWindow(self.window, SW_HIDE);
            }
        }
        (self.zoom, self.inside, self.hot) = (0.0, false, None);
        self.cells.clear();
    }

    /// Which item is at a point of the window.
    pub(super) fn hit(&self, x: f32, y: f32) -> Option<usize> {
        self.cells.iter().position(|cell| cell.holds(x, y))
    }

    /// Far enough above the dock to drop something out of it.
    pub(super) fn pulled_out(&self, y: f32) -> bool {
        y < self.shelf.top - (self.shelf.bottom - self.shelf.top) * 0.55
    }

    /// How far grown icons reach from the edge of the screen.
    pub(super) fn reach(&self) -> i32 {
        self.deep - (self.shelf.bottom - self.big * (1.0 + FOOT)) as i32
    }

    pub(super) fn depth(&self) -> i32 {
        self.deep
    }

    /// A place along the window as one along the edge of the screen.
    pub(super) fn along(&self, x: i32) -> i32 {
        self.start + x
    }

    /// Where the middle of an item is along the edge of the screen.
    pub(super) fn middle_of(&self, index: usize) -> Option<i32> {
        Some(self.start + *self.middles.get(index)? as i32)
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.window);
        }
    }
}

pub(super) fn starting(now: Instant) -> Hop {
    Hop { since: now, until: now + Duration::from_secs(8) }
}

pub(super) fn attention(now: Instant) -> Hop {
    Hop { since: now, until: now + Duration::from_secs_f32(HOP * 3.0 - 0.01) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hop_ends_on_the_ground() {
        let now = Instant::now();
        let after = |seconds: f32| now + Duration::from_secs_f32(seconds);
        let mut hop = starting(now);
        assert!(hop.height(after(HOP / 2.0)).unwrap() > 0.99);
        assert!(hop.height(after(HOP * 5.0)).unwrap() < 0.01);
        // The window is there in the middle of the second hop, which is still finished.
        hop.finish(after(HOP * 1.4));
        assert!(hop.height(after(HOP * 1.9)).is_some());
        assert!(hop.height(after(HOP * 2.01)).is_none());
        assert!(attention(now).height(after(HOP * 2.5)).unwrap() > 0.99);
        assert!(attention(now).height(after(HOP * 3.01)).is_none());
    }

    #[test]
    fn values_arrive_and_then_rest() {
        let mut value = 0.0;
        let mut steps = 0;
        while approach(&mut value, 1.0, 0.016, 0.075, 0.004) {
            steps += 1;
            assert!(value <= 1.0 && steps < 60);
        }
        assert!(value == 1.0 && steps > 10);
    }
}
