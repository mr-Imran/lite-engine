//! Room on the taskbar for something of ours, between the program buttons and the symbols.
//!
//! On Windows 10 the strip with the program buttons ends a little earlier then. Windows makes it as
//! long as before whenever something changes there, so this has to be looked after.

use crate::bars::{screen_of, taskbars};
use crate::dock::Edge;
use crate::layout::{children, rect_of};
use crate::win::{is_light, is_windows_11, only_tried, scale};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    IsWindow, SetWindowPos, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seat {
    /// The window of the taskbar.
    pub bar: isize,
    /// The free place on the screen.
    pub area: RECT,
    pub screen: RECT,
    pub edge: Edge,
    pub scale: f32,
    pub light: bool,
}

/// The strip with the buttons, and what comes after it.
struct Ends {
    bar: HWND,
    strip: Option<HWND>,
    end: i32,
}

fn ends() -> Option<(Ends, Seat)> {
    if only_tried() && std::env::var_os("LITE_ENGINE_TASKBAR").is_none() {
        return None;
    }
    let bar = taskbars().into_iter().next()?;
    let screen = screen_of(bar.monitor)?;
    let edge = Edge::of(&bar.rect, &screen);
    let parts = children(bar.window);
    let part = |name: &str| parts.iter().find(|(_, class)| class == name).map(|(window, _)| *window);
    let symbols = part("TrayNotifyWnd")?;
    let end = edge.along(&rect_of(symbols)).0;
    let strip = if is_windows_11() { None } else { part("ReBarWindow32") };
    // Tests look at scalings that no screen here has.
    let tried = std::env::var("LITE_ENGINE_SCALE").ok().and_then(|scale| scale.parse().ok()).filter(|_| only_tried());
    let seat = Seat { bar: bar.window.0 as isize, area: bar.rect, screen, edge, scale: tried.unwrap_or_else(|| scale(bar.window)), light: is_light() };
    Some((Ends { bar: bar.window, strip, end }, seat))
}

fn end_strip(ends: &Ends, edge: Edge, at: i32) {
    let Some(strip) = ends.strip else {
        return;
    };
    let now = rect_of(strip);
    let (from, to) = edge.along(&now);
    // It may be on its way to another place, and never gets shorter than a few buttons.
    if to == at || at - from < 100 {
        return;
    }
    let (wide, high) = edge.window((at - from, edge.depth(&now)));
    let how = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
    let _ = unsafe { SetWindowPos(strip, None, 0, 0, wide, high, how) };
}

/// Makes room that is `long` units long, and says where. `None` if there is no taskbar.
pub fn take(long: f32) -> Option<Seat> {
    let (ends, mut seat) = ends()?;
    let from = ends.end - (long * seat.scale).ceil() as i32;
    if from <= seat.edge.along(&seat.area).0 {
        return None;
    }
    end_strip(&ends, seat.edge, from);
    if seat.edge.upright() {
        (seat.area.top, seat.area.bottom) = (from, ends.end);
    } else {
        (seat.area.left, seat.area.right) = (from, ends.end);
    }
    Some(seat)
}

/// Gives the room back to the program buttons.
pub fn give_back() {
    if let Some((ends, seat)) = ends().filter(|(ends, _)| unsafe { IsWindow(Some(ends.bar)) }.as_bool()) {
        end_strip(&ends, seat.edge, ends.end);
    }
}
