//! The panel above an icon with live pictures of its windows. Windows itself draws the pictures.

use super::apps::{App, Window};
use super::edge::Edge;
use super::paint::{Area, Painter, Pane};
use crate::surface::Surface;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties,
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_VISIBLE,
};
use windows::Win32::Graphics::Gdi::{BitBlt, CreateRoundRectRgn, GetDC, ReleaseDC, SetWindowRgn, SRCCOPY};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE,
};

const MOST: usize = 12;
const PICTURE: (f32, f32) = (208.0, 122.0);
const NARROWEST: f32 = 112.0;
const TITLE: f32 = 30.0;
const AIR: f32 = 9.0;

struct Picture {
    window: isize,
    thumbnail: isize,
}

struct Shown {
    app: String,
    windows: Vec<Window>,
    panes: Vec<Pane>,
    pictures: Vec<Picture>,
    dib: Surface,
    size: (i32, i32),
    scale: f32,
    light: bool,
}

pub(crate) struct Panel {
    pub(crate) window: HWND,
    shown: Option<Shown>,
}

/// Where the panel goes: beside which edge of which screen, how far from it, and its middle there.
#[derive(Clone, Copy)]
pub(crate) struct Spot {
    pub(crate) edge: Edge,
    pub(crate) middle: i32,
    pub(crate) far: i32,
    pub(crate) screen: RECT,
    pub(crate) scale: f32,
    pub(crate) light: bool,
}

/// How many panes fit side by side and can still be told apart.
fn most(room: f32, scale: f32) -> usize {
    ((room / (78.0 * scale)) as usize).clamp(1, MOST)
}

/// Panes of the given picture widths side by side, no wider than `room`: every picture with its
/// pane, and the size of the whole panel.
fn arrange(shapes: &[(f32, f32)], room: f32, scale: f32) -> (Vec<(Area, Area)>, (f32, f32)) {
    let (air, title) = (AIR * scale, TITLE * scale);
    let gaps = air * 2.0 * shapes.len() as f32 + air * 2.0;
    let full = |shape: &(f32, f32)| {
        let fit = (PICTURE.0 / shape.0.max(1.0)).min(PICTURE.1 / shape.1.max(1.0));
        (shape.0 * fit).max(NARROWEST) * scale
    };
    let wanted: f32 = shapes.iter().map(full).sum();
    let share = ((room - gaps) / wanted.max(1.0)).clamp(0.2, 1.0);
    let high = PICTURE.1 * scale * share;
    let mut left = air;
    let places = shapes.iter().map(|shape| {
        let wide = full(shape) * share;
        let pane = Area::new(left, air, left + wide + 2.0 * air, air + title + high + air);
        let picture = Area::new(left + air, air + title, left + air + wide, air + title + high);
        left = pane.right;
        (pane, picture)
    });
    let places: Vec<_> = places.collect();
    (places, (left + air, title + high + 3.0 * air))
}

/// The largest rectangle of the given shape in the middle of `area`.
fn inside(area: Area, shape: (f32, f32)) -> RECT {
    let (wide, high) = (area.right - area.left, area.bottom - area.top);
    let fit = (wide / shape.0.max(1.0)).min(high / shape.1.max(1.0));
    let (w, h) = (shape.0 * fit, shape.1 * fit);
    let (x, y) = (area.left + (wide - w) / 2.0, area.top + (high - h) / 2.0);
    RECT { left: x.round() as i32, top: y.round() as i32, right: (x + w).round() as i32, bottom: (y + h).round() as i32 }
}

impl Panel {
    pub(crate) fn new(window: HWND) -> Self {
        Self { window, shown: None }
    }

    pub(crate) fn app(&self) -> Option<&str> {
        self.shown.as_ref().map(|shown| shown.app.as_str())
    }

    /// Whether it already shows these windows.
    pub(crate) fn shows(&self, app: &App) -> bool {
        self.shown.as_ref().is_some_and(|shown| shown.app == app.id && shown.windows == app.windows)
    }

    pub(crate) fn show(&mut self, app: &App, spot: Spot, painter: &mut Painter) {
        self.close();
        let taken = if spot.edge.upright() { spot.far } else { 0 };
        let room = (spot.screen.right - spot.screen.left - taken) as f32 - 24.0 * spot.scale;
        let mut pictures = Vec::new();
        let mut shapes = Vec::new();
        for window in app.windows.iter().take(most(room, spot.scale)) {
            unsafe {
                let Ok(thumbnail) = DwmRegisterThumbnail(self.window, HWND(window.handle as *mut _)) else {
                    continue;
                };
                let size = DwmQueryThumbnailSourceSize(thumbnail).unwrap_or_default();
                shapes.push((size.cx.max(16) as f32, size.cy.max(16) as f32));
                pictures.push(Picture { window: window.handle, thumbnail });
            }
        }
        let (places, size) = arrange(&shapes, room, spot.scale);
        let size = (size.0.ceil() as i32, size.1.ceil() as i32);
        let (false, Some(dib)) = (pictures.is_empty(), Surface::new(size.0, size.1)) else {
            release(&pictures);
            return;
        };
        let mut panes = Vec::new();
        for (((pane, area), picture), shape) in places.into_iter().zip(&pictures).zip(&shapes) {
            let properties = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
                rcDestination: inside(area, *shape),
                opacity: 255,
                fVisible: true.into(),
                ..Default::default()
            };
            unsafe {
                let _ = DwmUpdateThumbnailProperties(picture.thumbnail, &properties);
            }
            let title = app.windows.iter().find(|window| window.handle == picture.window);
            let title = title.map(|window| window.title.clone()).filter(|title| !title.is_empty());
            let (side, gap) = (22.0 * spot.scale, 4.0 * spot.scale);
            let close = Area::new(area.right - side, pane.top + gap, area.right, pane.top + gap + side);
            let title = title.unwrap_or_else(|| app.name.clone());
            panes.push(Pane { title, area: pane, picture: area, close, hot: false, close_hot: false });
        }
        let (left, top) = spot.edge.beside(&spot.screen, spot.middle, spot.far, size, 8);
        let (scale, light) = (spot.scale, spot.light);
        let windows = app.windows.clone();
        self.shown = Some(Shown { app: app.id.clone(), windows, panes, pictures, dib, size, scale, light });
        self.draw(painter);
        unsafe {
            let round = (20.0 * scale) as i32;
            // Windows owns the region from here on.
            SetWindowRgn(self.window, Some(CreateRoundRectRgn(0, 0, size.0 + 1, size.1 + 1, round, round)), false);
            let flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
            let _ = SetWindowPos(self.window, Some(HWND_TOPMOST), left, top, size.0, size.1, flags);
        }
        self.present();
    }

    fn draw(&mut self, painter: &mut Painter) {
        if let Some(shown) = &self.shown {
            painter.panel(&shown.dib, shown.size, &shown.panes, shown.scale, shown.light);
        }
    }

    /// Puts the finished picture on the window.
    pub(crate) fn present(&self) {
        if let Some(shown) = &self.shown {
            unsafe {
                let target = GetDC(Some(self.window));
                let _ = BitBlt(target, 0, 0, shown.size.0, shown.size.1, Some(shown.dib.dc), 0, 0, SRCCOPY);
                ReleaseDC(Some(self.window), target);
            }
        }
    }

    /// The pointer is at this place; `None` once it has left.
    pub(crate) fn point(&mut self, at: Option<(f32, f32)>, painter: &mut Painter) {
        let Some(shown) = &mut self.shown else {
            return;
        };
        let mut changed = false;
        for pane in &mut shown.panes {
            let hot = at.is_some_and(|(x, y)| pane.area.holds(x, y));
            let close_hot = at.is_some_and(|(x, y)| pane.close.holds(x, y));
            changed |= (hot, close_hot) != (pane.hot, pane.close_hot);
            (pane.hot, pane.close_hot) = (hot, close_hot);
        }
        if changed {
            self.draw(painter);
            self.present();
        }
    }

    /// The window at this place, and whether its cross was hit.
    pub(crate) fn window_at(&self, x: f32, y: f32) -> Option<(isize, bool)> {
        let shown = self.shown.as_ref()?;
        let index = shown.panes.iter().position(|pane| pane.area.holds(x, y))?;
        Some((shown.pictures[index].window, shown.panes[index].close.holds(x, y)))
    }

    pub(crate) fn close(&mut self) {
        if let Some(shown) = self.shown.take() {
            release(&shown.pictures);
            unsafe {
                let _ = ShowWindow(self.window, SW_HIDE);
            }
        }
    }
}

fn release(pictures: &[Picture]) {
    for picture in pictures {
        unsafe {
            let _ = DwmUnregisterThumbnail(picture.thumbnail);
        }
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.close();
        unsafe {
            let _ = DestroyWindow(self.window);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panes_stand_side_by_side_and_fit_the_screen() {
        for (count, room) in [(1, 1900.0), (3, 1900.0), (12, 1900.0), (12, 900.0)] {
            for scale in [1.0, 1.5] {
                let count = count.min(most(room, scale));
                let shapes = vec![(1920.0, 1080.0); count];
                let (places, size) = arrange(&shapes, room, scale);
                assert_eq!(places.len(), count);
                assert!(size.0 <= room + 1.0, "{count} in {room}: {}", size.0);
                for (pane, picture) in &places {
                    assert!(picture.left > pane.left && picture.right < pane.right && picture.bottom < pane.bottom);
                    assert!(pane.bottom <= size.1 && pane.right <= size.0);
                }
                assert!(places.windows(2).all(|pair| pair[0].0.right <= pair[1].0.left));
            }
        }
        // A tall window keeps its shape in the middle of a pane that is wide enough to read.
        let (places, _) = arrange(&[(400.0, 1000.0)], 1900.0, 1.0);
        let picture = inside(places[0].1, (400.0, 1000.0));
        // 48.8 wide: 48 or 49 whole pixels, depending on where it starts.
        assert!((48..=49).contains(&(picture.right - picture.left)));
        assert_eq!(picture.bottom - picture.top, 122);
    }
}
