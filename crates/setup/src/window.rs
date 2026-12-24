//! The small window of the setup, which also removes the program again.

use crate::bundle;
use crate::place::{self, Choice, PROGRAM};
use lite_core::home::Home;
use lite_core::settings::Look;
use lite_desktop::talk;
use lite_ui::area::Area;
use lite_ui::colours::Colours;
use lite_ui::paint::{Font, Side};
use lite_ui::ui::{icon, id, Kind, Ui};
use lite_ui::window::{self, Content, Shape, OWN, TITLE};
use lite_ui::{dialogs, logo};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

const NEWS: u32 = OWN;
const SHAPE: Shape = Shape { size: (600.0, 440.0), least: None };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// Asks where to, and what else.
    Ask,
    /// Replaces the version that is there and opens it again.
    Update,
    /// Like the first, but without a question, for tests and for managed computers.
    Quiet,
}

#[derive(Clone, Debug, PartialEq)]
enum Step {
    Ask,
    Works,
    Done,
    Failed(String),
}

#[derive(Default)]
struct Work {
    /// In parts of 1000.
    progress: AtomicU32,
    answer: Mutex<Option<Result<(), String>>>,
}

#[derive(Clone)]
enum Task {
    Install { bundle: &'static [u8], choice: Choice, way: Way },
    Remove { folder: PathBuf, all: bool },
}

struct Setup {
    window: HWND,
    colours: Colours,
    task: Task,
    step: Step,
    work: Arc<Work>,
    browse: bool,
}

fn install(bundle: &[u8], choice: &Choice, progress: impl FnMut(f32)) -> Result<(), String> {
    let files = bundle::unpack(bundle).map_err(|error| error.message())?;
    let worked = talk::service().is_some();
    place::install(&files, choice, progress)?;
    if worked {
        // The wallpaper comes back at once, whatever happens to the window.
        start(&choice.folder, &["--background"]);
    }
    Ok(())
}

fn start(folder: &Path, words: &[&str]) {
    let _ = std::process::Command::new(folder.join(PROGRAM)).args(words).current_dir(folder).spawn();
}

impl Setup {
    fn new(window: HWND, task: Task) -> Self {
        let mut setup = Self { window, colours: Colours::new(&Look::default()), task, step: Step::Ask, work: Arc::default(), browse: false };
        if matches!(setup.task, Task::Install { way: Way::Update, .. }) {
            setup.begin();
        }
        setup
    }

    fn begin(&mut self) {
        (self.step, self.work) = (Step::Works, Arc::default());
        let (work, window, task) = (Arc::clone(&self.work), self.window.0 as isize, self.task.clone());
        std::thread::spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            let tell = || _ = unsafe { PostMessageW(Some(HWND(window as *mut _)), NEWS, WPARAM(0), LPARAM(0)) };
            let done = match &task {
                Task::Install { bundle, choice, .. } => install(bundle, choice, |part| {
                    work.progress.store((part * 1000.0) as u32, Ordering::Relaxed);
                    tell();
                }),
                Task::Remove { folder, all } => place::uninstall(folder, Home::find().filter(|_| *all).as_ref()),
            };
            *work.answer.lock().unwrap() = Some(done);
            tell();
        });
    }

    fn ask(&mut self, ui: &mut Ui, mut area: Area) {
        let c = *ui.colours;
        let line = |ui: &mut Ui, area: &mut Area, name: &str, about: &str, on: &mut bool| {
            let mut line = area.cut_top(46.0);
            let control = line.cut_right(46.0);
            ui.switch(id(name), &control.middle(46.0, 28.0), name, on);
            line.cut_top(4.0);
            ui.text(name, Font::TEXT, &line.cut_top(20.0), c.text);
            ui.text(about, Font::SMALL, &line.cut_top(17.0), c.dim);
        };
        let mut buttons = area.cut_bottom(38.0);
        match &mut self.task {
            Task::Install { choice, .. } => {
                ui.text("Folder", Font::SMALL, &area.cut_top(18.0), c.dim);
                let mut place = area.cut_top(36.0);
                let other = place.cut_right(100.0);
                place.cut_right(8.0);
                ui.paint.fill(&place, 6.0, c.field);
                ui.text(&choice.folder.display().to_string(), Font::TEXT.sized(13.0), &place.within(12.0, 0.0), c.text);
                self.browse |= ui.button(id("folder"), &other, icon::FOLDER, "Other", Kind::Plain, true);
                area.cut_top(12.0);
                line(ui, &mut area, "Start with Windows", "Only the small service that shows the wallpaper", &mut choice.with_windows);
                line(ui, &mut area, "Icon on the desktop", "", &mut choice.on_desktop);
                if ui.button(id("go"), &buttons.cut_right(130.0), "", "Install", Kind::Main, true) {
                    self.begin();
                }
            }
            Task::Remove { all, .. } => {
                ui.words("Wallpaper and taskbar go back to what they were. Your videos and pictures stay where they are.", Font::TEXT, &mut area, c.text);
                area.cut_top(12.0);
                line(ui, &mut area, "Also remove my settings", "With the list of wallpapers and what was loaded from the Workshop", all);
                if ui.button(id("go"), &buttons.cut_right(130.0), "", "Remove", Kind::Main, true) {
                    self.begin();
                }
                buttons.cut_right(8.0);
                if ui.button(id("no"), &buttons.cut_right(100.0), "", "Keep it", Kind::Plain, true) {
                    window::close(self.window);
                }
            }
        }
    }
}

impl Content for Setup {
    fn colours(&self) -> Colours {
        self.colours
    }

    fn colours_changed(&mut self) {
        self.colours = Colours::new(&Look::default());
    }

    fn frame(&mut self, ui: &mut Ui, area: Area) {
        let c = *ui.colours;
        let mut area = area.within(36.0, 0.0);
        area.cut_top(TITLE);
        area.cut_bottom(28.0);
        let mut head = area.cut_top(64.0);
        logo::draw(ui, &head.cut_left(64.0));
        head.cut_left(18.0);
        head.cut_top(8.0);
        ui.text("Lite Engine", Font::HEAD.sized(24.0), &head.cut_top(30.0), c.text);
        let removes = matches!(self.task, Task::Remove { .. });
        let about = if removes { "Remove from this computer".into() } else { format!("Version {} · by Imran, imrann.my.id", env!("CARGO_PKG_VERSION")) };
        ui.text(&about, Font::TEXT.sized(13.0), &head.cut_top(20.0), c.dim);
        area.cut_top(24.0);
        match self.step.clone() {
            Step::Ask => self.ask(ui, area),
            Step::Works => {
                let part = self.work.progress.load(Ordering::Relaxed) as f32 / 1000.0;
                area.cut_top(50.0);
                ui.text(if removes { "Removing…" } else { "Installing…" }, Font::TEXT.side(Side::Middle), &area.cut_top(24.0), c.text);
                area.cut_top(10.0);
                let bar = area.cut_top(6.0);
                ui.paint.fill(&bar, 3.0, c.field);
                let part = ui.moving(id("progress"), 0, part.max(0.04));
                ui.paint.fill(&Area { w: bar.w * part, ..bar }, 3.0, c.accent);
            }
            Step::Done => {
                let mut buttons = area.cut_bottom(38.0);
                area.cut_top(50.0);
                let words = if removes { "It is gone. Thank you for having tried it." } else { "Everything is ready." };
                ui.text(words, Font::TEXT.side(Side::Middle), &area.cut_top(24.0), c.text);
                let name = if removes { "Close" } else { "Open Lite Engine" };
                if ui.button(id("end"), &buttons.cut_right(160.0), "", name, Kind::Main, true) {
                    if let Task::Install { choice, .. } = &self.task {
                        start(&choice.folder, &[]);
                    }
                    window::close(self.window);
                }
            }
            Step::Failed(why) => {
                let mut buttons = area.cut_bottom(38.0);
                area.cut_top(20.0);
                ui.text(icon::WARNING, Font::ICON.sized(26.0), &area.cut_top(34.0), c.text);
                area.cut_top(10.0);
                ui.words(&why, Font::TEXT, &mut area, c.text);
                if ui.button(id("again"), &buttons.cut_right(130.0), "", "Try again", Kind::Main, true) {
                    self.begin();
                }
                buttons.cut_right(8.0);
                if ui.button(id("no"), &buttons.cut_right(100.0), "", "Close", Kind::Plain, true) {
                    window::close(self.window);
                }
            }
        }
    }

    fn after(&mut self, window: HWND, _: bool) -> bool {
        let browse = std::mem::take(&mut self.browse);
        if browse {
            if let (Task::Install { choice, .. }, Some(folder)) = (&mut self.task, dialogs::folder(window, w!("Where to install Lite Engine"))) {
                choice.folder = place::folder_in(&folder);
            }
        }
        browse
    }

    fn message(&mut self, message: u32, _: WPARAM, _: LPARAM) -> bool {
        if message == NEWS {
            let answer = self.work.answer.lock().unwrap().take();
            match answer {
                Some(Ok(())) => {
                    self.step = Step::Done;
                    if let Task::Install { choice, way: Way::Update, .. } = &self.task {
                        start(&choice.folder, &[]);
                        window::close(self.window);
                    }
                }
                Some(Err(why)) => self.step = Step::Failed(why),
                None => {}
            }
        }
        message == NEWS
    }

    fn files(&mut self, _: Vec<PathBuf>) {}
}

/// Installs what is in the bundle. `to` is another folder than the one that would be offered.
pub fn setup(bundle: &'static [u8], way: Way, to: Option<PathBuf>, behind: bool) -> Result<(), String> {
    let mut choice = place::proposal();
    if let Some(folder) = to {
        choice.folder = folder;
    }
    if way == Way::Quiet {
        return install(bundle, &choice, |_| {});
    }
    let task = Task::Install { bundle, choice, way };
    window::run(w!("LiteEngineSetup"), "Lite Engine Setup", SHAPE, behind, |window| Box::new(Setup::new(window, task))).map_err(|error| error.message())
}

/// Removes the program that is in `folder`; this program must not be in there.
pub fn remove(folder: PathBuf, quiet: bool) -> Result<(), String> {
    if quiet {
        return place::uninstall(&folder, None);
    }
    let task = Task::Remove { folder, all: false };
    window::run(w!("LiteEngineSetup"), "Remove Lite Engine", SHAPE, false, |window| Box::new(Setup::new(window, task))).map_err(|error| error.message())
}
