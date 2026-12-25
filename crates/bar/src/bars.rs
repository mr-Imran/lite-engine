//! The taskbars of all screens.

use std::ffi::c_void;
use windows::core::{w, BOOL, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Taskbar {
    pub(crate) window: HWND,
    pub(crate) rect: RECT,
    pub(crate) monitor: HMONITOR,
}

impl Taskbar {
    pub(crate) fn is_horizontal(&self) -> bool {
        self.rect.right - self.rect.left >= self.rect.bottom - self.rect.top
    }
}

/// The one of the first screen comes first. A test may bring one of its own.
pub(crate) fn taskbars() -> Vec<Taskbar> {
    let mut found = Vec::new();
    let stands_in = std::env::var("LITE_ENGINE_TASKBAR").ok().map(HSTRING::from);
    let real = [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")];
    let classes = stands_in.as_ref().map_or(real, |name| [PCWSTR(name.as_ptr()), w!("")]);
    for class in classes.into_iter().filter(|class| unsafe { !class.as_wide().is_empty() }) {
        let mut last = None;
        while let Ok(window) = unsafe { FindWindowExW(None, last, class, None) } {
            let mut rect = RECT::default();
            if unsafe { GetWindowRect(window, &mut rect) }.is_ok() {
                let monitor = unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) };
                found.push(Taskbar { window, rect, monitor });
            }
            last = Some(window);
        }
    }
    found
}

pub(crate) fn screen_of(monitor: HMONITOR) -> Option<RECT> {
    let mut about = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(monitor, &mut about) }.as_bool().then_some(about.rcMonitor)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Cover {
    #[default]
    None,
    /// A window was made as large as it gets next to the taskbar.
    Maximised,
    /// The uppermost window fills all of the screen, as games and films do.
    Full,
}

struct Search {
    monitor: HMONITOR,
    screen: RECT,
    own: u32,
    first: bool,
    cover: Cover,
}

/// What covers a screen. Windows of the process `own` do not count.
pub(crate) fn covered(monitor: HMONITOR, own: u32) -> Cover {
    unsafe extern "system" fn next(window: HWND, search: LPARAM) -> BOOL {
        let search = &mut *(search.0 as *mut Search);
        if !counts(window, search) {
            return true.into();
        }
        if std::mem::take(&mut search.first) {
            let (mut rect, screen) = (RECT::default(), search.screen);
            let known = GetWindowRect(window, &mut rect).is_ok();
            let whole = rect.left <= screen.left && rect.top <= screen.top && rect.right >= screen.right && rect.bottom >= screen.bottom;
            // One with a title that was maximised reaches a little over the edges as well.
            if known && whole && !WINDOW_STYLE(GetWindowLongPtrW(window, GWL_STYLE) as u32).contains(WS_CAPTION) {
                search.cover = Cover::Full;
                return false.into();
            }
        }
        if IsZoomed(window).as_bool() {
            search.cover = Cover::Maximised;
        }
        (search.cover == Cover::None).into()
    }
    let Some(screen) = screen_of(monitor) else {
        return Cover::None;
    };
    let mut search = Search { monitor, screen, own, first: true, cover: Cover::None };
    let _ = unsafe { EnumWindows(Some(next), LPARAM(&raw mut search as isize)) };
    search.cover
}

unsafe fn counts(window: HWND, search: &Search) -> bool {
    if !IsWindowVisible(window).as_bool() || IsIconic(window).as_bool() {
        return false;
    }
    if MonitorFromWindow(window, MONITOR_DEFAULTTONULL) != search.monitor {
        return false;
    }
    let look = WINDOW_EX_STYLE(GetWindowLongPtrW(window, GWL_EXSTYLE) as u32);
    if look.contains(WS_EX_TOOLWINDOW) || look.contains(WS_EX_NOACTIVATE) || look.contains(WS_EX_TRANSPARENT) {
        return false;
    }
    let mut process = 0;
    GetWindowThreadProcessId(window, Some(&mut process));
    let mut cloaked = 0u32;
    let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut cloaked).cast::<c_void>(), 4);
    let mut name = [0; 32];
    let length = GetClassNameW(window, &mut name).max(0) as usize;
    let class = String::from_utf16_lossy(&name[..length]);
    process != search.own && cloaked == 0 && !matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
}
