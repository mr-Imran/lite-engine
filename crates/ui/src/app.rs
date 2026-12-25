//! The content of the window: a title with the pages, and the page that is open.

use crate::area::Area;
use crate::colours::Colours;
use crate::model::Model;
use crate::pages::library::LibraryPage;
use crate::pages::settings::SettingsPage;
use crate::pages::taskbar::TaskbarPage;
use crate::pages::widgets::WidgetsPage;
use crate::pages::workshop::WorkshopPage;
use crate::paint::Font;
use crate::thumbs::Thumbs;
use crate::ui::{icon, id, Cursor, Id, Key, Kind, Role, Ui};
use crate::updates::{Stage, Updates};
use crate::window::{self, Content, Shape, CAPTION, OWN, TITLE};
use lite_core::home::Home;
use lite_core::settings::Follow;
use lite_desktop::small::of_windows;
use lite_desktop::talk::Word;
use lite_style::system::System;
use lite_widgets::{Ground, Grounds};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, SetTimer};

const CLASS: PCWSTR = w!("LiteEngineWindow");
const THUMBS: u32 = OWN;
/// Another start of the program wants a certain page.
const OPEN: u32 = OWN + 1;
/// The helper for the Workshop has answered.
pub(crate) const WORKSHOP: u32 = OWN + 2;
/// There is news about a new version.
const UPDATES: u32 = OWN + 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Library,
    Workshop,
    Widgets,
    Taskbar,
    Settings,
}

const PAGES: [(Page, &str); 5] =
    [(Page::Library, "Library"), (Page::Workshop, "Workshop"), (Page::Widgets, "Widgets"), (Page::Taskbar, "Taskbar & dock"), (Page::Settings, "Settings")];

/// Something that opens a dialog of Windows, or takes a while. It is done after the frame.
#[derive(Clone, Debug, PartialEq)]
pub enum Later {
    AddFiles,
    AddFolder,
    ShowInFolder(PathBuf),
    Visit(String),
    Relink(String),
}

/// What all pages share.
pub struct Shared {
    pub model: Model,
    pub thumbs: Thumbs,
    pub updates: Updates,
    pub later: Vec<Later>,
    /// For messages of helpers.
    pub window: isize,
    wanted: Vec<(PathBuf, u32)>,
    grounds: Arc<Mutex<HashMap<GroundKey, Option<Ground>>>>,
}

/// A picture, the shape of the screen, and whether the glass is light.
type GroundKey = (PathBuf, (u32, u32), bool);

impl Shared {
    /// What a screen shows, as a picture.
    pub fn wallpaper(&self, screen: &str) -> Option<PathBuf> {
        let wallpaper = &self.model.settings.wallpaper;
        let item = wallpaper.on(screen).item.filter(|_| wallpaper.running);
        item.and_then(|id| Some(self.model.library.find(&id)?.picture().to_owned())).or_else(of_windows)
    }

    /// For a thread that has found something out: it makes the window look at it.
    pub fn waker(&self) -> impl Fn() + Send + 'static {
        let window = self.window;
        move || _ = unsafe { PostMessageW(Some(HWND(window as *mut _)), THUMBS, WPARAM(0), LPARAM(0)) }
    }

    /// Remembers the colour of the wallpaper, if the window is to have it.
    fn see(&mut self) {
        let look = &self.model.settings.look;
        if look.follow != Follow::Wallpaper || look.accent.is_some() {
            return;
        }
        let Some(screen) = self.model.screens.iter().find(|screen| screen.main) else {
            return;
        };
        let shape = screen.shape();
        // The colour is the same for light and dark glass.
        if let Some(ground) = self.wallpaper(&screen.name).and_then(|file| self.ground(&file, shape, System::now().light)) {
            self.model.settings.look.seen = ground.colour;
        }
    }

    /// The soft wallpaper that is behind the widgets. It is made by a thread, and the window hears of it.
    pub fn ground(&self, file: &Path, shape: (u32, u32), light: bool) -> Option<Ground> {
        let key = (file.to_owned(), shape, light);
        let mut known = self.grounds.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(ground) = known.get(&key) {
            return ground.clone();
        }
        known.insert(key.clone(), None);
        let (all, wake) = (self.grounds.clone(), self.waker());
        let _ = std::thread::Builder::new().name("ground".into()).spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let ground = Grounds::default().of(&key.0, key.1, key.2);
            all.lock().unwrap_or_else(PoisonError::into_inner).insert(key, ground);
            wake();
        });
        None
    }

    /// Draws the small picture of a file, or something in its place until it is there.
    pub fn picture(&mut self, ui: &mut Ui, file: &Path, area: &Area, radius: f32, sign: &str, zoom: f32) {
        let wide = if area.w > 340.0 { 640 } else { 384 };
        let mut hash = DefaultHasher::new();
        (file, wide, ui.paint.born).hash(&mut hash);
        let key = hash.finish();
        if !ui.paint.has_image(key) {
            if let Some(still) = self.thumbs.take(file, wide) {
                let _ = ui.paint.put_image(key, still.size, &still.pixels);
            } else {
                self.wanted.push((file.to_owned(), wide));
            }
        }
        let there = ui.paint.has_image(key);
        let solid = ui.moving(id(key), 0, f32::from(u8::from(there)));
        if solid < 1.0 {
            let c = ui.colours;
            ui.paint.fill(area, radius, c.field);
            if self.thumbs.has_none(file, wide) {
                ui.text(sign, Font::ICON.sized(28.0), area, c.dim);
            }
        }
        ui.paint.image(key, area, radius, solid, zoom);
    }
}

pub struct App {
    shared: Shared,
    page: Page,
    colours: Colours,
    library: LibraryPage,
    workshop: WorkshopPage,
    widgets: WidgetsPage,
    taskbar: TaskbarPage,
    settings: SettingsPage,
    /// To be said as soon as the window is there.
    news: Option<String>,
}

impl App {
    fn new(window: HWND, home: Home, page: Page, quiet: bool, start: fn()) -> Self {
        let model = Model::new(home, start);
        // The service can be paused elsewhere as well.
        unsafe { SetTimer(Some(window), 1, 1000, None) };
        let news = (!model.lost().is_empty()).then(|| {
            format!("A part of the settings was damaged and is back to what it was at the beginning: {}.", model.lost().join(", "))
        });
        let previews = model.engine_folder().join("previews");
        let mut updates = Updates::new(&model.home, window.0 as isize, UPDATES);
        if model.settings.updates.look && !quiet {
            updates.look(false);
        }
        let thumbs = Thumbs::new(window, THUMBS, previews);
        let mut app = Self {
            news,
            colours: Colours::new(&model.settings.look),
            shared: Shared { model, thumbs, updates, later: Vec::new(), window: window.0 as isize, wanted: Vec::new(), grounds: Arc::default() },
            page: Page::Library,
            library: LibraryPage::default(),
            workshop: WorkshopPage::default(),
            widgets: WidgetsPage::default(),
            taskbar: TaskbarPage::default(),
            settings: SettingsPage::default(),
        };
        app.open(page);
        app
    }

    fn open(&mut self, page: Page) {
        match (self.page == Page::Workshop, page == Page::Workshop) {
            (false, true) => self.workshop.enter(&mut self.shared),
            (true, false) => self.workshop.leave(),
            _ => {}
        }
        self.page = page;
        self.taskbar.opened();
    }

    fn title(&mut self, ui: &mut Ui, area: Area) {
        let c = *ui.colours;
        ui.paint.fill(&area, 0.0, c.panel);
        ui.paint.fill(&Area { y: area.bottom() - 1.0, h: 1.0, ..area }, 0.0, c.line);
        let mut rest = area;
        rest.cut_right(3.0 * CAPTION + 10.0);
        rest.cut_left(16.0);
        crate::logo::draw(ui, &rest.cut_left(24.0).middle(24.0, 24.0));
        rest.cut_left(10.0);
        ui.text("Lite Engine", Font::HEAD.sized(15.0), &rest.cut_left(96.0), c.text);
        rest.cut_left(18.0);
        for (index, (page, name)) in PAGES.into_iter().enumerate() {
            let wide = ui.paint.measure(name, &Font::STRONG, 1e4).0 + 28.0;
            let place = rest.cut_left(wide);
            let own = id("page").of(index);
            let chosen = page == self.page;
            let touch = ui.touch(own, &place.within(0.0, 8.0), Role::Tab, name, if chosen { "chosen" } else { "" });
            let bright = ui.moving(own, 0, f32::from(u8::from(chosen || touch.hover)));
            ui.text(name, Font::STRONG.side(crate::paint::Side::Middle), &place, c.dim.mix(c.text, bright));
            let line = ui.moving(own, 1, f32::from(u8::from(chosen)));
            let under = Area::new(place.x + 14.0, area.bottom() - 3.0, place.w - 28.0, 3.0);
            ui.paint.fill(&under.middle(under.w * line, 3.0), 1.5, c.accent.at(line));
            if touch.focus {
                ui.paint.frame(&place.within(2.0, 9.0), 6.0, 2.0, c.accent_text);
            }
            if touch.hover {
                ui.cursor = Cursor::Hand;
            }
            if touch.clicked || ui.input.ctrl && ui.has(Key::Letter(char::from(b'1' + index as u8))) {
                self.open(page);
            }
        }
        if let Some(release) = self.shared.updates.found().filter(|_| self.page != Page::Settings) {
            let name = format!("Version {}", release.version);
            let place = rest.cut_right(ui.wide(icon::DOWNLOAD, &name)).within(0.0, 9.0);
            rest.cut_right(8.0);
            if ui.button(id("new version"), &place, icon::DOWNLOAD, &name, Kind::Main, true) {
                self.open(Page::Settings);
                ui.memory.scroll_up(id("settings"));
            }
        }
        let model = &mut self.shared.model;
        let doing = model.doing;
        if doing.shows || doing.paused {
            let mut button = |sign: &str, name: &str| ui.sign(id(name), &rest.cut_right(34.0).within(1.0, 8.0), sign, name, Kind::Quiet);
            if model.settings.rotation.active && button(icon::NEXT, "Next wallpaper") {
                model.say(Word::Next);
            }
            let (sign, name) = if doing.paused { (icon::PLAY, "Go on") } else { (icon::PAUSE, "Pause the wallpaper") };
            if button(sign, name) {
                model.say(Word::Pause);
                model.doing.paused = !doing.paused;
            }
        }
    }
}

impl Content for App {
    fn colours(&self) -> Colours {
        self.colours
    }

    fn colours_changed(&mut self) {
        // Windows says the same when it has another wallpaper.
        self.shared.grounds.lock().unwrap_or_else(PoisonError::into_inner).clear();
        self.colours = Colours::new(&self.shared.model.settings.look);
    }

    fn frame(&mut self, ui: &mut Ui, area: Area) {
        let mut rest = area;
        let title = rest.cut_top(TITLE);
        if let Some(news) = self.news.take() {
            ui.memory.toast(news, true);
        }
        self.shared.thumbs.collect();
        self.shared.see();
        match self.page {
            Page::Library => self.library.draw(ui, rest, &mut self.shared),
            Page::Workshop => self.workshop.draw(ui, rest, &mut self.shared),
            Page::Widgets => self.widgets.draw(ui, rest, &mut self.shared),
            Page::Taskbar => self.taskbar.draw(ui, rest, &mut self.shared),
            Page::Settings => self.settings.draw(ui, rest, &mut self.shared),
        }
        self.title(ui, title);
        self.shared.thumbs.want(std::mem::take(&mut self.shared.wanted));
    }

    fn after(&mut self, window: HWND, held: bool) -> bool {
        let model = &mut self.shared.model;
        model.settings.tidy();
        let looks = Colours::new(&model.settings.look);
        let mut again = looks != self.colours;
        self.colours = looks;
        again |= model.save(held).unwrap_or(false);
        for later in std::mem::take(&mut self.shared.later) {
            again = true;
            match later {
                Later::AddFiles => self.library.add(crate::dialogs::files(window), &mut self.shared),
                Later::AddFolder => self.library.add(crate::dialogs::folder(window, w!("Add a folder with wallpapers")).into_iter().collect(), &mut self.shared),
                Later::ShowInFolder(file) => crate::dialogs::show_in_folder(&file),
                Later::Visit(address) => crate::dialogs::visit(&address),
                Later::Relink(item) => {
                    if let Some(file) = crate::dialogs::files(window).first() {
                        self.shared.model.library.relink(&item, file);
                    }
                }
            }
        }
        again
    }

    fn message(&mut self, message: u32, what: WPARAM, _: LPARAM) -> bool {
        match message {
            OPEN => {
                if let Some((page, _)) = what.0.checked_sub(1).and_then(|index| PAGES.get(index)) {
                    self.open(*page);
                }
                true
            }
            THUMBS => true,
            WORKSHOP => {
                self.workshop.answers(&mut self.shared);
                true
            }
            UPDATES => {
                if let Some(setup) = self.shared.updates.answers() {
                    // It waits until this window is closed, and opens it again at the end.
                    match std::process::Command::new(&setup).arg("--update").spawn() {
                        Ok(_) => window::close(HWND(self.shared.window as *mut _)),
                        Err(error) => self.shared.updates.failed(format!("The setup could not be started. {error}")),
                    }
                }
                if matches!(self.shared.updates.stage(), Stage::Failed(_)) {
                    self.news = Some(self.shared.updates.says());
                }
                true
            }
            window::TICK => {
                let before = (self.shared.model.doing, self.shared.model.screens.len());
                self.shared.model.look();
                self.workshop.tick(&self.shared);
                before != (self.shared.model.doing, self.shared.model.screens.len())
            }
            _ => false,
        }
    }

    fn files(&mut self, files: Vec<PathBuf>) {
        self.open(Page::Library);
        self.library.add(files, &mut self.shared);
    }
}

/// Opens the window, or a page in the one that is open. `start` starts the service if it is not there;
/// `quiet` is for tests.
pub fn run(home: Home, page: Option<Page>, quiet: bool, start: fn()) -> windows::core::Result<()> {
    let number = PAGES.iter().position(|(known, _)| Some(*known) == page).map_or(0, |index| index + 1);
    if !quiet && window::show(CLASS, OPEN, number) {
        // It is open already.
        return Ok(());
    }
    let shape = Shape { size: (1240.0, 800.0), least: Some((980.0, 620.0)) };
    window::run(CLASS, "Lite Engine", shape, quiet, |window| Box::new(App::new(window, home, page.unwrap_or(Page::Library), quiet, start)))
}

pub fn search_id() -> Id {
    id("search")
}
