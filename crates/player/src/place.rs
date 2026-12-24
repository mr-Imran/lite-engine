//! Which part of a picture goes where.

use lite_core::settings::Fit;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Part {
    pub(crate) left: i32,
    pub(crate) top: i32,
    pub(crate) right: i32,
    pub(crate) bottom: i32,
}

/// `size` in the middle of `within`.
fn middle(size: (f64, f64), within: (f64, f64)) -> Part {
    let (left, top) = ((within.0 - size.0) / 2.0, (within.1 - size.1) / 2.0);
    let whole = |value: f64| value.round() as i32;
    Part { left: whole(left), top: whole(top), right: whole(left + size.0), bottom: whole(top + size.1) }
}

/// A screen that shows only a part of what is spread over several: `whole` is the size of all of them,
/// and `at` is where this one begins.
pub(crate) fn part(seen: Part, shown: Part, at: (i32, i32), screen: (u32, u32)) -> Option<(Part, Part)> {
    /// The same for both directions: from the picture, on all screens, and this screen.
    fn cut(seen: (i32, i32), shown: (i32, i32), screen: (i32, i32)) -> Option<((i32, i32), (i32, i32))> {
        let (from, to) = (shown.0.max(screen.0), shown.1.min(screen.1));
        let scale = f64::from(seen.1 - seen.0) / f64::from(shown.1 - shown.0);
        let back = |value: i32| seen.0 + (f64::from(value - shown.0) * scale).round() as i32;
        let picture = (back(from), back(to));
        (from < to && picture.0 < picture.1).then_some((picture, (from - screen.0, to - screen.0)))
    }
    let end = (at.0 + screen.0 as i32, at.1 + screen.1 as i32);
    let across = cut((seen.left, seen.right), (shown.left, shown.right), (at.0, end.0))?;
    let down = cut((seen.top, seen.bottom), (shown.top, shown.bottom), (at.1, end.1))?;
    let part = |across: (i32, i32), down: (i32, i32)| Part { left: across.0, top: down.0, right: across.1, bottom: down.1 };
    Some((part(across.0, down.0), part(across.1, down.1)))
}

/// The part of the picture that is seen, and where on the screen it is.
pub(crate) fn place(fit: Fit, picture: (u32, u32), screen: (u32, u32)) -> (Part, Part) {
    let real = |size: (u32, u32)| (f64::from(size.0.max(1)), f64::from(size.1.max(1)));
    let (picture, screen) = (real(picture), real(screen));
    let across = (screen.0 / picture.0, screen.1 / picture.1);
    let scale = match fit {
        Fit::Stretch => return (middle(picture, picture), middle(screen, screen)),
        Fit::Fill => across.0.max(across.1),
        Fit::Whole => across.0.min(across.1),
        Fit::Middle => 1.0,
    };
    let shown = ((picture.0 * scale).min(screen.0), (picture.1 * scale).min(screen.1));
    (middle((shown.0 / scale, shown.1 / scale), picture), middle(shown, screen))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(left: i32, top: i32, right: i32, bottom: i32) -> Part {
        Part { left, top, right, bottom }
    }

    #[test]
    fn filling_cuts_what_does_not_fit() {
        assert_eq!(place(Fit::Fill, (1920, 1080), (1920, 1080)), (part(0, 0, 1920, 1080), part(0, 0, 1920, 1080)));
        assert_eq!(place(Fit::Fill, (3840, 1080), (1920, 1080)), (part(960, 0, 2880, 1080), part(0, 0, 1920, 1080)));
        assert_eq!(place(Fit::Fill, (1000, 2000), (2000, 1000)), (part(0, 750, 1000, 1250), part(0, 0, 2000, 1000)));
    }

    #[test]
    fn the_whole_picture_leaves_bars() {
        assert_eq!(place(Fit::Whole, (1000, 1000), (1920, 1080)), (part(0, 0, 1000, 1000), part(420, 0, 1500, 1080)));
    }

    #[test]
    fn in_the_middle_it_keeps_its_size() {
        assert_eq!(place(Fit::Middle, (800, 600), (1920, 1080)), (part(0, 0, 800, 600), part(560, 240, 1360, 840)));
        assert_eq!(place(Fit::Middle, (4000, 600), (2000, 1000)), (part(1000, 0, 3000, 600), part(0, 200, 2000, 800)));
    }

    #[test]
    fn several_screens_show_one_picture_together() {
        // Two screens side by side, the right one is smaller and lower.
        let (seen, shown) = place(Fit::Stretch, (3200, 1080), (3200, 1080));
        assert_eq!(super::part(seen, shown, (0, 0), (1920, 1080)), Some((part(0, 0, 1920, 1080), part(0, 0, 1920, 1080))));
        assert_eq!(super::part(seen, shown, (1920, 60), (1280, 1020)), Some((part(1920, 60, 3200, 1080), part(0, 0, 1280, 1020))));
        // Half as large as the screens, and with bars left and right that one screen has for itself.
        let (seen, shown) = place(Fit::Whole, (500, 500), (3000, 1000));
        assert_eq!(super::part(seen, shown, (1000, 0), (1000, 1000)), Some((part(0, 0, 500, 500), part(0, 0, 1000, 1000))));
        assert_eq!(super::part(seen, shown, (0, 0), (1000, 1000)), None);
    }

    #[test]
    fn stretching_uses_everything() {
        assert_eq!(place(Fit::Stretch, (10, 500), (1920, 1080)), (part(0, 0, 10, 500), part(0, 0, 1920, 1080)));
    }
}
