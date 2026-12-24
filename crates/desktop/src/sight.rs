//! Whether anybody can see the desktop.
//!
//! Windows tells when a window opens, moves or goes; only then is there something to find out. No
//! timer runs while nothing happens.

use crate::area::{overlap, size, Free};
use crate::screens::Screen;
use lite_core::rules::{View, World};
use std::cell::Cell;
use std::ffi::c_void;
use std::mem::size_of;
use windows::core::{w, BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWINDOWATTRIBUTE,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::*;

/// So little of the desktop is no reason to play: a gap between two windows, in thousandths.
const LITTLE: i64 = 15;

/// Windows that belong to the desktop and hide nothing of the wallpaper that matters.
const OF_THE_DESKTOP: [&str; 7] = [
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "LiteEngineDock",
    "LiteEngineWidget",
    "LiteEngineWallpaper",
];

fn about<T>(window: HWND, what: DWMWINDOWATTRIBUTE, into: &mut T) -> bool {
    let into: *mut T = into;
    unsafe { DwmGetWindowAttribute(window, what, into.cast::<c_void>(), size_of::<T>() as u32) }.is_ok()
}

fn class(window: HWND) -> String {
    let mut name = [0; 64];
    let length = unsafe { GetClassNameW(window, &mut name) };
    String::from_utf16_lossy(&name[..length.max(0) as usize])
}

/// The area a window really hides, or nothing if one can see through it or it is not there.
fn hides(window: HWND) -> Option<RECT> {
    unsafe {
        if !IsWindowVisible(window).as_bool() || IsIconic(window).as_bool() {
            return None;
        }
        let look = WINDOW_EX_STYLE(GetWindowLongPtrW(window, GWL_EXSTYLE) as u32);
        if look.contains(WS_EX_TRANSPARENT) {
            return None;
        }
        if look.contains(WS_EX_LAYERED) {
            // Those that say how solid they are can be judged, the others may have any shape.
            let (mut alpha, mut how) = (0, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
            let solid = GetLayeredWindowAttributes(window, None, Some(&mut alpha), Some(&mut how)).is_ok()
                && how.contains(LWA_ALPHA)
                && !how.contains(LWA_COLORKEY)
                && alpha == 255;
            if !solid {
                return None;
            }
        }
        // Windows on other desktops and sleeping apps only seem to be there.
        let mut cloaked = 0u32;
        if about(window, DWMWA_CLOAKED, &mut cloaked) && cloaked != 0 {
            return None;
        }
        // Without the shadow around it.
        let mut area = RECT::default();
        let known = about(window, DWMWA_EXTENDED_FRAME_BOUNDS, &mut area) || GetWindowRect(window, &mut area).is_ok();
        (known && area.right > area.left && area.bottom > area.top).then_some(area)
    }
}

/// What the windows leave of every screen.
fn views(screens: &[Screen]) -> Vec<View> {
    unsafe extern "system" fn next(window: HWND, list: LPARAM) -> BOOL {
        if let Some(area) = hides(window) {
            if !OF_THE_DESKTOP.contains(&class(window).as_str()) {
                (*(list.0 as *mut Vec<(HWND, RECT)>)).push((window, area));
            }
        }
        true.into()
    }
    let mut windows: Vec<(HWND, RECT)> = Vec::new();
    let _ = unsafe { EnumWindows(Some(next), LPARAM(&raw mut windows as isize)) };
    let front = unsafe { GetForegroundWindow() };
    screens
        .iter()
        .map(|screen| {
            let mut free = Free::new(screen.work);
            windows.iter().for_each(|(_, area)| free.cover(area));
            let covers = |area: &RECT| overlap(area, &screen.area).is_some_and(|both| size(&both) == size(&screen.area));
            // A window that was only made larger ends above the taskbar and has a frame.
            let full = windows.iter().any(|(window, area)| *window == front && covers(area) && !has_frame(*window));
            View { covered: free.size() * 1000 <= size(&screen.work) * LITTLE, full_screen: full }
        })
        .collect()
}

fn has_frame(window: HWND) -> bool {
    let look = WINDOW_STYLE(unsafe { GetWindowLongPtrW(window, GWL_STYLE) } as u32);
    look.contains(WS_CAPTION) && look.contains(WS_MAXIMIZE)
}

/// File name of the program a window belongs to, in lower case.
fn program(window: HWND) -> String {
    let mut process = 0;
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut process));
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) else {
            return String::new();
        };
        let (mut path, mut length) = ([0u16; 1024], 1024);
        let known = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut length);
        let _ = CloseHandle(handle);
        if known.is_err() {
            return String::new();
        }
        lite_core::settings::program_name(&String::from_utf16_lossy(&path[..length as usize]))
    }
}

fn saves_battery() -> bool {
    let mut power = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut power) }.is_ok() && power.SystemStatusFlag == 1
}

/// What is going on. `away` and `others_make_sound` are only known to those who listen for them.
pub fn look(screens: &[Screen], away: bool, others_make_sound: bool) -> World {
    if away {
        return World { away, screens: vec![View::default(); screens.len()], ..World::default() };
    }
    World {
        away,
        others_make_sound,
        battery_saver: saves_battery(),
        front: program(unsafe { GetForegroundWindow() }),
        screens: views(screens),
    }
}

thread_local! {
    static TELL: Cell<(isize, u32)> = const { Cell::new((0, 0)) };
}

/// Says when it is worth to look again. Many changes in a row are one message, sent as soon as the
/// thread gets to it.
pub struct Watch {
    hooks: Vec<Hook>,
    /// Every move of the program in front. A window that becomes as large as the screen says no
    /// more than that, and to listen to all programs would mean to hear every move of the pointer.
    front: Option<(u32, Hook)>,
}

struct Hook(HWINEVENTHOOK);

const HOW: u32 = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;

impl Hook {
    /// `process` 0 is all of them.
    fn new(from: u32, to: u32, process: u32) -> Option<Self> {
        let hook = unsafe { SetWinEventHook(from, to, None, Some(changed), process, 0, HOW) };
        (!hook.is_invalid()).then_some(Self(hook))
    }
}

impl Drop for Hook {
    fn drop(&mut self) {
        let _ = unsafe { UnhookWinEvent(self.0) };
    }
}

/// Set on the window while a message is on its way.
const PENDING: PCWSTR = w!("LiteEngineLook");

unsafe extern "system" fn changed(_: HWINEVENTHOOK, _: u32, window: HWND, object: i32, part: i32, _: u32, _: u32) {
    // Only whole windows, not what is inside of them, and not the pointer.
    if object != OBJID_WINDOW.0 || part != 0 || window.is_invalid() || GetAncestor(window, GA_ROOT) != window {
        return;
    }
    let (to, message) = TELL.get();
    let to = HWND(to as *mut _);
    if GetPropW(to, PENDING).is_invalid() && SetPropW(to, PENDING, Some(windows::Win32::Foundation::HANDLE(to.0))).is_ok() {
        let _ = PostMessageW(Some(to), message, WPARAM(0), LPARAM(0));
    }
}

impl Watch {
    /// `window` belongs to this thread and gets `message`; it has to call [`Watch::seen`] for it.
    pub fn new(window: isize, message: u32) -> Self {
        TELL.set((window, message));
        let whole = [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
            (EVENT_OBJECT_SHOW, EVENT_OBJECT_HIDE),
            (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
        ];
        let hooks = whole.into_iter().filter_map(|(from, to)| Hook::new(from, to, 0)).collect();
        let mut watch = Self { hooks, front: None };
        watch.seen();
        watch
    }

    /// The message has arrived; from here on there can be another one.
    pub fn seen(&mut self) {
        let _ = unsafe { RemovePropW(HWND(TELL.get().0 as *mut _), PENDING) };
        let mut process = 0;
        unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut process)) };
        if self.front.as_ref().is_none_or(|(known, _)| *known != process) {
            let what = EVENT_OBJECT_LOCATIONCHANGE;
            self.front = Hook::new(what, what, process).filter(|_| process != 0).map(|hook| (process, hook));
        }
    }

    /// Whether Windows lets us listen at all.
    pub fn works(&self) -> bool {
        !self.hooks.is_empty()
    }
}
