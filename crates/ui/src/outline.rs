//! Reads the path data of an SVG icon, so that logos can be drawn sharp at any size.

/// One step of an outline, in absolute coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Move(f32, f32),
    Line(f32, f32),
    Curve([f32; 6]),
    Close,
}

struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn skip(&mut self) {
        while self.data.get(self.at).is_some_and(|c| c.is_ascii_whitespace() || *c == b',') {
            self.at += 1;
        }
    }

    fn number(&mut self) -> Option<f32> {
        self.skip();
        let start = self.at;
        if matches!(self.data.get(self.at), Some(b'-' | b'+')) {
            self.at += 1;
        }
        let mut point = false;
        while let Some(c) = self.data.get(self.at) {
            match c {
                b'0'..=b'9' => {}
                // A second point starts the next number, as in "1.5.5".
                b'.' if !point => point = true,
                _ => break,
            }
            self.at += 1;
        }
        std::str::from_utf8(&self.data[start..self.at]).ok()?.parse().ok()
    }

    fn numbers<const N: usize>(&mut self) -> Option<[f32; N]> {
        let mut out = [0.0; N];
        for value in &mut out {
            *value = self.number()?;
        }
        Some(out)
    }
}

/// Reads M, L, H, V, C, S and Z in both forms. Anything else gives `None`.
pub fn parse(path: &str) -> Option<Vec<Step>> {
    let mut reader = Reader { data: path.as_bytes(), at: 0 };
    let mut steps = Vec::new();
    let (mut x, mut y) = (0.0f32, 0.0f32);
    let (mut start_x, mut start_y) = (0.0f32, 0.0f32);
    let mut handle: Option<(f32, f32)> = None;
    let mut command = 0u8;
    loop {
        reader.skip();
        let Some(&next) = reader.data.get(reader.at) else {
            break;
        };
        if next.is_ascii_alphabetic() {
            command = next;
            reader.at += 1;
        } else if command == 0 || matches!(command, b'z' | b'Z') {
            return None;
        }
        let relative = command.is_ascii_lowercase();
        let (ox, oy) = if relative { (x, y) } else { (0.0, 0.0) };
        let mut next_handle = None;
        match command.to_ascii_uppercase() {
            b'M' => {
                let [px, py] = reader.numbers()?;
                (x, y) = (ox + px, oy + py);
                (start_x, start_y) = (x, y);
                steps.push(Step::Move(x, y));
                // More pairs after a move are lines.
                command = if relative { b'l' } else { b'L' };
            }
            b'L' => {
                let [px, py] = reader.numbers()?;
                (x, y) = (ox + px, oy + py);
                steps.push(Step::Line(x, y));
            }
            b'H' => {
                x = ox + reader.number()?;
                steps.push(Step::Line(x, y));
            }
            b'V' => {
                y = oy + reader.number()?;
                steps.push(Step::Line(x, y));
            }
            b'C' | b'S' => {
                let (x1, y1) = if command.eq_ignore_ascii_case(&b'C') {
                    let [px, py] = reader.numbers()?;
                    (ox + px, oy + py)
                } else {
                    handle.map_or((x, y), |(hx, hy)| (2.0 * x - hx, 2.0 * y - hy))
                };
                let [x2, y2, ex, ey] = reader.numbers()?;
                steps.push(Step::Curve([x1, y1, ox + x2, oy + y2, ox + ex, oy + ey]));
                next_handle = Some((ox + x2, oy + y2));
                (x, y) = (ox + ex, oy + ey);
            }
            b'Z' => {
                (x, y) = (start_x, start_y);
                steps.push(Step::Close);
            }
            _ => return None,
        }
        handle = next_handle;
    }
    Some(steps)
}

/// Icon outlines on a 24 × 24 grid. The logos come from Simple Icons (CC0); the marks themselves
/// belong to their owners and are used only to name the service.
pub const STEAM: &str = "M11.979 0C5.678 0 .511 4.86.022 11.037l6.432 2.658c.545-.371 1.203-.59 1.912-.59.063 0 .125.004.188.006l2.861-4.142V8.91c0-2.495 2.028-4.524 4.524-4.524 2.494 0 4.524 2.031 4.524 4.527s-2.03 4.525-4.524 4.525h-.105l-4.076 2.911c0 .052.004.105.004.159 0 1.875-1.515 3.396-3.39 3.396-1.635 0-3.016-1.173-3.331-2.727L.436 15.27C1.862 20.307 6.486 24 11.979 24c6.627 0 11.999-5.373 11.999-12S18.605 0 11.979 0zM7.54 18.21l-1.473-.61c.262.543.714.999 1.314 1.25 1.297.539 2.793-.076 3.332-1.375.263-.63.264-1.319.005-1.949s-.75-1.121-1.377-1.383c-.624-.26-1.29-.249-1.878-.03l1.523.63c.956.4 1.409 1.5 1.009 2.455-.397.957-1.497 1.41-2.454 1.012H7.54zm11.415-9.303c0-1.662-1.353-3.015-3.015-3.015-1.665 0-3.015 1.353-3.015 3.015 0 1.665 1.35 3.015 3.015 3.015 1.663 0 3.015-1.35 3.015-3.015zm-5.273-.005c0-1.252 1.013-2.266 2.265-2.266 1.249 0 2.266 1.014 2.266 2.266 0 1.251-1.017 2.265-2.266 2.265-1.253 0-2.265-1.014-2.265-2.265z";
pub const GITHUB: &str = "M12 .297c-6.63 0-12 5.373-12 12 0 5.303 3.438 9.8 8.205 11.385.6.113.82-.258.82-.577 0-.285-.01-1.04-.015-2.04-3.338.724-4.042-1.61-4.042-1.61C4.422 18.07 3.633 17.7 3.633 17.7c-1.087-.744.084-.729.084-.729 1.205.084 1.838 1.236 1.838 1.236 1.07 1.835 2.809 1.305 3.495.998.108-.776.417-1.305.76-1.605-2.665-.3-5.466-1.332-5.466-5.93 0-1.31.465-2.38 1.235-3.22-.135-.303-.54-1.523.105-3.176 0 0 1.005-.322 3.3 1.23.96-.267 1.98-.399 3-.405 1.02.006 2.04.138 3 .405 2.28-1.552 3.285-1.23 3.285-1.23.645 1.653.24 2.873.12 3.176.765.84 1.23 1.91 1.23 3.22 0 4.61-2.805 5.625-5.475 5.92.42.36.81 1.096.81 2.22 0 1.606-.015 2.896-.015 3.286 0 .315.21.69.825.57C20.565 22.092 24 17.592 24 12.297c0-6.627-5.373-12-12-12";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_logos_are_readable_and_stay_inside_their_grid() {
        for path in [STEAM, GITHUB] {
            let steps = parse(path).expect("a readable path");
            assert!(steps.len() > 20);
            assert!(matches!(steps[0], Step::Move(..)));
            for step in steps {
                let points: Vec<f32> = match step {
                    Step::Move(x, y) | Step::Line(x, y) => vec![x, y],
                    Step::Curve(points) => points.to_vec(),
                    Step::Close => Vec::new(),
                };
                assert!(points.iter().all(|value| (-0.1..=24.2).contains(value)), "{points:?}");
            }
        }
    }

    #[test]
    fn short_number_forms_and_repeats_are_understood() {
        let steps = parse("M1.5.5l-1-.5 2 2h3V9z").unwrap();
        assert_eq!(
            steps,
            [
                Step::Move(1.5, 0.5),
                Step::Line(0.5, 0.0),
                Step::Line(2.5, 2.0),
                Step::Line(5.5, 2.0),
                Step::Line(5.5, 9.0),
                Step::Close,
            ]
        );
        assert_eq!(parse("M0 0c1 0 2 1 2 2s1 2 2 2").unwrap()[2], {
            Step::Curve([2.0, 3.0, 3.0, 4.0, 4.0, 4.0])
        });
        assert!(parse("M0 0a1 1 0 0 0 2 2").is_none());
        assert!(parse("5 5").is_none());
    }
}
