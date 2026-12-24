//! How much of a screen is left when windows lie on it.

use windows::Win32::Foundation::RECT;

/// The part of `area` that is inside `within`.
pub(crate) fn overlap(area: &RECT, within: &RECT) -> Option<RECT> {
    let both = RECT {
        left: area.left.max(within.left),
        top: area.top.max(within.top),
        right: area.right.min(within.right),
        bottom: area.bottom.min(within.bottom),
    };
    (both.left < both.right && both.top < both.bottom).then_some(both)
}

pub(crate) fn size(area: &RECT) -> i64 {
    i64::from(area.right - area.left) * i64::from(area.bottom - area.top)
}

/// The free parts of a screen, as rectangles that do not touch each other.
pub(crate) struct Free(Vec<RECT>);

/// With more pieces than this something is surely to be seen.
const MOST: usize = 64;

impl Free {
    pub(crate) fn new(screen: RECT) -> Self {
        Self(vec![screen])
    }

    /// Takes away what a window covers.
    pub(crate) fn cover(&mut self, window: &RECT) {
        if self.0.len() > MOST {
            return;
        }
        let mut left = Vec::with_capacity(self.0.len() + 3);
        for piece in &self.0 {
            let Some(gone) = overlap(piece, window) else {
                left.push(*piece);
                continue;
            };
            let parts = [
                RECT { bottom: gone.top, ..*piece },
                RECT { top: gone.bottom, ..*piece },
                RECT { top: gone.top, bottom: gone.bottom, right: gone.left, ..*piece },
                RECT { top: gone.top, bottom: gone.bottom, left: gone.right, ..*piece },
            ];
            left.extend(parts.into_iter().filter(|part| part.left < part.right && part.top < part.bottom));
        }
        self.0 = left;
    }

    pub(crate) fn size(&self) -> i64 {
        self.0.iter().map(size).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: RECT = area(0, 0, 100, 50);

    const fn area(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT { left, top, right, bottom }
    }

    fn free(windows: &[RECT]) -> i64 {
        let mut free = Free::new(SCREEN);
        windows.iter().for_each(|window| free.cover(window));
        free.size()
    }

    #[test]
    fn windows_side_by_side_cover_everything() {
        assert_eq!(free(&[area(-8, -8, 50, 58), area(50, 0, 100, 50)]), 0);
        assert_eq!(free(&[area(0, 0, 50, 50), area(51, 0, 100, 50)]), 50);
    }

    #[test]
    fn what_is_covered_twice_counts_once() {
        assert_eq!(free(&[area(10, 10, 20, 20), area(15, 15, 25, 25)]), 5000 - 175);
        assert_eq!(free(&[area(200, 0, 300, 50)]), 5000);
    }

    #[test]
    fn many_small_windows_do_not_take_forever() {
        let small: Vec<RECT> = (0..2000).map(|index| area(index % 100, index / 100, index % 100 + 1, index / 100 + 1)).collect();
        assert!(free(&small) > 0);
    }
}
