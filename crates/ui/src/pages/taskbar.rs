//! The taskbar: ready-made looks, everything about them one by one, the dock, and the options that
//! Windows has itself but spreads over several places.

use super::{card, row, ROW};
use crate::app::Shared;
use crate::area::Area;
use crate::colours::{Colour, ACCENTS};
use crate::paint::Font;
use crate::ui::{icon, id, Cursor, Kind, Role, Ui};
use lite_bar::is_windows_11;
use lite_bar::options::{WindowsOption, WindowsTaskbar};
use lite_core::settings::{Arrangement, BarShape, BarStyle, Readout, Taskbar, Tint};

#[derive(Default)]
pub struct TaskbarPage {
    /// What Windows uses now; asked when the page is opened.
    options: Option<(Vec<(WindowsOption, u32)>, bool)>,
}

const ARRANGEMENTS: [(Arrangement, &str); 4] = [
    (Arrangement::Left, "As Windows"),
    (Arrangement::Programs, "Programs centred"),
    (Arrangement::Centre, "All centred"),
    (Arrangement::Dock, "Dock"),
];
const STYLES: [(BarStyle, &str); 5] = [
    (BarStyle::Usual, "As Windows"),
    (BarStyle::Clear, "Clear"),
    (BarStyle::Blur, "Blur"),
    (BarStyle::Glass, "Glass"),
    (BarStyle::Solid, "Solid"),
];
const SHAPES: [(BarShape, &str); 3] = [(BarShape::Whole, "Whole"), (BarShape::Rounded, "Rounded"), (BarShape::Islands, "Islands")];

/// Looks to begin with. Size, colours and all else stay as the user has them.
const LOOKS: [(&str, Arrangement, BarStyle, BarShape, u8); 6] = [
    ("Clear", Arrangement::Centre, BarStyle::Clear, BarShape::Whole, 0),
    ("Glass", Arrangement::Left, BarStyle::Glass, BarShape::Whole, 55),
    ("Centred", Arrangement::Centre, BarStyle::Glass, BarShape::Whole, 60),
    ("Floating", Arrangement::Centre, BarStyle::Clear, BarShape::Rounded, 80),
    ("Islands", Arrangement::Centre, BarStyle::Clear, BarShape::Islands, 80),
    ("Mac dock", Arrangement::Dock, BarStyle::Clear, BarShape::Islands, 45),
];

fn place_in<T: PartialEq>(list: &[(T, &str)], value: &T) -> usize {
    list.iter().position(|(known, _)| known == value).unwrap_or(0)
}

/// How a bar looks, in parts of its width: the piece from, to, and what is on it.
fn pieces(bar: &Taskbar) -> Vec<(f32, f32)> {
    let docked = bar.arrangement == Arrangement::Dock;
    match bar.shape {
        _ if docked => vec![(0.33, 0.67), (0.86, 1.0)],
        BarShape::Whole | BarShape::Rounded => vec![(0.0, 1.0)],
        BarShape::Islands => match bar.arrangement {
            Arrangement::Left => vec![(0.0, 0.42), (0.86, 1.0)],
            Arrangement::Programs => vec![(0.0, 0.12), (0.36, 0.64), (0.86, 1.0)],
            _ => vec![(0.3, 0.7), (0.86, 1.0)],
        },
    }
}

/// The numbers on the taskbar, which open the panel.
fn readout(ui: &mut Ui, place: &mut Area, readout: &mut Readout) {
    let rows = if readout.active { 6.0 } else { 1.0 };
    card(ui, place, "Computer load", "Small numbers beside the clock. A click on them opens a panel with graphs and details.", rows * ROW, |ui, mut area| {
        let control = row(ui, &mut area, "Show it on the taskbar", "", 60.0);
        ui.switch(id("readout on"), &control, "Show it on the taskbar", &mut readout.active);
        if !readout.active {
            return;
        }
        for (name, about, on) in [
            ("Processor", "", &mut readout.processor),
            ("Graphics", "", &mut readout.graphics),
            ("Memory", "", &mut readout.memory),
            ("Temperature", "Of the graphics chip. Windows tells that of the processor only to drivers.", &mut readout.heat),
            ("Fahrenheit", "", &mut readout.fahrenheit),
        ] {
            let control = row(ui, &mut area, name, about, 60.0);
            ui.switch(id("readout").of(name), &control, name, on);
        }
    });
}

impl TaskbarPage {
    pub fn opened(&mut self) {
        self.options = None;
    }

    pub fn draw(&mut self, ui: &mut Ui, area: Area, shared: &mut Shared) {
        ui.scroll(id("taskbar"), &area, |ui, content| {
            let wide = (content.w - 48.0).min(860.0);
            let mut place = Area { x: content.x + (content.w - wide) / 2.0, w: wide, ..content };
            place.cut_top(22.0);
            let top = content.y;
            readout(ui, &mut place, &mut shared.model.settings.readout);
            self.first(ui, &mut place, shared);
            let bar = &mut shared.model.settings.taskbar;
            if bar.active && !is_windows_11() {
                self.arrangement(ui, &mut place, bar);
                self.look(ui, &mut place, bar);
            }
            self.windows(ui, &mut place, shared);
            place.y - top + 10.0
        });
    }

    fn first(&mut self, ui: &mut Ui, place: &mut Area, shared: &mut Shared) {
        if is_windows_11() {
            let about = "Windows 11 draws its taskbar in another way, and Lite Engine does not reach into it.";
            card(ui, place, "Taskbar & dock", about, 24.0, |ui, area| {
                let c = *ui.colours;
                ui.text("The dock and the looks are for Windows 10. The options of Windows below work on both.", Font::TEXT, &area, c.dim);
            });
            shared.model.settings.taskbar.active = false;
            return;
        }
        let active = shared.model.settings.taskbar.active;
        let high = ROW + if active { 190.0 + 14.0 + 40.0 } else { 0.0 };
        card(ui, place, "Taskbar & dock", "Can be undone at any time. Nothing of Windows is changed for good.", high, |ui, mut area| {
            let control = row(ui, &mut area, "Let Lite Engine shape the taskbar", "", 60.0);
            let bar = &mut shared.model.settings.taskbar;
            if ui.switch(id("bar on"), &control, "Let Lite Engine shape the taskbar", &mut bar.active) && *bar == (Taskbar { active: true, ..Taskbar::default() }) {
                // Something should be there to be seen when it is switched on for the first time.
                choose(bar, 1);
            }
            if !active {
                return;
            }
            preview(ui, &area.cut_top(190.0), shared);
            area.cut_top(14.0);
            let bar = &mut shared.model.settings.taskbar;
            let line = area.cut_top(36.0);
            for (index, place) in line.columns(LOOKS.len(), 8.0).enumerate() {
                let (name, arrangement, style, shape, strength) = LOOKS[index];
                let chosen = (bar.arrangement, bar.style, bar.shape, bar.strength) == (arrangement, style, shape, strength);
                if ui.button(id("bar look").of(index), &place, "", name, if chosen { Kind::Main } else { Kind::Plain }, true) {
                    choose(bar, index);
                }
            }
        });
    }

    fn arrangement(&mut self, ui: &mut Ui, place: &mut Area, bar: &mut Taskbar) {
        let docked = bar.arrangement == Arrangement::Dock;
        let (about, rows) = match bar.arrangement {
            Arrangement::Dock => ("Icons that grow under the pointer, with previews. The clock stays where it is.", 3.0),
            _ => ("Where Start and the programs stand.", 1.0),
        };
        card(ui, place, "Arrangement", about, rows * ROW, |ui, mut area| {
            let control = area.cut_top(ROW).middle(area.w, 34.0);
            if let Some(chosen) = ui.tabs(id("arrangement"), &control, &ARRANGEMENTS.map(|(_, name)| name), place_in(&ARRANGEMENTS, &bar.arrangement)) {
                bar.arrangement = ARRANGEMENTS[chosen].0;
            }
            if !docked {
                return;
            }
            for (name, about, value, range, unit) in [
                ("Size of the icons", "", &mut bar.icons, (24.0, 64.0), ""),
                ("Growth under the pointer", "100 % stays as it is", &mut bar.zoom, (100.0, 220.0), " %"),
            ] {
                let control = row(ui, &mut area, name, about, 320.0);
                let mut now = f32::from(*value);
                if ui.slider(id(name), &control, name, &mut now, range, 2.0, &format!("{value}{unit}")) {
                    *value = now as u16;
                }
            }
        });
    }

    fn look(&mut self, ui: &mut Ui, place: &mut Area, bar: &mut Taskbar) {
        let docked = bar.arrangement == Arrangement::Dock;
        let pieces = docked || bar.shape != BarShape::Whole;
        let own = bar.tint == Tint::Own;
        let rows = 4.0 + if docked { -1.0 } else { 0.0 } + if pieces { 2.0 } else { 1.0 } + if own { 1.0 } else { 0.0 };
        card(ui, place, "Look", "", rows * ROW, |ui, mut area| {
            let c = *ui.colours;
            if !docked {
                let control = row(ui, &mut area, "Shape", "", 460.0);
                if let Some(chosen) = ui.tabs(id("bar shape"), &control, &SHAPES.map(|(_, name)| name), place_in(&SHAPES, &bar.shape)) {
                    bar.shape = SHAPES[chosen].0;
                }
            }
            if !pieces {
                let control = row(ui, &mut area, "Material", "", 460.0);
                if let Some(chosen) = ui.tabs(id("bar style"), &control, &STYLES.map(|(_, name)| name), place_in(&STYLES, &bar.style)) {
                    bar.style = STYLES[chosen].0;
                }
            }
            let tints = [(Tint::Theme, "Light or dark"), (Tint::Accent, "Accent"), (Tint::Own, "Own")];
            let control = row(ui, &mut area, "Colour", "", 460.0);
            if let Some(chosen) = ui.tabs(id("bar tint"), &control, &tints.map(|(_, name)| name), place_in(&tints, &bar.tint)) {
                bar.tint = tints[chosen].0;
            }
            if own {
                let mut control = row(ui, &mut area, "Own colour", "", 460.0);
                for (index, (name, colour)) in ACCENTS.into_iter().chain(DEEP).enumerate() {
                    let dot = control.cut_left(26.0).middle(24.0, 24.0);
                    control.cut_left(10.0);
                    let own = id("bar colour").of(index);
                    let chosen = bar.colour == colour;
                    let touch = ui.touch(own, &dot, Role::Choice, name, if chosen { "chosen" } else { "" });
                    ui.paint.fill(&dot, 12.0, Colour([colour[0], colour[1], colour[2], 255].map(|part| f32::from(part) / 255.0)));
                    let on = ui.moving(own, 0, if chosen { 1.0 } else { f32::from(u8::from(touch.hover || touch.focus)) * 0.4 });
                    ui.paint.frame(&dot.inside(-4.0), 16.0, 2.0, c.text.at(on));
                    ui.tip(own, &dot, &touch, name);
                    if touch.hover {
                        ui.cursor = Cursor::Hand;
                    }
                    if touch.clicked {
                        bar.colour = colour;
                    }
                }
            }
            let mut slide = |ui: &mut Ui, name: &str, about: &str, value: &mut u8, most: f32, unit: &str| {
                let control = row(ui, &mut area, name, about, 320.0);
                let mut now = f32::from(*value);
                if ui.slider(id(name), &control, name, &mut now, (0.0, most), 1.0, &format!("{value}{unit}")) {
                    *value = now as u8;
                }
            };
            slide(ui, "Strength of the colour", "0 % is fully clear", &mut bar.strength, 100.0, " %");
            if pieces {
                slide(ui, "Round corners", "", &mut bar.roundness, 20.0, "");
                slide(ui, "Space around", "", &mut bar.gap, 5.0, "");
            }
            let name = "Solid while a window is maximised";
            let control = row(ui, &mut area, name, "", 60.0);
            ui.switch(id(name), &control, name, &mut bar.fill_when_maximised);
        });
    }

    fn windows(&mut self, ui: &mut Ui, place: &mut Area, shared: &mut Shared) {
        let windows = WindowsTaskbar::new(shared.model.home.folder());
        let (options, changed) = self.options.get_or_insert_with(|| {
            let known = WindowsOption::ALL.into_iter().filter(|option| option.available());
            (known.map(|option| (option, windows.get(option))).collect(), windows.changed())
        });
        let rows = options.len() as f32 + f32::from(u8::from(*changed));
        let (mut wish, mut undo) = (None, false);
        card(ui, place, "Options of Windows", "They stay when Lite Engine is closed. What they were before is kept.", rows * ROW, |ui, mut area| {
            for (option, value) in options.iter() {
                let (name, about, choices) = words(*option);
                if choices.is_empty() {
                    let control = row(ui, &mut area, name, about, 60.0);
                    let mut on = *value == 1;
                    if ui.switch(id(name), &control, name, &mut on) {
                        wish = Some((*option, u32::from(on)));
                    }
                } else {
                    let control = row(ui, &mut area, name, about, 210.0);
                    if let Some(chosen) = ui.choice(id(name), &control, name, choices, *value as usize) {
                        wish = Some((*option, chosen as u32));
                    }
                }
            }
            if *changed {
                let control = row(ui, &mut area, "Back to how it was", "Before the first change here", 120.0);
                undo = ui.button(id("bar undo"), &control, icon::REFRESH, "Undo", Kind::Plain, true);
            }
        });
        let done = match wish {
            _ if undo => windows.undo(),
            Some((option, value)) => windows.set(option, value),
            None => return,
        };
        if let Err(error) = done {
            ui.memory.toast(format!("Windows did not accept the change: {error}"), true);
        }
        self.options = None;
    }
}

const DEEP: [(&str, [u8; 3]); 5] = [
    ("Black", [0x08, 0x09, 0x0C]),
    ("Night", [0x14, 0x20, 0x3A]),
    ("Forest", [0x12, 0x33, 0x26]),
    ("Wine", [0x3D, 0x12, 0x22]),
    ("White", [0xFF, 0xFF, 0xFF]),
];

fn choose(bar: &mut Taskbar, look: usize) {
    let (_, arrangement, style, shape, strength) = LOOKS[look];
    (bar.arrangement, bar.style, bar.shape, bar.strength) = (arrangement, style, shape, strength);
}

fn words(option: WindowsOption) -> (&'static str, &'static str, &'static [&'static str]) {
    match option {
        WindowsOption::Search => ("Search", "", &["Hidden", "Only an icon", "A box"]),
        WindowsOption::Combine => ("Group the buttons of a program", "", &["Always", "When it is full", "Never"]),
        WindowsOption::SmallIcons => ("Small buttons", "The taskbar becomes lower", &[]),
        WindowsOption::TaskView => ("Button for Task View", "", &[]),
        WindowsOption::Seconds => ("Seconds in the clock", "Windows then draws it every second", &[]),
        WindowsOption::Alignment => ("Start and programs", "", &["On the left", "In the middle"]),
        WindowsOption::AutoHide => ("Hide the taskbar when it is not needed", "", &[]),
        WindowsOption::LightBar => ("Light taskbar", "With dark text", &[]),
        WindowsOption::AllScreens => ("Taskbar on every screen", "", &[]),
    }
}

/// The lower part of a screen, with the wallpaper that is on now.
fn preview(ui: &mut Ui, area: &Area, shared: &mut Shared) {
    let c = *ui.colours;
    let shown = shared.model.shown().item;
    let file = shown.and_then(|item| shared.model.library.find(&item).map(|item| item.file.clone()));
    ui.paint.clip(area);
    match file {
        Some(file) => shared.picture(ui, &file, area, 10.0, icon::PICTURE, 1.0),
        None => ui.paint.fill(area, 10.0, c.accent.mix(Colour::hex(0x10_18_28), 0.55)),
    }
    ui.paint.unclip();
    let bar = &shared.model.settings.taskbar;
    let light = c.light;
    let tint = match bar.tint {
        Tint::Theme if light => Colour::hex(0xF3_F3_F3),
        Tint::Theme => Colour::hex(0x14_16_18),
        Tint::Accent => c.accent,
        Tint::Own => Colour([bar.colour[0], bar.colour[1], bar.colour[2], 255].map(|part| f32::from(part) / 255.0)),
    };
    let docked = bar.arrangement == Arrangement::Dock;
    let cut = docked || bar.shape != BarShape::Whole;
    let solid = match bar.style {
        _ if cut => f32::from(bar.strength) / 100.0,
        BarStyle::Usual => 0.92,
        BarStyle::Solid => 1.0,
        _ => f32::from(bar.strength) / 100.0,
    };
    let high = 34.0;
    let strip = Area::new(area.x, area.bottom() - high, area.w, high);
    let (gap, round) = if cut { (f32::from(bar.gap) * 0.85, f32::from(bar.roundness) * 0.85) } else { (0.0, 0.0) };
    for (from, to) in pieces(bar) {
        let own = id("bar piece").of((from * 100.0) as u32);
        let from = ui.moving(own, 0, from);
        let piece = Area::new(strip.x + strip.w * from, strip.y, strip.w * (to - from), high).within(if cut { gap * 2.0 } else { 0.0 }, gap);
        ui.paint.fill(&piece, round.min(piece.h / 2.0), tint.at(solid));
    }
    // Start and the programs, and the clock.
    let icon_side = if docked { f32::from(bar.icons) * 0.55 } else { 16.0 };
    let step = icon_side + if docked { 5.0 } else { 14.0 };
    let count = 7;
    let all = count as f32 * step;
    let middle = area.x + (area.w - all) / 2.0;
    let left = ui.moving(id("bar programs"), 0, match bar.arrangement {
        Arrangement::Left | Arrangement::Programs => area.x + 14.0,
        _ => middle,
    });
    let first = ui.moving(id("bar programs"), 1, match bar.arrangement {
        Arrangement::Left => area.x + 14.0 + step,
        Arrangement::Programs => middle,
        _ => middle + step,
    });
    let base = strip.bottom() - 9.0;
    let zoom = f32::from(bar.zoom) / 100.0;
    let grown = |index: usize| match index {
        _ if !docked => 1.0,
        3 => zoom,
        2 | 4 => 1.0 + (zoom - 1.0) * 0.45,
        _ => 1.0,
    };
    // The others make room for those that grow, to both sides.
    let mut x = first - (0..count).map(|index| (grown(index) - 1.0) * icon_side).sum::<f32>() / 2.0;
    for index in 0..count {
        let side = icon_side * grown(index);
        let at = match index {
            0 if docked => x - step,
            0 => left,
            _ => x,
        };
        if index > 0 {
            x += side + step - icon_side;
        }
        let [r, g, b] = ACCENTS[index % ACCENTS.len()].1;
        let colour = match index {
            0 if light => Colour::hex(0x30_38_48),
            0 => Colour::hex(0xF0_F4_FA),
            _ => Colour([r, g, b, 255].map(|part| f32::from(part) / 255.0)),
        };
        ui.paint.fill(&Area::new(at, base - side, side, side), side * 0.24, colour);
    }
    let text = if light { Colour::hex(0x10_14_1C) } else { Colour::hex(0xFF_FF_FF) };
    ui.text("12:30", Font::SMALL, &Area::new(strip.right() - 56.0, strip.y, 40.0, high), text);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_stand_side_by_side() {
        for (arrangement, _) in ARRANGEMENTS {
            for (shape, _) in SHAPES {
                let pieces = pieces(&Taskbar { arrangement, shape, ..Taskbar::default() });
                assert!(pieces.iter().all(|(from, to)| from < to));
                assert!(pieces.windows(2).all(|pair| pair[0].1 < pair[1].0));
                assert_eq!(pieces.last().unwrap().1, 1.0);
            }
        }
    }

    #[test]
    fn every_look_changes_something() {
        for index in 0..LOOKS.len() {
            let mut bar = Taskbar::default();
            choose(&mut bar, index);
            assert_ne!(bar, Taskbar::default());
        }
    }
}
