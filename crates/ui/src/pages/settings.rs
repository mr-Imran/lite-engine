//! Looks, rules for pausing, changing wallpapers, and what this program is.

use super::{card, row, ROW};
use crate::app::{Later, Shared};
use crate::area::Area;
use crate::colours::{Colour, ACCENTS};
use crate::paint::{Font, Side};
use crate::ui::{icon, id, Cursor, Kind, Role, Ui};
use crate::updates::{self, Stage};
use crate::window::clipboard;
use lite_core::settings::{program_name, OnBattery, Order, Theme};
use lite_desktop::sign_in;

#[derive(Default)]
pub struct SettingsPage {
    program: String,
    /// Whether it starts with Windows; asked when the page is opened.
    starts: Option<bool>,
}

/// Who makes this, as shown in the window.
pub const MAKER: (&str, &str, &str) = ("Imran", "https://github.com/mr-imran", "https://imrann.my.id");

const EVERY: [(u32, &str); 9] = [
    (0, "Only by hand"),
    (1, "Every minute"),
    (5, "Every 5 minutes"),
    (15, "Every 15 minutes"),
    (30, "Every half hour"),
    (60, "Every hour"),
    (180, "Every 3 hours"),
    (720, "Twice a day"),
    (1440, "Once a day"),
];

const LIMITS: [(u16, &str); 6] = [(0, "As in the video"), (60, "At most 60"), (48, "At most 48"), (30, "At most 30"), (24, "At most 24"), (15, "At most 15")];

fn clock(minute: u16) -> String {
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

impl SettingsPage {
    pub fn draw(&mut self, ui: &mut Ui, area: Area, shared: &mut Shared) {
        ui.scroll(id("settings"), &area, |ui, content| {
            let wide = (content.w - 48.0).min(860.0);
            let mut place = Area { x: content.x + (content.w - wide) / 2.0, w: wide, ..content };
            place.cut_top(22.0);
            let top = content.y;
            if shared.updates.found().is_some() {
                self.updates(ui, &mut place, shared);
            }
            self.look(ui, &mut place, shared);
            self.start(ui, &mut place);
            self.rules(ui, &mut place, shared);
            self.turns(ui, &mut place, shared);
            self.day_night(ui, &mut place, shared);
            self.scenes(ui, &mut place, shared);
            if shared.updates.found().is_none() {
                self.updates(ui, &mut place, shared);
            }
            self.about(ui, &mut place, shared);
            place.y - top + 10.0
        });
    }

    fn look(&mut self, ui: &mut Ui, place: &mut Area, shared: &mut Shared) {
        let look = &mut shared.model.settings.look;
        card(ui, place, "Appearance", "", 2.0 * ROW, |ui, mut area| {
            let c = *ui.colours;
            let themes = [Theme::System, Theme::Light, Theme::Dark, Theme::Black];
            let at = themes.iter().position(|theme| *theme == look.theme).unwrap_or(0);
            let control = row(ui, &mut area, "Theme", "", 340.0);
            if let Some(theme) = ui.tabs(id("theme"), &control, &["As Windows", "Light", "Dark", "Black"], at) {
                look.theme = themes[theme];
            }
            let mut control = row(ui, &mut area, "Accent colour", "", 340.0);
            let choices = std::iter::once(("As Windows", None)).chain(ACCENTS.map(|(name, colour)| (name, Some(colour))));
            for (index, (name, colour)) in choices.enumerate() {
                let dot = control.cut_left(30.0).middle(24.0, 24.0);
                control.cut_left(10.0);
                let own = id("accent").of(index);
                let chosen = look.accent == colour;
                let touch = ui.touch(own, &dot, Role::Choice, name, if chosen { "chosen" } else { "" });
                match colour {
                    Some([r, g, b]) => ui.paint.fill(&dot, 12.0, Colour([r, g, b, 255].map(|part| f32::from(part) / 255.0))),
                    None => {
                        ui.paint.fill(&dot, 12.0, c.field);
                        ui.text(icon::SCREEN, Font::ICON.sized(11.0), &dot, c.dim);
                    }
                }
                let on = ui.moving(own, 0, if chosen { 1.0 } else { f32::from(u8::from(touch.hover || touch.focus)) * 0.4 });
                ui.paint.frame(&dot.inside(-4.0), 16.0, 2.0, c.text.at(on));
                ui.tip(own, &dot, &touch, name);
                if touch.hover {
                    ui.cursor = Cursor::Hand;
                }
                if touch.clicked {
                    look.accent = colour;
                }
            }
        });
    }

    fn start(&mut self, ui: &mut Ui, place: &mut Area) {
        let mut on = *self.starts.get_or_insert_with(sign_in::starts);
        card(ui, place, "Start", "", ROW, |ui, mut area| {
            let control = row(ui, &mut area, "Start with Windows", "Only the small service, not this window", 60.0);
            if ui.switch(id("sign in with windows"), &control, "Start with Windows", &mut on) {
                let own = std::env::current_exe().unwrap_or_default();
                let command = format!("\"{}\" --background", own.display());
                if sign_in::set(on.then_some(command.as_str())).is_err() {
                    ui.memory.toast("Windows does not allow to change this.", true);
                }
                self.starts = None;
            }
        });
    }

    fn rules(&mut self, ui: &mut Ui, place: &mut Area, shared: &mut Shared) {
        let settings = &mut shared.model.settings;
        let chips = settings.pause.programs.len().div_ceil(3) as f32 * 36.0;
        let about = "A wallpaper that nobody can see stands still and costs nothing.";
        card(ui, place, "Saving power", about, 6.0 * ROW + chips, |ui, mut area| {
            let rules = &mut settings.pause;
            let switch = |ui: &mut Ui, area: &mut Area, name: &str, about: &str, on: &mut bool| {
                let control = row(ui, area, name, about, 60.0);
                ui.switch(id(name), &control, name, on);
            };
            switch(ui, &mut area, "Pause when windows cover the desktop", "Every screen for itself", &mut rules.when_covered);
            switch(ui, &mut area, "Pause for games and films in full screen", "", &mut rules.in_full_screen);
            let ways = [OnBattery::Slow, OnBattery::Pause, OnBattery::Play];
            let at = ways.iter().position(|way| *way == rules.on_battery).unwrap_or(0);
            let control = row(ui, &mut area, "When Windows saves battery", "", 210.0);
            if let Some(way) = ui.choice(id("battery"), &control, "Battery", &["Half as many pictures", "Pause", "Go on as usual"], at) {
                rules.on_battery = ways[way];
            }
            let play = &mut settings.playback;
            let at = LIMITS.iter().position(|(limit, _)| *limit == play.frame_limit).unwrap_or(0);
            let control = row(ui, &mut area, "Pictures per second", "Fewer need less power", 210.0);
            if let Some(limit) = ui.choice(id("limit"), &control, "Pictures per second", &LIMITS.map(|(_, name)| name), at) {
                play.frame_limit = LIMITS[limit].0;
            }
            switch(ui, &mut area, "Silent when something else can be heard", "Music, films and calls come first", &mut play.quiet_for_others);
            let mut control = row(ui, &mut area, "Pause for these programs", "While their window is in front", 320.0);
            let add = control.cut_right(70.0);
            control.cut_right(8.0);
            ui.field(id("program"), &control, "", "game.exe", &mut self.program, &clipboard());
            let name = program_name(&self.program);
            let enter = ui.memory.writes() && ui.has(crate::ui::Key::Enter);
            if (ui.button(id("program add"), &add, "", "Add", Kind::Plain, !name.is_empty()) || enter) && !name.is_empty() {
                rules.programs.push(name);
                self.program.clear();
            }
            let c = *ui.colours;
            let mut gone = None;
            for (row, names) in rules.programs.chunks(3).enumerate() {
                let line = area.cut_top(36.0);
                for (column, (name, place)) in names.iter().zip(line.columns(3, 8.0)).enumerate() {
                    let mut chip = place.within(0.0, 3.0);
                    ui.paint.fill(&chip, 6.0, c.field);
                    let close = chip.cut_right(30.0);
                    ui.text(name, Font::TEXT.sized(13.0), &chip.within(10.0, 0.0), c.text);
                    if ui.sign(id("program gone").of(name), &close, icon::CLOSE, &format!("Remove {name}"), Kind::Quiet) {
                        gone = Some(row * 3 + column);
                    }
                }
            }
            if let Some(index) = gone {
                rules.programs.remove(index);
            }
        });
    }

    fn turns(&mut self, ui: &mut Ui, place: &mut Area, shared: &mut Shared) {
        let model = &mut shared.model;
        let active = model.settings.rotation.active;
        let rows = if active { 5.0 } else { 1.0 };
        let about = "The favourites, or everything, one after the other.";
        card(ui, place, "Change the wallpaper by itself", about, rows * ROW, |ui, mut area| {
            let control = row(ui, &mut area, "Take turns", "", 60.0);
            let rules = &mut model.settings.rotation;
            let liked: Vec<String> = model.library.items.iter().filter(|item| item.favourite).map(|item| item.id.clone()).collect();
            let all: Vec<String> = model.library.items.iter().map(|item| item.id.clone()).collect();
            if ui.switch(id("turns"), &control, "Take turns", &mut rules.active) && rules.active {
                rules.items = if liked.len() > 1 { liked.clone() } else { all.clone() };
                (model.settings.wallpaper.running, model.settings.day_night.active) = (true, false);
            }
            if !active {
                return;
            }
            let control = row(ui, &mut area, "Which ones", &format!("{} wallpapers", rules.items.len()), 210.0);
            let which = usize::from(rules.items != liked);
            if let Some(chosen) = ui.choice(id("which"), &control, "Which ones", &["The favourites", "The whole library"], which) {
                rules.items = if chosen == 0 { liked } else { all };
                if chosen == 0 && rules.items.is_empty() {
                    ui.memory.toast("There are no favourites yet. Mark some with the star in the library.", false);
                }
            }
            let at = EVERY.iter().position(|(every, _)| *every == rules.every).unwrap_or(4);
            let control = row(ui, &mut area, "When", "", 210.0);
            if let Some(every) = ui.choice(id("every"), &control, "When", &EVERY.map(|(_, name)| name), at) {
                rules.every = EVERY[every].0;
            }
            let control = row(ui, &mut area, "In random order", "Every one has its turn before one comes again", 60.0);
            let mut random = rules.order == Order::Shuffled;
            if ui.switch(id("random"), &control, "In random order", &mut random) {
                rules.order = if random { Order::Shuffled } else { Order::InTurn };
            }
            let control = row(ui, &mut area, "Another one at every sign-in", "", 60.0);
            ui.switch(id("sign in"), &control, "Another one at every sign-in", &mut rules.at_sign_in);
        });
    }

    fn day_night(&mut self, ui: &mut Ui, place: &mut Area, shared: &mut Shared) {
        let model = &mut shared.model;
        let active = model.settings.day_night.active;
        let rows = if active { 3.0 } else { 1.0 };
        card(ui, place, "Day and night", "One wallpaper for the light, one for the dark.", rows * ROW, |ui, mut area| {
            let both = &mut model.settings.day_night;
            let control = row(ui, &mut area, "Change with the time of day", "", 60.0);
            if ui.switch(id("day night"), &control, "Change with the time of day", &mut both.active) && both.active {
                (model.settings.wallpaper.running, model.settings.rotation.active) = (true, false);
            }
            if !active {
                return;
            }
            let names: Vec<&str> = std::iter::once("What is chosen").chain(model.library.items.iter().map(|item| item.title.as_str())).collect();
            for (name, item, begins) in [("Day", &mut both.day, &mut both.day_begins), ("Night", &mut both.night, &mut both.night_begins)] {
                let mut control = row(ui, &mut area, name, "", 460.0);
                let time = control.cut_right(190.0);
                control.cut_right(14.0);
                let at = item.as_ref().and_then(|id| model.library.items.iter().position(|known| known.id == *id)).map_or(0, |at| at + 1);
                if let Some(chosen) = ui.choice(id(name), &control, name, &names, at) {
                    *item = chosen.checked_sub(1).map(|index| model.library.items[index].id.clone());
                }
                let mut minute = f32::from(*begins);
                if ui.slider(id(name).of("time"), &time, &format!("{name} begins"), &mut minute, (0.0, 1425.0), 15.0, &clock(*begins)) {
                    *begins = minute as u16;
                }
            }
        });
    }

    fn scenes(&mut self, ui: &mut Ui, place: &mut Area, shared: &mut Shared) {
        let scenes = &mut shared.model.settings.scenes;
        card(ui, place, "Scenes and web pages", "Wallpapers that were made with Wallpaper Engine.", 2.0 * ROW, |ui, mut area| {
            let control = row(ui, &mut area, "They may follow the pointer", "", 60.0);
            ui.switch(id("scenes pointer"), &control, "They may follow the pointer", &mut scenes.interactive);
            let control = row(ui, &mut area, "They may move to music", "Needs a little more power, since it listens all the time", 60.0);
            ui.switch(id("scenes music"), &control, "They may move to music", &mut scenes.hears);
        });
    }

    fn updates(&mut self, ui: &mut Ui, place: &mut Area, shared: &mut Shared) {
        let found = shared.updates.found().cloned();
        let news = found.as_ref().map_or(0, |release| release.news.len());
        let high = 2.0 * ROW + news as f32 * 20.0;
        card(ui, place, "Updates", "", high, |ui, mut area| {
            let c = *ui.colours;
            let updates = &mut shared.updates;
            let name = if found.is_some() { "A new version" } else { "Newest version" };
            let mut control = row(ui, &mut area, name, &updates.says(), 250.0);
            let own = id("update");
            match (updates.stage().clone(), &found) {
                (Stage::Loading(done), Some(release)) => {
                    let all = release.setup.as_ref().map_or(1, |setup| setup.size.max(1));
                    if ui.button(own.of("stop"), &control.cut_right(90.0), "", "Cancel", Kind::Plain, true) {
                        updates.stop();
                    }
                    control.cut_right(12.0);
                    let bar = control.middle(control.w, 6.0);
                    ui.paint.fill(&bar, 3.0, c.field);
                    ui.paint.fill(&Area { w: bar.w * (done as f32 / all as f32).min(1.0), ..bar }, 3.0, c.accent);
                }
                (_, Some(release)) => {
                    let main = if release.setup.is_some() { "Update now" } else { "Open its page" };
                    if ui.button(own, &control.cut_right(130.0), "", main, Kind::Main, !updates.busy()) {
                        if release.setup.is_some() {
                            updates.load();
                        } else {
                            shared.later.push(Later::Visit(release.page.clone()));
                        }
                    }
                    control.cut_right(8.0);
                    if ui.button(own.of("page"), &control.cut_right(110.0), "", "What is new", Kind::Quiet, true) {
                        shared.later.push(Later::Visit(release.page.clone()));
                    }
                }
                _ => {
                    if ui.button(own, &control.cut_right(110.0), "", "Look now", Kind::Plain, !updates.busy()) {
                        updates.look(true);
                    }
                }
            }
            for line in found.iter().flat_map(|release| &release.news) {
                ui.text(&format!("·  {line}"), Font::TEXT.sized(13.0), &area.cut_top(20.0), c.dim);
            }
            let control = row(ui, &mut area, "Look for new versions", "Asks GitHub once a day, when this window is opened", 60.0);
            ui.switch(id("updates look"), &control, "Look for new versions", &mut shared.model.settings.updates.look);
        });
    }

    fn about(&mut self, ui: &mut Ui, place: &mut Area, shared: &mut Shared) {
        card(ui, place, "About", "", 96.0, |ui, mut area| {
            let c = *ui.colours;
            crate::logo::draw(ui, &area.cut_left(72.0).middle(56.0, 56.0));
            area.cut_left(16.0);
            let mut right = area.cut_right(250.0);
            area.cut_top(16.0);
            ui.text(&format!("Lite Engine {}", updates::OWN), Font::HEAD, &area.cut_top(24.0), c.text);
            ui.text(&format!("Made by {}. Free software, GPL-2.0-or-later.", MAKER.0), Font::TEXT.sized(13.0), &area.cut_top(20.0), c.dim);
            ui.text("Nothing is sent anywhere about you or this computer.", Font::SMALL, &area.cut_top(18.0), c.dim);
            right.cut_top(12.0);
            for (sign, name, address) in [(icon::WORLD, "imrann.my.id", MAKER.2), ("", "github.com/mr-imran", MAKER.1)] {
                let line = right.cut_top(34.0);
                let own = id(address);
                let touch = ui.touch(own, &line, Role::Link, name, "");
                let hover = ui.moving(own, 0, f32::from(u8::from(touch.hover || touch.focus)));
                ui.paint.fill(&line, 6.0, c.field.at(hover));
                let mut inner = line.within(12.0, 0.0);
                let mark = inner.cut_left(16.0);
                if sign.is_empty() {
                    ui.paint.shape(crate::outline::GITHUB, 24.0, &mark.middle(16.0, 16.0), c.text);
                } else {
                    ui.text(sign, Font::ICON.sized(15.0), &mark, c.text);
                }
                inner.cut_left(10.0);
                ui.text(name, Font::TEXT.side(Side::Start), &inner, c.accent_text);
                if touch.hover {
                    ui.cursor = Cursor::Hand;
                }
                if touch.clicked {
                    shared.later.push(Later::Visit(address.into()));
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_written_as_on_a_clock() {
        assert_eq!([0, 425, 1425].map(clock), ["00:00", "07:05", "23:45"]);
    }
}
