//! Clocks, meters and more for the desktop: a small copy of the screen to put them in their place,
//! and all kinds to choose from.

use super::{dot, row};
use crate::app::{Later, Shared};
use crate::area::Area;
use crate::colours::{Colour, ACCENTS};
use crate::paint::{Font, Side};
use crate::ui::{icon, id, Cursor, Id, Key, Kind as Look, Role, Ui};
use crate::window::clipboard;
use lite_core::settings::{Card, Format, Measure, Shade, Task, Town, Widget, WidgetKind, Widgets, MOST_CITIES, MOST_TASKS};
use lite_desktop::screens::Screen;
use lite_style::motion::{LIFTED, PRESSED};
use lite_widgets::weather::{self, Found};
use lite_widgets::{family, format, formats, name, place as place_of, size, size_of, zones::CITIES, grid as grid_of, Family, Look as Glass, Now, GAP, KINDS, UNIT};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::RECT;

const SIDE: f32 = 320.0;
/// How near to a line something has to be to be drawn to it, on the map.
const PULL: f32 = 5.0;
/// At most so many; every one is a window.
const MOST: usize = 24;
/// A mouse that somebody has left lying there is no reason to move.
const AWAKE: Duration = Duration::from_secs(8);
/// How large the examples are.
const SAMPLE: f32 = 0.74;
const CARDS: [(Card, &str); 3] = [(Card::Glass, "Glass"), (Card::Solid, "Solid"), (Card::Nothing, "None")];
const SHADES: [(Shade, &str); 3] = [(Shade::Auto, "As Windows"), (Shade::Light, "Light"), (Shade::Dark, "Dark")];
const MEASURES: [(Measure, &str); 4] = [(Measure::Processor, "CPU"), (Measure::Memory, "Memory"), (Measure::Graphics, "GPU"), (Measure::Disk, "Drives")];

pub struct WidgetsPage {
    chosen: Option<usize>,
    /// Which screen the map shows.
    screen: usize,
    /// What is being pulled, and where in it the mouse has taken it.
    pull: Option<(usize, f32, f32)>,
    began: Instant,
    /// Where the mouse is, and since when.
    mouse: (Option<(f32, f32)>, Option<Instant>),
    /// Everything stands still until the mouse is on it, so an open window costs nothing.
    run: f64,
    town: String,
    /// The towns with this name, or that nobody knows; and an answer that is still to come.
    found: Option<Vec<Found>>,
    asks: Option<Receiver<Option<Vec<Found>>>>,
}

impl Default for WidgetsPage {
    fn default() -> Self {
        Self { chosen: None, screen: 0, pull: None, began: Instant::now(), mouse: (None, None), run: 0.0, town: String::new(), found: None, asks: None }
    }
}

fn part(screen: &Screen, map: &Area, area: &RECT) -> Area {
    let one = map.w / (screen.area.right - screen.area.left).max(1) as f32;
    let (x, y) = ((area.left - screen.area.left) as f32, (area.top - screen.area.top) as f32);
    Area::new(map.x + x * one, map.y + y * one, (area.right - area.left) as f32 * one, (area.bottom - area.top) as f32 * one)
}

/// Where a widget is on the map.
fn on_map(widget: &Widget, screen: &Screen, map: &Area, grid: bool) -> Area {
    part(screen, map, &place_of(widget, &screen.work, screen.scale, grid))
}

fn meet(one: &RECT, other: &RECT) -> bool {
    one.left < other.right && other.left < one.right && one.top < other.bottom && other.top < one.bottom
}

/// The widgets on one screen, by their number. The main screen also has those whose screen is gone.
fn those_on(items: &[Widget], screens: &[Screen], screen: usize) -> Vec<usize> {
    let main = screens.iter().position(|screen| screen.main).unwrap_or(0);
    let place = |widget: &Widget| screens.iter().position(|screen| screen.name == widget.screen).unwrap_or(main);
    (0..items.len()).filter(|index| place(&items[*index]) == screen).collect()
}

/// Remembers where a widget lies, whatever the size of the screen will be.
fn put(widget: &mut Widget, area: &RECT, work: &RECT) {
    let share = |from: i32, to: i32, start: i32, end: i32| ((from + to) as f32 / 2.0 - start as f32) / (end - start).max(1) as f32;
    (widget.x, widget.y) = (share(area.left, area.right, work.left, work.right), share(area.top, area.bottom, work.top, work.bottom));
}

/// The first place on a screen where nothing else is: beside each other on the grid, from the upper
/// right, where the fewest icons are.
fn free_place(items: &[Widget], new: &Widget, screens: &[Screen], at: usize) -> (f32, f32) {
    let screen = &screens[at];
    let taken: Vec<RECT> = those_on(items, screens, at).into_iter().map(|index| place_of(&items[index], &screen.work, screen.scale, true)).collect();
    let scale = screen.scale * f32::from(new.size) / 100.0;
    let (w, h) = size(new);
    let work = &screen.work;
    let (corner, step) = grid_of(work, scale);
    // The same distance is kept on the far sides.
    let count = |to: i32, first: f32, own: f32| (((to as f32 - GAP * scale - own * scale - first) / step + 0.01).floor() as i32).max(0);
    let (columns, rows) = (count(work.right, corner.0, w), count(work.bottom, corner.1, h));
    let mut one = new.clone();
    // Whole tiles, although the grid has four lines for each.
    for row in (0..=rows).step_by(4) {
        for column in (0..=columns).rev().step_by(4) {
            let (left, top) = (corner.0 + step * column as f32, corner.1 + step * row as f32);
            put(&mut one, &RECT { left: left as i32, top: top as i32, right: (left + w * scale) as i32, bottom: (top + h * scale) as i32 }, work);
            let place = place_of(&one, work, screen.scale, true);
            if !taken.iter().any(|taken| meet(taken, &place)) {
                return (one.x, one.y);
            }
        }
    }
    (0.5, 0.5)
}

/// An example for the choice of all kinds.
fn sample(kind: WidgetKind) -> Widget {
    // The calendar and others that are usually large have a smaller one as well.
    let format = formats(kind).iter().copied().find(|format| matches!(format, Format::Small | Format::Wide));
    let task = |text: &str, done| Task { text: text.into(), done };
    Widget {
        kind,
        format,
        title: match kind {
            WidgetKind::Note => "Shopping".into(),
            _ => String::new(),
        },
        text: "Coffee, oat milk and something green".into(),
        tasks: vec![task("Water plants", true), task("Call Mia", false), task("Back up", false)],
        ..Widget::default()
    }
}

/// All colours that can be chosen, in as many lines as they need.
fn colours(ui: &mut Ui, own: Id, place: &mut Area, usual: &str, now: &mut Option<[u8; 3]>) {
    let mut line = place.cut_top(32.0);
    let all = std::iter::once((usual, None)).chain(ACCENTS.into_iter().map(|(name, colour)| (name, Some(colour)))).chain([("White", Some([255; 3]))]);
    for (index, (name, colour)) in all.enumerate() {
        if line.w < 24.0 {
            line = place.cut_top(32.0);
        }
        let sign = if colour.is_none() { icon::REFRESH } else { "" };
        if dot(ui, own.of(index), &mut line, name, colour, sign, *now == colour) {
            *now = colour;
        }
    }
}

/// The sizes of a widget as small shapes, since that is what they differ in.
fn sizes(ui: &mut Ui, place: &mut Area, widget: &mut Widget) {
    let all = formats(widget.kind);
    if all.len() < 2 {
        return;
    }
    let c = *ui.colours;
    let chosen = format(widget);
    let line = place.cut_top(58.0);
    let mut x = line.x;
    // From the smallest to the largest, however the kind has them.
    for (shape, name) in [(Format::Small, "Small"), (Format::Wide, "Wide"), (Format::Large, "Large"), (Format::Huge, "Extra large")] {
        if !all.contains(&shape) {
            continue;
        }
        let (w, h) = size_of(shape);
        let cell = Area::new(x, line.y, w * 0.098 + 24.0, line.h);
        x += cell.w + 8.0;
        let own = id("widget format").of(name);
        let is = shape == chosen;
        let touch = ui.touch(own, &cell, Role::Choice, name, if is { "chosen" } else { "" });
        let on = ui.moving(own, 0, f32::from(u8::from(is)));
        let hover = ui.moving(own, 1, f32::from(u8::from(touch.hover)));
        ui.paint.fill(&cell, 6.0, c.field.mix(c.text, 0.05 * hover));
        ui.paint.frame(&cell, 6.0, 2.0, c.accent_text.at(on));
        ui.paint.fill(&cell.middle(w * 0.098, h * 0.098), 3.0, c.dim.mix(c.accent_text, on));
        if touch.focus {
            ui.paint.frame(&cell.inside(-3.0), 9.0, 2.0, c.accent_text);
        }
        ui.tip(own, &cell, &touch, name);
        if touch.hover {
            ui.cursor = Cursor::Hand;
        }
        if touch.clicked {
            widget.format = Some(shape);
        }
    }
    place.cut_top(10.0);
}

fn slide(ui: &mut Ui, place: &mut Area, name: &str, value: f32, range: (f32, f32), step: f32) -> Option<f32> {
    let mut line = place.cut_top(36.0);
    let dim = ui.colours.dim;
    ui.text(name, Font::TEXT.sized(13.0), &line.cut_left(82.0), dim);
    let mut pulled = value;
    ui.slider(id("widget").of(name), &line.middle(line.w, 26.0), name, &mut pulled, range, step, &format!("{value:.0} %")).then_some(pulled)
}

fn label(ui: &mut Ui, place: &mut Area, text: &str) {
    let dim = ui.colours.dim;
    ui.text(text, Font::TEXT.sized(13.0), &place.cut_top(24.0), dim);
}

/// What the widgets look like on a screen, as the service does it.
fn glass(ui: &Ui, shared: &Shared, screen: &Screen, moving: bool) -> Glass {
    let widgets = &shared.model.settings.widgets;
    let light = match widgets.shade {
        Shade::Auto => ui.colours.system.light,
        Shade::Light => true,
        Shade::Dark => false,
    };
    let ground = shared.wallpaper(&screen.name).and_then(|file| shared.ground(&file, screen.shape(), light));
    let [r, g, b, _] = ui.colours.accent.0.map(|part| (part * 255.0).round() as u8);
    let clear = ui.colours.system.clear || widgets.card != Card::Glass;
    Glass {
        light,
        accent: widgets.colour.unwrap_or([r, g, b]),
        card: if clear { widgets.card } else { Card::Solid },
        solid: f32::from(widgets.solid) / 100.0,
        ground: ground.map(|ground| ground.picture),
        moving,
    }
}

impl WidgetsPage {
    pub fn draw(&mut self, ui: &mut Ui, area: Area, shared: &mut Shared) {
        let mut rest = area;
        let side = rest.cut_right(SIDE);
        self.screen = self.screen.min(shared.model.screens.len().saturating_sub(1));
        self.chosen = self.chosen.filter(|chosen| *chosen < shared.model.settings.widgets.items.len());
        if let Some(found) = self.asks.as_ref().and_then(|asks| asks.try_recv().ok()) {
            self.asks = None;
            match found {
                Some(found) => self.found = Some(found),
                None => ui.memory.toast("Open-Meteo does not answer. Is the internet there?", true),
            }
        }
        if ui.input.mouse != self.mouse.0 {
            self.mouse = (ui.input.mouse, Some(Instant::now()));
        }
        let awake = self.mouse.1.is_some_and(|moved| moved.elapsed() < AWAKE);
        let over = awake && ui.input.mouse.is_some_and(|mouse| rest.has(mouse)) && !ui.blocked && ui.colours.system.moves;
        if over {
            self.run = self.began.elapsed().as_secs_f64();
        }
        let now = Now::sample(self.run);
        let look = shared.model.screens.get(self.screen).cloned().map(|screen| glass(ui, shared, &screen, over)).unwrap_or_default();
        ui.scroll(id("widgets"), &rest, |ui, content| {
            let mut place = content.within(20.0, 0.0);
            let top = place.y;
            place.cut_top(14.0);
            self.head(ui, place.cut_top(36.0), shared);
            place.cut_top(12.0);
            self.map(ui, &mut place, area.h * 0.56, shared, &look, &now);
            place.cut_top(20.0);
            self.kinds(ui, &mut place, shared, &look, &now);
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
        on(ui, "Keep to the grid", &mut widgets.grid);
        let count = shared.model.screens.len();
        if count > 1 {
            let names: Vec<String> = (1..=count).map(|number| format!("Screen {number}")).collect();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            if let Some(screen) = ui.tabs(id("widgets screen"), &area.cut_right((92.0 * count as f32).min(area.w)), &names, self.screen) {
                (self.screen, self.chosen) = (screen, None);
            }
        }
    }

    fn map(&mut self, ui: &mut Ui, place: &mut Area, most: f32, shared: &mut Shared, look: &Glass, now: &Now) {
        let c = *ui.colours;
        let Some(screen) = shared.model.screens.get(self.screen).cloned() else {
            return;
        };
        let (wide, high) = ((screen.area.right - screen.area.left).max(1) as f32, (screen.area.bottom - screen.area.top).max(1) as f32);
        let one = (place.w / wide).min(most.max(160.0) / high);
        let map = place.cut_top(high * one).middle(wide * one, high * one);
        ui.paint.fill(&map, 12.0, Colour::hex(0x1B_2A_41));
        if let Some(picture) = shared.wallpaper(&screen.name) {
            shared.picture(ui, &picture, &map, 12.0, icon::PICTURE, 1.0);
        }
        // What the taskbar takes away.
        let work = part(&screen, &map, &screen.work);
        for bar in [
            Area { h: work.y - map.y, ..map },
            Area { y: work.bottom(), h: map.bottom() - work.bottom(), ..map },
            Area { w: work.x - map.x, ..map },
            Area { x: work.right(), w: map.right() - work.right(), ..map },
        ] {
            if bar.w > 0.5 && bar.h > 0.5 {
                // Only a part of the whole, so that the corners stay round.
                ui.paint.clip(&bar);
                ui.paint.fill(&map, 12.0, Colour::hex(0x0B_0D_12).at(0.72));
                ui.paint.unclip();
            }
        }
        ui.paint.frame(&map, 12.0, 1.0, c.line);

        let here = those_on(&shared.model.settings.widgets.items, &shared.model.screens, self.screen);
        let widgets = &mut shared.model.settings.widgets;
        let (grid, solid) = (widgets.grid, if widgets.active { 1.0 } else { 0.35 });
        // The grid is seen as long as something is carried over it.
        let shown = ui.moving(id("widgets grid"), 0, f32::from(u8::from(grid && self.pull.is_some())));
        if shown > 0.0 {
            let size = self.pull.and_then(|(pulled, ..)| widgets.items.get(pulled)).map_or(100, |widget| widget.size);
            let ((left, top), step) = grid_of(&screen.work, screen.scale * f32::from(size) / 100.0);
            let along = |from: f32, to: i32| (0..).map(move |index| from + step * index as f32).take_while(move |at| *at < to as f32);
            for y in along(top, screen.work.bottom) {
                for x in along(left, screen.work.right) {
                    let at = (map.x + (x - screen.area.left as f32) * one, map.y + (y - screen.area.top as f32) * one);
                    ui.paint.fill(&Area::new(at.0 - 1.0, at.1 - 1.0, 2.0, 2.0), 0.0, Colour::hex(0xFF_FF_FF).at(0.45 * shown));
                }
            }
        }
        let mut lines = (None, None);
        // What is carried lies on top of the others.
        let pulled = self.pull.map(|(pulled, ..)| pulled);
        for index in here.iter().copied().filter(|index| Some(*index) != pulled).chain(pulled.filter(|pulled| here.contains(pulled))) {
            let own = id("widget").of(index);
            let place = on_map(&widgets.items[index], &screen, &map, grid);
            let touch = ui.touch(own, &place, Role::Item, name(widgets.items[index].kind), if self.chosen == Some(index) { "chosen" } else { "" });
            let mouse = ui.input.mouse.unwrap_or_default();
            if touch.hover && ui.input.pressed {
                (self.chosen, self.pull) = (Some(index), Some((index, mouse.0 - place.x - place.w / 2.0, mouse.1 - place.y - place.h / 2.0)));
            }
            if touch.hover || touch.held {
                ui.cursor = Cursor::Hand;
            }
            let carried = self.pull.filter(|(pulled, ..)| *pulled == index && touch.held);
            if let Some((_, x, y)) = carried {
                let (mut to_x, mut to_y) = (mouse.0 - x, mouse.1 - y);
                if !grid {
                    // The middle of the screen and of the other widgets draw it to them.
                    let others: Vec<Area> = here.iter().filter(|other| **other != index).map(|other| on_map(&widgets.items[*other], &screen, &map, false)).collect();
                    let near = |to: f32, all: Vec<f32>| all.into_iter().find(|line| (line - to).abs() < PULL);
                    lines.0 = near(to_x, std::iter::once(work.x + work.w / 2.0).chain(others.iter().map(|other| other.x + other.w / 2.0)).collect());
                    lines.1 = near(to_y, std::iter::once(work.y + work.h / 2.0).chain(others.iter().map(|other| other.y + other.h / 2.0)).collect());
                    (to_x, to_y) = (lines.0.unwrap_or(to_x), lines.1.unwrap_or(to_y));
                }
                // Never further than it can be seen as a whole.
                let share = |to: f32, from: f32, long: f32, own: f32| {
                    let half = (own / 2.0).min(long / 2.0);
                    (to.clamp(from + half, from + long - half) - from) / long.max(1.0)
                };
                let widget = &mut widgets.items[index];
                (widget.x, widget.y) = (share(to_x, work.x, work.w, place.w), share(to_y, work.y, work.h, place.h));
            } else if pulled == Some(index) && grid {
                // It was let go, and stays where the grid has drawn it to.
                let widget = &mut widgets.items[index];
                let area = place_of(widget, &screen.work, screen.scale, true);
                put(widget, &area, &screen.work);
            }
            if touch.focus && !ui.memory.writes() {
                let widget = &mut widgets.items[index];
                let step = if grid { (UNIT + GAP) * screen.scale * f32::from(widget.size) / 400.0 } else { 10.0 };
                let (across, down) = (step / (screen.work.right - screen.work.left).max(1) as f32, step / (screen.work.bottom - screen.work.top).max(1) as f32);
                for key in &ui.input.keys {
                    match key {
                        Key::Left => widget.x -= across,
                        Key::Right => widget.x += across,
                        Key::Up => widget.y -= down,
                        Key::Down => widget.y += down,
                        _ => continue,
                    }
                    let area = place_of(widget, &screen.work, screen.scale, grid);
                    put(widget, &area, &screen.work);
                }
                self.chosen = Some(index);
            }
            // While it is carried it is where the mouse is. Then it goes to its place on the grid.
            let aim = on_map(&widgets.items[index], &screen, &map, grid && carried.is_none());
            let (x, y) = if carried.is_some() {
                (ui.hold(own, 1, aim.x - map.x), ui.hold(own, 2, aim.y - map.y))
            } else {
                (ui.glide(own, 1, aim.x - map.x), ui.glide(own, 2, aim.y - map.y))
            };
            let lift = ui.moving(own, 3, f32::from(u8::from(carried.is_some())));
            if lift > 0.0 && grid {
                let target = on_map(&widgets.items[index], &screen, &map, true);
                ui.paint.fill(&target, 12.0 * one, c.accent.at(0.35 * lift));
            }
            let flat = Area { x: map.x + x, y: map.y + y, ..aim };
            let place = flat.inside(-(LIFTED - 1.0) * lift * flat.w / 2.0);
            let place = Area { y: flat.y - (LIFTED - 1.0) * lift * flat.h / 2.0, h: flat.h * (1.0 + (LIFTED - 1.0) * lift), ..place };
            if lift > 0.0 {
                ui.paint.shadow(&place, 8.0, 1.6 * lift);
            }
            ui.paint.widget(index as u64, &widgets.items[index], look, &map, now, &place, solid);
            let on = ui.moving(own, 0, if self.chosen == Some(index) { 1.0 } else { f32::from(u8::from(touch.hover)) * 0.5 });
            if on > 0.0 {
                ui.paint.frame(&place.inside(-3.0), 9.0, 2.0, c.accent.at(on));
            }
        }
        if let Some(x) = lines.0 {
            ui.paint.line((x, map.y), (x, map.bottom()), 1.0, c.accent);
        }
        if let Some(y) = lines.1 {
            ui.paint.line((map.x, y), (map.right(), y), 1.0, c.accent);
        }
        if !ui.input.down {
            self.pull = None;
        }
        if here.is_empty() {
            let text = "Choose something below. It appears here, and you can pull it to its place.";
            let place = map.middle(map.w.min(500.0), 40.0);
            ui.paint.fill(&place, 20.0, Colour::hex(0).at(0.60));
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

    /// All kinds, as they would look on this desktop.
    fn kinds(&mut self, ui: &mut Ui, place: &mut Area, shared: &mut Shared, look: &Glass, now: &Now) {
        let c = *ui.colours;
        let full = shared.model.settings.widgets.items.len() >= MOST;
        // Without a card they would have nothing to be seen on here.
        let look = Glass { card: if look.card == Card::Nothing { Card::Glass } else { look.card }, ..look.clone() };
        for group in Family::ALL {
            ui.text(group.name(), Font::HEAD, &place.cut_top(24.0), c.text);
            place.cut_top(10.0);
            let (mut x, high) = (place.x, UNIT * SAMPLE);
            for (index, kind) in KINDS.into_iter().enumerate().filter(|(_, kind)| family(*kind) == group) {
                let widget = sample(kind);
                let wide = size(&widget).0 * SAMPLE;
                if x + wide > place.right() + 0.5 {
                    x = place.x;
                    place.cut_top(high + 40.0);
                }
                let tile = Area::new(x, place.y, wide, high);
                x += wide + GAP;
                let own = id("widget kind").of(index);
                let touch = ui.touch(own, &Area { h: high + 26.0, ..tile }, Role::Button, name(kind), "Add");
                let hover = ui.moving(own, 0, f32::from(u8::from(touch.hover || touch.focus)));
                let press = ui.moving(own, 1, f32::from(u8::from(touch.held)));
                let shown = tile.middle(tile.w * (1.0 - (1.0 - PRESSED) * press), tile.h * (1.0 - (1.0 - PRESSED) * press));
                // The part of the wallpaper on which it lies here.
                let screen = Area::new(place.x, tile.y - 80.0, place.w, place.w * 0.5625);
                ui.paint.widget(0x100 + index as u64, &widget, &look, &screen, now, &shown, 1.0);
                ui.paint.fill(&shown, 12.0 * SAMPLE, Colour::hex(0xFF_FF_FF).at(0.05 * hover));
                ui.paint.frame(&shown, 12.0 * SAMPLE, 1.0, c.accent_text.at(0.8 * hover));
                let below = Area::new(tile.x, tile.bottom() + 5.0, tile.w, 20.0);
                ui.text(name(kind), Font::TEXT.sized(13.0), &below, c.dim.mix(c.text, hover));
                if hover > 0.0 {
                    let plus = Area::new(shown.right() - 30.0, shown.y + 6.0, 24.0, 24.0);
                    ui.paint.fill(&plus, 12.0, c.accent.at(hover));
                    ui.text(icon::ADD, Font::ICON.sized(11.0), &plus, c.on_accent.at(hover));
                }
                if touch.hover {
                    ui.cursor = Cursor::Hand;
                }
                if touch.clicked && full {
                    ui.memory.toast(format!("There are {MOST} already, and that is the most."), true);
                } else if touch.clicked {
                    self.add(kind, shared);
                    ui.memory.scroll_up(id("widgets"));
                }
            }
            place.cut_top(high + 44.0);
        }
    }

    fn add(&mut self, kind: WidgetKind, shared: &mut Shared) {
        let Some(screen) = shared.model.screens.get(self.screen) else {
            return;
        };
        let widgets = &mut shared.model.settings.widgets;
        // How the hours and degrees are written is the same for all, and so is the town.
        let before = |has: fn(&Widget) -> bool| widgets.items.iter().rev().find(|widget| has(widget)).cloned().unwrap_or_default();
        let (last, weather) = (before(|_| true), before(|widget| widget.town.is_some()));
        let mut new = Widget {
            kind,
            screen: screen.name.clone(),
            size: last.size,
            twelve_hours: last.twelve_hours,
            fahrenheit: weather.fahrenheit,
            town: weather.town,
            ..Widget::default()
        };
        (new.x, new.y) = free_place(&widgets.items, &new, &shared.model.screens, self.screen);
        widgets.items.push(new);
        widgets.active = true;
        self.choose(Some(widgets.items.len() - 1));
    }

    fn choose(&mut self, which: Option<usize>) {
        (self.chosen, self.found) = (which, None);
        self.town.clear();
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
                None => common(ui, &mut place, &mut shared.model.settings.widgets),
            }
            place.y - top + 16.0
        });
    }

    fn options(&mut self, ui: &mut Ui, place: &mut Area, chosen: usize, shared: &mut Shared) {
        let c = *ui.colours;
        let mut head = place.cut_top(28.0);
        if ui.sign(id("widget all"), &head.cut_left(28.0), icon::LEFT, "All widgets", Look::Quiet) {
            return self.choose(None);
        }
        head.cut_left(6.0);
        let mut widget = shared.model.settings.widgets.items[chosen].clone();
        let before = (format(&widget), widget.size);
        ui.text(name(widget.kind), Font::HEAD, &head, c.text);
        place.cut_top(12.0);
        sizes(ui, place, &mut widget);
        self.content(ui, place, &mut widget, shared);
        place.cut_top(8.0);
        label(ui, place, "Card");
        let cards = ["As all", CARDS[0].1, CARDS[1].1, CARDS[2].1];
        let at = widget.card.and_then(|own| CARDS.iter().position(|(card, _)| *card == own)).map_or(0, |at| at + 1);
        if let Some(card) = ui.tabs(id("widget card"), &place.cut_top(34.0), &cards, at) {
            widget.card = card.checked_sub(1).map(|card| CARDS[card].0);
        }
        place.cut_top(8.0);
        label(ui, place, "Colour");
        colours(ui, id("widget colour"), place, "As all", &mut widget.colour);
        place.cut_top(4.0);
        if let Some(size) = slide(ui, place, "Scale", f32::from(widget.size), (50.0, 250.0), 5.0) {
            widget.size = size as u16;
        }
        if before != (format(&widget), widget.size) {
            // It grows to the right and down, and leaves alone what is on its left and above it.
            if let Some(screen) = shared.model.screens.get(self.screen) {
                let widgets = &shared.model.settings.widgets;
                let area = |widget: &Widget| place_of(widget, &screen.work, screen.scale, widgets.grid);
                let (old, new) = (area(&widgets.items[chosen]), area(&widget));
                let moved = RECT { left: old.left, top: old.top, right: old.left + new.right - new.left, bottom: old.top + new.bottom - new.top };
                put(&mut widget, &moved, &screen.work);
            }
        }
        shared.model.settings.widgets.items[chosen] = widget;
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
            self.choose(Some(shared.model.settings.widgets.items.len() - 1));
        }
        if gone {
            self.remove(shared);
        }
    }

    /// What this kind of widget shows.
    fn content(&mut self, ui: &mut Ui, place: &mut Area, widget: &mut Widget, shared: &mut Shared) {
        use WidgetKind::*;
        let c = *ui.colours;
        match widget.kind {
            Note => {
                ui.field(id("widget title"), &place.cut_top(36.0), "", "Title", &mut widget.title, &clipboard());
                place.cut_top(8.0);
                ui.field(id("widget text"), &place.cut_top(36.0), "", "What the note says", &mut widget.text, &clipboard());
                place.cut_top(8.0);
            }
            Tasks => tasks(ui, place, widget),
            World => cities(ui, place, widget),
            Weather => self.weather(ui, place, widget, shared),
            Meter => {
                let at = MEASURES.iter().position(|(measure, _)| *measure == widget.measure).unwrap_or(0);
                if let Some(measure) = ui.tabs(id("widget measure"), &place.cut_top(34.0), &MEASURES.map(|(_, name)| name), at) {
                    widget.measure = MEASURES[measure].0;
                }
                place.cut_top(8.0);
            }
            Batteries => {
                ui.words("The battery of this computer, and Bluetooth devices that report their charge to Windows.", Font::TEXT.sized(13.0), place, c.dim);
                place.cut_top(8.0);
            }
            _ => {}
        }
        if matches!(widget.kind, Clock | World | AuroraClock | OrbitClock | StarClock | Sky | Weather) {
            let control = row(ui, place, "AM and PM", "", 46.0);
            ui.switch(id("widget half"), &control, "AM and PM", &mut widget.twelve_hours);
        }
    }

    /// The town is only looked for when the user says so, since that asks somebody on the internet.
    fn weather(&mut self, ui: &mut Ui, place: &mut Area, widget: &mut Widget, shared: &mut Shared) {
        let c = *ui.colours;
        let named = widget.town.as_ref().map_or("No town yet", |town| town.name.as_str());
        ui.text(named, Font::STRONG, &place.cut_top(24.0), c.text);
        let mut line = place.cut_top(36.0);
        let go = line.cut_right(40.0);
        line.cut_right(6.0);
        let own = id("widget town");
        ui.field(own, &line, "", "Name of your town", &mut self.town, &clipboard());
        let enter = ui.memory.writes() && ui.input.keys.contains(&Key::Enter);
        if (ui.sign(own.of("go"), &go, icon::SEARCH, "Look for this town", Look::Plain) || enter) && self.asks.is_none() && !self.town.trim().is_empty() {
            let (tell, asks) = channel();
            let (name, wake) = (self.town.clone(), shared.waker());
            let _ = std::thread::Builder::new().name("towns".into()).spawn(move || {
                let _ = tell.send(weather::search(&name));
                wake();
            });
            (self.asks, self.found) = (Some(asks), None);
        }
        place.cut_top(6.0);
        if self.asks.is_some() {
            label(ui, place, "Looking for it");
        }
        let mut chosen = None;
        for (index, town) in self.found.iter().flatten().enumerate() {
            let line = place.cut_top(44.0);
            let own = own.of(index);
            let touch = ui.touch(own, &line, Role::Item, &town.name, &town.about);
            let hover = ui.moving(own, 0, f32::from(u8::from(touch.hover || touch.focus)));
            ui.paint.fill(&line, 6.0, c.field.at(hover));
            let mut inner = line.within(10.0, 4.0);
            ui.text(&town.name, Font::TEXT, &inner.cut_top(19.0), c.text);
            ui.text(&town.about, Font::SMALL, &inner, c.dim);
            if touch.hover {
                ui.cursor = Cursor::Hand;
            }
            if touch.clicked {
                chosen = Some(Town { name: town.name.clone(), latitude: town.place.latitude, longitude: town.place.longitude });
            }
        }
        if self.found.as_ref().is_some_and(Vec::is_empty) {
            label(ui, place, "No town has this name.");
        }
        if chosen.is_some() {
            widget.town = chosen;
            self.found = None;
            self.town.clear();
        }
        let control = row(ui, place, "Fahrenheit", "", 46.0);
        ui.switch(id("widget fahrenheit"), &control, "Fahrenheit", &mut widget.fahrenheit);
        ui.words("Weather data by Open-Meteo (CC BY 4.0). It only learns where the town is.", Font::SMALL, place, c.dim);
        place.cut_top(4.0);
        let link = place.cut_top(30.0);
        if ui.button(id("open-meteo"), &link.middle(link.w, 28.0), icon::WORLD, "open-meteo.com", Look::Quiet, true) {
            shared.later.push(Later::Visit("https://open-meteo.com/".into()));
        }
        place.cut_top(4.0);
    }
}

/// What all widgets have in common.
fn common(ui: &mut Ui, place: &mut Area, widgets: &mut Widgets) {
    let c = *ui.colours;
    ui.text("All widgets", Font::HEAD, &place.cut_top(28.0), c.text);
    place.cut_top(4.0);
    ui.words("Click one in the small copy of the screen to change only that one.", Font::TEXT.sized(13.0), place, c.dim);
    place.cut_top(12.0);
    label(ui, place, "Card");
    let at = CARDS.iter().position(|(card, _)| *card == widgets.card).unwrap_or(0);
    if let Some(card) = ui.tabs(id("widgets card"), &place.cut_top(34.0), &CARDS.map(|(_, name)| name), at) {
        widgets.card = CARDS[card].0;
    }
    if widgets.card == Card::Glass {
        place.cut_top(4.0);
        if let Some(solid) = slide(ui, place, "Strength", f32::from(widgets.solid), (0.0, 100.0), 5.0) {
            widgets.solid = solid as u8;
        }
    }
    if widgets.card != Card::Nothing {
        place.cut_top(8.0);
        let at = SHADES.iter().position(|(shade, _)| *shade == widgets.shade).unwrap_or(0);
        if let Some(shade) = ui.tabs(id("widgets shade"), &place.cut_top(34.0), &SHADES.map(|(_, name)| name), at) {
            widgets.shade = SHADES[shade].0;
        }
    }
    place.cut_top(12.0);
    label(ui, place, "Colour");
    colours(ui, id("widgets colour"), place, "As the window", &mut widgets.colour);
    place.cut_top(4.0);
    let control = row(ui, place, "Movement", "Without it they need next to nothing", 46.0);
    ui.switch(id("widgets moving"), &control, "Movement", &mut widgets.moving);
    place.cut_top(8.0);
    ui.words("They lie between the wallpaper and the icons. If a window covers the desktop, they stop.", Font::SMALL, place, c.dim);
}

fn tasks(ui: &mut Ui, place: &mut Area, widget: &mut Widget) {
    let c = *ui.colours;
    ui.field(id("widget title"), &place.cut_top(36.0), "", "Title", &mut widget.title, &clipboard());
    place.cut_top(10.0);
    let mut gone = None;
    for (index, task) in widget.tasks.iter_mut().enumerate() {
        let mut line = place.cut_top(36.0);
        place.cut_top(4.0);
        let own = id("widget task").of(index);
        let mark = line.cut_left(30.0).middle(22.0, 22.0);
        let named = if task.text.is_empty() { "Task" } else { &task.text };
        let touch = ui.touch(own, &mark, Role::Switch, named, if task.done { "on" } else { "off" });
        let done = ui.moving(own, 0, f32::from(u8::from(task.done)));
        ui.paint.frame(&mark, 11.0, 1.5, c.dim);
        ui.paint.fill(&mark, 11.0, c.accent.at(done));
        ui.text(icon::CHECK, Font::ICON.sized(12.0), &mark, c.on_accent.at(done));
        if touch.focus {
            ui.paint.frame(&mark.inside(-3.0), 14.0, 2.0, c.accent_text);
        }
        if touch.hover {
            ui.cursor = Cursor::Hand;
        }
        task.done ^= touch.clicked;
        if ui.sign(own.of("off"), &line.cut_right(32.0).middle(30.0, 30.0), icon::CLOSE, "Remove this task", Look::Quiet) {
            gone = Some(index);
        }
        line.cut_right(4.0);
        ui.field(own.of("text"), &line, "", "What is to be done", &mut task.text, &clipboard());
    }
    if let Some(gone) = gone {
        widget.tasks.remove(gone);
    }
    if widget.tasks.len() < MOST_TASKS && ui.button(id("widget task").of("new"), &place.cut_top(34.0), icon::ADD, "Add a task", Look::Plain, true) {
        widget.tasks.push(Task::default());
        ui.memory.focus(id("widget task").of(widget.tasks.len() - 1).of("text"));
    }
    place.cut_top(8.0);
}

fn cities(ui: &mut Ui, place: &mut Area, widget: &mut Widget) {
    let names: Vec<&str> = std::iter::once("None").chain(CITIES.iter().map(|(city, _)| *city)).collect();
    if widget.cities.is_empty() {
        widget.cities = ["New York", "London", "Dubai", "Tokyo"].map(String::from).into();
    }
    // The small one has a place for one.
    let count = if format(widget) == Format::Small { 1 } else { MOST_CITIES };
    let mut gone = None;
    for index in 0..count.min(widget.cities.len() + 1) {
        let at = widget.cities.get(index).and_then(|own| names.iter().position(|city| city == own)).unwrap_or(0);
        if let Some(chosen) = ui.choice(id("widget city").of(index), &place.cut_top(34.0), "City", &names, at) {
            match (chosen, widget.cities.get_mut(index)) {
                (0, _) => gone = Some(index),
                (_, Some(city)) => *city = names[chosen].into(),
                (_, None) => widget.cities.push(names[chosen].into()),
            }
        }
        place.cut_top(6.0);
    }
    // At least one stays, or it would show the usual ones again.
    if let Some(gone) = gone.filter(|gone| widget.cities.len() > 1 && *gone < widget.cities.len()) {
        widget.cities.remove(gone);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(scale: f32) -> Screen {
        let area = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        Screen { name: "a".into(), title: "A".into(), handle: 0, output: "A".into(), area, work: RECT { bottom: 1040, ..area }, main: true, scale }
    }

    #[test]
    fn new_ones_do_not_cover_others() {
        let screen = screen(1.0);
        let mut items: Vec<Widget> = Vec::new();
        for kind in KINDS {
            // Without a screen of its own it is on the main one.
            let mut new = Widget { kind, ..Widget::default() };
            (new.x, new.y) = free_place(&items, &new, std::slice::from_ref(&screen), 0);
            items.push(new);
        }
        let places: Vec<RECT> = items.iter().map(|item| place_of(item, &screen.work, 1.0, true)).collect();
        // Sixty small tiles fit on this screen, and all kinds together need fewer.
        for (index, one) in places.iter().enumerate() {
            assert!(one.left >= 12 && one.right <= 1908 && one.top >= 12 && one.bottom <= 1040, "{index} is outside");
            assert!(places[index + 1..].iter().all(|other| !meet(one, other)), "{index} covers another");
        }
        assert_eq!((places[0].top, 1920 - places[0].right), (22, 21), "the first one is in the corner");
    }

    #[test]
    fn what_was_put_on_the_grid_stays_there() {
        for scale in [1.0, 1.25, 1.5] {
            let screen = screen(scale);
            let mut widget = Widget { kind: WidgetKind::Weather, x: 0.31, y: 0.44, ..Widget::default() };
            let area = place_of(&widget, &screen.work, scale, true);
            put(&mut widget, &area, &screen.work);
            assert_eq!(place_of(&widget, &screen.work, scale, true), area, "at {scale}");
            // Also if the grid is switched off then.
            let free = place_of(&widget, &screen.work, scale, false);
            assert!((free.left - area.left).abs() <= 1 && (free.top - area.top).abs() <= 1);
        }
    }

    #[test]
    fn examples_are_small_enough_for_the_choice() {
        assert!(KINDS.iter().all(|kind| size(&sample(*kind)).1 <= UNIT));
    }
}
