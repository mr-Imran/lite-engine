//! Clocks, meters and more for the desktop: a small copy of the screen to put them in their place,
//! and all kinds to choose from.

use super::row;
use crate::app::Shared;
use crate::area::{Area, Tiles};
use crate::colours::{Colour, ACCENTS};
use crate::paint::{Font, Side};
use crate::ui::{icon, id, Cursor, Key, Kind as Look, Role, Ui};
use crate::window::clipboard;
use lite_core::rules::Run;
use lite_core::settings::{Card, Widget, WidgetKind};
use lite_desktop::screens::Screen;
use lite_widgets::{name, size, uses_text, Now, Pose, KINDS};
use std::time::Instant;

const SIDE: f32 = 320.0;
/// How near to a line something has to be to be drawn to it, on the map.
const PULL: f32 = 5.0;
/// At most so many; every one is a window.
const MOST: usize = 24;
const CARDS: [(Card, &str); 4] = [(Card::Glass, "Glass"), (Card::Dark, "Dark"), (Card::Light, "Light"), (Card::Nothing, "None")];

pub struct WidgetsPage {
    chosen: Option<usize>,
    /// Which screen the map shows.
    screen: usize,
    /// What is being pulled, and where in it the mouse has taken it.
    pull: Option<(usize, f32, f32)>,
    began: Instant,
    /// Everything stands still until the mouse is on it, so an open window costs nothing.
    run: f64,
}

impl Default for WidgetsPage {
    fn default() -> Self {
        Self { chosen: None, screen: 0, pull: None, began: Instant::now(), run: 0.0 }
    }
}

/// Where a widget is on the map.
fn on_map(widget: &Widget, screen: &Screen, map: &Area) -> Area {
    let area = Pose::new(widget, &screen.work, screen.scale, Run::Play).area;
    let one = map.w / (screen.area.right - screen.area.left).max(1) as f32;
    let (x, y) = ((area.left - screen.area.left) as f32, (area.top - screen.area.top) as f32);
    Area::new(map.x + x * one, map.y + y * one, (area.right - area.left) as f32 * one, (area.bottom - area.top) as f32 * one)
}

fn meet(one: &Area, other: &Area) -> bool {
    one.x < other.right() && other.x < one.right() && one.y < other.bottom() && other.y < one.bottom()
}

/// The widgets on one screen, by their number. The main screen also has those whose screen is gone.
fn those_on(items: &[Widget], screens: &[Screen], screen: usize) -> Vec<usize> {
    let main = screens.iter().position(|screen| screen.main).unwrap_or(0);
    let place = |widget: &Widget| screens.iter().position(|screen| screen.name == widget.screen).unwrap_or(main);
    (0..items.len()).filter(|index| place(&items[*index]) == screen).collect()
}

/// The first place on a screen where nothing else is.
fn free_place(items: &[Widget], new: &Widget, screens: &[Screen], at: usize) -> (f32, f32) {
    let screen = &screens[at];
    let map = Area::new(0.0, 0.0, 1000.0, 1000.0);
    let taken: Vec<Area> = those_on(items, screens, at).into_iter().map(|index| on_map(&items[index], screen, &map)).collect();
    let places = [0.12, 0.36, 0.62, 0.86].into_iter().flat_map(|y| [0.86, 0.5, 0.14, 0.68, 0.32].map(|x| (x, y)));
    places
        .into_iter()
        .find(|(x, y)| {
            let place = on_map(&Widget { x: *x, y: *y, ..new.clone() }, screen, &map).inside(-6.0);
            !taken.iter().any(|taken| meet(taken, &place))
        })
        .unwrap_or((0.5, 0.5))
}

impl WidgetsPage {
    pub fn draw(&mut self, ui: &mut Ui, area: Area, shared: &mut Shared) {
        let mut rest = area;
        let side = rest.cut_right(SIDE);
        self.screen = self.screen.min(shared.model.screens.len().saturating_sub(1));
        self.chosen = self.chosen.filter(|chosen| *chosen < shared.model.settings.widgets.items.len());
        let over = ui.input.mouse.is_some_and(|mouse| rest.has(mouse)) && !ui.blocked;
        if over {
            self.run = self.began.elapsed().as_secs_f64();
        }
        let now = Now::sample(self.run);
        ui.scroll(id("widgets"), &rest, |ui, content| {
            let mut place = content.within(20.0, 0.0);
            let top = place.y;
            place.cut_top(14.0);
            self.head(ui, place.cut_top(36.0), shared);
            place.cut_top(12.0);
            self.map(ui, &mut place, area.h * 0.50, shared, &now);
            place.cut_top(16.0);
            self.kinds(ui, &mut place, shared, &now);
            place.y - top + 24.0
        });
        self.side(ui, side, shared);
        // They move for as long as somebody has the mouse there.
        ui.again |= over;
    }

    fn head(&mut self, ui: &mut Ui, mut area: Area, shared: &mut Shared) {
        let c = *ui.colours;
        let widgets = &mut shared.model.settings.widgets;
        let mut on = |ui: &mut Ui, name: &str, value: &mut bool| {
            ui.switch(id("widgets").of(name), &area.cut_left(46.0).middle(46.0, 28.0), name, value);
            area.cut_left(8.0);
            let wide = ui.paint.measure(name, &Font::TEXT, 1e4).0 + 2.0;
            ui.text(name, Font::TEXT, &area.cut_left(wide), c.text);
            area.cut_left(24.0);
        };
        on(ui, "On the desktop", &mut widgets.active);
        on(ui, "Moving", &mut widgets.moving);
        let count = shared.model.screens.len();
        if count > 1 {
            let names: Vec<String> = (1..=count).map(|number| format!("Screen {number}")).collect();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            if let Some(screen) = ui.tabs(id("widgets screen"), &area.cut_right((92.0 * count as f32).min(area.w)), &names, self.screen) {
                (self.screen, self.chosen) = (screen, None);
            }
        }
    }

    fn map(&mut self, ui: &mut Ui, place: &mut Area, most: f32, shared: &mut Shared, now: &Now) {
        let c = *ui.colours;
        let Some(screen) = shared.model.screens.get(self.screen).cloned() else {
            return;
        };
        let (wide, high) = ((screen.area.right - screen.area.left).max(1) as f32, (screen.area.bottom - screen.area.top).max(1) as f32);
        let one = (place.w / wide).min(most.max(160.0) / high);
        let map = place.cut_top(high * one).middle(wide * one, high * one);
        ui.paint.fill(&map, 10.0, Colour::hex(0x1B_2A_41));
        let shown = shared.model.settings.wallpaper.on(&screen.name).item.filter(|_| shared.model.settings.wallpaper.running);
        if let Some(item) = shown.and_then(|id| shared.model.library.find(&id).cloned()) {
            shared.picture(ui, item.picture(), &map, 10.0, super::library::sign(item.kind), 1.0);
        }
        // What the taskbar takes away.
        let bar = Area::new(map.x, map.y + (screen.work.bottom - screen.area.top) as f32 * one, map.w, (screen.area.bottom - screen.work.bottom) as f32 * one);
        if bar.h > 0.5 {
            ui.paint.fill(&bar, 0.0, Colour::hex(0x0B_0D_12).at(0.72));
        }
        ui.paint.frame(&map, 10.0, 1.0, c.line);

        let here = those_on(&shared.model.settings.widgets.items, &shared.model.screens, self.screen);
        let widgets = &mut shared.model.settings.widgets;
        let solid = if widgets.active { 1.0 } else { 0.35 };
        let mut lines = (None, None);
        for index in here.iter().copied() {
            let place = on_map(&widgets.items[index], &screen, &map);
            let own = id("widget").of(index);
            let touch = ui.touch(own, &place, Role::Item, name(widgets.items[index].kind), if self.chosen == Some(index) { "chosen" } else { "" });
            let mouse = ui.input.mouse.unwrap_or_default();
            if touch.hover && ui.input.pressed {
                (self.chosen, self.pull) = (Some(index), Some((index, mouse.0 - place.x - place.w / 2.0, mouse.1 - place.y - place.h / 2.0)));
            }
            if touch.hover || touch.held {
                ui.cursor = Cursor::Hand;
            }
            if let Some((_, x, y)) = self.pull.filter(|(pulled, ..)| *pulled == index && touch.held) {
                let work = (screen.work.left - screen.area.left, screen.work.top - screen.area.top, screen.work.right - screen.area.left, screen.work.bottom - screen.area.top);
                let work = [work.0, work.1, work.2, work.3].map(|side| side as f32 * one);
                let (mut to_x, mut to_y) = (mouse.0 - x - map.x, mouse.1 - y - map.y);
                // The middle of the screen and of the other widgets draw it to them.
                let others: Vec<Area> = here.iter().filter(|other| **other != index).map(|other| on_map(&widgets.items[*other], &screen, &map)).collect();
                let near = |to: f32, all: Vec<f32>| all.into_iter().find(|line| (line - to).abs() < PULL);
                let across = near(to_x, std::iter::once((work[0] + work[2]) / 2.0).chain(others.iter().map(|other| other.x + other.w / 2.0 - map.x)).collect());
                let down = near(to_y, std::iter::once((work[1] + work[3]) / 2.0).chain(others.iter().map(|other| other.y + other.h / 2.0 - map.y)).collect());
                (to_x, to_y) = (across.unwrap_or(to_x), down.unwrap_or(to_y));
                lines = (across, down);
                // Never further than it can be seen as a whole.
                let part = |to: f32, from: f32, end: f32, long: f32| {
                    let half = (long / 2.0).min((end - from) / 2.0);
                    (to.clamp(from + half, end - half) - from) / (end - from).max(1.0)
                };
                let widget = &mut widgets.items[index];
                (widget.x, widget.y) = (part(to_x, work[0], work[2], place.w), part(to_y, work[1], work[3], place.h));
            }
            if touch.focus && !ui.memory.writes() {
                let widget = &mut widgets.items[index];
                for key in &ui.input.keys {
                    match key {
                        Key::Left => widget.x -= 0.01,
                        Key::Right => widget.x += 0.01,
                        Key::Up => widget.y -= 0.01,
                        Key::Down => widget.y += 0.01,
                        _ => {}
                    }
                }
                self.chosen = Some(index);
            }
            let place = on_map(&widgets.items[index], &screen, &map);
            ui.paint.widget(&widgets.items[index], now, &place, solid);
            let on = ui.moving(own, 0, if self.chosen == Some(index) { 1.0 } else { f32::from(u8::from(touch.hover)) * 0.5 });
            if on > 0.0 {
                ui.paint.frame(&place.inside(-3.0), 8.0, 2.0, c.accent.at(on));
            }
        }
        if let Some(x) = lines.0 {
            ui.paint.line((map.x + x, map.y), (map.x + x, map.bottom()), 1.0, c.accent);
        }
        if let Some(y) = lines.1 {
            ui.paint.line((map.x, map.y + y), (map.right(), map.y + y), 1.0, c.accent);
        }
        if !ui.input.down {
            self.pull = None;
        }
        if here.is_empty() {
            let text = "Choose something below. It appears here, and you can pull it to its place.";
            let place = map.middle(map.w.min(500.0), 40.0);
            ui.paint.fill(&place, 20.0, Colour::hex(0).at(0.55));
            ui.text(text, Font::TEXT.sized(13.0).side(Side::Middle), &place, Colour::hex(0xFF_FF_FF));
        }
        if self.chosen.is_some() && ui.has(Key::Delete) && !ui.memory.writes() {
            self.remove(shared);
        }
    }

    fn remove(&mut self, shared: &mut Shared) {
        if let Some(chosen) = self.chosen.take() {
            shared.model.settings.widgets.items.remove(chosen);
        }
    }

    fn kinds(&mut self, ui: &mut Ui, place: &mut Area, shared: &mut Shared, now: &Now) {
        let c = *ui.colours;
        ui.text("Add a widget", Font::HEAD, &place.cut_top(24.0), c.text);
        place.cut_top(8.0);
        let mut tiles = Tiles::new(KINDS.len(), place.w, 190.0, 12.0, 30.0);
        tiles.tile.1 = 142.0;
        let full = shared.model.settings.widgets.items.len() >= MOST;
        for (index, kind) in KINDS.into_iter().enumerate() {
            let tile = tiles.place(index, place.x, place.y);
            let own = id("widget kind").of(index);
            let touch = ui.touch(own, &tile, Role::Button, name(kind), "");
            let hover = ui.moving(own, 0, f32::from(u8::from(touch.hover || touch.focus)));
            // A dark ground on every theme: that is what most wallpapers are like.
            ui.paint.fill(&tile, 10.0, Colour::hex(0x24_30_46).mix(Colour::hex(0x33_45_66), hover));
            let mut inner = tile.within(12.0, 10.0);
            let mut line = inner.cut_bottom(22.0);
            let (wide, high) = size(kind);
            let scale = (inner.w / wide).min(inner.h / high).min(0.6) * (1.0 + 0.04 * hover);
            let sample = Widget { kind, text: "Buy milk, call the bank".into(), ..Widget::default() };
            ui.paint.widget(&sample, now, &inner.middle(wide * scale, high * scale), 1.0);
            let white = Colour::hex(0xFF_FF_FF);
            ui.text(icon::ADD, Font::ICON.sized(12.0), &line.cut_right(16.0), white.at(0.4 + 0.6 * hover));
            ui.text(name(kind), Font::TEXT.sized(13.0), &line, white.at(0.78 + 0.22 * hover));
            if touch.focus {
                ui.paint.frame(&tile.inside(-2.0), 12.0, 2.0, c.accent_text);
            }
            if touch.hover {
                ui.cursor = Cursor::Hand;
            }
            if touch.clicked && full {
                ui.memory.toast(format!("There are {MOST} already, and that is the most."), true);
            } else if touch.clicked {
                self.add(kind, shared);
            }
        }
        place.cut_top(tiles.height());
    }

    fn add(&mut self, kind: WidgetKind, shared: &mut Shared) {
        let Some(screen) = shared.model.screens.get(self.screen) else {
            return;
        };
        let widgets = &mut shared.model.settings.widgets;
        // The next one should look like the one before.
        let before = widgets.items.last().cloned().unwrap_or_default();
        let mut new = Widget { kind, screen: screen.name.clone(), card: before.card, solid: before.solid, twelve_hours: before.twelve_hours, ..Widget::default() };
        (new.x, new.y) = free_place(&widgets.items, &new, &shared.model.screens, self.screen);
        widgets.items.push(new);
        widgets.active = true;
        self.chosen = Some(widgets.items.len() - 1);
    }

    fn side(&mut self, ui: &mut Ui, area: Area, shared: &mut Shared) {
        let c = *ui.colours;
        ui.paint.fill(&area, 0.0, c.panel);
        ui.paint.fill(&Area { w: 1.0, ..area }, 0.0, c.line);
        ui.scroll(id("widget side"), &area, |ui, content| {
            let mut place = content.within(18.0, 0.0);
            let top = place.y;
            place.cut_top(16.0);
            match self.chosen {
                Some(chosen) => self.options(ui, &mut place, chosen, shared),
                None => {
                    ui.text("Widgets", Font::HEAD, &place.cut_top(26.0), c.text);
                    ui.words("They lie between the wallpaper and the icons. If a window covers the desktop, they stop and need nothing.", Font::TEXT.sized(13.0), &mut place, c.dim);
                    place.cut_top(8.0);
                    ui.words("Click one in the small copy of the screen to change it.", Font::TEXT.sized(13.0), &mut place, c.dim);
                }
            }
            place.y - top + 16.0
        });
    }

    fn options(&mut self, ui: &mut Ui, place: &mut Area, chosen: usize, shared: &mut Shared) {
        let c = *ui.colours;
        let widget = &mut shared.model.settings.widgets.items[chosen];
        ui.text(name(widget.kind), Font::HEAD, &place.cut_top(26.0), c.text);
        place.cut_top(10.0);
        if uses_text(widget.kind) {
            ui.field(id("widget text"), &place.cut_top(36.0), "", "What the note says", &mut widget.text, &clipboard());
            place.cut_top(8.0);
        }
        if let Some(card) = ui.tabs(id("widget card"), &place.cut_top(34.0), &CARDS.map(|(_, name)| name), CARDS.iter().position(|(card, _)| *card == widget.card).unwrap_or(0)) {
            widget.card = CARDS[card].0;
        }
        place.cut_top(6.0);
        let slide = |ui: &mut Ui, place: &mut Area, name: &str, value: f32, range: (f32, f32), step: f32| {
            let mut line = place.cut_top(36.0);
            ui.text(name, Font::TEXT.sized(13.0), &line.cut_left(82.0), c.dim);
            let mut pulled = value;
            ui.slider(id("widget").of(name), &line.middle(line.w, 26.0), name, &mut pulled, range, step, &format!("{value:.0} %")).then_some(pulled)
        };
        if let Some(size) = slide(ui, place, "Size", f32::from(widget.size), (50.0, 250.0), 5.0) {
            widget.size = size as u16;
        }
        if widget.card != Card::Nothing {
            if let Some(solid) = slide(ui, place, "Card", f32::from(widget.solid), (0.0, 100.0), 5.0) {
                widget.solid = solid as u8;
            }
        }
        place.cut_top(8.0);
        ui.text("Colour", Font::TEXT.sized(13.0), &place.cut_top(22.0), c.dim);
        let mut line = place.cut_top(32.0);
        let all = std::iter::once(("As it was made", None)).chain(ACCENTS.into_iter().map(|(name, colour)| (name, Some(colour)))).chain([("White", Some([255; 3]))]);
        for (index, (name, colour)) in all.enumerate() {
            if line.w < 24.0 {
                line = place.cut_top(32.0);
            }
            let dot = line.cut_left(24.0).middle(22.0, 22.0);
            line.cut_left(8.0);
            let own = id("widget colour").of(index);
            let chosen = widget.colour == colour;
            let touch = ui.touch(own, &dot, Role::Choice, name, if chosen { "chosen" } else { "" });
            match colour {
                Some([r, g, b]) => ui.paint.fill(&dot, 11.0, Colour([r, g, b, 255].map(|part| f32::from(part) / 255.0))),
                None => {
                    ui.paint.fill(&dot, 11.0, c.field);
                    ui.text(icon::REFRESH, Font::ICON.sized(11.0), &dot, c.text);
                }
            }
            let on = ui.moving(own, 0, if chosen { 1.0 } else { f32::from(u8::from(touch.hover || touch.focus)) * 0.4 });
            ui.paint.frame(&dot.inside(-3.0), 14.0, 2.0, c.text.at(on));
            ui.tip(own, &dot, &touch, name);
            if touch.hover {
                ui.cursor = Cursor::Hand;
            }
            if touch.clicked {
                widget.colour = colour;
            }
        }
        place.cut_top(6.0);
        if matches!(widget.kind, WidgetKind::Clock | WidgetKind::AuroraClock | WidgetKind::OrbitClock | WidgetKind::StarClock | WidgetKind::Sky) {
            let control = row(ui, place, "AM and PM", "", 46.0);
            ui.switch(id("widget half"), &control, "AM and PM", &mut widget.twelve_hours);
        }
        place.cut_top(10.0);
        let mut line = place.cut_top(36.0);
        let copy = line.cut_left(line.w / 2.0 - 4.0);
        line.cut_left(8.0);
        let (again, gone) = (ui.button(id("widget copy"), &copy, icon::ADD, "Copy", Look::Plain, true), ui.button(id("widget off"), &line, icon::DELETE, "Remove", Look::Plain, true));
        if again && shared.model.settings.widgets.items.len() < MOST {
            let mut new = shared.model.settings.widgets.items[chosen].clone();
            if self.screen < shared.model.screens.len() {
                (new.x, new.y) = free_place(&shared.model.settings.widgets.items, &new, &shared.model.screens, self.screen);
            }
            shared.model.settings.widgets.items.push(new);
            self.chosen = Some(shared.model.settings.widgets.items.len() - 1);
        }
        if gone {
            self.remove(shared);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::RECT;

    #[test]
    fn new_ones_do_not_cover_others() {
        let area = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        let screen = Screen { name: "a".into(), title: "A".into(), handle: 0, output: "A".into(), area, work: area, main: true, scale: 1.0 };
        let mut items: Vec<Widget> = Vec::new();
        for kind in KINDS {
            // Without a screen of its own it is on the main one.
            let mut new = Widget { kind, ..Widget::default() };
            (new.x, new.y) = free_place(&items, &new, std::slice::from_ref(&screen), 0);
            items.push(new);
        }
        let map = Area::new(0.0, 0.0, 1920.0, 1080.0);
        let places: Vec<Area> = items.iter().take(9).map(|item| on_map(item, &screen, &map)).collect();
        for (index, one) in places.iter().enumerate() {
            assert!(one.x >= 0.0 && one.right() <= 1920.0 && one.y >= 0.0 && one.bottom() <= 1080.0);
            assert!(places[index + 1..].iter().all(|other| !meet(one, other)), "{index} covers another");
        }
    }
}
