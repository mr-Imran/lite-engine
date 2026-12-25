//! The toolkit. There are no objects for buttons and lists: the window is described anew for every
//! frame, and each control says at once whether it was used. What has to last between two frames,
//! such as how far something is scrolled, is in [`Memory`].

use crate::area::Area;
use crate::colours::{Colour, Colours};
use crate::paint::{Font, Paint, Side};
use lite_style::frames::Watch;
use lite_style::motion::{Spring, Timeline, Tween, HOVER};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Instant;

/// Tells controls apart. It has to be the same in every frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Id(u64);

pub fn id(what: impl Hash) -> Id {
    let mut hash = DefaultHasher::new();
    what.hash(&mut hash);
    // 0 is nobody.
    Id(hash.finish() | 1)
}

impl Id {
    pub fn of(self, what: impl Hash) -> Self {
        id((self.0, what))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Tab,
    Enter,
    Escape,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Back,
    Delete,
    /// With Ctrl held.
    Letter(char),
    Function(u8),
}

/// What has happened since the last frame.
#[derive(Clone, Debug, Default)]
pub struct Input {
    pub mouse: Option<(f32, f32)>,
    pub down: bool,
    pub pressed: bool,
    pub released: bool,
    pub right: bool,
    pub twice: bool,
    pub wheel: f32,
    pub keys: Vec<Key>,
    pub text: String,
    pub shift: bool,
    pub ctrl: bool,
}

/// What a control tells about the mouse and the keyboard.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Touch {
    pub hover: bool,
    pub held: bool,
    pub clicked: bool,
    pub twice: bool,
    /// Clicked with the other button.
    pub right: bool,
    /// It has the keyboard, and the user works with it.
    pub focus: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Button,
    Switch,
    Slider,
    Field,
    Choice,
    Tab,
    Item,
    Link,
}

/// A control as programs for blind people and tests see it.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub id: Id,
    pub area: Area,
    pub role: Role,
    pub name: String,
    pub value: String,
}

struct Popup {
    id: Id,
    below: Area,
    options: Vec<String>,
    chosen: usize,
}

#[derive(Default)]
struct Scrolled {
    way: Spring,
    to: f32,
    /// Where the bar was taken, if it is being pulled.
    pull: Option<f32>,
}

#[derive(Default)]
struct Edited {
    caret: usize,
    /// The other end of what is selected.
    from: usize,
    shift: f32,
}

#[derive(Default)]
pub struct Memory {
    active: Id,
    focus: Id,
    /// The keyboard was used last, so the focus is shown.
    keyboard: bool,
    /// The time of the window, and what is on its way in it.
    line: Timeline,
    fading: HashMap<(Id, u8), Tween>,
    going: HashMap<(Id, u8), Spring>,
    scrolled: HashMap<Id, Scrolled>,
    edited: HashMap<Id, Edited>,
    popup: Option<Popup>,
    answer: Option<(Id, usize)>,
    hovered: Option<(Id, Instant)>,
    order: Vec<Id>,
    before: Option<Instant>,
    /// How long it has been painting, in real seconds, and what that has cost.
    clock: f64,
    watch: Watch,
    toast: Option<(String, Instant, bool)>,
    /// Where is written, for the windows of input methods.
    pub caret: Option<(f32, f32)>,
    pub nodes: Vec<Node>,
}

impl Memory {
    pub fn focus(&mut self, id: Id) {
        self.focus = id;
    }

    /// A text field is being written in.
    pub fn writes(&self) -> bool {
        self.edited.contains_key(&self.focus)
    }

    pub fn popup_open(&self) -> bool {
        self.popup.is_some()
    }

    /// Shows a short message at the lower edge.
    pub fn toast(&mut self, text: impl Into<String>, bad: bool) {
        self.toast = Some((text.into(), Instant::now(), bad));
    }

    /// Goes back to the beginning.
    pub fn scroll_up(&mut self, id: Id) {
        self.scrolled.remove(&id);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The one thing most people want to do here.
    Main,
    Plain,
    /// Only seen when the mouse is on it.
    Quiet,
    Danger,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cursor {
    Arrow,
    Hand,
    Text,
}

pub struct Ui<'a> {
    pub paint: &'a mut Paint,
    pub colours: &'a Colours,
    pub memory: &'a mut Memory,
    pub input: &'a Input,
    /// Something is still moving, so there should be another frame at once.
    pub again: bool,
    /// Something was used; other parts of the window may look different now.
    pub used: bool,
    pub cursor: Cursor,
    /// Controls do not react, because something lies on top of them.
    pub blocked: bool,
    tip: Option<(Area, String)>,
    clips: Vec<Area>,
    now: Instant,
}

/// Where a text field gets and leaves its text besides the keyboard.
pub trait Clipboard {
    fn take(&self) -> Option<String>;
    fn put(&self, text: &str);
}

pub mod icon {
    //! Signs of the icon font of Windows 10 and 11.
    pub const SEARCH: &str = "\u{E721}";
    pub const ADD: &str = "\u{E710}";
    pub const FOLDER: &str = "\u{E8B7}";
    pub const STAR: &str = "\u{E734}";
    pub const STAR_FULL: &str = "\u{E735}";
    pub const SCREEN: &str = "\u{E7F4}";
    pub const PLAY: &str = "\u{E768}";
    pub const PAUSE: &str = "\u{E769}";
    pub const NEXT: &str = "\u{E893}";
    pub const BACK: &str = "\u{E892}";
    pub const SETTINGS: &str = "\u{E713}";
    pub const DOWN: &str = "\u{E70D}";
    pub const CHECK: &str = "\u{E73E}";
    pub const CLOSE: &str = "\u{E8BB}";
    pub const SMALLER: &str = "\u{E921}";
    pub const LARGER: &str = "\u{E922}";
    pub const NORMAL: &str = "\u{E923}";
    pub const DELETE: &str = "\u{E74D}";
    pub const OPEN: &str = "\u{E8A7}";
    pub const SOUND: &str = "\u{E767}";
    pub const SILENT: &str = "\u{E74F}";
    pub const WARNING: &str = "\u{E7BA}";
    pub const PICTURE: &str = "\u{E8B9}";
    pub const DOWNLOAD: &str = "\u{E896}";
    pub const SHUFFLE: &str = "\u{E8B1}";
    pub const WIDGET: &str = "\u{E71D}";
    pub const BAR: &str = "\u{E90E}";
    pub const REFRESH: &str = "\u{E72C}";
    pub const WORLD: &str = "\u{E774}";
    pub const INFO: &str = "\u{E946}";
    pub const LEFT: &str = "\u{E76B}";
    pub const RIGHT: &str = "\u{E76C}";
    pub const UP: &str = "\u{E70E}";
    pub const EDIT: &str = "\u{E70F}";
    pub const CLOCK: &str = "\u{E823}";
}

const CORNER: f32 = 6.0;

impl<'a> Ui<'a> {
    pub fn new(paint: &'a mut Paint, colours: &'a Colours, memory: &'a mut Memory, input: &'a Input) -> Self {
        let now = Instant::now();
        // After a pause nothing should jump.
        let seconds = memory.before.replace(now).map_or(0.0, |before| (now - before).as_secs_f64());
        memory.clock += seconds;
        let seconds = seconds.clamp(0.004, 0.034);
        memory.line.slow ^= input.keys.contains(&Key::Function(11));
        memory.watch.shown ^= input.keys.contains(&Key::Function(12));
        memory.line.moves = colours.system.moves;
        memory.line.frame(seconds);
        let mut again = false;
        let forward = !input.shift;
        if input.keys.contains(&Key::Tab) && !memory.order.is_empty() {
            let at = memory.order.iter().position(|id| *id == memory.focus);
            let count = memory.order.len();
            let next = match at {
                Some(at) if forward => (at + 1) % count,
                Some(at) => (at + count - 1) % count,
                None if forward => 0,
                None => count - 1,
            };
            (memory.focus, memory.keyboard, again) = (memory.order[next], true, true);
        }
        if input.pressed {
            memory.keyboard = false;
        }
        memory.order.clear();
        memory.nodes.clear();
        let blocked = memory.popup.is_some();
        let clips = vec![paint.area()];
        Self {
            paint,
            colours,
            memory,
            input,
            again,
            used: false,
            cursor: Cursor::Arrow,
            blocked,
            tip: None,
            clips,
            now,
        }
    }

    /// Fades to `to`: for how solid something is, and for colours.
    pub fn moving(&mut self, id: Id, what: u8, to: f32) -> f32 {
        let Memory { fading, line, .. } = &mut *self.memory;
        let fade = fading.entry((id, what)).or_insert(Tween::at(to));
        fade.go(to, HOVER, line);
        fade.get(line)
    }

    /// Is pulled to `to`: for what goes from one place to another.
    pub fn glide(&mut self, id: Id, what: u8, to: f32) -> f32 {
        let Memory { going, line, .. } = &mut *self.memory;
        let way = going.entry((id, what)).or_insert(Spring::at(to));
        way.go(to, line);
        way.get(0.1, line)
    }

    /// Is there at once, because the mouse has it. From here it goes on with [`Ui::glide`].
    pub fn hold(&mut self, id: Id, what: u8, at: f32) -> f32 {
        self.memory.going.entry((id, what)).or_default().jump(at);
        at
    }

    pub fn has(&self, key: Key) -> bool {
        !self.blocked && self.input.keys.contains(&key)
    }

    /// The part of an area that can be seen.
    fn seen(&self, area: &Area) -> Area {
        self.clips.last().map_or(*area, |clip| clip.both(area))
    }

    fn mouse_on(&self, area: &Area) -> bool {
        !self.blocked && self.input.mouse.is_some_and(|mouse| self.seen(area).has(mouse))
    }

    /// Mouse and keyboard for a control in this area.
    pub fn touch(&mut self, id: Id, area: &Area, role: Role, name: &str, value: &str) -> Touch {
        let seen = !self.seen(area).is_empty();
        if !self.blocked {
            self.memory.nodes.push(Node { id, area: self.seen(area), role, name: name.into(), value: value.into() });
            self.memory.order.push(id);
        }
        let hover = seen && self.mouse_on(area) && (self.memory.active == id || self.memory.active == Id::default());
        let mut touch = Touch { hover, focus: self.memory.focus == id && self.memory.keyboard, ..Touch::default() };
        if hover && self.input.pressed {
            (self.memory.active, self.memory.focus) = (id, id);
        }
        touch.held = self.memory.active == id && self.input.down;
        if self.memory.active == id && self.input.released {
            self.memory.active = Id::default();
            touch.clicked = hover;
        }
        touch.twice = hover && self.input.twice;
        touch.right = hover && self.input.right;
        if touch.focus && !self.blocked && role != Role::Field {
            touch.clicked |= self.input.keys.contains(&Key::Enter) || self.input.text == " ";
        }
        self.used |= touch.clicked || touch.right;
        touch
    }

    fn ring(&mut self, area: &Area, radius: f32, touch: &Touch) {
        if touch.focus {
            self.paint.frame(&area.inside(-3.0), radius + 3.0, 2.0, self.colours.accent_text);
        }
    }

    /// Explains a control when the mouse has been on it for a moment.
    pub fn tip(&mut self, id: Id, area: &Area, touch: &Touch, text: &str) {
        if !touch.hover {
            if self.memory.hovered.is_some_and(|(known, _)| known == id) {
                self.memory.hovered = None;
            }
            return;
        }
        let since = match self.memory.hovered {
            Some((known, since)) if known == id => since,
            _ => {
                self.memory.hovered = Some((id, self.now));
                self.now
            }
        };
        if self.now.duration_since(since).as_millis() > 450 {
            self.tip = Some((*area, text.into()));
        } else {
            self.again = true;
        }
    }

    pub fn text(&mut self, text: &str, font: Font, area: &Area, colour: Colour) {
        if !self.seen(area).is_empty() {
            self.paint.text(text, &font, area, colour);
        }
    }

    /// Text of any length from the top of `area`; what it needs is cut off there.
    pub fn words(&mut self, text: &str, font: Font, area: &mut Area, colour: Colour) {
        let font = if font.lines == 1 { font.lines(0) } else { font };
        let high = self.paint.measure(text, &font, area.w).1.ceil();
        let place = area.cut_top(high);
        self.text(text, font, &place, colour);
    }

    fn look(&self, kind: Kind) -> (Colour, Colour) {
        let c = self.colours;
        match kind {
            Kind::Main => (c.accent, c.on_accent),
            Kind::Plain => (c.field, c.text),
            Kind::Quiet => (c.field.at(0.0), c.text),
            Kind::Danger => (c.bad.at(0.14), c.bad),
        }
    }

    /// A button with a sign, a text, or both. Buttons that do not work now are only shown.
    pub fn button(&mut self, id: Id, area: &Area, sign: &str, text: &str, kind: Kind, works: bool) -> bool {
        self.button_named(id, area, sign, text, text, kind, works)
    }

    /// Only a sign; `name` explains it.
    pub fn sign(&mut self, id: Id, area: &Area, sign: &str, name: &str, kind: Kind) -> bool {
        self.button_named(id, area, sign, "", name, kind, true)
    }

    #[allow(clippy::too_many_arguments)]
    fn button_named(&mut self, id: Id, area: &Area, sign: &str, text: &str, name: &str, kind: Kind, works: bool) -> bool {
        let touch = if works { self.touch(id, area, Role::Button, name, "") } else { Touch::default() };
        let (back, front) = self.look(kind);
        let hover = self.moving(id, 0, if touch.hover { 1.0 } else { 0.0 });
        let towards = if kind == Kind::Main { self.colours.on_accent } else { self.colours.text };
        let quiet = if kind == Kind::Quiet { self.colours.field.at(hover) } else { back.mix(towards.at(back.0[3]), 0.09 * hover) };
        let pushed = if touch.held { quiet.mix(self.colours.back, 0.25) } else { quiet };
        let solid = if works { 1.0 } else { 0.45 };
        self.paint.fill(area, CORNER, pushed.at(solid));
        self.ring(area, CORNER, &touch);
        let front = front.at(solid);
        if touch.hover {
            self.cursor = Cursor::Hand;
        }
        if text.is_empty() {
            self.text(sign, Font::ICON, area, front);
            self.tip(id, area, &touch, name);
        } else if sign.is_empty() {
            self.text(text, Font::STRONG.side(Side::Middle), &area.within(6.0, 0.0), front);
        } else {
            let wide = self.paint.measure(text, &Font::STRONG, 1e4).0;
            let mut both = area.middle((wide + 26.0).min(area.w - 12.0), area.h);
            self.text(sign, Font::ICON, &both.cut_left(18.0), front);
            both.cut_left(8.0);
            self.text(text, Font::STRONG, &both, front);
        }
        touch.clicked
    }

    /// How wide a button has to be for its text.
    pub fn wide(&mut self, sign: &str, text: &str) -> f32 {
        self.paint.measure(text, &Font::STRONG, 1e4).0 + if sign.is_empty() { 28.0 } else { 54.0 }
    }

    pub fn switch(&mut self, id: Id, area: &Area, name: &str, on: &mut bool) -> bool {
        let place = Area::new(area.right() - 42.0, area.y + (area.h - 22.0) / 2.0, 42.0, 22.0);
        let touch = self.touch(id, &place, Role::Switch, name, if *on { "on" } else { "off" });
        if touch.clicked {
            *on = !*on;
        }
        let at = self.glide(id, 0, if *on { 20.0 } else { 0.0 }) / 20.0;
        let c = *self.colours;
        self.paint.fill(&place, 11.0, c.field.mix(c.text, 0.12).mix(c.accent, at));
        self.ring(&place, 11.0, &touch);
        let size = if touch.held { 17.0 } else { 14.0 + 1.0 * self.moving(id, 1, f32::from(u8::from(touch.hover))) };
        let knob = Area::new(place.x + 11.0 + at * 20.0 - size / 2.0, place.y + 11.0 - size / 2.0, size, size);
        self.paint.fill(&knob, size / 2.0, c.dim.mix(c.on_accent, at));
        if touch.hover {
            self.cursor = Cursor::Hand;
        }
        touch.clicked
    }

    /// Pulls a value from one end of the range to the other. True while it changes.
    #[allow(clippy::too_many_arguments)]
    pub fn slider(&mut self, id: Id, area: &Area, name: &str, value: &mut f32, range: (f32, f32), step: f32, says: &str) -> bool {
        let touch = self.touch(id, area, Role::Slider, name, says);
        let mut line = *area;
        let label = line.cut_right(56.0);
        let track = line.within(9.0, (line.h - 4.0) / 2.0);
        let before = *value;
        if touch.held {
            if let Some(mouse) = self.input.mouse {
                *value = range.0 + ((mouse.0 - track.x) / track.w.max(1.0)).clamp(0.0, 1.0) * (range.1 - range.0);
            }
        }
        if touch.focus && !self.blocked {
            for key in &self.input.keys {
                match key {
                    Key::Left | Key::Down => *value -= step,
                    Key::Right | Key::Up => *value += step,
                    Key::Home => *value = range.0,
                    Key::End => *value = range.1,
                    _ => {}
                }
            }
        }
        *value = ((*value / step).round() * step).clamp(range.0, range.1);
        let part = (*value - range.0) / (range.1 - range.0);
        let c = *self.colours;
        self.paint.fill(&track, 2.0, c.field.mix(c.text, 0.14));
        self.paint.fill(&Area { w: track.w * part, ..track }, 2.0, c.accent);
        let size = 14.0 + 4.0 * self.moving(id, 0, f32::from(u8::from(touch.hover || touch.held)));
        let knob = Area::new(track.x + track.w * part - size / 2.0, track.y + 2.0 - size / 2.0, size, size);
        self.paint.fill(&knob.inside(-1.0), size, c.line);
        self.paint.fill(&knob, size, if c.light { c.accent } else { c.text });
        self.ring(&knob, size / 2.0, &touch);
        self.text(says, Font::SMALL.side(Side::End), &label, c.dim);
        if touch.hover || touch.held {
            self.cursor = Cursor::Hand;
        }
        let changed = *value != before;
        self.used |= changed;
        changed
    }

    /// A few choices next to each other.
    pub fn tabs(&mut self, id: Id, area: &Area, options: &[&str], chosen: usize) -> Option<usize> {
        let c = *self.colours;
        self.paint.fill(area, CORNER + 2.0, c.field);
        let places: Vec<Area> = area.inside(3.0).columns(options.len(), 2.0).collect();
        let x = self.glide(id, 0, places.get(chosen).map_or(0.0, |place| place.x - area.x));
        if let Some(place) = places.get(chosen) {
            self.paint.fill(&Area { x: area.x + x, ..*place }, CORNER, if c.light { c.card } else { c.field.mix(c.text, 0.16) });
        }
        let mut answer = None;
        for (index, (option, place)) in options.iter().zip(&places).enumerate() {
            let own = id.of(index);
            let touch = self.touch(own, place, Role::Choice, option, if index == chosen { "chosen" } else { "" });
            let font = if index == chosen { Font::STRONG } else { Font::TEXT };
            let bright = self.moving(own, 0, f32::from(u8::from(touch.hover || index == chosen)));
            self.text(option, font.sized(13.0).side(Side::Middle), place, c.dim.mix(c.text, bright));
            self.ring(place, CORNER, &touch);
            if touch.hover {
                self.cursor = Cursor::Hand;
            }
            if touch.clicked && index != chosen {
                answer = Some(index);
            }
        }
        answer
    }

    /// One of many choices, in a list that opens.
    pub fn choice(&mut self, id: Id, area: &Area, name: &str, options: &[&str], chosen: usize) -> Option<usize> {
        let says = options.get(chosen).copied().unwrap_or("");
        let touch = self.touch(id, area, Role::Choice, name, says);
        let c = *self.colours;
        let hover = self.moving(id, 0, f32::from(u8::from(touch.hover)));
        self.paint.fill(area, CORNER, c.field.mix(c.text, 0.07 * hover));
        self.ring(area, CORNER, &touch);
        let mut inner = area.within(12.0, 0.0);
        self.text(icon::DOWN, Font::ICON.sized(10.0), &inner.cut_right(14.0), c.dim);
        self.text(says, Font::TEXT, &inner, c.text);
        if touch.hover {
            self.cursor = Cursor::Hand;
        }
        if touch.clicked {
            let options = options.iter().map(|option| (*option).to_owned()).collect();
            self.memory.popup = Some(Popup { id, below: *area, options, chosen });
            self.memory.fading.insert((id, 9), Tween::at(0.0));
        }
        self.memory.answer.take_if(|(whose, _)| *whose == id).map(|(_, index)| index)
    }

    /// A menu at the mouse or below a button. The answer comes in a later frame from [`Ui::answer`].
    pub fn open_menu(&mut self, id: Id, below: Area, options: &[&str]) {
        let options = options.iter().map(|option| (*option).to_owned()).collect();
        self.memory.popup = Some(Popup { id, below, options, chosen: usize::MAX });
        self.memory.fading.insert((id, 9), Tween::at(0.0));
        self.used = true;
    }

    pub fn answer(&mut self, id: Id) -> Option<usize> {
        self.memory.answer.take_if(|(whose, _)| *whose == id).map(|(_, index)| index)
    }

    /// Shows what `inside` draws in a part of the window that can be scrolled. `inside` gets the
    /// place for its content, moved by what is scrolled, and says how high the content is.
    pub fn scroll(&mut self, id: Id, area: &Area, inside: impl FnOnce(&mut Self, Area) -> f32) {
        let on = self.mouse_on(area);
        let Memory { scrolled, line, .. } = &mut *self.memory;
        let was = scrolled.entry(id).or_default();
        let (at, pull) = (was.way.get(0.5, line), was.pull);
        let shown = self.seen(area);
        self.paint.clip(&shown);
        self.clips.push(shown);
        let high = inside(self, Area { y: area.y - self.paint.pixel(at), h: 1e6, ..*area });
        self.clips.pop();

        let most = (high - area.h).max(0.0);
        let bar = Area::new(area.right() - 10.0, area.y + 2.0, 8.0, area.h - 4.0);
        let size = (area.h / high.max(1.0) * bar.h).clamp(28.0, bar.h);
        // What was drawn inside may have sent it back to the top, and then nothing is known about it.
        let mut to = self.memory.scrolled.get(&id).map_or(0.0, |was| was.to);
        let mut pulled = pull;
        if most > 0.0 {
            if on {
                to -= self.input.wheel * 100.0;
            }
            if on && !self.memory.writes() {
                for key in &self.input.keys {
                    match key {
                        Key::PageDown => to += area.h * 0.9,
                        Key::PageUp => to -= area.h * 0.9,
                        Key::Home => to = 0.0,
                        Key::End => to = most,
                        _ => {}
                    }
                }
            }
            let knob = Area { y: bar.y + (bar.h - size) * (at / most).min(1.0), h: size, ..bar };
            let mouse = self.input.mouse.unwrap_or_default();
            let hover = self.mouse_on(&bar);
            if hover && self.input.pressed {
                pulled = Some(if knob.has(mouse) { mouse.1 - knob.y } else { size / 2.0 });
                self.memory.active = id;
            }
            if let Some(from) = pulled {
                to = (mouse.1 - from - bar.y) / (bar.h - size).max(1.0) * most;
            }
            let wide = 3.0 + 3.0 * self.moving(id, 0, f32::from(u8::from(hover || pulled.is_some())));
            let solid = self.moving(id, 1, if on || pulled.is_some() { 0.45 } else { 0.0 });
            self.paint.fill(&Area { x: knob.right() - wide, w: wide, ..knob }, wide / 2.0, self.colours.dim.at(solid));
        }
        if self.input.released && pulled.take().is_some() {
            self.memory.active = Id::default();
        }
        self.paint.unclip();
        to = to.clamp(0.0, most);
        let Memory { scrolled, line, .. } = &mut *self.memory;
        let was = scrolled.entry(id).or_default();
        if pulled.is_some() {
            was.way.jump(to);
        } else {
            was.way.go(to, line);
        }
        self.again |= was.way.aim() != at;
        (was.to, was.pull) = (to, pulled);
    }

    /// Scrolls so that a place inside of the content can be seen.
    pub fn scroll_to(&mut self, id: Id, from: f32, to: f32, high: f32) {
        let scrolled = self.memory.scrolled.entry(id).or_default();
        let target = scrolled.to.min(from).max(to - high);
        if target != scrolled.to {
            scrolled.to = target;
            self.again = true;
        }
    }

    /// One line of text to write in. True when it has changed.
    pub fn field(&mut self, id: Id, area: &Area, sign: &str, hint: &str, text: &mut String, clipboard: &dyn Clipboard) -> bool {
        let touch = self.touch(id, area, Role::Field, hint, text);
        let c = *self.colours;
        let own = self.memory.focus == id;
        self.paint.fill(area, CORNER, if own { c.card } else { c.field });
        let line = self.moving(id, 0, f32::from(u8::from(own)));
        self.paint.frame(area, CORNER, 1.0 + line * 0.5, c.line.mix(c.accent, line));
        if touch.hover {
            self.cursor = Cursor::Text;
        }
        let mut inner = area.within(10.0, 0.0);
        if !sign.is_empty() {
            self.text(sign, Font::ICON.sized(14.0), &inner.cut_left(16.0), c.dim);
            inner.cut_left(8.0);
        }
        if !own {
            self.memory.edited.remove(&id);
            let (words, colour) = if text.is_empty() { (hint, c.dim) } else { (text.as_str(), c.text) };
            self.text(words, Font::TEXT, &inner, colour);
            return false;
        }
        let mut letters: Vec<char> = text.chars().collect();
        let mut edited = self.memory.edited.remove(&id).unwrap_or(Edited { caret: letters.len(), from: 0, shift: 0.0 });
        edited.caret = edited.caret.min(letters.len());
        edited.from = edited.from.min(letters.len());
        let mut changed = false;
        if !self.blocked {
            if let Some(mouse) = self.input.mouse.filter(|_| touch.held) {
                let at = self.paint.letter_at(text, &Font::TEXT, mouse.0 - inner.x + edited.shift);
                edited.caret = letters_in(text, at);
                if self.input.pressed && !self.input.shift {
                    edited.from = edited.caret;
                }
            }
            if touch.twice {
                (edited.from, edited.caret) = (0, letters.len());
            }
            changed = write(&mut letters, &mut edited, self.input, clipboard);
            if self.input.keys.contains(&Key::Escape) {
                self.memory.focus = Id::default();
            }
        }
        if changed {
            *text = letters.iter().collect();
            self.used = true;
        }
        let place = |ui: &mut Self, count: usize| {
            let before: usize = letters[..count].iter().map(|letter| letter.len_utf16()).sum();
            ui.paint.place_of(text, &Font::TEXT, before)
        };
        let (caret, from) = (place(self, edited.caret), place(self, edited.from));
        edited.shift = edited.shift.min(caret).max(caret - inner.w + 2.0).max(0.0);
        self.paint.clip(&self.seen(&inner));
        let marked = Area::new(inner.x - edited.shift + caret.min(from), inner.y + 6.0, (caret - from).abs(), inner.h - 12.0);
        self.paint.fill(&marked, 2.0, c.accent.at(0.3));
        if text.is_empty() {
            self.text(hint, Font::TEXT, &inner, c.dim);
        } else {
            let all = Area { x: inner.x - edited.shift, w: 1e5, ..inner };
            self.paint.text(text, &Font::TEXT, &all, c.text);
        }
        let stands = Area::new(self.paint.pixel(inner.x - edited.shift + caret), inner.y + 7.0, 1.0, inner.h - 14.0);
        self.paint.fill(&stands, 0.0, c.text);
        self.memory.caret = Some((stands.x, stands.bottom()));
        self.paint.unclip();
        self.memory.edited.insert(id, edited);
        changed
    }

    /// Everything that lies on top. Has to be called last.
    pub fn finish(&mut self) {
        self.blocked = false;
        self.popup();
        self.again |= self.memory.line.running() > 0;
        if let Some((area, text)) = self.tip.take().filter(|_| self.memory.popup.is_none()) {
            let all = self.paint.area();
            let font = Font::SMALL.lines(4);
            let (w, h) = self.paint.measure(&text, &font, 280.0);
            let x = (area.x + area.w / 2.0 - w / 2.0 - 9.0).clamp(6.0, (all.w - w - 24.0).max(6.0));
            let below = area.bottom() + 6.0;
            let y = if below + h + 12.0 > all.h { area.y - h - 18.0 } else { below };
            let place = Area::new(x, y, w + 18.0, h + 10.0);
            self.paint.shadow(&place, 5.0, 0.7);
            self.paint.fill(&place, 5.0, self.colours.card);
            self.paint.frame(&place, 5.0, 1.0, self.colours.line);
            self.paint.text(&text, &font, &place.within(9.0, 4.0), self.colours.text);
        }
        if let Some((text, since, bad)) = &self.memory.toast {
            let (text, bad, age) = (text.clone(), *bad, self.now.duration_since(*since).as_secs_f32());
            let long = 2.5 + text.len() as f32 * 0.05;
            if age > long {
                self.memory.toast = None;
            } else {
                let solid = (age / 0.15).min((long - age) / 0.3).clamp(0.0, 1.0);
                let all = self.paint.area();
                let font = Font::TEXT.lines(3);
                let (w, h) = self.paint.measure(&text, &font, (all.w - 120.0).min(560.0));
                let place = Area::new((all.w - w - 40.0) / 2.0, all.h - h - 48.0 + (1.0 - solid) * 12.0, w + 40.0, h + 20.0);
                let (back, front) = if bad { (self.colours.bad, self.colours.card) } else { (self.colours.text, self.colours.back) };
                self.paint.shadow(&place, 10.0, solid);
                self.paint.fill(&place, 10.0, back.at(solid));
                self.paint.text(&text, &font, &place.within(20.0, 0.0), front.at(solid));
                self.again = true;
            }
        }
        let Memory { watch, clock, .. } = &mut *self.memory;
        watch.frame(*clock, self.now.elapsed().as_secs_f32());
        if watch.shown {
            self.overlay();
        }
    }

    /// What it costs, for whoever works on it: F12 shows it, and F11 makes everything ten times slower.
    fn overlay(&mut self) {
        let Memory { watch, clock, line, .. } = &*self.memory;
        let ((last, longest), frames, moving) = (watch.took(*clock), watch.in_last_second(*clock), line.running());
        let slow = if line.slow { ", 10x slower" } else { "" };
        let all = self.paint.area();
        let place = Area::new(12.0, all.h - 36.0, 420.0, 24.0);
        self.paint.fill(&place, 6.0, Colour::hex(0).at(0.82));
        let text = format!("{last:.2} ms, {longest:.2} at most, {frames} frames/s, {moving} moving{slow}");
        self.paint.text(&text, &Font::SMALL, &place.within(10.0, 0.0), Colour::hex(0xFF_FF_FF));
    }

    fn popup(&mut self) {
        let Some(popup) = self.memory.popup.take() else {
            return;
        };
        let (all, c) = (self.paint.area(), *self.colours);
        let row = 32.0;
        let widest = popup.options.iter().map(|option| self.paint.measure(option, &Font::TEXT, 1e4).0).fold(0.0, f32::max);
        let wide = (widest + 52.0).max(popup.below.w).min(all.w - 16.0);
        let high = (popup.options.len() as f32 * row + 8.0).min(all.h - 16.0);
        let x = popup.below.x.min(all.w - wide - 8.0).max(8.0);
        let below = popup.below.bottom() + 4.0;
        let y = if below + high > all.h - 8.0 { (popup.below.y - high - 4.0).max(8.0) } else { below };
        let open = self.moving(popup.id, 9, 1.0);
        let place = Area::new(x, y - (1.0 - open) * 6.0, wide, high);
        self.paint.shadow(&place, 8.0, open);
        self.paint.fill(&place, 8.0, c.card.at(open));
        self.paint.frame(&place, 8.0, 1.0, c.line.at(open));
        let mut answer = None;
        self.scroll(popup.id.of("list"), &place.inside(1.0), |ui, mut list| {
            list.cut_top(3.0);
            for (index, option) in popup.options.iter().enumerate() {
                let line = list.cut_top(row).within(4.0, 1.0);
                let own = popup.id.of(("option", index));
                let touch = ui.touch(own, &line, Role::Item, option, if index == popup.chosen { "chosen" } else { "" });
                if touch.hover || touch.focus {
                    ui.paint.fill(&line, 5.0, c.field);
                    ui.cursor = Cursor::Hand;
                }
                let mut inner = line.within(8.0, 0.0);
                if popup.chosen != usize::MAX {
                    let mark = inner.cut_left(22.0);
                    if index == popup.chosen {
                        ui.text(icon::CHECK, Font::ICON.sized(12.0), &mark, c.accent_text);
                    }
                }
                ui.text(option, Font::TEXT, &inner, c.text);
                if touch.clicked {
                    answer = Some(index);
                }
            }
            popup.options.len() as f32 * row + 6.0
        });
        let beside = self.input.pressed && !self.input.mouse.is_some_and(|mouse| place.has(mouse));
        if let Some(index) = answer {
            self.memory.answer = Some((popup.id, index));
            (self.memory.focus, self.used) = (popup.id, true);
        } else if !beside && !self.input.keys.contains(&Key::Escape) {
            self.memory.popup = Some(popup);
        } else {
            self.again = true;
        }
    }
}

/// How many letters are in the first `units` units of UTF-16.
fn letters_in(text: &str, units: usize) -> usize {
    let mut left = units;
    text.chars().take_while(|letter| left.checked_sub(letter.len_utf16()).map(|rest| left = rest).is_some()).count()
}

/// Does to the letters what the keys say. True if they are different then.
fn write(letters: &mut Vec<char>, edited: &mut Edited, input: &Input, clipboard: &dyn Clipboard) -> bool {
    let mut changed = false;
    let marked = |edited: &Edited| edited.caret.min(edited.from)..edited.caret.max(edited.from);
    let mut put = |letters: &mut Vec<char>, edited: &mut Edited, new: &str| {
        let range = marked(edited);
        let new: Vec<char> = new.chars().filter(|letter| !letter.is_control()).collect();
        changed |= !range.is_empty() || !new.is_empty();
        let end = range.start + new.len();
        letters.splice(range, new);
        (edited.caret, edited.from) = (end, end);
    };
    for key in &input.keys {
        let to = match key {
            Key::Left if input.ctrl => word(letters, edited.caret, false),
            Key::Right if input.ctrl => word(letters, edited.caret, true),
            Key::Left if !input.shift && edited.caret != edited.from => marked(edited).start,
            Key::Right if !input.shift && edited.caret != edited.from => marked(edited).end,
            Key::Left => edited.caret.saturating_sub(1),
            Key::Right => (edited.caret + 1).min(letters.len()),
            Key::Home => 0,
            Key::End => letters.len(),
            Key::Back | Key::Delete => {
                if edited.caret == edited.from {
                    edited.from = match key {
                        Key::Back if input.ctrl => word(letters, edited.caret, false),
                        Key::Back => edited.caret.saturating_sub(1),
                        _ => (edited.caret + 1).min(letters.len()),
                    };
                }
                put(letters, edited, "");
                continue;
            }
            Key::Letter('a') => {
                (edited.from, edited.caret) = (0, letters.len());
                continue;
            }
            Key::Letter('c' | 'x') => {
                let range = marked(edited);
                if !range.is_empty() {
                    clipboard.put(&letters[range].iter().collect::<String>());
                    if *key == Key::Letter('x') {
                        put(letters, edited, "");
                    }
                }
                continue;
            }
            Key::Letter('v') => {
                if let Some(text) = clipboard.take() {
                    put(letters, edited, &text);
                }
                continue;
            }
            _ => continue,
        };
        edited.caret = to;
        if !input.shift {
            edited.from = to;
        }
    }
    if !input.text.is_empty() {
        put(letters, edited, &input.text);
    }
    changed
}

/// Where the next word begins, or the one before.
fn word(letters: &[char], at: usize, forward: bool) -> usize {
    let space = |index: usize| letters[index].is_whitespace();
    let mut at = at;
    if forward {
        while at < letters.len() && !space(at) {
            at += 1;
        }
        while at < letters.len() && space(at) {
            at += 1;
        }
    } else {
        while at > 0 && space(at - 1) {
            at -= 1;
        }
        while at > 0 && !space(at - 1) {
            at -= 1;
        }
    }
    at
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[derive(Default)]
    struct Board(RefCell<String>);

    impl Clipboard for Board {
        fn take(&self) -> Option<String> {
            Some(self.0.borrow().clone())
        }

        fn put(&self, text: &str) {
            *self.0.borrow_mut() = text.into();
        }
    }

    fn typed(start: &str, caret: usize, inputs: &[(&[Key], &str, bool, bool)]) -> (String, usize) {
        let (mut letters, board): (Vec<char>, _) = (start.chars().collect(), Board::default());
        let mut edited = Edited { caret, from: caret, shift: 0.0 };
        for (keys, text, shift, ctrl) in inputs {
            let input = Input { keys: keys.to_vec(), text: (*text).into(), shift: *shift, ctrl: *ctrl, ..Input::default() };
            write(&mut letters, &mut edited, &input, &board);
        }
        (letters.into_iter().collect(), edited.caret)
    }

    #[test]
    fn what_is_drawn_may_send_its_page_back_to_the_top() {
        use windows::core::w;
        use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_POPUP};
        let window = unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!(""), WS_POPUP, 0, 0, 200, 100, None, None, None, None) }.unwrap();
        let mut paint = Paint::new(window, (200, 100), 1.0, 0).unwrap();
        let (colours, mut memory, input) = (Colours::new(&lite_core::settings::Look::default()), Memory::default(), Input::default());
        let page = id("page");
        memory.scrolled.entry(page).or_default().to = 300.0;
        paint.begin(colours.back);
        let mut ui = Ui::new(&mut paint, &colours, &mut memory, &input);
        // This is what happens when a widget is added.
        ui.scroll(page, &Area::new(0.0, 0.0, 200.0, 100.0), |ui, _| {
            ui.memory.scroll_up(page);
            900.0
        });
        assert_eq!(ui.memory.scrolled[&page].to, 0.0);
        let _ = paint.end(false);
        drop(paint);
        unsafe { DestroyWindow(window) }.unwrap();
    }

    #[test]
    fn writing_and_deleting() {
        assert_eq!(typed("ab", 1, &[(&[], "ü", false, false)]), ("aüb".into(), 2));
        assert_eq!(typed("abc", 2, &[(&[Key::Back], "", false, false)]), ("ac".into(), 1));
        assert_eq!(typed("abc", 2, &[(&[Key::Delete, Key::Delete], "", false, false)]), ("ab".into(), 2));
        assert_eq!(typed("one two", 7, &[(&[Key::Back], "", false, true)]), ("one ".into(), 4));
    }

    #[test]
    fn what_is_marked_is_replaced() {
        let left = [Key::Left, Key::Left];
        assert_eq!(typed("abcd", 3, &[(&left, "", true, false), (&[], "x", false, false)]), ("axd".into(), 2));
        assert_eq!(typed("abcd", 3, &[(&left, "", true, false), (&[Key::Right], "", false, false)]), ("abcd".into(), 3));
    }

    #[test]
    fn cut_and_paste() {
        let (all, cut, paste) = ([Key::Letter('a')], [Key::Letter('x')], [Key::Letter('v'), Key::Letter('v')]);
        assert_eq!(typed("ab", 0, &[(&all, "", false, true), (&cut, "", false, true), (&paste, "", false, true)]), ("abab".into(), 4));
    }

    #[test]
    fn letters_outside_of_the_first_plane_count_as_one() {
        assert_eq!([0, 1, 3, 4].map(|units| letters_in("a😀b", units)), [0, 1, 2, 3]);
    }
}
