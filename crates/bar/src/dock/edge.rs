//! The side of the screen a dock stands on.
//!
//! A dock is worked out as if it stood at the bottom: x goes along the edge, and y down to it. Only
//! what meets the screen is turned to where the dock really is.

use super::paint::Area;
use windows::Win32::Foundation::{POINT, RECT};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Edge {
    #[default]
    Bottom,
    Top,
    Left,
    Right,
}

impl Edge {
    /// Where a taskbar is on its screen, also while it has slid out of it.
    pub(crate) fn of(bar: &RECT, screen: &RECT) -> Self {
        if bar.right - bar.left >= bar.bottom - bar.top {
            if bar.top - screen.top < screen.bottom - bar.bottom { Self::Top } else { Self::Bottom }
        } else if bar.left - screen.left < screen.right - bar.right {
            Self::Left
        } else {
            Self::Right
        }
    }

    /// Whether the icons stand one below the other.
    pub(crate) fn upright(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }

    /// Start and end of `area` along the edge.
    pub(crate) fn along(self, area: &RECT) -> (i32, i32) {
        if self.upright() { (area.top, area.bottom) } else { (area.left, area.right) }
    }

    /// How far `area` reaches into the screen.
    pub(crate) fn depth(self, area: &RECT) -> i32 {
        if self.upright() { area.right - area.left } else { area.bottom - area.top }
    }

    /// Width and height of a window that is `size` long and deep.
    pub(crate) fn window(self, size: (i32, i32)) -> (i32, i32) {
        if self.upright() { (size.1, size.0) } else { size }
    }

    /// The strip of `screen` along this edge that is so deep.
    pub(crate) fn strip(self, screen: &RECT, deep: i32) -> RECT {
        let mut strip = *screen;
        match self {
            Self::Bottom => strip.top = screen.bottom - deep,
            Self::Top => strip.bottom = screen.top + deep,
            Self::Left => strip.right = screen.left + deep,
            Self::Right => strip.left = screen.right - deep,
        }
        strip
    }

    /// Left top corner of a window that is so deep and begins at `along`.
    pub(crate) fn corner(self, screen: &RECT, along: i32, deep: i32) -> (i32, i32) {
        let strip = self.strip(screen, deep);
        if self.upright() { (strip.left, along) } else { (along, strip.top) }
    }

    /// Turns a place on the window. `deep` is how deep the window is.
    pub(crate) fn turn(self, area: Area, deep: f32) -> Area {
        let Area { left, top, right, bottom } = area;
        match self {
            Self::Bottom => area,
            Self::Top => Area::new(left, deep - bottom, right, deep - top),
            Self::Left => Area::new(deep - bottom, left, deep - top, right),
            Self::Right => Area::new(top, left, bottom, right),
        }
    }

    /// The way back for a point.
    pub(crate) fn back(self, (x, y): (i32, i32), deep: i32) -> (i32, i32) {
        match self {
            Self::Bottom => (x, y),
            Self::Top => (x, deep - y),
            Self::Left => (y, deep - x),
            Self::Right => (y, x),
        }
    }

    /// The point `far` from the edge and at `along`.
    pub(crate) fn point(self, screen: &RECT, along: i32, far: i32) -> POINT {
        match self {
            Self::Bottom => POINT { x: along, y: screen.bottom - far },
            Self::Top => POINT { x: along, y: screen.top + far },
            Self::Left => POINT { x: screen.left + far, y: along },
            Self::Right => POINT { x: screen.right - far, y: along },
        }
    }

    /// Left top corner of something of the given size that stands `far` from the edge with its
    /// middle at `along`, and stays `air` inside the screen.
    pub(crate) fn beside(self, screen: &RECT, along: i32, far: i32, size: (i32, i32), air: i32) -> (i32, i32) {
        let at = self.point(screen, along, far);
        let (x, y) = match self {
            Self::Bottom => (at.x - size.0 / 2, at.y - size.1),
            Self::Top => (at.x - size.0 / 2, at.y),
            Self::Left => (at.x, at.y - size.1 / 2),
            Self::Right => (at.x - size.0, at.y - size.1 / 2),
        };
        let within = |at: i32, size: i32, from: i32, to: i32| at.min(to - air - size).max(from + air);
        (within(x, size.0, screen.left, screen.right), within(y, size.1, screen.top, screen.bottom))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: RECT = RECT { left: 1920, top: 0, right: 3840, bottom: 1080 };
    const ALL: [Edge; 4] = [Edge::Bottom, Edge::Top, Edge::Left, Edge::Right];

    #[test]
    fn a_taskbar_is_found_at_its_edge_also_while_it_is_away() {
        for edge in ALL {
            let deep = if edge.upright() { 62 } else { 40 };
            assert_eq!(Edge::of(&edge.strip(&SCREEN, deep), &SCREEN), edge);
            // Slid out until two pixels are left.
            let (mut away, by) = (edge.strip(&SCREEN, deep), deep - 2);
            let (x, y) = match edge {
                Edge::Bottom => (0, by),
                Edge::Top => (0, -by),
                Edge::Left => (-by, 0),
                Edge::Right => (by, 0),
            };
            (away.left, away.right, away.top, away.bottom) = (away.left + x, away.right + x, away.top + y, away.bottom + y);
            assert_eq!(Edge::of(&away, &SCREEN), edge);
            assert_eq!(edge.depth(&away), deep);
        }
    }

    #[test]
    fn a_point_comes_back_to_where_it_was() {
        let (long, deep) = (600, 150);
        for edge in ALL {
            let area = Area::new(100.0, 60.0, 140.0, 100.0);
            let turned = edge.turn(area, deep as f32);
            assert_eq!((turned.right - turned.left, turned.bottom - turned.top), (40.0, 40.0));
            let size = edge.window((long, deep));
            assert!(turned.right <= size.0 as f32 && turned.bottom <= size.1 as f32);
            let middle = (((turned.left + turned.right) / 2.0) as i32, ((turned.top + turned.bottom) / 2.0) as i32);
            assert_eq!(edge.back(middle, deep), (120, 80), "{edge:?}");
            // On the screen it is as far from the edge as it was from the lower end.
            let corner = edge.corner(&SCREEN, 200, deep);
            let there = edge.point(&SCREEN, 200 + 120, deep - 80);
            assert_eq!((corner.0 + middle.0, corner.1 + middle.1), (there.x, there.y), "{edge:?}");
        }
    }

    #[test]
    fn things_beside_the_dock_stay_on_the_screen() {
        for edge in ALL {
            let (start, end) = edge.along(&SCREEN);
            for along in [start, (start + end) / 2, end] {
                let (x, y) = edge.beside(&SCREEN, along, 80, (430, 180), 8);
                assert!(x >= SCREEN.left + 8 && x + 430 <= SCREEN.right - 8 && y >= 8 && y + 180 <= 1072, "{edge:?} {x} {y}");
            }
        }
        assert_eq!(Edge::Bottom.beside(&SCREEN, 2500, 80, (400, 180), 8), (2300, 820));
        assert_eq!(Edge::Left.beside(&SCREEN, 500, 80, (400, 180), 8), (2000, 410));
    }
}
