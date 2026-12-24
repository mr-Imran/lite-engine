//! A dock of its own for Windows 10: icons that grow under the pointer, dots under open programs and
//! previews of their windows. It stands in for Start and the program buttons of the taskbar, at
//! whichever edge of the screen that is, and hides together with it.
//!
//! The dock runs on a thread of its own, so nothing the wallpaper does can make it stutter, and a
//! second thread looks for programs and loads icons, so nothing there can either.

pub(crate) mod apps;
pub(crate) mod badges;
pub(crate) mod edge;
pub mod fit;
pub(crate) mod icons;
pub(crate) mod paint;
mod panel;
pub mod parts;
mod raster;
mod screen;
mod space;
mod ui;

pub(crate) use edge::Edge;
pub(crate) use paint::Look;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// A taskbar the dock stands on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Bar {
    pub(crate) window: isize,
    pub(crate) monitor: isize,
    /// Where it is when it can be seen, on which screen.
    pub(crate) rect: RECT,
    pub(crate) screen: RECT,
    pub(crate) edge: Edge,
    /// It slides out of the screen when it is not needed, and the dock with it.
    pub(crate) hides: bool,
    /// Where the clock and the symbols begin, along the edge.
    pub(crate) clock: i32,
    pub(crate) scale: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Wanted {
    pub(crate) bars: Vec<Bar>,
    pub(crate) look: Look,
    /// Icon size at 100 % scaling, and the size of the one under the pointer in percent.
    pub(crate) icons: u16,
    pub(crate) zoom: u16,
    pub(crate) search: bool,
    pub(crate) task_view: bool,
    pub(crate) directory: PathBuf,
}

/// What the dock and its owner tell each other.
#[derive(Default)]
struct Shared {
    wanted: Mutex<Option<Wanted>>,
    found: Mutex<Option<apps::Found>>,
    /// The window that takes messages for the dock.
    main: AtomicIsize,
    stop: AtomicBool,
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    fn tell(&self, message: u32) {
        let main = self.main.load(Ordering::Acquire);
        if main != 0 {
            unsafe {
                let _ = PostMessageW(Some(HWND(main as *mut _)), message, WPARAM(0), LPARAM(0));
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct Dock {
    running: Option<(Arc<Shared>, JoinHandle<()>)>,
    guard: bool,
}

impl Dock {
    /// Shows the dock or changes it; `false` if it cannot run.
    pub(crate) fn show(&mut self, wanted: Wanted) -> bool {
        if !std::mem::replace(&mut self.guard, true) {
            spawn_guard();
        }
        if self.running.as_ref().is_some_and(|(_, thread)| thread.is_finished()) {
            self.hide();
        }
        if let Some((shared, _)) = &self.running {
            let mut known = lock(&shared.wanted);
            if known.as_ref() != Some(&wanted) {
                *known = Some(wanted);
                drop(known);
                shared.tell(ui::SETTINGS);
            }
            return true;
        }
        let shared = Arc::new(Shared::default());
        *lock(&shared.wanted) = Some(wanted);
        let own = shared.clone();
        let started = std::thread::Builder::new().name("dock".into()).spawn(move || ui::run(own));
        self.running = started.ok().map(|thread| (shared, thread));
        self.running.is_some()
    }

    pub(crate) fn hide(&mut self) {
        if let Some((shared, thread)) = self.running.take() {
            shared.stop.store(true, Ordering::Release);
            shared.tell(ui::STOP);
            let _ = thread.join();
            // Also if the thread did not get that far.
            parts::show_all();
        }
    }
}

impl Drop for Dock {
    fn drop(&mut self) {
        self.hide();
    }
}

/// Command line of the process that brings the taskbar back should this one be killed.
pub const GUARD: &str = "--dock-guard";

fn spawn_guard() {
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;
    const NO_WINDOW: u32 = 0x0800_0000;
    if cfg!(test) {
        return;
    }
    if let Ok(program) = std::env::current_exe() {
        let id = std::process::id().to_string();
        let mut command = std::process::Command::new(program);
        // It must not keep the output of this process open for whoever reads it.
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        let _ = command.args([GUARD, &id]).creation_flags(NO_WINDOW).spawn();
    }
}

/// Waits for the end of that process. If it went without putting the taskbar back, this does.
pub fn guard(process: u32) {
    use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, INFINITE, PROCESS_SYNCHRONIZE};
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, process).map(|handle| windows::core::Owned::new(handle)) else {
            return;
        };
        WaitForSingleObject(*process, INFINITE);
    }
    // Nothing is hidden any more after a normal end.
    if parts::show_all() > 0 {
        crate::bars::taskbars().iter().for_each(|bar| crate::accent::fill(bar.window, crate::accent::Filling::Usual, 0, 0));
        if let Some(window) = ui::create(windows::Win32::UI::WindowsAndMessaging::WS_EX_TOOLWINDOW) {
            let bars = crate::bars::taskbars();
            let bars = bars.iter().filter_map(|bar| crate::bars::screen_of(bar.monitor).map(|screen| (Edge::of(&bar.rect, &screen), screen)));
            space::tidy(window, &bars.collect::<Vec<_>>());
        }
    }
}
