//! The thread of the dock: takes what the user does, moves the icons, and keeps up with Windows.
//!
//! Window procedures only note what happened. Everything is handled in the loop, so a menu, which
//! runs a loop of its own, can never get in the way.

use super::apps::{self, App, Found, Scout};
use super::edge::Edge;
use super::icons::Icon;
use super::paint::{Painter, Tile};
use super::panel::{Panel, Spot};
use super::screen::{approach, attention, starting, Dragged, Item, Screen, Stage, What};
use super::space::Space;
use super::{lock, parts, Shared, Wanted};
use crate::start_place::StartPlace;
use crate::win::to_wide;
use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Once};
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{ValidateRect, HMONITOR};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SendInput, SetCapture, TrackMouseEvent, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_KEYUP, TME_LEAVE, TRACKMOUSEEVENT, VIRTUAL_KEY, VK_LWIN, VK_S, VK_TAB, VK_X,
};
use windows::Win32::UI::Shell::ABN_POSCHANGED;
use windows::Win32::UI::WindowsAndMessaging::*;

/// The settings changed, the scout is back, the dock should go.
pub(super) const SETTINGS: u32 = WM_APP + 1;
const FOUND: u32 = WM_APP + 2;
pub(super) const STOP: u32 = WM_APP + 3;
/// Windows has something to say about the strip that is kept free.
const SPACE: u32 = WM_APP + 4;
/// Only in debug builds: a pointer that is not really there, for tests on a desktop in use.
const FAKE: u32 = WM_APP + 9;

const LOOK_EVERY: Duration = Duration::from_secs(2);
const CHECK_EVERY: Duration = Duration::from_millis(1000);
/// Time on an icon until its windows are shown, and until they go again.
const HOVER: Duration = Duration::from_millis(420);
const AWAY: Duration = Duration::from_millis(280);

enum Event {
    Move(isize, i32, i32, bool),
    Leave(isize),
    Down(isize, i32, i32),
    Up(isize, i32, i32),
    Right(isize, i32, i32),
    Middle(isize, i32, i32),
    Released,
    Paint,
    /// Something about this window: opened, closed, renamed, in front, asking for attention.
    Shell(u32, isize),
    Front,
    /// A taskbar that hides has moved.
    Bar,
    /// So has the window of Start or Search.
    Start,
    Space,
    Settings,
    Found,
}

thread_local! {
    static EVENTS: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
    /// The windows to watch, and whether each is a taskbar.
    static WATCHED: RefCell<Vec<(isize, bool)>> = const { RefCell::new(Vec::new()) };
}

fn note(event: Event) {
    EVENTS.with(|events| {
        let mut events = events.borrow_mut();
        // Only the last place of the pointer counts.
        if let (Event::Move(window, ..), Some(Event::Move(before, ..))) = (&event, events.last()) {
            if window == before {
                events.pop();
            }
        }
        events.push(event);
    });
}

static SHELL_MESSAGE: AtomicU32 = AtomicU32::new(0);

extern "system" fn window_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let id = window.0 as isize;
    let (x, y) = (i32::from(l.0 as i16), i32::from((l.0 >> 16) as i16));
    match message {
        WM_MOUSEMOVE => note(Event::Move(id, x, y, false)),
        WM_MOUSELEAVE => note(Event::Leave(id)),
        WM_LBUTTONDOWN => note(Event::Down(id, x, y)),
        WM_LBUTTONUP => note(Event::Up(id, x, y)),
        WM_RBUTTONUP => note(Event::Right(id, x, y)),
        WM_MBUTTONUP => note(Event::Middle(id, x, y)),
        WM_CAPTURECHANGED => note(Event::Released),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_PAINT => {
            unsafe {
                let _ = ValidateRect(Some(window), None);
            }
            note(Event::Paint);
        }
        WM_ERASEBKGND => return LRESULT(1),
        SETTINGS => note(Event::Settings),
        FOUND => note(Event::Found),
        SPACE if w.0 as u32 == ABN_POSCHANGED => note(Event::Space),
        STOP => unsafe {
            // Also out of an open menu.
            let _ = EndMenu();
        },
        FAKE if cfg!(debug_assertions) => match w.0 {
            0 => note(Event::Leave(id)),
            1 => note(Event::Move(id, x, y, true)),
            2 => note(Event::Down(id, x, y)),
            3 => note(Event::Up(id, x, y)),
            _ => note(Event::Middle(id, x, y)),
        },
        _ if message == SHELL_MESSAGE.load(Ordering::Relaxed) && message != 0 => note(Event::Shell(w.0 as u32, l.0)),
        _ => return unsafe { DefWindowProcW(window, message, w, l) },
    }
    LRESULT(0)
}

unsafe extern "system" fn in_front(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    note(Event::Front);
}

unsafe extern "system" fn moved(_: HWINEVENTHOOK, _: u32, window: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object != OBJID_WINDOW.0 {
        return;
    }
    let known = WATCHED.with(|all| all.borrow().iter().find(|(known, _)| *known == window.0 as isize).copied());
    match known {
        Some((_, true)) => note(Event::Bar),
        Some((_, false)) => note(Event::Start),
        None => {}
    }
}

/// Tells when a window of another program moves.
struct Watch(HWINEVENTHOOK);

impl Watch {
    fn new(window: isize) -> Option<Self> {
        let mut process = 0;
        let thread = unsafe { GetWindowThreadProcessId(handle(window), Some(&mut process)) };
        if thread == 0 {
            return None;
        }
        let what = EVENT_OBJECT_LOCATIONCHANGE;
        let hook = unsafe { SetWinEventHook(what, what, None, Some(moved), process, thread, WINEVENT_OUTOFCONTEXT) };
        (!hook.is_invalid()).then_some(Self(hook))
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        unsafe {
            let _ = UnhookWinEvent(self.0);
        }
    }
}

const CLASS: PCWSTR = w!("LiteEngineDock");

pub(super) fn create(style: WINDOW_EX_STYLE) -> Option<HWND> {
    static ONCE: Once = Once::new();
    unsafe {
        let module = GetModuleHandleW(None).ok()?;
        ONCE.call_once(|| {
            RegisterClassExW(&WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(window_proc),
                hInstance: module.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: CLASS,
                ..Default::default()
            });
        });
        CreateWindowExW(style, CLASS, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(module.into()), None).ok()
    }
}

/// What the scout is asked to do.
enum Ask {
    Look,
    Keep(Box<App>),
    Remove(String),
    Order(Vec<String>),
}

struct Helper {
    ask: Sender<Ask>,
    thread: Arc<AtomicU32>,
}

impl Helper {
    fn start(shared: &Arc<Shared>, wanted: &Wanted) -> Self {
        let (ask, asked) = channel();
        let thread = Arc::new(AtomicU32::new(0));
        let (own, shared, directory) = (thread.clone(), shared.clone(), wanted.directory.clone());
        let scale = wanted.bars.iter().map(|bar| bar.scale).fold(1.0, f32::max);
        let side = if super::fit::ICONS.end() * super::fit::ZOOM.end() / 100 < 142 && scale < 1.3 { 128 } else { 256 };
        let _ = std::thread::Builder::new()
            .name("dock-scout".into())
            .spawn(move || scout(&shared, &asked, &own, &directory, side));
        Self { ask, thread }
    }

    fn ask(&self, what: Ask) {
        let _ = self.ask.send(what);
        self.wake(WM_APP);
    }

    fn wake(&self, message: u32) {
        let thread = self.thread.load(Ordering::Acquire);
        if thread != 0 {
            unsafe {
                let _ = PostThreadMessageW(thread, message, WPARAM(0), LPARAM(0));
            }
        }
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        self.wake(WM_QUIT);
    }
}

fn scout(shared: &Shared, asked: &Receiver<Ask>, thread: &AtomicU32, directory: &std::path::Path, side: u32) {
    unsafe {
        let ready = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let mut message = MSG::default();
        let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
        thread.store(GetCurrentThreadId(), Ordering::Release);
        let mut scout = Scout::new(directory, side);
        let mut last: Option<Found> = None;
        while !shared.stop.load(Ordering::Acquire) {
            let found = scout.look();
            if last.as_ref() != Some(&found) {
                *lock(&shared.found) = Some(found.clone());
                last = Some(found);
                shared.tell(FOUND);
            }
            if GetMessageW(&mut message, None, 0, 0).0 <= 0 {
                break;
            }
            DispatchMessageW(&message);
            for ask in asked.try_iter() {
                match ask {
                    Ask::Look => {}
                    Ask::Keep(app) => scout.keep(&app),
                    Ask::Remove(id) => scout.remove(&id),
                    Ask::Order(order) => scout.set_order(order),
                }
            }
        }
        drop(scout);
        if ready {
            CoUninitialize();
        }
    }
}

pub(super) fn run(shared: Arc<Shared>) {
    unsafe {
        let ready = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let hidden = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        if let (Some(main), Some(panel)) = (create(WS_EX_TOOLWINDOW), create(hidden | WS_EX_TOPMOST)) {
            shared.main.store(main.0 as isize, Ordering::Release);
            let topic = to_wide("SHELLHOOK");
            SHELL_MESSAGE.store(RegisterWindowMessageW(PCWSTR(topic.as_ptr())), Ordering::Relaxed);
            let listening = RegisterShellHookWindow(main).as_bool();
            let front = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(in_front),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            let wanted = lock(&shared.wanted).clone();
            if let Some(wanted) = wanted {
                Ui::new(main, panel, shared.clone(), wanted).run();
            }
            if listening {
                let _ = DeregisterShellHookWindow(main);
            }
            let _ = UnhookWinEvent(front);
            shared.main.store(0, Ordering::Release);
            let _ = DestroyWindow(main);
        }
        if ready {
            CoUninitialize();
        }
    }
}

/// A mouse button that is down on an icon.
struct Press {
    window: isize,
    id: String,
    from: (i32, i32),
    /// Set once the pointer has moved far enough to mean it.
    dragged: Option<(f32, f32)>,
    order: Vec<String>,
}

/// The icon the pointer rests on.
struct Hover {
    window: isize,
    id: String,
    since: Instant,
    /// Not after a click; the user knows then what is there.
    waiting: bool,
}

struct Ui {
    main: HWND,
    shared: Arc<Shared>,
    helper: Helper,
    wanted: Wanted,
    painter: Painter,
    tiles: Vec<(Tile, Arc<Icon>)>,
    items: Vec<Item>,
    screens: Vec<Screen>,
    panel: Panel,
    press: Option<Press>,
    hover: Option<Hover>,
    /// Since when the pointer is neither on the dock nor on the panel.
    away: Option<Instant>,
    on_panel: bool,
    /// The dock it belongs to.
    panel_on: isize,
    /// Where the Start menu opens.
    start: StartPlace,
    watch: Vec<Watch>,
    focus: Option<String>,
    looked: Instant,
    look_at: Option<Instant>,
    checked: Instant,
    ready: bool,
    fake: bool,
}

impl Ui {
    fn new(main: HWND, panel: HWND, shared: Arc<Shared>, wanted: Wanted) -> Self {
        let helper = Helper::start(&shared, &wanted);
        let now = Instant::now();
        Self {
            main,
            shared,
            helper,
            wanted,
            painter: Painter::default(),
            tiles: Vec::new(),
            items: Vec::new(),
            screens: Vec::new(),
            panel: Panel::new(panel),
            press: None,
            hover: None,
            away: None,
            on_panel: false,
            panel_on: 0,
            start: StartPlace::default(),
            watch: Vec::new(),
            focus: None,
            looked: now,
            look_at: None,
            checked: now,
            ready: false,
            fake: false,
        }
    }

    fn run(&mut self) {
        for tile in [Tile::Start, Tile::Search, Tile::TaskView] {
            if let Some(icon) = self.painter.tile(tile) {
                self.tiles.push((tile, icon));
            }
        }
        self.match_bars();
        let mut last = Instant::now();
        let mut moving = false;
        while !self.shared.stop.load(Ordering::Acquire) {
            if !moving {
                self.wait();
                last = Instant::now();
            }
            unsafe {
                let mut message = MSG::default();
                while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&message);
                }
            }
            for event in EVENTS.with(RefCell::take) {
                self.handle(event);
            }
            let now = Instant::now();
            self.keep_up(now);
            self.follow_bars(now);
            // After a pause, as with an open menu, things go on where they were.
            let passed = now.saturating_duration_since(last).as_secs_f32().min(0.05);
            last = now;
            moving = self.step(now, passed);
            if moving && unsafe { DwmFlush() }.is_err() {
                std::thread::sleep(Duration::from_millis(12));
            }
        }
        self.panel.close();
        self.screens.clear();
        parts::show_all();
    }

    /// Sleeps until something happens or is due.
    fn wait(&self) {
        let now = Instant::now();
        let hover = self.hover.as_ref().filter(|hover| hover.waiting).map(|hover| hover.since + HOVER);
        let due = [self.look_at, hover, self.away.map(|since| since + AWAY)];
        let leaves = self.screens.iter().filter_map(|screen| screen.leaves);
        let next = due.into_iter().flatten().chain(leaves).fold(self.checked + CHECK_EVERY, Instant::min);
        let pause = next.saturating_duration_since(now).as_millis() as u32 + 1;
        unsafe {
            MsgWaitForMultipleObjectsEx(None, pause, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
    }

    /// Turns a place on a dock to where it would be on one at the bottom.
    fn turned(&self, event: Event) -> Event {
        let back = |window: isize, x: i32, y: i32| {
            let screen = self.screens.iter().find(|screen| screen.window.0 as isize == window);
            screen.map_or((x, y), |screen| screen.back(x, y))
        };
        match event {
            Event::Move(window, x, y, fake) => {
                let (x, y) = back(window, x, y);
                Event::Move(window, x, y, fake)
            }
            Event::Down(window, x, y) => {
                let (x, y) = back(window, x, y);
                Event::Down(window, x, y)
            }
            Event::Up(window, x, y) => {
                let (x, y) = back(window, x, y);
                Event::Up(window, x, y)
            }
            Event::Right(window, x, y) => {
                let (x, y) = back(window, x, y);
                Event::Right(window, x, y)
            }
            Event::Middle(window, x, y) => {
                let (x, y) = back(window, x, y);
                Event::Middle(window, x, y)
            }
            other => other,
        }
    }

    fn handle(&mut self, event: Event) {
        let panel = self.panel.window.0 as isize;
        match self.turned(event) {
            Event::Move(window, x, y, fake) => {
                self.fake = fake;
                if !fake {
                    track(window);
                }
                self.on_panel = window == panel;
                if window == panel {
                    self.away = None;
                    self.panel.point(Some((x as f32, y as f32)), &mut self.painter);
                } else {
                    self.pointer_moved(window, x, y);
                }
            }
            Event::Leave(window) => {
                if window == panel {
                    self.on_panel = false;
                    self.panel.point(None, &mut self.painter);
                } else {
                    self.pointer_left(window);
                }
                // The dock may say so only after the pointer has reached the panel.
                if !self.on_panel {
                    self.away = Some(Instant::now());
                }
            }
            Event::Down(window, x, y) if window != panel => self.pressed(window, x, y),
            Event::Up(window, x, y) if window == panel => {
                if let Some((window, close)) = self.panel.window_at(x as f32, y as f32) {
                    self.panel_clicked(window, close);
                }
            }
            Event::Middle(window, x, y) if window == panel => {
                if let Some((window, _)) = self.panel.window_at(x as f32, y as f32) {
                    self.panel_clicked(window, true);
                }
            }
            Event::Up(_, x, y) => self.released(x, y),
            Event::Released => {
                if self.press.take().is_some_and(|press| press.dragged.is_some()) {
                    self.ask_look(Duration::ZERO);
                    self.arrange_again();
                }
            }
            Event::Right(window, x, y) if window != panel => self.menu(window, x, y),
            Event::Middle(window, x, y) => {
                if let Some(app) = self.item_at(window, x, y).and_then(|index| self.items[index].app()) {
                    apps::open(&app.open);
                }
            }
            Event::Paint => self.panel.present(),
            Event::Shell(code, window) => self.shell(code, window),
            Event::Front => self.check(),
            Event::Start => self.place_start(None),
            Event::Space => self.screens.iter_mut().filter_map(|screen| screen.space.as_mut()).for_each(Space::again),
            Event::Settings => {
                let wanted = lock(&self.shared.wanted).clone();
                if let Some(wanted) = wanted {
                    self.wanted = wanted;
                    self.match_bars();
                    self.arrange_again();
                    self.check();
                }
            }
            Event::Found => self.arrange_again(),
            _ => {}
        }
    }

    fn shell(&mut self, code: u32, window: isize) {
        const FLASH: u32 = 0x8006;
        const FULL_SCREEN: u32 = 0x8004;
        match code {
            FLASH if !self.in_front(window) => {
                let now = Instant::now();
                if let Some(item) = self.items.iter_mut().find(|item| has(item, window)) {
                    if !item.alert {
                        item.hop = Some(attention(now));
                    }
                    item.alert = true;
                    self.redraw();
                }
            }
            HSHELL_WINDOWACTIVATED | FULL_SCREEN => self.check(),
            // A new window shows its name and icon only after a moment.
            HSHELL_WINDOWCREATED | HSHELL_WINDOWDESTROYED | HSHELL_REDRAW => self.ask_look(Duration::from_millis(60)),
            _ => {}
        }
    }

    fn ask_look(&mut self, after: Duration) {
        let at = Instant::now() + after;
        self.look_at = Some(self.look_at.map_or(at, |known| known.min(at)));
    }

    fn redraw(&mut self) {
        for screen in &mut self.screens {
            screen.dirty = true;
        }
    }

    /// One dock for each taskbar.
    fn match_bars(&mut self) {
        let bars = self.wanted.bars.clone();
        self.screens.retain(|screen| bars.iter().any(|bar| bar.window == screen.bar.window));
        for bar in bars {
            if let Some(screen) = self.screens.iter_mut().find(|screen| screen.bar.window == bar.window) {
                screen.bar = bar;
            } else if let Some(window) = create(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) {
                let space = create(WS_EX_TOOLWINDOW).map(|window| Space::new(window, SPACE));
                self.screens.push(Screen::new(window, bar, space));
            }
        }
        self.watch();
        self.redraw();
    }

    fn tile(&self, tile: Tile) -> Option<Arc<Icon>> {
        self.tiles.iter().find(|known| known.0 == tile).map(|known| known.1.clone())
    }

    /// Brings the icons in line with what the scout found.
    fn arrange_again(&mut self) {
        // While something is dragged, the order belongs to the user.
        if self.press.as_ref().is_some_and(|press| press.dragged.is_some()) {
            return;
        }
        let found = lock(&self.shared.found).clone();
        let Some(found) = found else {
            return;
        };
        let mut wanted: Vec<(String, What, Option<Arc<Icon>>)> = vec![("start".into(), What::Start, self.tile(Tile::Start))];
        if self.wanted.search {
            wanted.push(("search".into(), What::Search, self.tile(Tile::Search)));
        }
        if self.wanted.task_view {
            wanted.push(("task view".into(), What::TaskView, self.tile(Tile::TaskView)));
        }
        for app in found.apps {
            let icon = Some(app.icon.clone());
            wanted.push((format!("app {}", app.id), What::App(app), icon));
        }
        if let Some(bin) = found.bin {
            let icon = Some(bin.icon.clone());
            wanted.push(("line".into(), What::Line, None));
            wanted.push(("bin".into(), What::Bin(bin), icon));
        }

        let first = self.items.is_empty();
        let now = Instant::now();
        let mut before: Vec<Option<Item>> = std::mem::take(&mut self.items).into_iter().map(Some).collect();
        let mut items: Vec<Item> = Vec::with_capacity(wanted.len());
        for (id, what, icon) in wanted {
            let known = before.iter_mut().find(|known| known.as_ref().is_some_and(|item| item.id == id)).and_then(Option::take);
            let mut item = known.unwrap_or_else(|| Item {
                id,
                what: What::Line,
                icon: None,
                presence: f32::from(u8::from(first)),
                gone: false,
                shift: 0.0,
                hop: None,
                alert: false,
            });
            let windows = |what: &What| if let What::App(app) = what { app.windows.len() } else { 0 };
            if windows(&what) > windows(&item.what) {
                if let Some(hop) = &mut item.hop {
                    hop.finish(now);
                }
            }
            item.alert &= windows(&what) > 0;
            (item.what, item.icon, item.gone) = (what, icon, false);
            items.push(item);
        }
        // What is gone shrinks where it was.
        for (index, item) in before.into_iter().enumerate() {
            if let Some(mut item) = item.filter(|item| item.presence > 0.0) {
                item.gone = true;
                items.insert(index.min(items.len()), item);
            }
        }
        self.items = items;
        let icons: Vec<u64> = self.items.iter().filter_map(|item| item.icon.as_ref()).map(|icon| icon.id).collect();
        self.painter.keep(&icons);
        if let Some(id) = self.panel.app().map(String::from) {
            let app = self.items.iter().filter_map(Item::app).find(|app| app.id == id && !app.windows.is_empty());
            match app.cloned() {
                Some(app) if !self.panel.shows(&app) => {
                    if let Some(spot) = self.spot(&id) {
                        self.panel.show(&app, spot, &mut self.painter);
                    }
                }
                None => self.panel.close(),
                _ => {}
            }
        }
        if !std::mem::replace(&mut self.ready, true) {
            self.check();
        }
        self.find_focus();
        self.redraw();
    }

    /// The things that nobody reports, and what is due.
    fn keep_up(&mut self, now: Instant) {
        if self.look_at.is_some_and(|at| at <= now) || now.saturating_duration_since(self.looked) >= LOOK_EVERY {
            (self.looked, self.look_at) = (now, None);
            self.helper.ask(Ask::Look);
        }
        if now.saturating_duration_since(self.checked) >= CHECK_EVERY {
            self.check();
        }
        let due = |hover: &&mut Hover| hover.waiting && now.saturating_duration_since(hover.since) >= HOVER;
        if let Some(hover) = self.hover.as_mut().filter(due) {
            hover.waiting = false;
            let id = hover.id.clone();
            if self.press.is_none() {
                self.show_windows(&id);
            }
        }
        if self.away.is_some_and(|since| now.saturating_duration_since(since) >= AWAY) {
            self.away = None;
            if self.panel.app().is_some() {
                self.panel.close();
                self.redraw();
            }
        }
    }

    /// Follows taskbars that hide, and Start and Search.
    fn watch(&mut self) {
        let bars = self.screens.iter().filter(|screen| screen.bar.hides).map(|screen| (screen.bar.window, true));
        let wanted: Vec<(isize, bool)> = bars.chain(self.start.windows().map(|window| (window, false))).collect();
        if WATCHED.with(|known| *known.borrow() != wanted) {
            self.watch.clear();
            // Both taskbars belong to one thread, which needs one hook.
            let mut threads = Vec::new();
            for (window, _) in &wanted {
                let thread = unsafe { GetWindowThreadProcessId(handle(*window), None) };
                if !threads.contains(&thread) {
                    threads.push(thread);
                    self.watch.extend(Watch::new(*window));
                }
            }
            WATCHED.with(|known| *known.borrow_mut() = wanted);
        }
    }

    /// Docks that hide go with their taskbar, but not while the user is busy with them.
    fn follow_bars(&mut self, now: Instant) {
        for screen in self.screens.iter_mut().filter(|screen| screen.bar.hides || screen.leaves.is_some()) {
            let window = screen.window.0 as isize;
            let pressed = self.press.as_ref().is_some_and(|press| press.window == window);
            let shows = self.panel.app().is_some() && self.panel_on == window;
            let calls = self.items.iter().any(|item| item.hop.is_some());
            screen.follow(screen.inside || pressed || shows || calls, now);
        }
    }

    fn check(&mut self) {
        self.checked = Instant::now();
        if !self.ready {
            return;
        }
        let own = unsafe { GetCurrentProcessId() };
        let stage = stage(&self.items, &self.wanted, &self.focus, &self.panel);
        for screen in &mut self.screens {
            let bar = handle(screen.bar.window);
            let there = unsafe { IsWindowVisible(bar) }.as_bool();
            let monitor = HMONITOR(screen.bar.monitor as *mut _);
            let hidden = !there || crate::bars::covered(monitor, own) == crate::bars::Cover::Full;
            screen.dirty |= hidden != screen.hidden;
            screen.hidden = hidden;
            if there {
                parts::hide(bar);
            }
            if hidden {
                continue;
            }
            screen.keep_space(&stage);
            if above(bar, screen.window) {
                screen.raise();
            }
            // Windows does not always say that the pointer has left.
            let mut pointer = POINT::default();
            if screen.inside && !self.fake && unsafe { GetCursorPos(&mut pointer) }.is_ok() {
                let (x, y) = screen.back(pointer.x - screen.origin.0, pointer.y - screen.origin.1);
                if screen.hit(x as f32, y as f32).is_none() && self.press.is_none() {
                    (screen.inside, screen.hot, screen.dirty) = (false, None, true);
                }
            }
        }
        self.find_focus();
        self.place_start(None);
    }

    /// Lets the Start menu open above the dock on that screen, or on the first one.
    fn place_start(&mut self, window: Option<isize>) {
        let Some(first) = self.screens.first() else {
            return;
        };
        let asked = window.and_then(|window| self.screens.iter().find(|screen| screen.window.0 as isize == window));
        // Windows scales the menu for the first screen.
        let screen = asked.filter(|screen| screen.bar.scale == first.bar.scale).unwrap_or(first);
        let (edge, area) = (screen.bar.edge, screen.bar.screen);
        if edge.upright() {
            self.start.restore();
            return;
        }
        let (left, deep) = screen.menu_place(&stage(&self.items, &self.wanted, &self.focus, &self.panel));
        self.start.place(left, (edge == Edge::Bottom).then_some(area.bottom - deep), &area);
        self.watch();
    }

    fn in_front(&self, window: isize) -> bool {
        front() == window
    }

    fn find_focus(&mut self) {
        let front = front();
        let mut changed = false;
        if let Some(item) = self.items.iter_mut().find(|item| has(item, front)) {
            changed |= std::mem::take(&mut item.alert);
        }
        let focus = self.items.iter().filter(|item| has(item, front)).find_map(Item::app).map(|app| app.id.clone());
        if focus != self.focus {
            (self.focus, changed) = (focus, true);
        }
        if changed {
            self.redraw();
        }
    }

    fn step(&mut self, now: Instant, passed: f32) -> bool {
        let (mut moving, mut hopping) = (false, false);
        for item in &mut self.items {
            let target = if item.gone { 0.0 } else { 1.0 };
            moving |= approach(&mut item.presence, target, passed, 0.085, 0.01);
            moving |= approach(&mut item.shift, 0.0, passed, 0.07, 0.01);
            if let Some(hop) = item.hop {
                hopping = true;
                if hop.over(now) {
                    item.hop = None;
                }
            }
        }
        self.items.retain(|item| !item.gone || item.presence > 0.0);
        let dragged = self.press.as_ref().and_then(|press| {
            let at = press.dragged?;
            let index = self.items.iter().position(|item| item.id == press.id)?;
            Some((press.window, Dragged { index, at }))
        });
        let mut stage = stage(&self.items, &self.wanted, &self.focus, &self.panel);
        stage.now = now;
        let mut going = moving || hopping;
        for screen in &mut self.screens {
            going |= screen.step(passed);
            if self.ready && (screen.dirty || moving || hopping) {
                let window = screen.window.0 as isize;
                let dragged = dragged.as_ref().filter(|dragged| dragged.0 == window).map(|dragged| &dragged.1);
                screen.draw(&stage, dragged, &mut self.painter);
            }
        }
        going
    }

    fn screen(&mut self, window: isize) -> Option<&mut Screen> {
        self.screens.iter_mut().find(|screen| screen.window.0 as isize == window)
    }

    fn item_at(&mut self, window: isize, x: i32, y: i32) -> Option<usize> {
        let count = self.items.len();
        self.screen(window)?.hit(x as f32, y as f32).filter(|index| *index < count)
    }

    fn pointer_moved(&mut self, window: isize, x: i32, y: i32) {
        if self.dragging(window, x, y) {
            return;
        }
        let Some(screen) = self.screen(window) else {
            return;
        };
        let hot = screen.hit(x as f32, y as f32);
        screen.aim = x as f32;
        screen.dirty |= hot != screen.hot;
        (screen.inside, screen.hot) = (hot.is_some(), hot);
        if hot.is_none() {
            self.hover = None;
            self.away.get_or_insert_with(Instant::now);
            return;
        }
        self.away = None;
        let Some(item) = hot.and_then(|index| self.items.get(index)) else {
            return;
        };
        if self.hover.as_ref().is_some_and(|hover| hover.id == item.id && hover.window == window) {
            return;
        }
        let (id, some) = (item.id.clone(), item.app().is_some_and(|app| !app.windows.is_empty()));
        // Once a panel is open, the next one comes at once.
        let open = self.panel.app().is_some();
        self.hover = Some(Hover { window, id: id.clone(), since: Instant::now(), waiting: some && !open });
        if open && some {
            self.show_windows(&id);
        } else if open {
            self.panel.close();
            self.redraw();
        }
    }

    fn pointer_left(&mut self, window: isize) {
        if self.press.as_ref().is_some_and(|press| press.window == window) {
            return;
        }
        if let Some(screen) = self.screen(window) {
            (screen.inside, screen.hot, screen.dirty) = (false, None, true);
        }
        self.hover = None;
    }

    fn pressed(&mut self, window: isize, x: i32, y: i32) {
        let Some(index) = self.item_at(window, x, y) else {
            return;
        };
        if let Some(hover) = &mut self.hover {
            hover.waiting = false;
        }
        let order = self.items.iter().map(|item| item.id.clone()).collect();
        self.press = Some(Press { window, id: self.items[index].id.clone(), from: (x, y), dragged: None, order });
        unsafe {
            SetCapture(handle(window));
        }
    }

    /// Moves the icon that is held; `false` if none is.
    fn dragging(&mut self, window: isize, x: i32, y: i32) -> bool {
        let Some(press) = self.press.as_mut().filter(|press| press.window == window) else {
            return false;
        };
        let Some(screen) = self.screens.iter_mut().find(|screen| screen.window.0 as isize == window) else {
            return false;
        };
        let Some(from) = self.items.iter().position(|item| item.id == press.id) else {
            return false;
        };
        let far = ((x - press.from.0).abs().max((y - press.from.1).abs())) as f32 > 6.0 * screen.bar.scale;
        if press.dragged.is_none() && (!far || self.items[from].app().is_none()) {
            return true;
        }
        press.dragged = Some((x as f32, y as f32));
        (screen.aim, screen.hot, screen.dirty) = (x as f32, None, true);
        let to = screen.cells.iter().position(|cell| x as f32 >= cell.left && (x as f32) < cell.right);
        if let Some(to) = to.filter(|to| *to != from && self.items.get(*to).is_some_and(|item| item.app().is_some())) {
            let item = self.items.remove(from);
            self.items.insert(to, item);
            // The others start from where they were.
            let (range, by) = if to > from { (from..to, 1.0) } else { (to + 1..from + 1, -1.0) };
            for item in &mut self.items[range] {
                item.shift += by;
            }
        }
        if self.panel.app().is_some() {
            self.panel.close();
        }
        true
    }

    fn released(&mut self, x: i32, y: i32) {
        let Some(press) = self.press.take() else {
            return;
        };
        unsafe {
            let _ = ReleaseCapture();
        }
        let window = press.window;
        let index = self.items.iter().position(|item| item.id == press.id);
        if press.dragged.is_some() {
            if let Some(index) = index {
                self.dropped(index, &press, y);
            }
        } else if let Some(index) = index.filter(|index| self.item_at(window, x, y) == Some(*index)) {
            self.clicked(index, window);
        }
        // The pointer may have left while the button held it.
        self.pointer_moved(window, x, y);
    }

    fn dropped(&mut self, index: usize, press: &Press, y: i32) {
        let out = self.screen(press.window).is_some_and(|screen| screen.pulled_out(y as f32));
        let Some(app) = self.items[index].app().cloned() else {
            return;
        };
        if out {
            if app.kept {
                self.helper.ask(Ask::Remove(app.id));
            }
            self.arrange_again();
        } else if self.items.iter().map(|item| &item.id).ne(press.order.iter()) {
            // Behind the last one that stays there is nothing to keep an order of.
            let last = self.items.iter().rposition(|item| item.app().is_some_and(|other| other.kept && other.id != app.id));
            if app.kept || last.is_some_and(|last| index < last) {
                if !app.kept {
                    self.helper.ask(Ask::Keep(Box::new(app.clone())));
                }
                let kept = self.items.iter().filter_map(Item::app).filter(|other| other.kept || other.id == app.id);
                self.helper.ask(Ask::Order(kept.map(|app| app.id.clone()).collect()));
            } else {
                self.arrange_again();
            }
        }
        self.redraw();
    }

    fn clicked(&mut self, index: usize, window: isize) {
        let now = Instant::now();
        self.panel.close();
        if matches!(self.items[index].what, What::Start | What::Search) {
            self.place_start(Some(window));
        }
        match &self.items[index].what {
            What::Start => unsafe {
                // What the Windows key does.
                if let Ok(bar) = FindWindowW(w!("Shell_TrayWnd"), None) {
                    let _ = PostMessageW(Some(bar), WM_SYSCOMMAND, WPARAM(SC_TASKLIST as usize), LPARAM(0));
                }
            },
            What::Search => press_keys(&[VK_LWIN, VK_S]),
            What::TaskView => press_keys(&[VK_LWIN, VK_TAB]),
            What::Bin(bin) => apps::open(&bin.open),
            What::Line => {}
            What::App(app) => {
                let windows: Vec<isize> = app.windows.iter().map(|window| window.handle).collect();
                match windows.as_slice() {
                    [] => {
                        apps::open(&app.open);
                        self.items[index].hop = Some(starting(now));
                    }
                    [only] if self.in_front(*only) => minimise(*only),
                    [only] => bring_up(*only),
                    several => bring_up(next_of(several, front())),
                }
            }
        }
        self.redraw();
    }

    fn panel_clicked(&mut self, window: isize, close: bool) {
        if close {
            close_window(window);
            self.ask_look(Duration::from_millis(250));
        } else {
            self.panel.close();
            self.away = None;
            bring_up(window);
            self.redraw();
        }
    }

    fn spot(&self, id: &str) -> Option<Spot> {
        let screen = match &self.hover {
            Some(hover) => self.screens.iter().find(|screen| screen.window.0 as isize == hover.window)?,
            None => self.screens.iter().find(|screen| !screen.hidden)?,
        };
        let index = self.items.iter().position(|item| item.app().is_some_and(|app| app.id == id))?;
        let scale = screen.bar.scale;
        Some(Spot {
            edge: screen.bar.edge,
            middle: screen.middle_of(index)?,
            far: screen.reach() + (8.0 * scale) as i32,
            screen: screen.bar.screen,
            scale,
            light: self.wanted.look.light,
        })
    }

    /// `item` is the name of the icon, not of the program.
    fn show_windows(&mut self, item: &str) {
        let app = self.items.iter().find(|known| known.id == item).and_then(Item::app).cloned();
        if let Some(app) = app.filter(|app| !app.windows.is_empty()) {
            if let Some(spot) = self.spot(&app.id) {
                self.panel.show(&app, spot, &mut self.painter);
                self.panel_on = self.hover.as_ref().map_or(0, |hover| hover.window);
                self.redraw();
            }
        }
    }

    fn menu(&mut self, window: isize, x: i32, y: i32) {
        self.panel.close();
        let index = self.item_at(window, x, y);
        let Some(screen) = self.screen(window) else {
            return;
        };
        let edge = screen.bar.edge;
        // Beside the shelf, next to where the pointer is.
        let far = screen.depth() - screen.shelf.top as i32 + (6.0 * screen.bar.scale) as i32;
        let at = edge.point(&screen.bar.screen, screen.along(x), far);
        if index.is_some_and(|index| matches!(self.items[index].what, What::Start)) {
            press_keys(&[VK_LWIN, VK_X]);
            return;
        }
        let app = index.and_then(|index| self.items[index].app()).cloned();
        let bin = index.and_then(|index| if let What::Bin(bin) = &self.items[index].what { Some(bin.open.clone()) } else { None });
        let mut entries: Vec<(String, Do)> = Vec::new();
        if let Some(app) = &app {
            let several = app.windows.len() > 1;
            for window in app.windows.iter().filter(|_| several).take(15) {
                let title: String = window.title.chars().take(60).collect();
                entries.push((title.replace('&', "&&"), Do::BringUp(window.handle)));
            }
            if several {
                entries.push(Do::line());
            }
            entries.push((if app.windows.is_empty() { "Open" } else { "New window" }.into(), Do::Open(app.open.clone())));
            entries.push(Do::line());
            entries.push(if app.kept {
                ("Remove from dock".into(), Do::Remove(app.id.clone()))
            } else {
                ("Keep in dock".into(), Do::Keep(Box::new(app.clone())))
            });
            if !app.windows.is_empty() {
                entries.push(Do::line());
                let all = app.windows.iter().map(|window| window.handle).collect();
                let label = if several { format!("Close all {} windows", app.windows.len()) } else { "Close window".into() };
                entries.push((label, Do::Close(all)));
            }
        } else if let Some(open) = bin {
            entries.push(("Open".into(), Do::Open(open)));
        } else {
            let own = std::env::current_exe().ok();
            if let Some(own) = own {
                entries.push(("Dock settings".into(), Do::Open(format!("\"{}\" --taskbar", own.display()))));
            }
            entries.push(("Windows taskbar settings".into(), Do::Open("ms-settings:taskbar".into())));
            entries.push(("Task Manager".into(), Do::Open("taskmgr.exe".into())));
        }
        let chosen = self.choose(&entries, at, edge);
        match chosen.map(|index| entries.swap_remove(index).1) {
            Some(Do::Open(what)) => apps::open(&what),
            Some(Do::BringUp(window)) => bring_up(window),
            Some(Do::Keep(app)) => self.helper.ask(Ask::Keep(app)),
            Some(Do::Remove(id)) => self.helper.ask(Ask::Remove(id)),
            Some(Do::Close(windows)) => {
                windows.into_iter().for_each(close_window);
                self.ask_look(Duration::from_millis(250));
            }
            Some(Do::Line) | None => {}
        }
        self.hover = None;
        self.check();
    }

    /// Shows a menu and waits for the answer.
    fn choose(&self, entries: &[(String, Do)], at: POINT, edge: Edge) -> Option<usize> {
        unsafe {
            let menu = CreatePopupMenu().ok()?;
            for (index, (label, what)) in entries.iter().enumerate() {
                let label = to_wide(label);
                let _ = if matches!(what, Do::Line) {
                    AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null())
                } else {
                    AppendMenuW(menu, MF_STRING, index + 1, PCWSTR(label.as_ptr()))
                };
            }
            // Without this the menu would stay open after a click somewhere else.
            let before = GetForegroundWindow();
            let _ = SetForegroundWindow(self.main);
            let side = match edge {
                Edge::Bottom => TPM_CENTERALIGN | TPM_BOTTOMALIGN,
                Edge::Top => TPM_CENTERALIGN | TPM_TOPALIGN,
                Edge::Left => TPM_LEFTALIGN | TPM_VCENTERALIGN,
                Edge::Right => TPM_RIGHTALIGN | TPM_VCENTERALIGN,
            };
            let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | side;
            let answer = TrackPopupMenuEx(menu, flags.0, at.x, at.y, self.main, None).0;
            let _ = PostMessageW(Some(self.main), WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(menu);
            if GetForegroundWindow() == self.main && !before.0.is_null() {
                let _ = SetForegroundWindow(before);
            }
            usize::try_from(answer).ok()?.checked_sub(1)
        }
    }
}

/// What an entry of a menu does.
enum Do {
    Open(String),
    BringUp(isize),
    Keep(Box<App>),
    Remove(String),
    Close(Vec<isize>),
    Line,
}

impl Do {
    fn line() -> (String, Self) {
        (String::new(), Self::Line)
    }
}

fn stage<'a>(items: &'a [Item], wanted: &Wanted, focus: &'a Option<String>, panel: &'a Panel) -> Stage<'a> {
    Stage {
        items,
        look: wanted.look,
        icons: wanted.icons,
        zoom: wanted.zoom,
        focus: focus.as_deref(),
        panel: panel.app(),
        now: Instant::now(),
    }
}

fn handle(window: isize) -> HWND {
    HWND(window as *mut _)
}

fn has(item: &Item, window: isize) -> bool {
    item.app().is_some_and(|app| app.windows.iter().any(|known| known.handle == window))
}

/// The window in use; for a dialog the one it belongs to.
fn front() -> isize {
    unsafe {
        let window = GetForegroundWindow();
        let owner = GetAncestor(window, GA_ROOTOWNER);
        if owner.0.is_null() { window.0 as isize } else { owner.0 as isize }
    }
}

fn track(window: isize) {
    let mut wanted = TRACKMOUSEEVENT {
        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: handle(window),
        dwHoverTime: 0,
    };
    unsafe {
        let _ = TrackMouseEvent(&mut wanted);
    }
}

/// Whether `first` lies over `second`.
fn above(first: HWND, second: HWND) -> bool {
    let mut window = unsafe { GetWindow(second, GW_HWNDPREV) }.ok();
    for _ in 0..500 {
        match window {
            Some(found) if found == first => return true,
            Some(found) if !found.0.is_null() => window = unsafe { GetWindow(found, GW_HWNDPREV) }.ok(),
            _ => return false,
        }
    }
    false
}

fn bring_up(window: isize) {
    unsafe {
        let window = handle(window);
        if IsIconic(window).as_bool() {
            let _ = ShowWindowAsync(window, SW_RESTORE);
        }
        // A program that asks something can only be used there.
        let popup = GetLastActivePopup(window);
        let target = if !popup.0.is_null() && IsWindowVisible(popup).as_bool() { popup } else { window };
        if !SetForegroundWindow(target).as_bool() {
            SwitchToThisWindow(target, true);
        }
    }
}

fn minimise(window: isize) {
    unsafe {
        let _ = PostMessageW(Some(handle(window)), WM_SYSCOMMAND, WPARAM(SC_MINIMIZE as usize), LPARAM(0));
    }
}

fn close_window(window: isize) {
    unsafe {
        let _ = PostMessageW(Some(handle(window)), WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0));
    }
}

/// Which of several windows a click brings up: the one used last, or the next one after it.
fn next_of(windows: &[isize], front: isize) -> isize {
    if let Some(at) = windows.iter().position(|window| *window == front) {
        return windows[(at + 1) % windows.len()];
    }
    let mut window = unsafe { GetTopWindow(None) }.ok();
    for _ in 0..2000 {
        match window {
            Some(found) if windows.contains(&(found.0 as isize)) => return found.0 as isize,
            Some(found) if !found.0.is_null() => window = unsafe { GetWindow(found, GW_HWNDNEXT) }.ok(),
            _ => break,
        }
    }
    windows[0]
}

fn press_keys(keys: &[VIRTUAL_KEY]) {
    let input = |key: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: key, dwFlags: flags, ..Default::default() } },
    };
    let down = keys.iter().map(|key| input(*key, KEYBD_EVENT_FLAGS(0)));
    let up = keys.iter().rev().map(|key| input(*key, KEYEVENTF_KEYUP));
    let all: Vec<INPUT> = down.chain(up).collect();
    unsafe {
        SendInput(&all, std::mem::size_of::<INPUT>() as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_goes_through_the_windows_of_a_program() {
        assert_eq!(next_of(&[10, 20, 30], 20), 30);
        assert_eq!(next_of(&[10, 20, 30], 30), 10);
        // None of them is in front, and none exists: the first.
        assert_eq!(next_of(&[-7, -8], 99), -7);
    }

    #[test]
    fn only_the_last_place_of_the_pointer_counts() {
        for x in 0..5 {
            note(Event::Move(1, x, 0, false));
        }
        note(Event::Down(1, 4, 0));
        note(Event::Move(1, 9, 0, false));
        let events = EVENTS.with(RefCell::take);
        assert!(matches!(events[..], [Event::Move(1, 4, 0, false), Event::Down(1, 4, 0), Event::Move(1, 9, 0, false)]));
    }
}
