//! Puts the parts of a GIF together. Each of its pictures only changes a piece of the one before.

/// What happens to a piece before the next one comes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum After {
    #[default]
    Stays,
    Cleared,
    /// As it was before this piece.
    Undone,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Piece {
    pub(crate) left: usize,
    pub(crate) top: usize,
    pub(crate) wide: usize,
    pub(crate) high: usize,
    pub(crate) after: After,
}

pub(crate) struct Canvas {
    wide: usize,
    pub(crate) pixels: Vec<u8>,
    last: Option<(Piece, Vec<u8>)>,
}

impl Canvas {
    pub(crate) fn new(wide: usize, high: usize) -> Self {
        Self { wide, pixels: vec![0; wide * high * 4], last: None }
    }

    /// Calls `each` with the bytes of every row of `piece` that is on the canvas, and with the
    /// number of that row in the piece.
    fn rows(&mut self, piece: &Piece, mut each: impl FnMut(&mut [u8], usize)) {
        let wide = piece.wide.min(self.wide.saturating_sub(piece.left));
        if wide == 0 {
            return;
        }
        let rows = self.pixels.chunks_exact_mut(self.wide * 4).skip(piece.top).take(piece.high);
        for (index, row) in rows.enumerate() {
            each(&mut row[piece.left * 4..][..wide * 4], index);
        }
    }

    /// Lays the next piece on the canvas. Its pixels are BGRA with the colours already multiplied.
    pub(crate) fn lay(&mut self, piece: Piece, pixels: &[u8]) {
        match self.last.take() {
            Some((old, _)) if old.after == After::Cleared => self.rows(&old, |row, _| row.fill(0)),
            Some((old, before)) if old.after == After::Undone => self.pixels = before,
            _ => {}
        }
        // Only that one ever needs to go back.
        let before = if piece.after == After::Undone { self.pixels.clone() } else { Vec::new() };
        let stride = piece.wide * 4;
        self.rows(&piece, |row, index| {
            let from = pixels.get(index * stride..).unwrap_or_default();
            for (there, new) in row.chunks_exact_mut(4).zip(from.chunks_exact(4)) {
                // A pixel of a GIF is either there or not.
                if new[3] >= 128 {
                    there.copy_from_slice(new);
                }
            }
        });
        self.last = Some((piece, before));
    }
}

/// How long a picture of a GIF is seen, from hundredths of a second. Browsers take very short times
/// for a mistake, and people have made their GIFs for browsers.
pub(crate) fn seconds(hundredths: u16) -> f64 {
    if hundredths < 2 { 0.1 } else { f64::from(hundredths) / 100.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: [u8; 4] = [0, 0, 255, 255];
    const BLUE: [u8; 4] = [255, 0, 0, 255];
    const NONE: [u8; 4] = [0; 4];

    fn piece(left: usize, wide: usize, after: After) -> Piece {
        Piece { left, top: 0, wide, high: 1, after }
    }

    fn seen(canvas: &Canvas) -> Vec<[u8; 4]> {
        canvas.pixels.chunks_exact(4).map(|pixel| [pixel[0], pixel[1], pixel[2], pixel[3]]).collect()
    }

    #[test]
    fn pieces_lie_on_top_of_each_other() {
        let mut canvas = Canvas::new(3, 1);
        canvas.lay(piece(0, 3, After::Stays), &[RED, RED, RED].concat());
        canvas.lay(piece(1, 2, After::Stays), &[BLUE, NONE].concat());
        assert_eq!(seen(&canvas), [RED, BLUE, RED]);
    }

    #[test]
    fn a_piece_goes_the_way_it_says() {
        let mut canvas = Canvas::new(3, 1);
        canvas.lay(piece(0, 3, After::Stays), &[RED, RED, RED].concat());
        canvas.lay(piece(0, 1, After::Undone), &BLUE);
        assert_eq!(seen(&canvas), [BLUE, RED, RED]);
        canvas.lay(piece(1, 1, After::Cleared), &BLUE);
        assert_eq!(seen(&canvas), [RED, BLUE, RED]);
        canvas.lay(piece(2, 1, After::Stays), &BLUE);
        assert_eq!(seen(&canvas), [RED, NONE, BLUE]);
    }

    #[test]
    fn a_broken_file_cannot_write_beside_the_canvas() {
        let mut canvas = Canvas::new(2, 1);
        canvas.lay(Piece { left: 1, top: 0, wide: 5, high: 9, after: After::Cleared }, &RED);
        canvas.lay(Piece { left: 7, top: 7, wide: 1, high: 1, after: After::Stays }, &RED);
        assert_eq!(seen(&canvas), [NONE, NONE]);
    }

    #[test]
    fn very_short_times_are_taken_as_browsers_do() {
        assert_eq!([0, 1, 2, 50].map(seconds), [0.1, 0.1, 0.02, 0.5]);
    }
}
