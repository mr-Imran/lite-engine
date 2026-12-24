//! The logo: a screen with a hill, and a moon that is also a play button's circle.

use crate::area::Area;
use crate::colours::Colour;
use crate::ui::Ui;

const HILL: &str = "M3 17C6 12.5 8.6 11 11 13.2C13 15 14.6 14.8 16.2 12.6C17.8 10.4 19.6 10.6 21 12.6L21 17C21 18.7 19.7 20 18 20L6 20C4.3 20 3 18.7 3 17Z";
const PLAY: &str = "M10.2 5.7C10.2 5 10.9 4.6 11.5 4.95L15.4 7.3C16 7.65 16 8.45 15.4 8.8L11.5 11.15C10.9 11.5 10.2 11.1 10.2 10.4Z";

/// The colours are always the same, whatever the theme is.
pub fn draw(ui: &mut Ui, area: &Area) {
    let part = |x: f32, y: f32, w: f32, h: f32| {
        let one = area.w / 24.0;
        Area::new(area.x + x * one, area.y + y * one, w * one, h * one)
    };
    ui.paint.fill(&part(1.0, 1.0, 22.0, 22.0), area.w * 0.25, Colour::hex(0x15_2A_5C));
    ui.paint.shape(HILL, 24.0, area, Colour::hex(0x3D_8B_FF));
    ui.paint.shape(PLAY, 24.0, area, Colour::hex(0xFF_D1_66));
}
