//! The pages of the window.

pub mod library;
mod options;
pub mod settings;
pub mod taskbar;
pub mod widgets;
pub mod workshop;

use crate::area::Area;
use crate::paint::Font;
use crate::ui::Ui;

/// A card with a head, for a group of settings. `inside` gets the place for its content and says
/// how high it is. The result is where the next card can begin.
pub(crate) fn card(ui: &mut Ui, area: &mut Area, head: &str, about: &str, high: f32, inside: impl FnOnce(&mut Ui, Area)) {
    let c = *ui.colours;
    let top = if about.is_empty() { 44.0 } else { 62.0 };
    let place = area.cut_top(high + top + 14.0);
    area.cut_top(14.0);
    ui.paint.fill(&place, 10.0, c.card);
    ui.paint.frame(&place, 10.0, 1.0, c.line);
    let mut inner = place.within(18.0, 0.0);
    inner.cut_top(12.0);
    ui.text(head, Font::HEAD, &inner.cut_top(24.0), c.text);
    if !about.is_empty() {
        ui.text(about, Font::SMALL, &inner.cut_top(18.0), c.dim);
    }
    inner.cut_top(8.0);
    inside(ui, inner.cut_top(high));
}

pub(crate) const ROW: f32 = 46.0;

/// A line with a name on the left; the result is the place for the control on the right.
pub(crate) fn row(ui: &mut Ui, area: &mut Area, name: &str, about: &str, wide: f32) -> Area {
    let c = *ui.colours;
    let mut line = area.cut_top(ROW);
    let control = line.cut_right(wide);
    line.cut_right(12.0);
    if about.is_empty() {
        ui.text(name, Font::TEXT, &line, c.text);
    } else {
        line.cut_top(4.0);
        ui.text(name, Font::TEXT, &line.cut_top(20.0), c.text);
        ui.text(about, Font::SMALL, &line.cut_top(17.0), c.dim);
    }
    control.middle(control.w, 32.0)
}
