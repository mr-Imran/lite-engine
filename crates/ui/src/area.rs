//! Places on the window, in units that are the same size on every screen.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Area {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn has(&self, point: (f32, f32)) -> bool {
        point.0 >= self.x && point.0 < self.right() && point.1 >= self.y && point.1 < self.bottom()
    }

    /// Smaller by so much on every side; larger if it is negative.
    pub fn inside(&self, by: f32) -> Self {
        self.within(by, by)
    }

    pub fn within(&self, across: f32, down: f32) -> Self {
        Self::new(self.x + across, self.y + down, (self.w - 2.0 * across).max(0.0), (self.h - 2.0 * down).max(0.0))
    }

    pub fn moved(&self, x: f32, y: f32) -> Self {
        Self { x: self.x + x, y: self.y + y, ..*self }
    }

    pub fn middle(&self, w: f32, h: f32) -> Self {
        Self::new(self.x + (self.w - w) / 2.0, self.y + (self.h - h) / 2.0, w, h)
    }

    pub fn both(&self, other: &Self) -> Self {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let (right, bottom) = (self.right().min(other.right()), self.bottom().min(other.bottom()));
        Self::new(x, y, (right - x).max(0.0), (bottom - y).max(0.0))
    }

    pub fn is_empty(&self) -> bool {
        self.w <= 0.0 || self.h <= 0.0
    }

    // Layouts are made by cutting pieces off: what is cut is the result, what is left stays here.

    pub fn cut_left(&mut self, w: f32) -> Self {
        let w = w.min(self.w);
        let piece = Self { w, ..*self };
        (self.x, self.w) = (self.x + w, self.w - w);
        piece
    }

    pub fn cut_right(&mut self, w: f32) -> Self {
        let w = w.min(self.w);
        self.w -= w;
        Self { x: self.x + self.w, w, ..*self }
    }

    pub fn cut_top(&mut self, h: f32) -> Self {
        let h = h.min(self.h);
        let piece = Self { h, ..*self };
        (self.y, self.h) = (self.y + h, self.h - h);
        piece
    }

    pub fn cut_bottom(&mut self, h: f32) -> Self {
        let h = h.min(self.h);
        self.h -= h;
        Self { y: self.y + self.h, h, ..*self }
    }

    /// `count` pieces next to each other with `gap` in between.
    pub fn columns(&self, count: usize, gap: f32) -> impl Iterator<Item = Self> + use<> {
        let (own, count) = (*self, count.max(1));
        let w = (own.w - gap * (count - 1) as f32) / count as f32;
        (0..count).map(move |index| Self { x: own.x + index as f32 * (w + gap), w, ..own })
    }
}

/// Tiles of one size in rows, as many as fit next to each other. They grow a little to fill the row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tiles {
    pub columns: usize,
    pub tile: (f32, f32),
    pub gap: f32,
    count: usize,
}

impl Tiles {
    /// `least` is the smallest width, `below` the height that is added under a picture of 16 to 9.
    pub fn new(count: usize, width: f32, least: f32, gap: f32, below: f32) -> Self {
        let columns = (((width + gap) / (least + gap)) as usize).max(1);
        let w = ((width + gap) / columns as f32 - gap).max(1.0);
        Self { columns, tile: (w, (w * 9.0 / 16.0).round() + below), gap, count }
    }

    pub fn height(&self) -> f32 {
        let rows = self.count.div_ceil(self.columns);
        (rows as f32 * (self.tile.1 + self.gap) - self.gap).max(0.0)
    }

    /// Where tile `index` is, if the first one is at `x` and `y`.
    pub fn place(&self, index: usize, x: f32, y: f32) -> Area {
        let (column, row) = ((index % self.columns) as f32, (index / self.columns) as f32);
        Area::new(x + column * (self.tile.0 + self.gap), y + row * (self.tile.1 + self.gap), self.tile.0, self.tile.1)
    }

    /// The tiles that can be seen between two heights, counted from the first row.
    pub fn seen(&self, from: f32, to: f32) -> std::ops::Range<usize> {
        let row = self.tile.1 + self.gap;
        let first = (from / row).max(0.0) as usize * self.columns;
        let end = ((to / row).max(0.0).ceil() as usize * self.columns).min(self.count);
        first.min(end)..end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cutting_uses_everything_once() {
        let mut rest = Area::new(10.0, 10.0, 100.0, 50.0);
        assert_eq!(rest.cut_left(30.0), Area::new(10.0, 10.0, 30.0, 50.0));
        assert_eq!(rest.cut_bottom(20.0), Area::new(40.0, 40.0, 70.0, 20.0));
        assert_eq!(rest.cut_right(20.0), Area::new(90.0, 10.0, 20.0, 30.0));
        assert_eq!(rest.cut_top(99.0), Area::new(40.0, 10.0, 50.0, 30.0));
        assert!(rest.is_empty());
    }

    #[test]
    fn tiles_fill_the_row() {
        let tiles = Tiles::new(10, 1000.0, 200.0, 10.0, 0.0);
        assert_eq!((tiles.columns, tiles.tile.0), (4, 242.5));
        let last = tiles.place(3, 0.0, 0.0);
        assert_eq!(last.right(), 1000.0);
        assert_eq!(tiles.place(4, 5.0, 0.0).x, 5.0);
        assert_eq!(tiles.height(), 3.0 * tiles.tile.1 + 20.0);
    }

    #[test]
    fn only_what_is_seen_is_drawn() {
        let tiles = Tiles::new(1000, 1000.0, 200.0, 10.0, 0.0);
        let row = tiles.tile.1 + 10.0;
        assert_eq!(tiles.seen(0.0, row * 2.0), 0..8);
        assert_eq!(tiles.seen(row * 1.5, row * 2.5), 4..12);
        assert_eq!(tiles.seen(row * 249.0, row * 900.0), 996..1000);
        assert_eq!(Tiles::new(0, 100.0, 50.0, 0.0, 0.0).seen(0.0, 100.0), 0..0);
    }
}
