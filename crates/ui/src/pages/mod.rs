//! The pages of the window.

pub mod library;
mod options;
pub mod settings;
pub mod taskbar;
pub mod widgets;
pub mod workshop;

use crate::area::Area;
use crate::colours::Colour;
use crate::paint::Font;
use crate::ui::{Cursor, Id, Role, Ui};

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

/// A round dot in a colour that can be chosen. One without a colour of its own has a sign that says
/// what it follows.
pub(crate) fn dot(ui: &mut Ui, own: Id, line: &mut Area, name: &str, colour: Option<[u8; 3]>, sign: &str, chosen: bool) -> bool {
    let c = *ui.colours;
    let dot = line.cut_left(24.0).middle(22.0, 22.0);
    line.cut_left(8.0);
    let touch = ui.touch(own, &dot, Role::Choice, name, if chosen { "chosen" } else { "" });
    ui.paint.fill(&dot, 11.0, colour.map_or(c.field, |[r, g, b]| Colour([r, g, b, 255].map(|part| f32::from(part) / 255.0))));
    // White is one of them, and so is the colour of the page.
    ui.paint.frame(&dot, 11.0, 1.0, c.line);
    if !sign.is_empty() {
        ui.text(sign, Font::ICON.sized(11.0), &dot, c.text);
    }
    let on = ui.moving(own, 0, if chosen { 1.0 } else { f32::from(u8::from(touch.hover || touch.focus)) * 0.4 });
    ui.paint.frame(&dot.inside(-3.0), 14.0, 2.0, c.text.at(on));
    ui.tip(own, &dot, &touch, name);
    if touch.hover {
        ui.cursor = Cursor::Hand;
    }
    touch.clicked
}
