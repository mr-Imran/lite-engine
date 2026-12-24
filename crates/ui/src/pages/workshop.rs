//! Wallpapers that other people have put into the Steam Workshop.
//!
//! Searching and downloading is the work of a helper of its own. It is started when this page is
//! opened and ends as soon as nothing needs it any more.

use super::library::sign;
use crate::app::{Later, Shared};
use crate::area::{Area, Tiles};
use crate::colours::Colour;
use crate::outline::STEAM;
use crate::paint::{Font, Side};
use crate::ui::{icon, id, Cursor, Key, Kind as Look, Role, Ui};
use crate::window::clipboard;
use lite_core::library::Kind;
use lite_scenes::workshop::{self, about, simple, Account, Ask, AssetSync, Client, Item, Page, Query, StateChange};
use lite_scenes::{engine, project, steam};
use qrcodegen::{QrCode, QrCodeEcc};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;
use std::time::{Duration, Instant};

const SIDE: f32 = 320.0;
/// How long to wait for the next letter before searching.
const TYPED: Duration = Duration::from_millis(400);
const KINDS: [(&str, &str); 5] = [("All", "all"), ("Scenes", "scene"), ("Videos", "video"), ("Web", "web"), ("Pictures", "image")];
const SORTS: [(&str, &str); 5] =
    [("Trending", "trend"), ("Most popular", "popular"), ("Best rated", "top_rated"), ("Most subscribed", "subscribed"), ("Newest", "recent")];
/// Other places with wallpapers that can be downloaded and dropped into the library.
const SITES: [(&str, &str); 9] = [
    ("Steam Workshop", "https://steamcommunity.com/app/431960/workshop/"),
    ("MotionBGs", "https://motionbgs.com/"),
    ("MoeWalls", "https://moewalls.com/"),
    ("DesktopHut", "https://www.desktophut.com/"),
    ("WallpaperWaves", "https://wallpaperwaves.com/"),
    ("Wallhaven", "https://wallhaven.cc/"),
    ("Pexels videos", "https://www.pexels.com/videos/"),
    ("Pixabay videos", "https://pixabay.com/videos/"),
    ("Mixkit videos", "https://mixkit.co/free-stock-video/"),
];

/// What to do as soon as the user has signed in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Wish {
    #[default]
    Nothing,
    Download(u64),
    Files,
}

#[derive(Default)]
pub struct WorkshopPage {
    open: bool,
    client: Option<Client>,
    /// Questions without an answer.
    waiting: u32,
    account: Account,
    /// The user is signing in, and this is to be scanned.
    signing_in: bool,
    code: Option<QrCode>,
    wish: Wish,

    text: String,
    kind: usize,
    sort: usize,
    /// When to search for what was typed.
    due: Option<Instant>,
    /// Answers to earlier searches are not wanted any more.
    serial: u64,
    pages: u32,
    total: usize,
    loading: bool,
    trouble: String,
    items: Vec<Item>,
    chosen: Option<u64>,
    /// The files of this one are deleted with the next click.
    sure: Option<u64>,

    downloads: BTreeSet<u64>,
    files: AssetSync,
    files_there: bool,
    told: Option<(String, bool)>,
}

fn kind_of(name: &str) -> Kind {
    match name {
        "scene" => Kind::Scene,
        "web" => Kind::Web,
        "image" => Kind::Picture,
        _ => Kind::Video,
    }
}

fn size_of(bytes: f64) -> String {
    match bytes / 1e6 {
        mega if mega < 0.1 => String::new(),
        mega if mega < 10.0 => format!("{mega:.1} MB"),
        mega if mega < 1000.0 => format!("{mega:.0} MB"),
        mega => format!("{:.1} GB", mega / 1000.0),
    }
}

fn first_large(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// What is to be known about an item in one line.
fn facts(item: &Item) -> String {
    let votes = if item.votes >= 1.0 { format!("{:.0} % like it", item.score * 100.0) } else { String::new() };
    let parts = [first_large(&item.kind), size_of(item.size), votes];
    parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ")
}

impl WorkshopPage {
    /// The user has come to this page.
    pub fn enter(&mut self, shared: &mut Shared) {
        self.open = true;
        self.files_there = steam::assets(&shared.model.engine_folder()).is_some();
        if self.client.is_none() {
            self.ask(shared, Ask::Status, &simple("status"));
        }
        if self.items.is_empty() {
            self.search(shared);
        }
    }

    pub fn leave(&mut self) {
        self.open = false;
        self.rest();
    }

    /// Ends the helper if there is nothing left to do for it.
    fn rest(&mut self) {
        if !self.open && self.waiting == 0 && !self.unfinished() {
            self.client = None;
        }
    }

    fn unfinished(&self) -> bool {
        self.signing_in || self.files.running || !self.downloads.is_empty()
    }

    fn ask(&mut self, shared: &Shared, ask: Ask, request: &Value) -> bool {
        if self.client.is_none() {
            let started = engine::helper()
                .ok_or_else(|| "The helper for the Workshop is missing. Please install Lite Engine again.".to_owned())
                .and_then(|helper| Client::start(&helper, &shared.model.engine_folder(), shared.window, crate::app::WORKSHOP));
            match started {
                Ok(client) => (self.client, self.waiting) = (Some(client), 0),
                Err(why) => {
                    self.trouble = why;
                    return false;
                }
            }
        }
        let sent = self.client.as_ref().is_some_and(|client| client.ask(ask, request));
        if sent {
            self.waiting += 1;
        } else {
            self.client = None;
        }
        sent
    }

    fn search(&mut self, shared: &Shared) {
        self.serial += 1;
        (self.pages, self.total, self.due, self.chosen) = (0, 0, None, None);
        self.items.clear();
        self.trouble.clear();
        self.next_page(shared, 1);
    }

    fn next_page(&mut self, shared: &Shared, page: u32) {
        let query = Query { text: self.text.clone(), sort: SORTS[self.sort].1, kind: KINDS[self.kind].1 };
        self.loading = self.ask(shared, Ask::Search { serial: self.serial, page }, &query.request(page));
    }

    /// The helper has answered.
    pub fn answers(&mut self, shared: &mut Shared) {
        let Some(replies) = self.client.as_ref().map(Client::replies) else {
            return;
        };
        for reply in replies {
            self.waiting = self.waiting.saturating_sub(1);
            if reply.value.get("code").and_then(Value::as_str) == Some("helper_lost") {
                self.client = None;
                self.downloads.clear();
                (self.files.running, self.signing_in, self.code) = (false, false, None);
            }
            self.answer(shared, reply.ask, &reply.value);
        }
        self.rest();
    }

    fn answer(&mut self, shared: &mut Shared, ask: Ask, value: &Value) {
        let problem = workshop::problem(value);
        match ask {
            Ask::Search { serial, page } if serial == self.serial => {
                self.loading = false;
                if let Some(problem) = problem {
                    self.trouble = problem;
                } else if let Some(found) = Page::parse(value) {
                    self.trouble.clear();
                    (self.pages, self.total) = (page, found.total);
                    // The order changes while one goes through the pages, so some come twice.
                    let known: BTreeSet<u64> = self.items.iter().map(|item| item.id).collect();
                    self.items.extend(found.items.into_iter().filter(|item| !known.contains(&item.id)));
                }
            }
            Ask::Search { .. } => {}
            Ask::Status => {
                if let Some(account) = value.get("auth_state").and_then(Account::parse) {
                    self.account = account;
                }
                if let Some(sync) = value.get("assets_sync") {
                    self.files_moved(shared, AssetSync::parse(sync));
                }
            }
            Ask::States | Ask::Download(_) | Ask::Cancel(_) | Ask::Delete(_) => {
                if let Some(problem) = problem {
                    self.told = Some((problem, true));
                    if let Ask::Download(item) = ask {
                        self.downloads.remove(&item);
                    }
                }
                for change in workshop::state_changes(value) {
                    self.item_moved(shared, change);
                }
            }
            Ask::Login | Ask::LoginPoll | Ask::LoginCancel | Ask::Logout => self.account_moved(shared, &ask, value, problem),
            Ask::Assets => {
                let sync = problem.map_or_else(|| AssetSync::parse(value), |error| AssetSync { error, ..AssetSync::default() });
                self.files_moved(shared, sync);
            }
        }
    }

    fn item_moved(&mut self, shared: &mut Shared, change: StateChange) {
        let mut title = String::new();
        if let Some(item) = self.items.iter_mut().find(|item| item.id == change.id) {
            item.state = change.state;
            title.clone_from(&item.title);
            if !change.folder.is_empty() {
                item.folder.clone_from(&change.folder);
            }
        }
        if change.state.busy || !self.downloads.remove(&change.id) {
            return;
        }
        if !change.error.is_empty() {
            self.told = Some((format!("“{title}” could not be downloaded. {}", change.error), true));
        } else if change.state.installed {
            self.told = Some(self.take(shared, Path::new(&change.folder)));
        }
    }

    /// Puts what was downloaded into the library.
    fn take(&self, shared: &mut Shared, folder: &Path) -> (String, bool) {
        if project::project_in(folder).is_none() {
            return ("The download has no wallpaper in it.".into(), true);
        }
        let (new, problems) = shared.model.add(&[folder]);
        let title = new.first().and_then(|new| shared.model.library.find(new)).map(|item| item.title.clone());
        match (problems.into_iter().next(), title) {
            (Some(problem), _) => (problem, true),
            (None, Some(title)) => (format!("“{title}” is in your library now."), false),
            (None, None) => ("It was in your library already.".into(), false),
        }
    }

    fn files_moved(&mut self, shared: &mut Shared, sync: AssetSync) {
        let ended = self.files.running && !sync.running;
        self.files = sync;
        if ended {
            self.files_there = steam::assets(&shared.model.engine_folder()).is_some();
            if self.files_there {
                self.told = Some(("Scenes can be shown now.".into(), false));
                // One that waits for the files gets another try.
                shared.model.say(lite_desktop::talk::Word::Read);
            }
        }
    }

    fn account_moved(&mut self, shared: &mut Shared, ask: &Ask, value: &Value, problem: Option<String>) {
        if let Some(problem) = problem {
            (self.signing_in, self.code, self.told) = (false, None, Some((problem, true)));
            return;
        }
        let Some(account) = Account::parse(value) else {
            return;
        };
        let new = account != self.account;
        self.account = account;
        match &self.account {
            Account::Scan(address) => {
                if self.signing_in && (new || self.code.is_none()) {
                    self.code = QrCode::encode_text(address, QrCodeEcc::Medium).ok();
                }
            }
            Account::SignedIn { owner, .. } => {
                self.code = None;
                let owner = *owner;
                let wish = std::mem::take(&mut self.wish);
                if !std::mem::take(&mut self.signing_in) {
                } else if !owner {
                    self.told = Some(("This account does not own Wallpaper Engine, which Steam asks for before it gives out wallpapers.".into(), true));
                } else {
                    match wish {
                        Wish::Download(item) => self.download(shared, item),
                        Wish::Files => self.get_files(shared),
                        Wish::Nothing => {}
                    }
                }
            }
            _ => {
                if std::mem::take(&mut self.signing_in) && *ask == Ask::LoginPoll {
                    self.told = Some(("The code is not valid any more. Please start again.".into(), true));
                }
                self.code = None;
            }
        }
    }

    fn sign_in(&mut self, shared: &Shared, wish: Wish) {
        (self.wish, self.code) = (wish, None);
        self.signing_in = self.ask(shared, Ask::Login, &simple("auth_start_qr"));
    }

    fn signed_in(&self) -> bool {
        matches!(self.account, Account::SignedIn { .. })
    }

    fn download(&mut self, shared: &Shared, item: u64) {
        if !self.signed_in() {
            self.sign_in(shared, Wish::Download(item));
        } else if self.ask(shared, Ask::Download(item), &about("download", item)) {
            self.downloads.insert(item);
        }
    }

    fn get_files(&mut self, shared: &Shared) {
        if !self.signed_in() {
            self.sign_in(shared, Wish::Files);
        } else {
            let running = self.ask(shared, Ask::Assets, &simple("sync_assets"));
            self.files = AssetSync { running, ..AssetSync::default() };
        }
    }

    /// Asks once a second how far everything is. `true` if there is something new to be seen soon.
    pub fn tick(&mut self, shared: &Shared) -> bool {
        // The helper answers one after the other, so more questions would only pile up.
        if self.client.is_none() || self.waiting > 0 || !self.unfinished() {
            return false;
        }
        if self.signing_in {
            self.ask(shared, Ask::LoginPoll, &simple("auth_poll"));
        }
        let ids: Vec<u64> = self.downloads.iter().copied().collect();
        if !ids.is_empty() {
            self.ask(shared, Ask::States, &workshop::states(&ids));
        }
        if self.files.running {
            self.ask(shared, Ask::Status, &simple("status"));
        }
        true
    }

    pub fn draw(&mut self, ui: &mut Ui, area: Area, shared: &mut Shared) {
        if let Some((text, bad)) = self.told.take() {
            ui.memory.toast(text, bad);
        }
        let mut rest = area;
        let side = rest.cut_right(SIDE);
        self.tools(ui, rest.cut_top(64.0).within(20.0, 14.0), shared);
        self.tiles(ui, rest, shared);
        self.side(ui, side, shared);
        match self.due {
            Some(due) if due <= Instant::now() => {
                self.search(shared);
                ui.memory.scroll_up(id("found"));
                ui.again = true;
            }
            Some(_) => ui.again = true,
            None => {}
        }
    }

    fn tools(&mut self, ui: &mut Ui, mut area: Area, shared: &mut Shared) {
        let c = *ui.colours;
        let sites = area.cut_right(ui.wide(icon::WORLD, "More places"));
        if ui.button(id("sites"), &sites, icon::WORLD, "More places", Look::Plain, true) {
            ui.open_menu(id("sites menu"), sites, &SITES.map(|(name, _)| name));
        }
        if let Some(site) = ui.answer(id("sites menu")) {
            shared.later.push(Later::Visit(SITES[site].1.into()));
        }
        area.cut_right(10.0);
        if let Some(sort) = ui.choice(id("found order"), &area.cut_right(150.0), "Order", &SORTS.map(|(name, _)| name), self.sort) {
            self.sort = sort;
            self.due = Some(Instant::now());
        }
        area.cut_right(10.0);
        ui.paint.shape(STEAM, 24.0, &area.cut_left(26.0).middle(24.0, 24.0), c.text);
        area.cut_left(12.0);
        if ui.field(id("found search"), &area.cut_left(210.0), icon::SEARCH, "Search the Workshop", &mut self.text, &clipboard()) {
            self.due = Some(Instant::now() + TYPED);
        }
        area.cut_left(10.0);
        let wide = area.w.min(360.0);
        if wide > 260.0 {
            if let Some(kind) = ui.tabs(id("found kind"), &area.cut_left(wide), &KINDS.map(|(name, _)| name), self.kind) {
                self.kind = kind;
                self.due = Some(Instant::now());
            }
        }
    }

    fn tiles(&mut self, ui: &mut Ui, area: Area, shared: &mut Shared) {
        let c = *ui.colours;
        if self.items.is_empty() {
            let mut place = area.middle(420.0f32.min(area.w - 40.0), 150.0);
            let (sign, head) = match () {
                () if !self.trouble.is_empty() => (icon::WARNING, "The Workshop does not answer"),
                () if self.loading || self.due.is_some() => (icon::CLOCK, "Looking into the Workshop…"),
                () => (icon::SEARCH, "Nothing found"),
            };
            ui.text(sign, Font::ICON.sized(34.0), &place.cut_top(50.0), c.dim);
            ui.text(head, Font::HEAD.side(Side::Middle), &place.cut_top(30.0), c.text);
            if !self.trouble.is_empty() {
                ui.words(&self.trouble, Font::TEXT.side(Side::Middle), &mut place, c.dim);
                place.cut_top(12.0);
                if ui.button(id("found again"), &place.cut_top(36.0).middle(140.0, 36.0), icon::REFRESH, "Try again", Look::Main, true) {
                    self.search(shared);
                }
            }
            return;
        }
        let tiles = Tiles::new(self.items.len(), area.w - 40.0, 180.0, 14.0, 34.0);
        let mut seen = 0;
        self.keys(ui, &tiles, area.h, shared);
        ui.scroll(id("found"), &area, |ui, content| {
            let from = area.y - content.y;
            let range = tiles.seen(from - 20.0, from + area.h);
            seen = range.end;
            for index in range {
                self.tile(ui, &tiles.place(index, content.x + 20.0, content.y + 4.0), index, shared);
            }
            tiles.height() + 24.0
        });
        // The next page is asked for a little before its place is reached.
        if !self.loading && self.trouble.is_empty() && seen + 3 * tiles.columns >= self.items.len() {
            if let Some(page) = workshop::next_page(self.pages, self.total) {
                self.next_page(shared, page);
            }
        }
    }

    fn keys(&mut self, ui: &mut Ui, tiles: &Tiles, high: f32, shared: &Shared) {
        if ui.memory.writes() {
            return;
        }
        let at = self.items.iter().position(|item| Some(item.id) == self.chosen);
        let mut to = at;
        for (key, by) in [(Key::Left, -1), (Key::Right, 1), (Key::Up, -(tiles.columns as isize)), (Key::Down, tiles.columns as isize)] {
            if ui.has(key) {
                to = at.map_or(Some(0), |at| at.checked_add_signed(by).filter(|to| *to < self.items.len()).or(Some(at)));
            }
        }
        if let Some(to) = to.filter(|_| to != at) {
            self.chosen = Some(self.items[to].id);
            let place = tiles.place(to, 0.0, 4.0);
            ui.scroll_to(id("found"), place.y - 10.0, place.bottom() + 10.0, high);
            ui.used = true;
        }
        let _ = shared;
    }

    fn tile(&mut self, ui: &mut Ui, place: &Area, index: usize, shared: &mut Shared) {
        let c = *ui.colours;
        let item = self.items[index].clone();
        let own = id("found").of(item.id);
        let chosen = self.chosen == Some(item.id);
        let touch = ui.touch(own, place, Role::Item, &item.title, if chosen { "chosen" } else { "" });
        let hover = ui.moving(own, 0, f32::from(u8::from(touch.hover)));
        let line = ui.moving(own, 1, f32::from(u8::from(chosen)));
        let mut rest = *place;
        let name = rest.cut_bottom(34.0);
        shared.picture(ui, Path::new(&item.preview), &rest, 8.0, sign(kind_of(&item.kind)), 1.0 + 0.05 * hover);
        if line > 0.0 || touch.focus {
            let colour = if touch.focus { c.text } else { c.accent.at(line) };
            ui.paint.frame(&rest.inside(-3.0), 11.0, 2.5, colour);
        }
        let (shade, white) = (Colour::hex(0).at(0.62), Colour::hex(0xFF_FF_FF));
        let known = shared.model.library.items.iter().any(|known| known.workshop == Some(item.id));
        let text = if known { "In your library".into() } else { first_large(&item.kind) };
        if !text.is_empty() {
            let wide = ui.paint.measure(&text, &Font::SMALL.sized(11.0), 1e3).0 + 14.0;
            let badge = Area::new(rest.x + 8.0, rest.bottom() - 30.0, wide, 22.0);
            ui.paint.fill(&badge, 11.0, if known { c.accent } else { shade });
            ui.text(&text, Font::SMALL.sized(11.0).side(Side::Middle), &badge, if known { c.on_accent } else { white });
        }
        if let Some(progress) = item.state.progress() {
            let track = Area::new(rest.x + 10.0, rest.bottom() - 6.0, rest.w - 20.0, 3.0);
            ui.paint.fill(&track, 1.5, shade);
            ui.paint.fill(&Area { w: track.w * progress, ..track }, 1.5, c.accent);
        }
        ui.text(&item.title, Font::TEXT.sized(13.0), &name.within(2.0, 4.0), c.dim.mix(c.text, hover.max(line)));
        if touch.hover {
            ui.cursor = Cursor::Hand;
        }
        if touch.clicked {
            (self.chosen, self.sure) = (Some(item.id), None);
        }
    }

    fn side(&mut self, ui: &mut Ui, area: Area, shared: &mut Shared) {
        let c = *ui.colours;
        ui.paint.fill(&area, 0.0, c.panel);
        ui.paint.fill(&Area { w: 1.0, ..area }, 0.0, c.line);
        ui.scroll(id("found side"), &area, |ui, content| {
            let mut place = content.within(18.0, 0.0);
            let top = place.y;
            place.cut_top(16.0);
            if self.signing_in {
                self.code(ui, &mut place, shared);
            } else {
                if let Some(item) = self.items.iter().find(|item| Some(item.id) == self.chosen).cloned() {
                    self.item(ui, &mut place, &item, shared);
                } else {
                    ui.words("Choose a wallpaper to see more about it.", Font::TEXT, &mut place, c.dim);
                    place.cut_top(18.0);
                }
                self.steam(ui, &mut place, shared);
            }
            place.y - top + 16.0
        });
    }

    fn code(&mut self, ui: &mut Ui, place: &mut Area, shared: &mut Shared) {
        let c = *ui.colours;
        let mut head = place.cut_top(30.0);
        ui.paint.shape(STEAM, 24.0, &head.cut_left(24.0).middle(24.0, 24.0), c.text);
        head.cut_left(10.0);
        ui.text("Sign in with Steam", Font::HEAD, &head, c.text);
        place.cut_top(8.0);
        ui.words("Open the Steam app on your phone, choose Steam Guard and scan this code. Lite Engine never sees your password.", Font::TEXT.sized(13.0), place, c.dim);
        place.cut_top(14.0);
        let paper = place.cut_top(place.w);
        ui.paint.fill(&paper, 10.0, Colour::hex(0xFF_FF_FF));
        match &self.code {
            Some(code) => {
                let count = code.size();
                let one = ((paper.w - 40.0) / count as f32).floor().max(1.0);
                let start = paper.middle(one * count as f32, one * count as f32);
                for (x, y) in (0..count).flat_map(|y| (0..count).map(move |x| (x, y))).filter(|(x, y)| code.get_module(*x, *y)) {
                    // A little larger, so that there are no lines between them.
                    ui.paint.fill(&Area::new(start.x + x as f32 * one, start.y + y as f32 * one, one + 0.3, one + 0.3), 0.0, Colour::hex(0));
                }
            }
            None => ui.text("The code is on its way…", Font::TEXT.side(Side::Middle), &paper, Colour::hex(0x55_55_55)),
        }
        place.cut_top(14.0);
        if ui.button(id("code off"), &place.cut_top(38.0), "", "Not now", Look::Plain, true) {
            (self.signing_in, self.code, self.wish) = (false, None, Wish::Nothing);
            self.ask(shared, Ask::LoginCancel, &simple("auth_cancel"));
        }
    }

    fn item(&mut self, ui: &mut Ui, place: &mut Area, item: &Item, shared: &mut Shared) {
        let c = *ui.colours;
        let picture = place.cut_top((place.w * 9.0 / 16.0).round());
        shared.picture(ui, Path::new(&item.preview), &picture, 8.0, sign(kind_of(&item.kind)), 1.0);
        place.cut_top(12.0);
        ui.words(&item.title, Font::HEAD.lines(2), place, c.text);
        place.cut_top(3.0);
        ui.text(&facts(item), Font::SMALL, &place.cut_top(18.0), c.dim);
        place.cut_top(12.0);

        let known = shared.model.library.items.iter().find(|known| known.workshop == Some(item.id)).map(|known| known.id.clone());
        let mut line = place.cut_top(38.0);
        let page = line.cut_right(38.0);
        line.cut_right(8.0);
        if ui.sign(id("found page"), &page, icon::OPEN, "Show it at Steam", Look::Plain) {
            shared.later.push(Later::Visit(item.page_url()));
        }
        if self.downloads.contains(&item.id) {
            let progress = item.state.progress().unwrap_or(0.0);
            let stop = line.cut_right(38.0);
            line.cut_right(8.0);
            ui.paint.fill(&line, 6.0, c.field);
            ui.paint.fill(&Area { w: line.w * progress, ..line }, 6.0, c.accent.at(0.35));
            let says = if item.state.total > 0.0 { format!("{:.0} % of {}", progress * 100.0, size_of(item.state.total)) } else { "Asking Steam…".into() };
            ui.text(&says, Font::TEXT.side(Side::Middle), &line, c.text);
            if ui.sign(id("found stop"), &stop, icon::CLOSE, "Stop the download", Look::Plain) {
                self.downloads.remove(&item.id);
                self.ask(shared, Ask::Cancel(item.id), &about("cancel_download", item.id));
            }
        } else if let Some(known) = known {
            if ui.button(id("found set"), &line, icon::SCREEN, "Set as wallpaper", Look::Main, true) {
                shared.model.show(&known);
            }
        } else if item.state.installed && !item.folder.is_empty() {
            if ui.button(id("found take"), &line, icon::ADD, "Into the library", Look::Main, true) {
                self.told = Some(self.take(shared, Path::new(&item.folder)));
            }
        } else if item.kind == "application" {
            ui.button(id("found no"), &line, "", "Programs are not shown", Look::Plain, false);
        } else if ui.button(id("found get"), &line, icon::DOWNLOAD, "Download", Look::Main, true) {
            self.download(shared, item.id);
        }
        // What Steam itself has downloaded is not ours to delete.
        let ours = Path::new(&item.folder).starts_with(shared.model.engine_folder());
        if item.state.installed && ours && !self.downloads.contains(&item.id) {
            place.cut_top(8.0);
            let sure = self.sure == Some(item.id);
            let text = if sure { "Really delete the files?" } else { "Delete the files" };
            if ui.button(id("found delete"), &place.cut_top(34.0), icon::DELETE, text, if sure { Look::Danger } else { Look::Quiet }, true) {
                self.sure = (!sure).then_some(item.id);
                if sure {
                    if let Some(known) = shared.model.library.items.iter().find(|known| known.workshop == Some(item.id)).map(|known| known.id.clone()) {
                        shared.model.library.remove(&known);
                    }
                    self.ask(shared, Ask::Delete(item.id), &about("delete_local", item.id));
                }
            }
        }
        if !item.tags.is_empty() {
            place.cut_top(14.0);
            ui.words(&item.tags.join(" · "), Font::SMALL.lines(2), place, c.dim);
        }
        if !item.description.is_empty() {
            place.cut_top(10.0);
            ui.words(&item.description, Font::TEXT.sized(13.0).lines(8), place, c.dim);
        }
        place.cut_top(18.0);
    }

    /// The account, and the files that every scene needs.
    fn steam(&mut self, ui: &mut Ui, place: &mut Area, shared: &mut Shared) {
        let c = *ui.colours;
        ui.paint.fill(&place.cut_top(1.0), 0.0, c.line);
        place.cut_top(12.0);
        let mut line = place.cut_top(34.0);
        ui.paint.shape(STEAM, 24.0, &line.cut_left(22.0).middle(20.0, 20.0), c.dim);
        line.cut_left(10.0);
        let (says, action) = match &self.account {
            Account::SignedIn { name, .. } => (if name.is_empty() { "Signed in".to_owned() } else { name.clone() }, "Sign out"),
            _ => ("Not signed in".to_owned(), "Sign in"),
        };
        if ui.button(id("account"), &line.cut_right(84.0).within(0.0, 2.0), "", action, Look::Plain, self.account != Account::Unknown || self.client.is_some()) {
            if self.signed_in() {
                self.ask(shared, Ask::Logout, &simple("auth_logout"));
            } else {
                self.sign_in(shared, Wish::Nothing);
            }
        }
        ui.text(&says, Font::TEXT, &line, c.text);
        if !self.signed_in() {
            place.cut_top(6.0);
            ui.words("Looking around needs no account. Steam only lets you download if the account owns Wallpaper Engine.", Font::SMALL, place, c.dim);
        }
        place.cut_top(12.0);
        if self.files_there {
            return;
        }
        ui.paint.fill(&place.cut_top(1.0), 0.0, c.line);
        place.cut_top(12.0);
        ui.text("Files for scenes", Font::STRONG, &place.cut_top(24.0), c.text);
        ui.words("Scenes use files that belong to Wallpaper Engine. They are not on this computer yet. Videos, web pages and pictures do without them.", Font::SMALL, place, c.dim);
        place.cut_top(10.0);
        let line = place.cut_top(36.0);
        if self.files.running {
            ui.paint.fill(&line, 6.0, c.field);
            ui.paint.fill(&Area { w: line.w * self.files.progress, ..line }, 6.0, c.accent.at(0.35));
            ui.text(&format!("{:.0} %", self.files.progress * 100.0), Font::TEXT.side(Side::Middle), &line, c.text);
        } else if ui.button(id("files"), &line, icon::DOWNLOAD, "Get them from Steam", Look::Plain, true) {
            self.get_files(shared);
        }
        if !self.files.error.is_empty() {
            place.cut_top(8.0);
            ui.words(&self.files.error, Font::SMALL, place, c.bad);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_facts_are_short() {
        assert_eq!([0.0, 2_340_000.0, 45_600_000.0, 1_250_000_000.0].map(size_of), ["", "2.3 MB", "46 MB", "1.2 GB"]);
        assert_eq!(first_large("scene"), "Scene");
        assert_eq!(first_large(""), "");
    }
}
