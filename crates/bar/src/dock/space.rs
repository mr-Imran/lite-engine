//! Keeps free what a dock needs besides the taskbar, the way toolbars at the edge of the screen do:
//! maximized windows end there. Windows calls that an app bar.

use super::edge::Edge;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;

/// Less is not worth moving every maximized window for.
const LEAST: i32 = 3;

pub(super) struct Space {
    window: HWND,
    message: u32,
    held: Option<(Edge, RECT, i32)>,
    /// What Windows gave for it.
    place: RECT,
}

fn about(window: HWND) -> APPBARDATA {
    APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: window, ..Default::default() }
}

fn side(edge: Edge) -> u32 {
    match edge {
        Edge::Bottom => ABE_BOTTOM,
        Edge::Top => ABE_TOP,
        Edge::Left => ABE_LEFT,
        Edge::Right => ABE_RIGHT,
    }
}

/// Asks for a strip at the edge of `screen`; Windows moves it next to the taskbar.
fn claim(window: HWND, edge: Edge, screen: &RECT, deep: i32) -> RECT {
    let mut data = about(window);
    (data.uEdge, data.rc) = (side(edge), edge.strip(screen, deep));
    unsafe {
        SHAppBarMessage(ABM_QUERYPOS, &mut data);
        data.rc = edge.strip(&data.rc, deep);
        SHAppBarMessage(ABM_SETPOS, &mut data);
    }
    data.rc
}

impl Space {
    /// `window` is never shown; it only stands for the strip, and gets `message` from Windows.
    pub(super) fn new(window: HWND, message: u32) -> Self {
        Self { window, message, held: None, place: RECT::default() }
    }

    /// Keeps `deep` pixels free besides the taskbar.
    pub(super) fn hold(&mut self, edge: Edge, screen: RECT, deep: i32) {
        if deep < LEAST {
            self.free();
            return;
        }
        if self.held.is_some_and(|held| (held.0, held.1) == (edge, screen) && (held.2 - deep).abs() < LEAST) {
            return;
        }
        if self.held.is_none() {
            let mut data = about(self.window);
            data.uCallbackMessage = self.message;
            if unsafe { SHAppBarMessage(ABM_NEW, &mut data) } == 0 {
                return;
            }
        }
        self.place = claim(self.window, edge, &screen, deep);
        self.held = Some((edge, screen, deep));
    }

    /// Something else at the edge has changed; the strip may have to move.
    pub(super) fn again(&mut self) {
        let Some((edge, screen, deep)) = self.held else {
            return;
        };
        let mut data = about(self.window);
        (data.uEdge, data.rc) = (side(edge), edge.strip(&screen, deep));
        unsafe { SHAppBarMessage(ABM_QUERYPOS, &mut data) };
        if edge.strip(&data.rc, deep) != self.place {
            self.place = claim(self.window, edge, &screen, deep);
        }
    }

    fn free(&mut self) {
        if self.held.take().is_some() {
            unsafe { SHAppBarMessage(ABM_REMOVE, &mut about(self.window)) };
        }
    }
}

impl Drop for Space {
    fn drop(&mut self) {
        self.free();
        unsafe {
            let _ = DestroyWindow(self.window);
        }
    }
}

/// Windows keeps the strip of a program that was killed until another one claims something there.
/// `window` is a window of the caller for that.
pub(super) fn tidy(window: HWND, bars: &[(Edge, RECT)]) {
    unsafe {
        if SHAppBarMessage(ABM_NEW, &mut about(window)) == 0 {
            return;
        }
        for (edge, screen) in bars {
            claim(window, *edge, screen, 1);
        }
        SHAppBarMessage(ABM_REMOVE, &mut about(window));
    }
}
