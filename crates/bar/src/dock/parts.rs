//! The parts of the Windows 10 taskbar the dock stands in for: Start, search, Task View and the
//! program buttons. They are only hidden and carry a mark, so that any later run finds them again.
//!
//! The program buttons of the first screen get an empty shape instead: Windows goes on drawing them
//! then, and the dock can see the badges on them.

use crate::win::to_wide;
use crate::bars::{taskbars, Taskbar};
use crate::layout::{children, rect_of};
use crate::options::WindowsOption;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateRectRgn, GetWindowRgnBox, SetWindowRgn, NULLREGION};
use windows::Win32::UI::WindowsAndMessaging::{
    GetPropW, IsWindowVisible, RemovePropW, SendMessageTimeoutW, SetPropW, SetWindowPos, SMTO_ABORTIFHUNG,
    SWP_ASYNCWINDOWPOS, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
    WM_SETTINGCHANGE,
};

const MARK: PCWSTR = w!("LiteEngineHidden");
const BUTTONS: &str = "ReBarWindow32";
const SEARCH_BOX: &str = "TrayDummySearchControl";

fn covered(class: &str) -> bool {
    matches!(class, "Start" | SEARCH_BOX | "TrayButton" | BUTTONS | "WorkerW")
}

fn seen(window: HWND, class: &str) -> bool {
    unsafe {
        let shaped = class == BUTTONS && GetWindowRgnBox(window, &mut RECT::default()) == NULLREGION;
        !shaped && IsWindowVisible(window).as_bool()
    }
}

fn show(window: HWND, shown: bool) {
    let what = if shown { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
    let flags = what | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
    unsafe {
        let _ = SetWindowPos(window, None, 0, 0, 0, 0, flags);
    }
}

/// Hides what the dock replaces. The clock and the symbols next to it stay.
pub(crate) fn hide(bar: HWND) {
    for (window, class) in children(bar) {
        unsafe {
            // Without the mark nobody could bring it back, so without it nothing is hidden.
            if !covered(&class) || !seen(window, &class) || SetPropW(window, MARK, Some(HANDLE(std::ptr::dangling_mut()))).is_err() {
                continue;
            }
            if class == BUTTONS {
                // Windows owns the shape from here on.
                SetWindowRgn(window, Some(CreateRectRgn(0, 0, 0, 0)), true);
            } else {
                show(window, false);
            }
        }
    }
}

/// Brings everything back that a dock has hidden or moved, also one that is not running any more.
pub fn show_all() -> usize {
    crate::start_place::put_back();
    let mut found = 0;
    for bar in taskbars() {
        for (window, class) in children(bar.window) {
            unsafe {
                if GetPropW(window, MARK).0.is_null() {
                    continue;
                }
                let _ = RemovePropW(window, MARK);
            }
            found += 1;
            if class == BUTTONS {
                unsafe { SetWindowRgn(window, None, true) };
            }
            // Switched off in Windows in the meantime.
            if class != SEARCH_BOX || WindowsOption::Search.current() == 2 {
                show(window, true);
            }
        }
    }
    if found > 0 {
        // Windows then checks itself which of its buttons are wanted.
        let topic = to_wide("TraySettings");
        for bar in taskbars() {
            unsafe {
                let text = LPARAM(topic.as_ptr() as isize);
                SendMessageTimeoutW(bar.window, WM_SETTINGCHANGE, WPARAM(0), text, SMTO_ABORTIFHUNG, 500, None);
            }
        }
    }
    found
}

/// Where the symbols and the clock begin, from the left or, on a bar at the side, from the top.
pub(crate) fn clock_start(bar: &Taskbar) -> i32 {
    let parts = children(bar.window);
    let frame = parts.iter().find(|(_, class)| matches!(class.as_str(), BUTTONS | "WorkerW"));
    let area = frame.map_or(bar.rect, |(frame, _)| rect_of(*frame));
    if bar.is_horizontal() {
        area.right.clamp(bar.rect.left, bar.rect.right)
    } else {
        area.bottom.clamp(bar.rect.top, bar.rect.bottom)
    }
}
