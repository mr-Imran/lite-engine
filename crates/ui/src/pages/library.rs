//! All wallpapers as tiles, and on the right what can be done with the chosen one.

use super::options::Options;
use crate::app::{search_id, Later, Shared};
use crate::area::{Area, Tiles};
use crate::paint::{Font, Side};
use crate::ui::{icon, id, Cursor, Key, Kind as Look, Role, Ui};
use crate::window::clipboard;
use lite_core::library::{Item, Kind};
use lite_core::settings::{Fit, Spread};
use std::path::PathBuf;

const SIDE: f32 = 320.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Filter {
    #[default]
    All,
    Favourites,
    Videos,
    Scenes,
    Web,
    Pictures,
}

const FILTERS: [(Filter, &str); 6] = [
    (Filter::All, "All"),
    (Filter::Favourites, "Favourites"),
    (Filter::Videos, "Videos"),
    (Filter::Scenes, "Scenes"),
    (Filter::Web, "Web"),
    (Filter::Pictures, "Pictures"),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Sort {
    #[default]
    Newest,
    Name,
    Kind,
}

#[derive(Default)]
pub struct LibraryPage {
    search: String,
    filter: Filter,
    sort: Sort,
    chosen: Option<String>,
    /// The name is being changed.
    title: Option<String>,
    menu_for: Option<String>,
    options: Options,
    /// What other programs have that is not in the library, for the menu that is open.
    elsewhere: Vec<(&'static str, Vec<PathBuf>)>,
    /// To be said with the next frame.
    told: Option<String>,
}

pub(crate) fn sign(kind: Kind) -> &'static str {
    match kind {
        Kind::Video => icon::PLAY,
        Kind::Animation => icon::REFRESH,
        Kind::Picture => icon::PICTURE,
        Kind::Scene => icon::WIDGET,
        Kind::Web => icon::WORLD,
    }
}

fn named(kind: Kind) -> &'static str {
    match kind {
        Kind::Video => "Video",
        Kind::Animation => "GIF",
        Kind::Picture => "Picture",
        Kind::Scene => "Scene",
        Kind::Web => "Web page",
    }
}

fn fits(item: &Item, filter: Filter, search: &str) -> bool {
    let kind = match filter {
        Filter::All => true,
        Filter::Favourites => item.favourite,
        Filter::Videos => matches!(item.kind, Kind::Video | Kind::Animation),
        Filter::Scenes => item.kind == Kind::Scene,
        Filter::Web => item.kind == Kind::Web,
        Filter::Pictures => item.kind == Kind::Picture,
    };
    let title = item.title.to_lowercase();
    kind && search.to_lowercase().split_whitespace().all(|word| title.contains(word))
}

/// The places of the items that are shown, in their order.
fn listed(items: &[Item], filter: Filter, sort: Sort, search: &str) -> Vec<usize> {
    let mut list: Vec<usize> = (0..items.len()).filter(|index| fits(&items[*index], filter, search)).collect();
    match sort {
        Sort::Newest => list.reverse(),
        Sort::Name => list.sort_by_cached_key(|index| items[*index].title.to_lowercase()),
        Sort::Kind => list.sort_by_cached_key(|index| (named(items[*index].kind), items[*index].title.to_lowercase())),
    }
    list
}

impl LibraryPage {
    pub fn add(&mut self, files: Vec<PathBuf>, shared: &mut Shared) {
        if files.is_empty() {
            return;
        }
        let (new, problems) = shared.model.add(&files);
        self.told = match problems.as_slice() {
            [] => None,
            [only] => Some(only.clone()),
            [first, ..] => Some(format!("{} of them could not be added. {first}", problems.len())),
        };
        if let Some(first) = new.first() {
            (self.chosen, self.filter) = (Some(first.clone()), Filter::All);
            self.search.clear();
        }
    }

    pub fn draw(&mut self, ui: &mut Ui, area: Area, shared: &mut Shared) {
        if let Some(told) = self.told.take() {
            ui.memory.toast(told, true);
        }
        let mut rest = area;
        let side = rest.cut_right(SIDE);
        if self.chosen.as_ref().is_none_or(|id| shared.model.library.find(id).is_none()) {
            let shown = shared.model.shown().item.filter(|id| shared.model.library.find(id).is_some());
            self.chosen = shown.or_else(|| shared.model.library.items.last().map(|item| item.id.clone()));
        }
        self.tools(ui, rest.cut_top(64.0).within(20.0, 14.0), shared);
        self.tiles(ui, rest, shared);
        self.side(ui, side, shared);
        if ui.input.ctrl && ui.has(Key::Letter('f')) {
            ui.memory.focus(search_id());
            ui.again = true;
        }
    }

    fn tools(&mut self, ui: &mut Ui, mut area: Area, shared: &mut Shared) {
        let add = area.cut_right(ui.wide(icon::ADD, "Add"));
        if ui.button(id("add"), &add, icon::ADD, "Add", Look::Main, true) {
            self.elsewhere = shared.model.elsewhere();
            let others: Vec<String> = self.elsewhere.iter().map(|(name, files)| format!("{} from {name}", files.len())).collect();
            let all: Vec<&str> = ["Files…", "A folder…"].into_iter().chain(others.iter().map(String::as_str)).collect();
            ui.open_menu(id("add menu"), add, &all);
        }
        match ui.answer(id("add menu")) {
            Some(0) => shared.later.push(Later::AddFiles),
            Some(1) => shared.later.push(Later::AddFolder),
            Some(chosen) => {
                let (_, found) = self.elsewhere.swap_remove(chosen - 2);
                self.add(found, shared);
            }
            None => {}
        }
        area.cut_right(10.0);
        let sorts = [Sort::Newest, Sort::Name, Sort::Kind];
        let at = sorts.iter().position(|sort| *sort == self.sort).unwrap_or(0);
        if let Some(sort) = ui.choice(id("sort"), &area.cut_right(130.0), "Order", &["Newest first", "By name", "By kind"], at) {
            self.sort = sorts[sort];
        }
        area.cut_right(10.0);
        ui.field(search_id(), &area.cut_left(220.0), icon::SEARCH, "Search", &mut self.search, &clipboard());
        area.cut_left(10.0);
        for (index, (filter, name)) in FILTERS.into_iter().enumerate() {
            let wide = ui.paint.measure(name, &Font::TEXT.sized(13.0), 1e4).0 + 24.0;
            if area.w < wide {
                break;
            }
            let place = area.cut_left(wide).within(0.0, 3.0);
            area.cut_left(4.0);
            let own = id("filter").of(index);
            let chosen = self.filter == filter;
            let touch = ui.touch(own, &place, Role::Choice, name, if chosen { "chosen" } else { "" });
            let c = *ui.colours;
            let (hover, on) = (ui.moving(own, 0, f32::from(u8::from(touch.hover))), ui.moving(own, 1, f32::from(u8::from(chosen))));
            ui.paint.fill(&place, 15.0, c.field.at(hover.max(on)).mix(c.accent.at(0.18), on));
            ui.text(name, Font::TEXT.sized(13.0).side(Side::Middle), &place, c.dim.mix(c.text, hover).mix(c.accent_text, on));
            if touch.focus {
                ui.paint.frame(&place.inside(-2.0), 16.0, 2.0, c.accent_text);
            }
            if touch.hover {
                ui.cursor = Cursor::Hand;
            }
            if touch.clicked {
                self.filter = filter;
                ui.memory.scroll_up(id("tiles"));
            }
        }
    }

    fn tiles(&mut self, ui: &mut Ui, area: Area, shared: &mut Shared) {
        let list = listed(&shared.model.library.items, self.filter, self.sort, &self.search);
        if list.is_empty() {
            return self.empty(ui, area, shared);
        }
        let inner = area.w - 40.0;
        let tiles = Tiles::new(list.len(), inner, 196.0, 14.0, 34.0);
        self.keys(ui, &list, &tiles, area.h, shared);
        ui.scroll(id("tiles"), &area, |ui, content| {
            let from = area.y - content.y;
            for index in tiles.seen(from - 20.0, from + area.h) {
                let item = shared.model.library.items[list[index]].clone();
                let place = tiles.place(index, content.x + 20.0, content.y + 4.0);
                self.tile(ui, &place, &item, shared);
            }
            tiles.height() + 24.0
        });
        self.menu(ui, shared);
    }

    fn keys(&mut self, ui: &mut Ui, list: &[usize], tiles: &Tiles, high: f32, shared: &mut Shared) {
        if ui.memory.writes() {
            return;
        }
        let items = &shared.model.library.items;
        let at = list.iter().position(|index| Some(&items[*index].id) == self.chosen.as_ref()).unwrap_or(0);
        let mut to = at;
        for (key, by) in [(Key::Left, -1), (Key::Right, 1), (Key::Up, -(tiles.columns as isize)), (Key::Down, tiles.columns as isize)] {
            if ui.has(key) {
                to = at.checked_add_signed(by).filter(|to| *to < list.len()).unwrap_or(at);
            }
        }
        if to != at {
            self.choose(&items[list[to]].id.clone());
            let place = tiles.place(to, 0.0, 4.0);
            ui.scroll_to(id("tiles"), place.y - 10.0, place.bottom() + 10.0, high);
            ui.used = true;
        }
        if ui.has(Key::Delete) {
            self.remove(ui, shared);
        }
    }

    fn choose(&mut self, item: &str) {
        (self.chosen, self.title) = (Some(item.into()), None);
    }

    fn remove(&mut self, ui: &mut Ui, shared: &mut Shared) {
        let Some(item) = self.chosen.take().and_then(|id| shared.model.library.remove(&id)) else {
            return;
        };
        ui.memory.toast(format!("“{}” was taken out of the library. The file is still there.", item.title), false);
        ui.used = true;
    }

    fn empty(&mut self, ui: &mut Ui, area: Area, shared: &mut Shared) {
        let c = *ui.colours;
        let mut place = area.middle(420.0f32.min(area.w - 40.0), 200.0);
        let nothing = shared.model.library.items.is_empty();
        let (sign, head, text) = if nothing {
            (icon::PICTURE, "Your library is empty", "Drop videos, GIFs, pictures or projects of Wallpaper Engine here, or choose them. They stay where they are; nothing is copied.")
        } else {
            (icon::SEARCH, "Nothing found", "No wallpaper has this name and kind.")
        };
        ui.text(sign, Font::ICON.sized(40.0), &place.cut_top(56.0), c.dim);
        ui.text(head, Font::HEAD.sized(18.0).side(Side::Middle), &place.cut_top(32.0), c.text);
        ui.words(text, Font::TEXT.side(Side::Middle), &mut place, c.dim);
        place.cut_top(16.0);
        let line = place.cut_top(36.0);
        if nothing {
            if ui.button(id("first"), &line.middle(180.0, 36.0), icon::ADD, "Choose files", Look::Main, true) {
                shared.later.push(Later::AddFiles);
            }
        } else if ui.button(id("all"), &line.middle(140.0, 36.0), "", "Show all", Look::Plain, true) {
            self.search.clear();
            self.filter = Filter::All;
        }
    }

    fn tile(&mut self, ui: &mut Ui, place: &Area, item: &Item, shared: &mut Shared) {
        let c = *ui.colours;
        let own = id(&item.id);
        let chosen = self.chosen.as_ref() == Some(&item.id);
        let on = shared.model.on_screens(&item.id);
        let star = Area::new(place.right() - 34.0, place.y + 6.0, 28.0, 28.0);
        let on_star = !ui.blocked && ui.input.mouse.is_some_and(|mouse| star.has(mouse));
        let touch = ui.touch(own, place, Role::Item, &item.title, if chosen { "chosen" } else { "" });
        let hover = ui.moving(own, 1, f32::from(u8::from(touch.hover)));
        let mut rest = *place;
        let name = rest.cut_bottom(34.0);
        shared.picture(ui, item.picture(), &rest, 8.0, sign(item.kind), 1.0 + 0.05 * hover);
        let line = ui.moving(own, 2, f32::from(u8::from(chosen)));
        if line > 0.0 {
            ui.paint.frame(&rest.inside(-3.0), 11.0, 2.5, c.accent.at(line));
        }
        if touch.focus {
            ui.paint.frame(&rest.inside(-3.0), 11.0, 2.5, c.text);
        }
        let badge = |ui: &mut Ui, at: Area, sign: &str, text: &str, back: crate::colours::Colour, front| {
            ui.paint.fill(&at, 11.0, back);
            let mut at = at.within(7.0, 0.0);
            if !sign.is_empty() {
                ui.text(sign, Font::ICON.sized(10.0), &at.cut_left(12.0), front);
                at.cut_left(5.0);
            }
            ui.text(text, Font::SMALL.sized(11.0), &at, front);
        };
        let white = crate::colours::Colour::hex(0xFF_FF_FF);
        let shade = crate::colours::Colour::hex(0).at(0.62);
        if !on.is_empty() {
            let all = on.len() == shared.model.screens.len();
            let text = if all { "On the desktop".into() } else { format!("Screen {}", on[0] + 1) };
            let wide = ui.paint.measure(&text, &Font::SMALL.sized(11.0), 1e3).0 + 32.0;
            badge(ui, Area::new(rest.x + 8.0, rest.y + 8.0, wide, 22.0), icon::SCREEN, &text, c.accent, c.on_accent);
        }
        if item.kind != Kind::Video {
            let text = named(item.kind);
            let wide = ui.paint.measure(text, &Font::SMALL.sized(11.0), 1e3).0 + 14.0;
            badge(ui, Area::new(rest.x + 8.0, rest.bottom() - 30.0, wide, 22.0), "", text, shade, white);
        }
        if item.favourite || hover > 0.0 {
            let solid = if item.favourite { 1.0 } else { hover };
            ui.paint.fill(&star, 14.0, shade.at(solid));
            let sign = if item.favourite { icon::STAR_FULL } else { icon::STAR };
            let gold = crate::colours::Colour::hex(0xFF_D1_66);
            ui.text(sign, Font::ICON.sized(13.0), &star, if item.favourite || on_star { gold } else { white }.at(solid));
        }
        ui.text(&item.title, Font::TEXT.sized(13.0), &name.within(2.0, 4.0), c.dim.mix(c.text, hover.max(line)));
        if touch.hover {
            ui.cursor = Cursor::Hand;
        }
        if touch.clicked && on_star {
            self.like(&item.id, shared);
        } else if touch.clicked || touch.right {
            self.choose(&item.id);
        }
        if touch.twice && !on_star {
            shared.model.show(&item.id);
        }
        if touch.right {
            self.menu_for = Some(item.id.clone());
            let mouse = ui.input.mouse.unwrap_or_default();
            let like = if item.favourite { "No favourite any more" } else { "Favourite" };
            ui.open_menu(id("tile menu"), Area::new(mouse.0, mouse.1, 0.0, 0.0), &["Set as wallpaper", like, "Show the file", "Take out of the library"]);
        }
    }

    fn like(&mut self, item: &str, shared: &mut Shared) {
        if let Some(item) = shared.model.library.items.iter_mut().find(|known| known.id == item) {
            item.favourite = !item.favourite;
        }
    }

    fn menu(&mut self, ui: &mut Ui, shared: &mut Shared) {
        let Some(answer) = ui.answer(id("tile menu")) else {
            return;
        };
        let Some(item) = self.menu_for.take() else {
            return;
        };
        match answer {
            0 => shared.model.show(&item),
            1 => self.like(&item, shared),
            2 => shared.later.extend(shared.model.library.find(&item).map(|item| Later::ShowInFolder(item.file.clone()))),
            _ => self.remove(ui, shared),
        }
    }

    fn side(&mut self, ui: &mut Ui, area: Area, shared: &mut Shared) {
        let c = *ui.colours;
        ui.paint.fill(&area, 0.0, c.panel);
        ui.paint.fill(&Area { w: 1.0, ..area }, 0.0, c.line);
        ui.scroll(id("side"), &area, |ui, content| {
            let mut place = content.within(18.0, 0.0);
            let top = place.y;
            place.cut_top(16.0);
            self.screens(ui, &mut place, shared);
            if let Some(item) = self.chosen.as_ref().and_then(|id| shared.model.library.find(id)).cloned() {
                self.item(ui, &mut place, &item, shared);
            }
            let chosen = self.chosen.as_ref().and_then(|id| shared.model.library.items.iter_mut().find(|item| item.id == *id));
            if let Some(item) = chosen.filter(|item| item.kind.needs_engine() && item.file.exists()) {
                self.options.draw(ui, &mut place, item);
            }
            self.playback(ui, &mut place, shared);
            place.y - top + 16.0
        });
    }

    /// A small map of the screens to choose one, and how the wallpaper is spread over them.
    fn screens(&mut self, ui: &mut Ui, place: &mut Area, shared: &mut Shared) {
        let model = &mut shared.model;
        if model.screens.len() < 2 {
            return;
        }
        let spreads = [Spread::Each, Spread::Same, Spread::Across];
        let at = spreads.iter().position(|spread| *spread == model.settings.wallpaper.spread).unwrap_or(0);
        if let Some(chosen) = ui.tabs(id("spread"), &place.cut_top(34.0), &["Separate", "Same", "Across"], at) {
            // What is seen now should also be seen after the change.
            let shown = model.shown();
            model.settings.wallpaper.spread = spreads[chosen];
            if spreads[chosen] != Spread::Each {
                model.screen = None;
                model.put(shown);
            }
        }
        place.cut_top(10.0);
        if model.settings.wallpaper.spread != Spread::Each {
            return;
        }
        let map = place.cut_top(78.0);
        let c = *ui.colours;
        let areas: Vec<_> = model.screens.iter().map(|screen| screen.area).collect();
        let edge = |of: fn(&windows::Win32::Foundation::RECT) -> i32, most: bool| {
            let all = areas.iter().map(of);
            (if most { all.max() } else { all.min() }).unwrap_or(0) as f32
        };
        let (left, top) = (edge(|area| area.left, false), edge(|area| area.top, false));
        let (wide, high) = (edge(|area| area.right, true) - left, edge(|area| area.bottom, true) - top);
        let scale = (map.w / wide).min(map.h / high);
        let whole = map.middle(wide * scale, high * scale);
        for (index, area) in areas.iter().enumerate() {
            let (x, y) = ((area.left as f32 - left) * scale, (area.top as f32 - top) * scale);
            let (w, h) = ((area.right - area.left) as f32 * scale, (area.bottom - area.top) as f32 * scale);
            let place = Area::new(whole.x + x, whole.y + y, w, h).inside(3.0);
            let own = id("screen").of(index);
            let chosen = shared.model.screen.is_none_or(|screen| screen == index);
            let name = format!("Screen {}: {}", index + 1, shared.model.screens[index].title);
            let touch = ui.touch(own, &place, Role::Choice, &name, if chosen { "chosen" } else { "" });
            let wallpaper = shared.model.settings.wallpaper.on(&shared.model.screens[index].name);
            let item = wallpaper.item.and_then(|id| shared.model.library.find(&id).cloned());
            match item {
                Some(item) => shared.picture(ui, item.picture(), &place, 5.0, sign(item.kind), 1.0),
                None => ui.paint.fill(&place, 5.0, c.field),
            }
            let on = ui.moving(own, 0, f32::from(u8::from(chosen)));
            ui.paint.frame(&place, 5.0, 1.0 + 1.5 * on, c.line.mix(c.accent, on));
            let number = place.middle(24.0, 24.0);
            ui.paint.fill(&number, 12.0, crate::colours::Colour::hex(0).at(0.6));
            ui.text(&(index + 1).to_string(), Font::STRONG.side(Side::Middle), &number, crate::colours::Colour::hex(0xFF_FF_FF));
            ui.tip(own, &place, &touch, &name);
            if touch.hover {
                ui.cursor = Cursor::Hand;
            }
            if touch.clicked {
                // A second click takes all of them again.
                shared.model.screen = if shared.model.screen == Some(index) { None } else { Some(index) };
            }
        }
        place.cut_top(6.0);
        let says = shared.model.screen.map_or("Changes count for all screens.".into(), |screen| {
            format!("Changes count for screen {}. Click it again for all.", screen + 1)
        });
        ui.text(&says, Font::SMALL.side(Side::Middle), &place.cut_top(18.0), c.dim);
        place.cut_top(12.0);
    }

    fn item(&mut self, ui: &mut Ui, place: &mut Area, item: &Item, shared: &mut Shared) {
        let c = *ui.colours;
        let picture = place.cut_top((place.w * 9.0 / 16.0).round());
        shared.picture(ui, item.picture(), &picture, 8.0, sign(item.kind), 1.0);
        place.cut_top(12.0);
        let mut line = place.cut_top(32.0);
        if let Some(mut title) = self.title.take() {
            let done = line.cut_right(34.0);
            line.cut_right(6.0);
            let own = id("title");
            ui.field(own, &line, "", "Name", &mut title, &clipboard());
            let ends = ui.has(Key::Enter) || ui.sign(id("title done"), &done.within(0.0, 0.0), icon::CHECK, "Keep this name", Look::Main);
            if ends && !title.trim().is_empty() {
                if let Some(known) = shared.model.library.items.iter_mut().find(|known| known.id == item.id) {
                    known.title = title.trim().into();
                }
            } else if !ends && !ui.has(Key::Escape) {
                self.title = Some(title);
            }
        } else {
            if ui.sign(id("rename"), &line.cut_right(32.0), icon::EDIT, "Change the name", Look::Quiet) {
                self.title = Some(item.title.clone());
                ui.memory.focus(id("title"));
            }
            ui.text(&item.title, Font::HEAD, &line, c.text);
        }
        let there = item.file.exists();
        let folder = item.file.parent().map(|folder| folder.display().to_string()).unwrap_or_default();
        let about = if there { format!("{} · {folder}", named(item.kind)) } else { "The file is not there any more.".into() };
        ui.text(&about, Font::SMALL, &place.cut_top(18.0), if there { c.dim } else { c.bad });
        place.cut_top(12.0);

        let mut line = place.cut_top(38.0);
        let more = line.cut_right(38.0);
        line.cut_right(8.0);
        if ui.sign(id("more"), &more, "\u{E712}", "More", Look::Plain) {
            self.menu_for = Some(item.id.clone());
            let like = if item.favourite { "No favourite any more" } else { "Favourite" };
            ui.open_menu(id("tile menu"), more, &["Set as wallpaper", like, "Show the file", "Take out of the library"]);
        }
        let screens = shared.model.on_screens(&item.id);
        let wanted: Vec<usize> = shared.model.screen.map_or_else(|| (0..shared.model.screens.len()).collect(), |screen| vec![screen]);
        let shown = !wanted.is_empty() && wanted.iter().all(|screen| screens.contains(screen));
        if !there {
            if ui.button(id("find"), &line, icon::FOLDER, "Find the file", Look::Main, true) {
                shared.later.push(Later::Relink(item.id.clone()));
            }
        } else if shown {
            if ui.button(id("off"), &line, icon::CLOSE, "Take off the desktop", Look::Plain, true) {
                if shared.model.screen.is_some() && shared.model.screens.len() > 1 {
                    let shown = lite_core::settings::Shown { item: None, ..shared.model.shown() };
                    shared.model.put(shown);
                } else {
                    shared.model.settings.wallpaper.running = false;
                }
            }
        } else {
            let text = shared.model.screen.map_or("Set as wallpaper".into(), |screen| format!("Set on screen {}", screen + 1));
            if ui.button(id("set"), &line, icon::SCREEN, &text, Look::Main, true) {
                shared.model.show(&item.id);
            }
        }
        place.cut_top(18.0);
    }

    fn playback(&mut self, ui: &mut Ui, place: &mut Area, shared: &mut Shared) {
        let c = *ui.colours;
        let model = &mut shared.model;
        let head = |ui: &mut Ui, place: &mut Area, text: &str| {
            ui.paint.fill(&place.cut_top(1.0), 0.0, c.line);
            place.cut_top(10.0);
            ui.text(text, Font::STRONG, &place.cut_top(24.0), c.text);
        };
        head(ui, place, "Picture");
        let line = |ui: &mut Ui, place: &mut Area, name: &str| {
            let mut line = place.cut_top(34.0);
            ui.text(name, Font::TEXT.sized(13.0), &line.cut_left(82.0), c.dim);
            line.middle(line.w, 26.0)
        };
        let fits = [Fit::Fill, Fit::Whole, Fit::Stretch, Fit::Middle];
        let mut shown = model.shown();
        let at = fits.iter().position(|fit| *fit == shown.fit).unwrap_or(0);
        let place_of = line(ui, place, "Size").inside(-3.0).within(3.0, 0.0);
        if let Some(fit) = ui.choice(id("fit"), &place_of, "Size", &["Fill the screen", "Whole picture", "Stretch", "Original size"], at) {
            shown.fit = fits[fit];
            model.put(shown);
        }
        let play = &mut model.settings.playback;
        let slide = |ui: &mut Ui, place: &mut Area, name: &str, value: &mut u16, range: (f32, f32), step: f32, unit: &str| {
            let area = line(ui, place, name);
            let mut pulled = f32::from(*value);
            let says = format!("{value}{unit}");
            if ui.slider(id("play").of(name), &area, name, &mut pulled, range, step, &says) {
                *value = pulled as u16;
            }
        };
        slide(ui, place, "Speed", &mut play.speed, (25.0, 200.0), 5.0, " %");
        slide(ui, place, "Brightness", &mut play.picture.brightness, (0.0, 200.0), 2.0, " %");
        slide(ui, place, "Contrast", &mut play.picture.contrast, (0.0, 200.0), 2.0, " %");
        slide(ui, place, "Saturation", &mut play.picture.saturation, (0.0, 200.0), 2.0, " %");
        let area = line(ui, place, "Colour");
        let mut hue = f32::from(play.picture.hue);
        if ui.slider(id("hue"), &area, "Colour", &mut hue, (-180.0, 180.0), 5.0, &format!("{}°", play.picture.hue)) {
            play.picture.hue = hue as i16;
        }
        if play.picture != lite_core::settings::Picture::default() || play.speed != 100 {
            let mut line = place.cut_top(34.0);
            if ui.button(id("reset"), &line.cut_right(130.0).within(0.0, 3.0), "", "Reset", Look::Quiet, true) {
                (play.picture, play.speed) = (Default::default(), 100);
            }
        }
        place.cut_top(10.0);
        head(ui, place, "Sound");
        let mut row = place.cut_top(34.0);
        let sign = row.cut_left(34.0);
        let (mark, name) = if play.muted { (icon::SILENT, "Sound on") } else { (icon::SOUND, "Sound off") };
        if ui.sign(id("mute"), &sign.within(0.0, 0.0), mark, name, Look::Plain) {
            play.muted = !play.muted;
        }
        row.cut_left(8.0);
        let mut volume = f32::from(play.volume);
        let says = if play.muted { "off".into() } else { format!("{} %", play.volume) };
        if ui.slider(id("volume"), &row.middle(row.w, 26.0), "Volume", &mut volume, (0.0, 100.0), 1.0, &says) {
            (play.volume, play.muted) = (volume as u8, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lite_core::library::{Item, Kind, Library};
    use std::path::Path;

    #[test]
    fn searching_filtering_and_sorting() {
        let mut library = Library::default();
        for file in ["Blue Sea.mp4", "a_cat.gif", "sea.png"] {
            library.add(Path::new(file), None);
        }
        library.put(Item::new("Zoo", Kind::Scene, Path::new("1/project.json")));
        library.items[2].favourite = true;
        let titles = |filter, sort, search: &str| -> Vec<&str> {
            listed(&library.items, filter, sort, search).into_iter().map(|index| library.items[index].title.as_str()).collect()
        };
        assert_eq!(titles(Filter::All, Sort::Newest, ""), ["Zoo", "sea", "a cat", "Blue Sea"]);
        assert_eq!(titles(Filter::All, Sort::Name, ""), ["a cat", "Blue Sea", "sea", "Zoo"]);
        assert_eq!(titles(Filter::All, Sort::Name, " SEA bl "), ["Blue Sea"]);
        assert_eq!(titles(Filter::Videos, Sort::Name, ""), ["a cat", "Blue Sea"]);
        assert_eq!(titles(Filter::Favourites, Sort::Name, ""), ["sea"]);
        assert_eq!(titles(Filter::Scenes, Sort::Name, ""), ["Zoo"]);
        assert_eq!(titles(Filter::Scenes, Sort::Name, "x"), [""; 0]);
    }
}
