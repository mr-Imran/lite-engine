//! Puts everything together: listens to Windows, asks the rules, tells the players.

use crate::others;
use crate::scenes::{self, About};
use crate::plan::{plan, Scene};
use crate::tray::{Choice, Tray, APP, KEY_SELECT, SELECT};
use crate::turn::{Memory, Turn};
use crate::walls::{self, Walls};
use lite_bar::Owner;
use lite_core::home::Home;
use lite_core::library::Library;
use lite_core::rules::{decide, Decision, Run, World};
use lite_core::settings::Settings;
use lite_core::store::Sections;
use lite_desktop::behind::{self, Place};
use lite_desktop::screens::{screens, Screen};
use lite_desktop::sight::{look, Watch};
use lite_desktop::small::of_windows;
use lite_desktop::talk::{self, Doing, Word};
use lite_monitor::{Monitor, Plan as Numbers};
use lite_player::Tell;
use lite_scenes::engine::{Engine, Phase};
use lite_scenes::steam;
use lite_widgets::{place as place_widget, Common, Plan as Shelf, Pose, Stage};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::{w, Result};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::*;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::SystemServices::{GUID_CONSOLE_DISPLAY_STATE, GUID_POWER_SAVING_STATUS};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows::Win32::UI::WindowsAndMessaging::*;

const LOOK: u32 = WM_APP + 2;
const PLAYER: u32 = WM_APP + 3;
const TRAY: u32 = WM_APP + 4;
const ENGINE: u32 = WM_APP + 5;

/// Timers of the window, by what is to be done then.
const LATER: usize = 1;
const FADED: usize = 2;
const TURN: usize = 3;
const SCREENS: usize = 4;
const HEAR: usize = 5;
const EXPLORER: usize = 6;

const FADE: Duration = Duration::from_millis(600);
/// While a window is dragged there is something new a hundred times in a second.
const NOT_BEFORE: Duration = Duration::from_millis(150);
/// How often to listen whether others make a sound; only while we do.
const LISTEN: Duration = Duration::from_millis(1500);

/// Opens the window of Lite Engine with these words.
pub type Open = fn(&[&str]);

struct Service {
    window: HWND,
    home: Home,
    settings: Settings,
    library: Library,
    memory: Memory,
    turn: Turn,
    screens: Vec<Screen>,
    place: Option<Place>,
    walls: Walls,
    /// Draws what our own player cannot.
    engine: Engine,
    drawn: Vec<Scene>,
    /// A picture of what every screen shows, for the glass of the widgets.
    pictures: Vec<Option<PathBuf>>,
    widgets: Stage,
    watch: Option<Watch>,
    looked: Instant,
    world: World,
    decision: Option<Decision>,
    others: bool,
    failed: bool,
    tray: Tray,
    taskbar: Owner,
    monitor: Monitor,
    open: Open,
}

thread_local! {
    /// Why nobody can see the desktop: it is locked, or the screens are off. Not in the service, because
    /// Windows may say so at any time, also while the service is at work.
    static LOCKED: Cell<bool> = const { Cell::new(false) };
    static DARK: Cell<bool> = const { Cell::new(false) };
    static SERVICE: RefCell<Option<Service>> = const { RefCell::new(None) };
}

fn seed() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |time| time.as_nanos() as u64)
}

fn minute() -> u16 {
    let now = unsafe { GetLocalTime() };
    now.wHour * 60 + now.wMinute
}

fn read(home: &Home) -> (Settings, Library) {
    let settings = Settings::read(&mut Sections::load(&home.settings()));
    (settings, Sections::load(&home.library()).take("library"))
}

impl Service {
    fn new(window: HWND, home: Home, open: Open) -> Self {
        let (settings, library) = read(&home);
        let mut memory: Memory = Sections::load(&home.memory()).take("memory");
        let turn = Turn::new(&settings, &mut memory, seed(), Instant::now());
        let mut taskbar = Owner::new(home.folder());
        taskbar.set(&settings.taskbar);
        let engine = Engine::new(home.folder().join("Engine"), window.0 as isize, ENGINE);
        Self {
            window,
            home,
            settings,
            library,
            memory,
            turn,
            screens: screens(),
            place: None,
            walls: Walls::default(),
            engine,
            drawn: Vec::new(),
            pictures: Vec::new(),
            widgets: Stage::default(),
            watch: None,
            looked: Instant::now(),
            world: World::default(),
            decision: None,
            others: false,
            failed: false,
            tray: Tray::new(window, TRAY),
            taskbar,
            monitor: Monitor::new(open),
            open,
        }
    }

    fn after(&self, timer: usize, time: Option<Duration>) {
        unsafe {
            match time {
                // Windows may wake us together with others; that saves power.
                Some(time) => {
                    let wait = time.as_millis().clamp(10, 3_600_000) as u32;
                    let slack = if wait > 5000 { 1000 } else { TIMERV_DEFAULT_COALESCING };
                    SetCoalescableTimer(Some(self.window), timer, wait, None, slack);
                }
                None => {
                    let _ = KillTimer(Some(self.window), timer);
                }
            }
        }
    }

    /// The numbers on the taskbar. They have nothing to do with the wallpaper.
    fn show_numbers(&mut self) {
        let readout = &self.settings.readout;
        let plan = readout.active.then(|| Numbers { readout: readout.clone(), unseen: LOCKED.get() || DARK.get() });
        self.monitor.set(plan);
    }

    /// Files, screens or the time have changed: shows what is to be shown now.
    fn show(&mut self) {
        let scenes = plan(&self.settings, &self.library, &self.screens, self.turn.item(minute()));
        let any = !scenes.is_empty() || self.has_widgets();
        self.pictures = self.has_widgets().then(|| self.pictures(&scenes)).unwrap_or_default();
        if any && self.place.is_none_or(|place| !place.exists()) {
            self.place = behind::find();
        }
        let tell = Tell { window: self.window.0 as isize, message: PLAYER };
        match self.place {
            Some(place) => {
                let (drawn, scenes): (Vec<_>, Vec<_>) = scenes.into_iter().partition(|scene| scene.kind.needs_engine());
                self.drawn = drawn;
                let shown = self.walls.show(scenes, !self.drawn.is_empty(), &place, &self.settings.playback, FADE, tell);
                if shown.is_err() {
                    self.place = None;
                }
            }
            // The Explorer is not ready yet.
            None if any => {}
            None => {
                self.walls.lose();
                self.drawn.clear();
            }
        }
        // What is new was put in front of them.
        self.widgets.raise();
        if self.place.is_none() && any {
            self.after(SCREENS, Some(Duration::from_secs(2)));
        }
        self.after(TURN, self.turn.left(minute(), Instant::now()));
        self.decision = None;
        self.look();
    }

    /// Where there is none of our wallpapers, the one of Windows is seen.
    fn pictures(&self, scenes: &[Scene]) -> Vec<Option<PathBuf>> {
        let mut pictures = vec![of_windows(); self.screens.len()];
        for scene in scenes {
            let picture = self.library.find(&scene.item).map(|item| item.picture().to_owned());
            scene.spots.iter().filter_map(|spot| Some((spot.screen, picture.clone()?))).for_each(|(screen, picture)| pictures[screen] = Some(picture));
        }
        pictures
    }

    /// Windows looks different, and the widgets do as it does.
    fn restyle(&mut self) {
        if self.has_widgets() {
            self.pictures = self.pictures(&plan(&self.settings, &self.library, &self.screens, self.turn.item(minute())));
            self.widgets.again();
            self.decision = None;
            self.look();
        }
    }

    fn has_widgets(&self) -> bool {
        self.settings.widgets.active && !self.settings.widgets.items.is_empty() && !self.screens.is_empty()
    }

    /// Looks at what is going on and tells the players if that changes anything.
    fn look(&mut self) {
        self.looked = Instant::now();
        self.show_numbers();
        self.after(LATER, None);
        if self.walls.is_empty() && self.drawn.is_empty() && !self.has_widgets() {
            // Nothing runs that could be paused, so there is nothing to look out for.
            self.widgets.set(None);
            (self.watch, self.decision) = (None, None);
            self.after(HEAR, None);
            self.walls.run(&[], false);
            self.draw();
            return;
        }
        let own = self.window.0 as isize;
        self.watch.get_or_insert_with(|| Watch::new(own, LOOK)).seen();
        self.world = look(&self.screens, LOCKED.get() || DARK.get(), self.others);
        self.decide();
        if self.turn.is_due(Instant::now()) {
            self.step(true);
        }
    }

    fn decide(&mut self) {
        let mut decision = decide(&self.world, &self.settings.pause, &self.settings.playback);
        self.place_widgets(&decision.screens);
        if self.memory.paused {
            decision.screens.iter_mut().for_each(|run| *run = (*run).max(Run::Hold));
            decision.sound = false;
        }
        let playback = &self.settings.playback;
        let listens = !playback.muted && playback.volume > 0 && playback.quiet_for_others;
        let moves = decision.screens.iter().any(|run| *run < Run::Hold);
        self.after(HEAR, (listens && moves).then_some(LISTEN));
        if self.decision.as_ref() != Some(&decision) {
            self.decision = Some(decision);
            self.draw();
        }
    }

    /// The widgets are seen for as long as the desktop is, also while the wallpaper stands still.
    fn place_widgets(&mut self, runs: &[Run]) {
        let Some(place) = self.place.filter(|_| self.has_widgets()) else {
            self.widgets.set(None);
            return;
        };
        let saves = self.settings.pause.when_covered;
        let main = self.screens.iter().position(|screen| screen.main).unwrap_or(0);
        let widgets = &self.settings.widgets;
        let poses = widgets.items.iter().map(|widget| {
            let index = self.screens.iter().position(|screen| screen.name == widget.screen).unwrap_or(main);
            let screen = &self.screens[index];
            let hidden = self.world.away || saves && self.world.screens.get(index).is_some_and(|view| view.covered);
            let run = if hidden { Run::Rest } else { runs.get(index).map_or(Run::Play, |run| (*run).min(Run::Hold)) };
            Pose {
                area: place_widget(widget, &screen.work, screen.scale, widgets.grid),
                screen: screen.area,
                behind: self.pictures.get(index).cloned().flatten(),
                scale: screen.scale * f32::from(widget.size) / 100.0,
                widget: widget.clone(),
                run,
            }
        });
        let common = Common {
            moving: widgets.moving,
            card: widgets.card,
            solid: f32::from(widgets.solid) / 100.0,
            shade: widgets.shade,
            colour: widgets.colour.or(self.settings.look.accent),
            follow: self.settings.look.follow,
        };
        let plan = Shelf { place, common, poses: poses.collect() };
        self.widgets.set(Some(plan));
    }

    /// Tells the players and the engine what the rules have decided.
    fn draw(&mut self) {
        let (runs, sound) = self.decision.as_ref().map_or((&[][..], false), |decision| (&decision.screens[..], decision.sound));
        let heard = self.walls.run(runs, sound);
        let Some(place) = self.place.filter(|_| !self.drawn.is_empty()) else {
            // What it shows stays until the others are there.
            if self.walls.is_settled() {
                self.engine.apply(None);
            }
            return;
        };
        self.engine.apply(Some(scenes::plan(
            &self.drawn,
            About {
                screens: &self.screens,
                runs,
                playback: &self.settings.playback,
                wishes: &self.settings.scenes,
                sound: sound && !heard,
                assets: steam::assets(&self.home.folder().join("Engine")),
                desktop: place.number(),
            },
        )));
    }

    /// The next wallpaper, or the one before. Nobody would see it now if all screens stand still.
    fn step(&mut self, forward: bool) {
        self.turn.step(forward, &mut self.memory, Instant::now());
        self.remember();
        self.show();
    }

    fn remember(&self) {
        let mut sections = Sections::default();
        sections.put("memory", &self.memory);
        let _ = sections.save(&self.home.memory());
    }

    fn hear(&mut self, word: Word) -> isize {
        match word {
            Word::Read => {
                let playback = self.settings.playback.clone();
                (self.settings, self.library) = read(&self.home);
                self.turn.change(&self.settings, &mut self.memory, seed());
                if playback != self.settings.playback {
                    self.walls.set_playback(&self.settings.playback);
                }
                self.taskbar.set(&self.settings.taskbar);
                self.failed = false;
                self.engine.again();
                self.show();
            }
            Word::Next => self.step(true),
            Word::Back => self.step(false),
            Word::Pause => {
                self.memory.paused = !self.memory.paused;
                self.remember();
                self.decide();
            }
            Word::Quit => unsafe { PostQuitMessage(0) },
            Word::Ask => return self.doing().bits(),
        }
        0
    }

    fn doing(&self) -> Doing {
        let moves = self.decision.as_ref().is_some_and(|decision| decision.screens.iter().any(|run| *run < Run::Hold));
        Doing { shows: !self.walls.is_empty() || !self.drawn.is_empty(), moves, paused: self.memory.paused, failed: self.failed }
    }

    fn players(&mut self) {
        let engine = self.engine.state();
        let ready = self.drawn.is_empty() || matches!(engine.phase, Phase::Runs | Phase::Failed);
        let mut news = self.walls.tidy(FADE, ready);
        self.after(FADED, news.again);
        // The windows of the engine come late.
        self.widgets.raise();
        if engine.phase == Phase::Failed {
            news.failed.extend(self.drawn.first().map(|scene| (scene.item.clone(), engine.why)));
        }
        for (item, why) in &news.failed {
            let title = self.library.find(item).map_or("", |item| item.title.as_str());
            if !self.failed {
                self.tray.tell(&format!("“{title}” cannot be shown"), why);
            }
            self.failed = true;
        }
        if self.drawn.is_empty() {
            self.draw();
        }
    }

    fn timer(&mut self, which: usize) {
        self.after(which, None);
        match which {
            LATER => self.look(),
            FADED => self.players(),
            TURN if self.turn.is_due(Instant::now()) => {
                // If nobody can see it, it waits until somebody can.
                if self.doing().moves {
                    self.step(true);
                }
            }
            TURN => self.show(),
            SCREENS => {
                self.screens = screens();
                self.show();
            }
            EXPLORER => {
                // It has been started again. All windows inside of it are gone.
                self.walls.lose();
                self.place = None;
                self.engine.apply(None);
                self.widgets.set(None);
                self.tray.appear();
                self.after(SCREENS, Some(Duration::from_millis(700)));
            }
            HEAR => {
                let others = others::can_be_heard(|process| self.engine.owns(process));
                if std::mem::replace(&mut self.others, others) != others {
                    self.world.others_make_sound = others;
                }
                self.decide();
            }
            _ => {}
        }
    }

}

/// What the user has clicked in the menu. The service is not borrowed while the menu is open, since
/// Windows goes on sending messages then.
fn menu(at: POINT) {
    let Some((tray, doing, turns, load)) = SERVICE.with_borrow(|service| {
        let service = service.as_ref()?;
        Some((service.tray.for_menu(), service.doing(), service.settings.rotation.active, service.monitor.is_running()))
    }) else {
        return;
    };
    let chosen = tray.menu(at, doing, turns, load);
    with(|service| match chosen {
        Some(Choice::Open) => (service.open)(&[]),
        Some(Choice::Load) => service.monitor.toggle(),
        Some(Choice::Next) => service.step(true),
        Some(Choice::Back) => service.step(false),
        Some(Choice::Pause) => _ = service.hear(Word::Pause),
        Some(Choice::Quit) => _ = service.hear(Word::Quit),
        None => {}
    });
}

/// Nothing happens if Windows sends something while another message is being worked on. What must not
/// be missed goes through a timer or a posted message, which wait for their turn.
fn with(work: impl FnOnce(&mut Service)) {
    SERVICE.with(|service| {
        if let Ok(mut service) = service.try_borrow_mut() {
            service.as_mut().map(work);
        }
    });
}

unsafe extern "system" fn answer(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        LOOK => with(|service| match NOT_BEFORE.checked_sub(service.looked.elapsed()) {
            // Until we have looked, no further message is sent.
            Some(rest) => service.after(LATER, Some(rest)),
            None => service.look(),
        }),
        PLAYER | ENGINE => with(Service::players),
        TRAY => match l.0 as u32 & 0xFFFF {
            WM_CONTEXTMENU => menu(POINT { x: (w.0 & 0xFFFF) as i16 as i32, y: (w.0 >> 16 & 0xFFFF) as i16 as i32 }),
            // With the mouse and with the keyboard.
            SELECT | KEY_SELECT => with(|service| (service.open)(&[])),
            _ => {}
        },
        talk::MESSAGE => {
            let mut answer = 0;
            if let Some(word) = Word::from(w.0) {
                with(|service| answer = service.hear(word));
            }
            return LRESULT(answer);
        }
        WM_TIMER => with(|service| service.timer(w.0)),
        // Screens say several times that they have changed, and need a moment.
        WM_DISPLAYCHANGE => _ = SetTimer(Some(window), SCREENS, 700, None),
        WM_SETTINGCHANGE if w.0 as u32 == SPI_SETWORKAREA.0 => _ = SetTimer(Some(window), SCREENS, 700, None),
        // The theme, the colour or the wallpaper of Windows.
        WM_SETTINGCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED => with(|service| service.restyle()),
        WM_TIMECHANGE => with(|service| {
            service.widgets.again();
            service.show();
        }),
        WM_WTSSESSION_CHANGE => {
            match w.0 as u32 {
                WTS_SESSION_LOCK | WTS_CONSOLE_DISCONNECT => LOCKED.set(true),
                WTS_SESSION_UNLOCK | WTS_CONSOLE_CONNECT => LOCKED.set(false),
                _ => {}
            }
            SetTimer(Some(window), LATER, 10, None);
        }
        WM_POWERBROADCAST if w.0 as u32 == PBT_APMRESUMEAUTOMATIC => with(|service| service.widgets.again()),
        WM_POWERBROADCAST if w.0 as u32 == PBT_POWERSETTINGCHANGE => {
            let about = &*(l.0 as *const POWERBROADCAST_SETTING);
            if about.PowerSetting == GUID_CONSOLE_DISPLAY_STATE {
                DARK.set(about.Data[0] == 0);
            } else {
                // While power is saved, less moves.
                with(|service| service.widgets.again());
            }
            SetTimer(Some(window), LATER, 10, None);
        }
        WM_CLOSE | WM_ENDSESSION => PostQuitMessage(0),
        _ if message == explorer() => _ = SetTimer(Some(window), EXPLORER, 10, None),
        _ => return DefWindowProcW(window, message, w, l),
    }
    LRESULT(0)
}

fn explorer() -> u32 {
    static MESSAGE: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *MESSAGE.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) })
}

/// Runs until it is told to quit. `open` shows the window of Lite Engine.
pub fn run(home: Home, open: Open) -> Result<()> {
    unsafe {
        // Only one for every user who is signed in.
        let _only = CreateMutexW(None, true, w!("Local\\LiteEngineService"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Ok(());
        }
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let _ = SetCurrentProcessExplicitAppUserModelID(APP);
        walls::register()?;
        let module: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW { lpfnWndProc: Some(answer), hInstance: module, lpszClassName: talk::CLASS, ..Default::default() };
        RegisterClassW(&class);
        // Not one that is only for messages: those are not told about screens and power.
        let window = CreateWindowExW(WS_EX_TOOLWINDOW, talk::CLASS, w!("Lite Engine"), WS_POPUP, 0, 0, 0, 0, None, None, Some(module), None)?;
        let service = Service::new(window, home, open);
        SERVICE.set(Some(service));
        let _ = WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION);
        let power = [GUID_CONSOLE_DISPLAY_STATE, GUID_POWER_SAVING_STATUS]
            .map(|what| RegisterPowerSettingNotification(window.into(), &what, DEVICE_NOTIFY_WINDOW_HANDLE));
        with(|service| {
            service.remember();
            service.show();
        });

        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            DispatchMessageW(&message);
        }

        for handle in power.into_iter().flatten() {
            let _ = UnregisterPowerSettingNotification(handle);
        }
        let _ = WTSUnRegisterSessionNotification(window);
        // Outside of the borrow, since windows get messages while they go.
        let service = SERVICE.take();
        drop(service);
        let _ = DestroyWindow(window);
        Ok(())
    }
}
