//! Where the Start menu and the search of Windows 10 open. Windows has no option for it and opens
//! them at the left, also when Start is in the middle or in a dock.
//!
//! Both windows exist all the time and are only shown when needed, so they are moved while nobody
//! sees them. A mark on them says where they belong, for the way back. Windows puts Search to sleep
//! when it is not used; it moves when it wakes up, before it can be seen.

use crate::win::process_file;
use std::collections::HashMap;
use std::ffi::c_void;
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HANDLE, HWND, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetPropW, GetWindowRect, GetWindowThreadProcessId, IsWindow, RemovePropW, SetPropW, SetWindowPos,
    SystemParametersInfoW, SPI_GETWORKAREA, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

const MARK: PCWSTR = w!("LiteEngineMoved");
/// How long to wait before asking a sleeping window once more.
const AGAIN: Duration = Duration::from_secs(120);
const PROGRAMS: [&str; 4] = ["startmenuexperiencehost.exe", "searchapp.exe", "searchui.exe", "searchhost.exe"];

/// A place as a mark, which must never be zero.
fn pack(x: i32, y: i32) -> isize {
    let part = |value: i32| (i64::from(value) + 0x0010_0000) as isize;
    (part(x) << 24) | part(y)
}

fn unpack(mark: isize) -> (i32, i32) {
    let part = |value: isize| (value - 0x0010_0000) as i32;
    (part(mark >> 24), part(mark & 0xFF_FFFF))
}

fn mark_of(window: HWND) -> Option<(i32, i32)> {
    let mark = unsafe { GetPropW(window, MARK) }.0 as isize;
    (mark != 0).then(|| unpack(mark))
}

fn find() -> Vec<HWND> {
    let mut found = Vec::new();
    let mut last = None;
    while let Ok(window) = unsafe { FindWindowExW(None, last, w!("Windows.UI.Core.CoreWindow"), None) } {
        let mut process = 0;
        unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
        let name = process_file(process).unwrap_or_default().to_lowercase();
        if PROGRAMS.iter().any(|program| name.ends_with(program)) {
            found.push(window);
        }
        last = Some(window);
    }
    found
}

fn place_of(window: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    unsafe { GetWindowRect(window, &mut rect) }.ok()?;
    (rect.right > rect.left).then_some(rect)
}

fn closed(window: HWND) -> bool {
    let mut cloaked = 0u32;
    let into = (&mut cloaked as *mut u32).cast::<c_void>();
    unsafe { DwmGetWindowAttribute(window, DWMWA_CLOAKED, into, 4) }.is_ok() && cloaked != 0
}

fn room() -> Option<i32> {
    let mut area = RECT::default();
    let into = (&mut area as *mut RECT).cast::<c_void>();
    unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(into), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) }.ok()?;
    Some(area.bottom - area.top)
}

fn move_to(window: HWND, (x, y): (i32, i32)) {
    // The programs behind these windows sleep most of the time and must not be waited for.
    let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
    let _ = unsafe { SetWindowPos(window, None, x, y, 0, 0, flags) };
}

/// Left top corner of a window of the given place, so that it begins at `left`, ends at `bottom` if
/// there is one, and stays on `screen` if it fits. `room` is how high the first screen is without
/// what is kept free on it.
fn target(rect: &RECT, home: (i32, i32), left: i32, bottom: Option<i32>, screen: &RECT, room: Option<i32>) -> (i32, i32) {
    let (wide, high) = (rect.right - rect.left, rect.bottom - rect.top);
    // The window of the Start menu is as wide as the screen; what can be seen begins at its left.
    let whole = wide >= screen.right - screen.left;
    let x = if whole { left } else { left.min(screen.right - wide) };
    // It is also as high as there is room, but Windows only changes that when it opens.
    let high = room.filter(|_| whole).unwrap_or(high);
    (x.max(screen.left), bottom.map_or(home.1, |bottom| bottom - high))
}

/// A move that was asked for.
#[derive(Clone, Copy)]
struct Asked {
    from: (i32, i32),
    to: (i32, i32),
    when: Instant,
}

/// Whether to ask for `wanted`. A window that sleeps answers later, and must not find a thousand
/// requests then.
fn must_ask(asked: Option<Asked>, here: (i32, i32), wanted: (i32, i32), now: Instant) -> bool {
    match asked.filter(|asked| asked.from == here && asked.to != here) {
        Some(asked) => asked.to != wanted || now.saturating_duration_since(asked.when) > AGAIN,
        None => wanted != here,
    }
}

#[derive(Default)]
pub(crate) struct StartPlace {
    windows: Vec<HWND>,
    looked: Option<Instant>,
    placed: HashMap<isize, Asked>,
}

// The handles are only numbers for windows of other programs.
unsafe impl Send for StartPlace {}

impl StartPlace {
    /// Lets both open with their left side at `left` and their lower edge at `bottom`.
    pub(crate) fn place(&mut self, left: i32, bottom: Option<i32>, screen: &RECT) {
        let old = self.looked.is_none_or(|looked| looked.elapsed() > Duration::from_secs(15));
        if old || self.windows.iter().any(|window| !unsafe { IsWindow(Some(*window)) }.as_bool()) {
            (self.windows, self.looked) = (find(), Some(Instant::now()));
        }
        let room = room();
        for window in &self.windows {
            let key = window.0 as isize;
            let Some(rect) = place_of(*window) else {
                continue;
            };
            let here = (rect.left, rect.top);
            let known = mark_of(*window);
            // An open one stays where it is, unless Windows has just put it back to its old place,
            // which it does the first time after the free space has changed.
            if !closed(*window) && known != Some(here) {
                continue;
            }
            // Windows itself has moved it, so that is its place now.
            let asked = self.placed.get(&key).copied();
            let moved = asked.is_some_and(|asked| asked.to != here && asked.from != here) && known != Some(here);
            let home = known.filter(|_| !moved).unwrap_or(here);
            let wanted = target(&rect, home, left, bottom, screen, room);
            let now = Instant::now();
            if must_ask(asked, here, wanted, now) {
                let mark = HANDLE(pack(home.0, home.1) as *mut c_void);
                if unsafe { SetPropW(*window, MARK, Some(mark)) }.is_ok() {
                    move_to(*window, wanted);
                    self.placed.insert(key, Asked { from: here, to: wanted, when: now });
                }
            } else if wanted == here {
                self.placed.insert(key, Asked { from: here, to: here, when: now });
            }
        }
    }

    /// The windows it takes care of.
    pub(crate) fn windows(&self) -> impl Iterator<Item = isize> + '_ {
        self.windows.iter().map(|window| window.0 as isize)
    }

    pub(crate) fn restore(&mut self) {
        if !self.placed.is_empty() {
            self.placed.clear();
            put_back();
        }
    }
}

impl Drop for StartPlace {
    fn drop(&mut self) {
        self.restore();
    }
}

/// Puts both back where Windows had them, also after a run that was killed.
pub(crate) fn put_back() {
    for window in find() {
        if let Some(home) = mark_of(window) {
            move_to(window, home);
            let _ = unsafe { RemovePropW(window, MARK) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_survives_as_a_mark() {
        for place in [(0, 0), (-1920, -25), (3840, 1040), (48, 400), (-32000, 32000)] {
            assert_ne!(pack(place.0, place.1), 0);
            assert_eq!(unpack(pack(place.0, place.1)), place);
        }
    }

    #[test]
    fn a_sleeping_window_is_asked_once() {
        let now = Instant::now();
        let (home, there, elsewhere) = ((48, 400), (347, 375), (300, 375));
        assert!(must_ask(None, home, there, now));
        assert!(!must_ask(None, there, there, now));
        let asked = Some(Asked { from: home, to: there, when: now });
        assert!(!must_ask(asked, home, there, now + Duration::from_secs(60)));
        assert!(must_ask(asked, home, there, now + AGAIN * 2));
        // Another place, or the old one, has to replace the request that still waits.
        assert!(must_ask(asked, home, elsewhere, now));
        assert!(must_ask(asked, home, home, now));
        // It has moved, and Windows then put it back or somewhere else.
        let done = Some(Asked { from: there, to: there, when: now });
        assert!(must_ask(done, home, there, now) && must_ask(done, elsewhere, there, now));
        assert!(!must_ask(asked, there, there, now));
    }

    #[test]
    fn menus_open_above_the_dock_and_stay_on_the_screen() {
        let screen = RECT { left: 1920, top: 0, right: 3840, bottom: 1080 };
        let start = RECT { left: 0, top: 0, right: 1920, bottom: 1040 };
        assert_eq!(target(&start, (0, 0), 2300, Some(1015), &screen, None), (2300, -25));
        // Windows will take 25 pixels off when it opens.
        assert_eq!(target(&start, (0, 0), 2300, Some(1015), &screen, Some(1015)), (2300, 0));
        let search = RECT { left: 48, top: 400, right: 832, bottom: 1040 };
        assert_eq!(target(&search, (48, 400), 2300, Some(1015), &screen, Some(1015)), (2300, 375));
        assert_eq!(target(&search, (48, 400), 3600, None, &screen, None), (3840 - 784, 400));
        assert_eq!(target(&search, (48, 400), 100, None, &screen, None).0, 1920);
    }
}
