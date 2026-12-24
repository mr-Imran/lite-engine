//! Where Start, search, Task View and the program buttons stand on the Windows 10 taskbar, which has
//! no option for that itself.

use crate::win::is_windows_11;
use crate::bars::Taskbar;
use crate::options::{ButtonCache, Buttons};
use lite_core::settings::Arrangement;
use std::collections::HashMap;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetClassNameW, GetParent, GetWindowRect, IsWindowVisible, SetWindowPos, SET_WINDOW_POS_FLAGS,
    SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOSENDCHANGING, SWP_NOSIZE, SWP_NOZORDER,
    };

const SEARCH_BOX: &str = "TrayDummySearchControl";

/// Positions inside a bar, in pixels from its left edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Plan {
    /// Start, with search and Task View next to it.
    head: i32,
    /// The first program button.
    buttons: i32,
}

/// `head` and `used` are the widths of Start with its neighbours and of the program buttons; the
/// buttons have to end before `end`.
fn plan(layout: Arrangement, wide: i32, head: i32, used: i32, end: i32) -> Plan {
    let spare = end - head - used;
    if used <= 0 || spare <= 0 {
        return Plan { head: 0, buttons: head };
    }
    match layout {
        Arrangement::Programs => Plan { head: 0, buttons: ((wide - used) / 2).clamp(head, head + spare) },
        Arrangement::Centre => {
            let left = ((wide - head - used) / 2).clamp(0, spare);
            Plan { head: left, buttons: left + head }
        }
        Arrangement::Left | Arrangement::Dock => Plan { head: 0, buttons: head },
    }
}

pub(crate) fn rect_of(window: HWND) -> RECT {
    let mut rect = RECT::default();
    let _ = unsafe { GetWindowRect(window, &mut rect) };
    rect
}

pub(crate) fn children(parent: HWND) -> Vec<(HWND, String)> {
    let mut found: Vec<(HWND, String)> = Vec::new();
    while let Ok(child) = unsafe { FindWindowExW(Some(parent), found.last().map(|last| last.0), PCWSTR::null(), None) } {
        let mut name = [0u16; 64];
        let length = unsafe { GetClassNameW(child, &mut name) }.max(0) as usize;
        found.push((child, String::from_utf16_lossy(&name[..length])));
        if found.len() > 64 {
            break;
        }
    }
    found
}

/// The windows of one bar that are moved.
struct Parts {
    bar: RECT,
    /// Start, search and Task View from left to right, with their widths.
    head: Vec<(HWND, i32)>,
    /// The strip with the program buttons; on the first screen it lies in a frame a little wider.
    frame: HWND,
    strip: HWND,
    list: HWND,
}

impl Parts {
    /// `order` is the order from before anything was moved.
    fn read(bar: HWND, list: HWND, order: &[HWND]) -> Option<Self> {
        let (mut head, mut frame) = (Vec::new(), None);
        for (window, class) in children(bar) {
            let rank = match class.as_str() {
                "Start" => 0,
                SEARCH_BOX => 1,
                "TrayButton" => 2,
                "ReBarWindow32" | "WorkerW" => {
                    frame = Some(window);
                    continue;
                }
                _ => continue,
            };
            let rect = rect_of(window);
            if rect.right > rect.left && unsafe { IsWindowVisible(window) }.as_bool() {
                let known = order.iter().position(|known| *known == window).unwrap_or(usize::MAX);
                head.push(((rank, known, rect.left), window, rect.right - rect.left));
            }
        }
        head.sort_by_key(|part| part.0);
        let head = head.into_iter().map(|(_, window, wide)| (window, wide)).collect();
        let strip = unsafe { GetParent(list) }.ok()?;
        Some(Self { bar: rect_of(bar), head, frame: frame?, strip, list })
    }

    /// Puts everything where the plan says. What is there already stays untouched.
    fn arrange(&self, plan: Plan) {
        let mut x = plan.head;
        for (window, wide) in &self.head {
            self.place(*window, &self.bar, x, None);
            x += wide;
        }
        let (frame, strip) = (rect_of(self.frame), rect_of(self.strip));
        let end = frame.right - self.bar.left;
        let left = x - (strip.left - frame.left);
        self.place(self.frame, &self.bar, left, Some(end - left));
        // The list keeps the width it has at the left. With less, Windows would shrink the buttons,
        // the middle would move, and so on.
        let head: i32 = self.head.iter().map(|part| part.1).sum();
        let strip = RECT { left: self.bar.left + x, ..strip };
        self.place(self.list, &strip, plan.buttons - x, Some(end - head));
    }

    fn place(&self, window: HWND, parent: &RECT, x: i32, wide: Option<i32>) {
        let now = rect_of(window);
        let resized = wide.is_some_and(|wide| (now.right - now.left - wide).abs() > 2);
        if (now.left - parent.left - x).abs() <= 2 && !resized {
            return;
        }
        let size = if wide.is_some() { SET_WINDOW_POS_FLAGS(0) } else { SWP_NOSIZE };
        let flags = size | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSENDCHANGING | SWP_ASYNCWINDOWPOS;
        unsafe {
            let _ = SetWindowPos(window, None, x, now.top - parent.top, wide.unwrap_or(0), now.bottom - now.top, flags);
        }
    }
}

#[derive(Default)]
struct Arranged {
    order: Vec<HWND>,
    /// From Start to the last button, when they stand together in the middle.
    group: Option<(i32, i32)>,
}

/// Arranges the parts of the taskbars and puts them back.
#[derive(Default)]
pub(crate) struct Arranger {
    bars: HashMap<isize, Arranged>,
    /// A copy that was killed can have left something behind.
    checked: bool,
}

impl Arranger {
    pub(crate) fn apply(&mut self, layout: Arrangement, bars: &[Taskbar], cache: &mut ButtonCache) {
        if is_windows_11() {
            return;
        }
        if !std::mem::replace(&mut self.checked, true) {
            for bar in bars.iter().filter(|bar| bar.is_horizontal()) {
                if left_behind(bar) {
                    self.bars.insert(bar.window.0 as isize, Arranged::default());
                }
            }
        }
        if matches!(layout, Arrangement::Left | Arrangement::Dock) {
            self.restore(cache);
            return;
        }
        self.bars.retain(|key, _| bars.iter().any(|bar| bar.window.0 as isize == *key));
        for bar in bars.iter().filter(|bar| bar.is_horizontal()) {
            let Some(buttons) = cache.read(bar.window) else {
                continue;
            };
            let state = self.bars.entry(bar.window.0 as isize).or_default();
            arrange(layout, bar.window, &buttons, state);
        }
    }

    pub(crate) fn group(&self, bar: HWND) -> Option<(i32, i32)> {
        self.bars.get(&(bar.0 as isize))?.group
    }

    pub(crate) fn restore(&mut self, cache: &mut ButtonCache) {
        for (bar, mut state) in self.bars.drain() {
            let bar = HWND(bar as *mut _);
            if let Some(buttons) = cache.read(bar) {
                arrange(Arrangement::Left, bar, &buttons, &mut state);
            }
        }
    }
}

/// Whether another run moved Start and did not put it back.
fn left_behind(bar: &Taskbar) -> bool {
    let start = children(bar.window).into_iter().find(|(_, class)| class == "Start");
    start.is_some_and(|(start, _)| rect_of(start).left - bar.rect.left > 2)
}

fn arrange(layout: Arrangement, bar: HWND, buttons: &Buttons, state: &mut Arranged) {
    let Some(parts) = Parts::read(bar, buttons.list, &state.order) else {
        return;
    };
    state.order = parts.head.iter().map(|part| part.0).collect();
    let head = parts.head.iter().map(|part| part.1).sum();
    let used = buttons.last - buttons.list_left;
    let end = rect_of(parts.frame).right - parts.bar.left;
    let plan = plan(layout, parts.bar.right - parts.bar.left, head, used, end);
    parts.arrange(plan);
    state.group = (layout == Arrangement::Centre).then_some((plan.head, plan.buttons + used));
}

#[cfg(test)]
mod tests {
    use super::*;
    use Arrangement::*;

    #[test]
    fn every_layout_stays_between_the_edge_and_the_clock() {
        // Start, search and Task View are 384 wide, the clock begins at 1635.
        assert_eq!(plan(Left, 1920, 384, 934, 1635), Plan { head: 0, buttons: 384 });
        assert_eq!(plan(Programs, 1920, 384, 934, 1635), Plan { head: 0, buttons: 493 });
        assert_eq!(plan(Centre, 1920, 384, 934, 1635), Plan { head: 301, buttons: 685 });
        assert_eq!(plan(Centre, 1920, 96, 934, 1635), Plan { head: 445, buttons: 541 });
        // Too much for the middle: as far as the clock allows, and never over it.
        assert_eq!(plan(Centre, 1920, 384, 1100, 1635), Plan { head: 151, buttons: 535 });
        // The middle would begin at 360, below the search box, so the buttons stand next to it.
        assert_eq!(plan(Programs, 1920, 384, 1200, 1635), Plan { head: 0, buttons: 384 });
        for layout in [Left, Programs, Centre, Dock] {
            for used in [0, 1, 500, 1251, 1300, 4000] {
                let plan = plan(layout, 1920, 384, used, 1635);
                assert!(plan.head >= 0 && plan.buttons >= plan.head + 384);
                assert!(plan.buttons + used <= 1635 || plan.head == 0 && plan.buttons == 384);
            }
        }
    }
}
