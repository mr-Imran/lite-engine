//! Keeps the taskbars the way the user wants them. Windows draws them again whenever it likes, so
//! this listens for the moments in which it does and puts its own touch on again.
//!
//! All of it happens on a thread of its own: Explorer sometimes takes a while to answer, and nobody
//! else should have to wait for it. While nothing is wanted there is no such thread.

use crate::accent::{fill, Filling};
use crate::bars::{covered, screen_of, taskbars, Cover};
use crate::dock::parts::clock_start;
use crate::dock::{Bar, Dock, Edge, Look as DockLook, Wanted};
use crate::layout::{children, rect_of, Arranger};
use crate::options::{auto_hide, ButtonCache, WindowsOption};
use crate::shape::{islands, Look, Shapes};
use crate::start_place::StartPlace;
use crate::win::{accent, is_light, is_windows_11, only_tried, scale};
use lite_core::settings::{Arrangement, BarShape, BarStyle, Taskbar, Tint};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::*;

const CHANGED: u32 = WM_APP + 1;
/// Not to look more often than this, however much happens.
const PACE: Duration = Duration::from_millis(40);
/// Explorer may answer an event after us, so there is a second look this much later.
const AGAIN: Duration = Duration::from_millis(150);
/// For everything that happens without an event.
const REST: Duration = Duration::from_millis(1500);

/// What the taskbars are to look like, for as long as this lives.
pub struct Owner {
    folder: PathBuf,
    wanted: Arc<Mutex<Taskbar>>,
    thread: Option<(u32, JoinHandle<()>)>,
}

fn lock(wanted: &Mutex<Taskbar>) -> MutexGuard<'_, Taskbar> {
    wanted.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Owner {
    /// `folder` is where the dock keeps which programs are in it.
    pub fn new(folder: &Path) -> Self {
        Self { folder: folder.into(), wanted: Arc::default(), thread: None }
    }

    pub fn set(&mut self, wanted: &Taskbar) {
        if !wanted.active || only_tried() {
            self.stop();
            return;
        }
        *lock(&self.wanted) = wanted.clone();
        if let Some((id, thread)) = &self.thread {
            if !thread.is_finished() {
                let _ = unsafe { PostThreadMessageW(*id, CHANGED, WPARAM(0), LPARAM(0)) };
                return;
            }
        }
        let (say, hear) = mpsc::channel();
        let (wanted, folder) = (self.wanted.clone(), self.folder.clone());
        let thread = std::thread::Builder::new().name("taskbar".into()).spawn(move || run(&wanted, folder, &say));
        // It can take messages from here on.
        self.thread = thread.ok().and_then(|thread| Some((hear.recv().ok()?, thread)));
    }

    /// Everything is as Windows had it when this comes back.
    fn stop(&mut self) {
        if let Some((id, thread)) = self.thread.take() {
            let _ = unsafe { PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0)) };
            let _ = thread.join();
        }
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        self.stop();
    }
}

struct Hook(HWINEVENTHOOK);

impl Drop for Hook {
    fn drop(&mut self) {
        let _ = unsafe { UnhookWinEvent(self.0) };
    }
}

thread_local! {
    /// Something has happened since the last look.
    static NEWS: Cell<bool> = const { Cell::new(false) };
}

unsafe extern "system" fn happened(_: HWINEVENTHOOK, _: u32, _: HWND, object: i32, _: i32, _: u32, _: u32) {
    // The pointer has events as well, and many of them.
    if object == OBJID_WINDOW.0 || object == OBJID_CLIENT.0 {
        NEWS.set(true);
    }
}

fn listen(from: u32, to: u32, process: u32, thread: u32) -> Option<Hook> {
    let how = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
    let hook = unsafe { SetWinEventHook(from, to, None, Some(happened), process, thread, how) };
    (!hook.is_invalid()).then_some(Hook(hook))
}

fn run(wanted: &Mutex<Taskbar>, folder: PathBuf, say: &mpsc::Sender<u32>) {
    unsafe {
        let ready = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let mut message = MSG::default();
        // Asking for a message is what gives a thread a queue for them.
        let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
        let _ = say.send(GetCurrentThreadId());
        let _everywhere = [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
            (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
        ]
        .map(|(from, to)| listen(from, to, 0, 0));

        let mut keeper = Keeper::new(folder);
        let mut looked = Instant::now();
        keeper.look(&lock(wanted).clone());
        let mut timer = SetTimer(None, 0, REST.as_millis() as u32, None);
        let mut second = false;
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let rang = message.message == WM_TIMER && message.hwnd.is_invalid();
            if message.message == CHANGED {
                NEWS.set(true);
            } else if !rang {
                DispatchMessageW(&message);
            }
            let news = NEWS.get();
            if !news && !rang {
                continue;
            }
            let next = match PACE.checked_sub(looked.elapsed()) {
                Some(rest) if news => rest,
                _ => {
                    NEWS.set(false);
                    keeper.look(&lock(wanted).clone());
                    looked = Instant::now();
                    second = news && !std::mem::replace(&mut second, news);
                    if news { AGAIN } else { REST }
                }
            };
            timer = SetTimer(None, timer, next.as_millis().max(10) as u32, None);
        }
        let _ = KillTimer(None, timer);
        drop(keeper);
        if ready {
            CoUninitialize();
        }
    }
}

/// Colour and strength of a bar or of a shape behind it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Coat {
    filling: Filling,
    rgb: u32,
    alpha: u8,
}

fn coat(wanted: &Taskbar, light: bool, accent: u32) -> Coat {
    let rgb = match wanted.tint {
        Tint::Theme if light => 0xF3F3F3,
        Tint::Theme => 0x141618,
        Tint::Accent => accent,
        Tint::Own => {
            let [r, g, b] = wanted.colour;
            u32::from_be_bytes([0, r, g, b])
        }
    };
    let filling = match wanted.style {
        BarStyle::Usual => Filling::Usual,
        BarStyle::Clear => Filling::Clear,
        BarStyle::Blur => Filling::Blur,
        BarStyle::Glass => Filling::Acrylic,
        BarStyle::Solid => Filling::Solid,
    };
    let alpha = if filling == Filling::Solid { 255 } else { (u32::from(wanted.strength.min(100)) * 255 / 100) as u8 };
    Coat { filling, rgb, alpha }
}

/// Knows what was done to which bar, to be able to undo it.
struct Keeper {
    dock: Dock,
    arranger: Arranger,
    buttons: ButtonCache,
    start: StartPlace,
    shapes: Shapes,
    folder: PathBuf,
    coated: Vec<isize>,
    /// Listens to the thread of Explorer that has the taskbars.
    bars: Option<(u32, Option<Hook>)>,
}

impl Keeper {
    fn new(folder: PathBuf) -> Self {
        Self {
            dock: Dock::default(),
            arranger: Arranger::default(),
            buttons: ButtonCache::default(),
            start: StartPlace::default(),
            shapes: Shapes::default(),
            folder,
            coated: Vec::new(),
            bars: None,
        }
    }

    fn look(&mut self, wanted: &Taskbar) {
        let bars = taskbars();
        self.listen(bars.first().map(|bar| bar.window));
        let (light, accent, hides) = (is_light(), accent(), auto_hide());
        let coat = coat(wanted, light, accent);

        let stands = wanted.arrangement == Arrangement::Dock && !is_windows_11() && !bars.is_empty();
        let stands = if stands {
            self.dock.show(self.dock_for(wanted, &bars, coat, light, accent, hides))
        } else {
            self.dock.hide();
            false
        };
        self.arranger.apply(if stands { Arrangement::Left } else { wanted.arrangement }, &bars, &mut self.buttons);
        self.follow_start(wanted.arrangement == Arrangement::Centre && !is_windows_11(), &bars);

        let own = unsafe { GetCurrentProcessId() };
        self.shapes.keep(&bars);
        for bar in &bars {
            let key = bar.window.0 as isize;
            let cover = covered(bar.monitor, own);
            if cover == Cover::Full {
                self.shapes.hide(key);
                continue;
            }
            let full = wanted.fill_when_maximised && cover == Cover::Maximised;
            // A bar that slides out of view would leave its shape standing.
            let shaped = (stands || wanted.shape != BarShape::Whole) && !full && !hides && bar.is_horizontal() && !is_windows_11();
            let shaped = shaped && {
                let look = self.shape_of(bar, wanted, stands, coat, light);
                self.shapes.show(bar, look)
            };
            let coat = match () {
                () if shaped => Coat { filling: Filling::Clear, rgb: 0, alpha: 0 },
                () if full => Coat { filling: Filling::Solid, alpha: 255, ..coat },
                () => coat,
            };
            if !shaped {
                self.shapes.hide(key);
            }
            let known = self.coated.iter().position(|known| *known == key);
            match (coat.filling, known) {
                (Filling::Usual, None) => {}
                (Filling::Usual, Some(at)) => {
                    self.coated.swap_remove(at);
                    fill(bar.window, Filling::Usual, 0, 0);
                }
                _ => {
                    if known.is_none() {
                        self.coated.push(key);
                    }
                    fill(bar.window, coat.filling, coat.rgb, coat.alpha);
                }
            }
        }
    }

    /// Program buttons come and go without anything that all windows would hear about.
    fn listen(&mut self, bar: Option<HWND>) {
        let mut process = 0;
        let thread = bar.map_or(0, |bar| unsafe { GetWindowThreadProcessId(bar, Some(&mut process)) });
        if self.bars.as_ref().is_none_or(|(known, _)| *known != thread) {
            let hook = (thread != 0).then(|| listen(EVENT_OBJECT_CREATE, EVENT_OBJECT_LOCATIONCHANGE, process, thread));
            self.bars = Some((thread, hook.flatten()));
        }
    }

    fn dock_for(&self, wanted: &Taskbar, bars: &[crate::bars::Taskbar], coat: Coat, light: bool, accent: u32, hides: bool) -> Wanted {
        let bars = bars.iter().map(|bar| {
            let screen = screen_of(bar.monitor).unwrap_or(bar.rect);
            let edge = Edge::of(&bar.rect, &screen);
            let rect = edge.strip(&screen, edge.depth(&bar.rect));
            let (window, monitor) = (bar.window.0 as isize, bar.monitor.0 as isize);
            Bar { window, monitor, rect, screen, edge, hides, clock: clock_start(bar), scale: scale(bar.window) }
        });
        // Nothing on it has to be read, so it may be clearer than a bar, but never quite gone.
        let alpha = if wanted.style == BarStyle::Solid { 255 } else { 60 + (u32::from(coat.alpha) * 175 / 255) as u8 };
        Wanted {
            bars: bars.collect(),
            look: DockLook { rgb: coat.rgb, alpha, light, accent },
            icons: wanted.icons,
            zoom: wanted.zoom,
            search: WindowsOption::Search.current() != 0,
            task_view: WindowsOption::TaskView.current() == 1,
            directory: self.folder.clone(),
        }
    }

    /// With Start in the middle, its menu opens there too. The dock sees to that itself.
    fn follow_start(&mut self, follows: bool, bars: &[crate::bars::Taskbar]) {
        let place = bars.first().filter(|bar| follows && bar.is_horizontal()).and_then(|bar| {
            let start = children(bar.window).into_iter().find(|(_, class)| class == "Start")?;
            Some((rect_of(start.0).left, screen_of(bar.monitor)?))
        });
        match place {
            Some((left, screen)) => self.start.place(left, None, &screen),
            None => self.start.restore(),
        }
    }

    fn shape_of(&mut self, bar: &crate::bars::Taskbar, wanted: &Taskbar, stands: bool, coat: Coat, light: bool) -> Look {
        let scale = scale(bar.window);
        let pixels = |length: u8| (f32::from(length) * scale).round() as i32;
        let size = (bar.rect.right - bar.rect.left, bar.rect.bottom - bar.rect.top);
        let (left, radius) = (pixels(wanted.gap.saturating_mul(2).min(6)), pixels(wanted.roundness));
        // On further screens the clock ends almost at the edge, so the shape runs out of the screen
        // there instead of rounding off the last digits.
        let first = unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.is_ok_and(|first| first == bar.window);
        let right = if first { size.0 - left } else { size.0 + radius };
        let parts = if stands {
            // The dock draws its own shape, only the clock needs one from here.
            let air = pixels(6);
            vec![((clock_start(bar) - bar.rect.left - air).max(0), right)]
        } else if wanted.shape == BarShape::Islands {
            let group = self.arranger.group(bar.window);
            let buttons = self.buttons.read(bar.window);
            buttons.map_or_else(|| vec![(left, right)], |buttons| islands(left, right, bar.rect.left, &buttons, group))
        } else {
            vec![(left, right)]
        };
        let margin_y = pixels(wanted.gap).min(size.1 / 4);
        Look { size, parts, margin_y, radius, rgb: coat.rgb, alpha: coat.alpha, rim: if stands { 110 } else { 40 }, light }
    }
}

impl Drop for Keeper {
    fn drop(&mut self) {
        self.dock.hide();
        self.start.restore();
        self.arranger.restore(&mut self.buttons);
        self.shapes.hide_all();
        for bar in taskbars() {
            if self.coated.contains(&(bar.window.0 as isize)) {
                fill(bar.window, Filling::Usual, 0, 0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_follow_the_theme_the_accent_or_the_user() {
        let mut wanted = Taskbar { style: BarStyle::Glass, strength: 50, ..Taskbar::default() };
        assert_eq!(coat(&wanted, true, 0), Coat { filling: Filling::Acrylic, rgb: 0xF3F3F3, alpha: 127 });
        wanted.tint = Tint::Accent;
        assert_eq!(coat(&wanted, true, 0x0078D4).rgb, 0x0078D4);
        (wanted.tint, wanted.colour) = (Tint::Own, [1, 2, 3]);
        assert_eq!(coat(&wanted, false, 0).rgb, 0x010203);
        wanted.style = BarStyle::Solid;
        assert_eq!(coat(&wanted, false, 0).alpha, 255);
    }

    #[test]
    fn nothing_runs_while_nothing_is_wanted() {
        let mut owner = Owner::new(Path::new("."));
        owner.set(&Taskbar::default());
        assert!(owner.thread.is_none());
    }
}
