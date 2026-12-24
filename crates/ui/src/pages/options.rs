//! What a wallpaper made with Wallpaper Engine lets the user change about it.

use crate::area::Area;
use crate::colours::Colour;
use crate::paint::Font;
use crate::ui::{id, Cursor, Role, Ui};
use crate::window::clipboard;
use lite_core::library::Item;
use lite_scenes::project::{display, format_color, parse_color, read, Project, Property, PropertyKind};
use serde_json::Value;

#[derive(Default)]
pub struct Options {
    /// Read once for the item that is chosen.
    project: Option<(String, Result<Project, String>)>,
    /// The colour that is being mixed.
    mixing: Option<String>,
}

/// Hue in degrees, saturation and brightness from 0 to 1.
fn to_hsv([r, g, b]: [f32; 3]) -> [f32; 3] {
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let range = most - least;
    let hue = match () {
        () if range <= 0.0 => 0.0,
        () if most == r => 60.0 * ((g - b) / range).rem_euclid(6.0),
        () if most == g => 60.0 * ((b - r) / range + 2.0),
        () => 60.0 * ((r - g) / range + 4.0),
    };
    [hue, if most > 0.0 { range / most } else { 0.0 }, most]
}

fn from_hsv([hue, saturation, bright]: [f32; 3]) -> [f32; 3] {
    [5.0, 3.0, 1.0].map(|n: f32| {
        let k = (n + hue / 60.0).rem_euclid(6.0);
        bright - bright * saturation * k.min(4.0 - k).clamp(0.0, 1.0)
    })
}

impl Options {
    /// Draws them and changes `item`. `true` if something was changed.
    pub fn draw(&mut self, ui: &mut Ui, place: &mut Area, item: &mut Item) -> bool {
        if self.project.as_ref().is_none_or(|(known, _)| *known != item.id) {
            (self.project, self.mixing) = (Some((item.id.clone(), read(&item.file))), None);
        }
        let c = *ui.colours;
        let Some((_, project)) = &self.project else {
            return false;
        };
        let project = match project {
            Ok(project) => project,
            Err(why) => {
                ui.words(why, Font::SMALL, place, c.bad);
                place.cut_top(12.0);
                return false;
            }
        };
        let values = project.values(&item.values);
        let shown = project.visible(&values);
        if shown.is_empty() {
            return false;
        }
        ui.paint.fill(&place.cut_top(1.0), 0.0, c.line);
        place.cut_top(10.0);
        let mut head = place.cut_top(26.0);
        if !item.values.is_empty() && ui.button(id("options reset"), &head.cut_right(70.0), "", "Reset", crate::ui::Kind::Quiet, true) {
            item.values.clear();
            return true;
        }
        ui.text("This wallpaper", Font::STRONG, &head, c.text);
        let mut change = None;
        for property in shown {
            let value = values.get(&property.key);
            if let Some(value) = one(ui, place, property, value, &mut self.mixing) {
                change = Some((property, value));
            }
        }
        place.cut_top(14.0);
        let Some((property, value)) = change else {
            return false;
        };
        // Only what differs is kept, so that an update of the wallpaper can bring better defaults.
        if value == property.default {
            item.values.remove(&property.key);
        } else {
            item.values.insert(property.key.clone(), value);
        }
        true
    }
}

fn one(ui: &mut Ui, place: &mut Area, property: &Property, value: Option<&Value>, mixing: &mut Option<String>) -> Option<Value> {
    let c = *ui.colours;
    let own = id("option").of(&property.key);
    let name = property.label.as_str();
    if property.kind == PropertyKind::Label {
        place.cut_top(6.0);
        ui.words(name, Font::SMALL, place, c.dim);
        place.cut_top(4.0);
        return None;
    }
    let value = value?;
    let mut line = place.cut_top(36.0);
    let wide = if property.kind == PropertyKind::Bool { 46.0 } else { line.w * 0.56 };
    let control = line.cut_right(wide).middle(wide, 28.0);
    line.cut_right(8.0);
    ui.text(name, Font::TEXT.sized(13.0), &line, c.dim);
    if ui.paint.measure(name, &Font::TEXT.sized(13.0), 1e4).0 > line.w {
        let hover = ui.touch(own.of("name"), &line, Role::Item, name, "");
        ui.tip(own.of("name"), &line, &hover, name);
    }
    match &property.kind {
        PropertyKind::Bool => {
            let mut on = value.as_bool() == Some(true);
            ui.switch(own, &control, name, &mut on).then(|| Value::from(on))
        }
        PropertyKind::Slider { min, max, step } => {
            let now = value.as_f64().unwrap_or(*min);
            let mut pulled = now as f32;
            let says = if step.fract() == 0.0 { format!("{now:.0}") } else { format!("{now:.2}") };
            let changed = ui.slider(own, &control, name, &mut pulled, (*min as f32, *max as f32), *step as f32, &says);
            // The way through f32 leaves digits behind that nobody wanted.
            changed.then(|| (f64::from(pulled) * 1000.0).round() / 1000.0).map(lite_scenes::project::from_number)
        }
        PropertyKind::Combo(options) => {
            let names: Vec<&str> = options.iter().map(|(name, _)| name.as_str()).collect();
            let at = options.iter().position(|(_, option)| display(option) == display(value)).unwrap_or(0);
            ui.choice(own, &control, name, &names, at).map(|chosen| options[chosen].1.clone())
        }
        PropertyKind::Text => {
            let mut text = value.as_str().unwrap_or("").to_owned();
            ui.field(own, &control, "", name, &mut text, &clipboard()).then(|| Value::from(text))
        }
        PropertyKind::Color => {
            let colour = value.as_str().and_then(parse_color).unwrap_or_default();
            let open = mixing.as_deref() == Some(property.key.as_str());
            let swatch = Area::new(control.right() - 46.0, control.y + 2.0, 46.0, 24.0);
            let touch = ui.touch(own, &swatch, Role::Button, name, value.as_str().unwrap_or(""));
            ui.paint.fill(&swatch, 6.0, Colour([colour[0], colour[1], colour[2], 1.0]));
            ui.paint.frame(&swatch, 6.0, if open || touch.focus { 2.0 } else { 1.0 }, if open || touch.focus { c.accent } else { c.line });
            if touch.hover {
                ui.cursor = Cursor::Hand;
            }
            if touch.clicked {
                *mixing = (!open).then(|| property.key.clone());
            }
            if !open {
                return None;
            }
            let mut mixed = to_hsv(colour);
            let mut changed = false;
            for (index, (name, most, unit)) in [("Hue", 360.0, "°"), ("Depth", 1.0, " %"), ("Light", 1.0, " %")].into_iter().enumerate() {
                let mut line = place.cut_top(30.0);
                ui.text(name, Font::SMALL, &line.cut_left(60.0), c.dim);
                let shown = if most > 1.0 { mixed[index] } else { mixed[index] * 100.0 };
                let says = format!("{shown:.0}{unit}");
                changed |= ui.slider(own.of(name), &line.middle(line.w, 24.0), name, &mut mixed[index], (0.0, most), most / 100.0, &says);
            }
            changed.then(|| Value::from(format_color(from_hsv(mixed))))
        }
        PropertyKind::Label => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_survive_the_mixer() {
        for colour in [[0.0, 0.0, 0.0], [1.0, 1.0, 1.0], [1.0, 0.5, 0.0], [0.2, 0.4, 1.0], [0.3, 0.9, 0.1], [0.9, 0.1, 0.7]] {
            let back = from_hsv(to_hsv(colour));
            assert!(colour.iter().zip(back).all(|(one, other)| (one - other).abs() < 0.001), "{colour:?} became {back:?}");
        }
    }
}
