//! The settings: where everything of page.rs is, how it looks and moves, and what clicks and keys do to it.
//! Knows nothing about the system it runs on.
use crate::{
    ease::{AWAY, OUT, SETTLE, Way, ease, set_still, shaken},
    field::{Field, Step},
    look::*,
    page::{self, Act, Choice, Control, Facts, INKS, Item, Now, SECTIONS, Tone},
    paint::{Layer, Rect, Rgba, icon},
    panel::shadow,
    text::{Fit, Style, Type},
};
use serde_json::{Value, json};
use std::collections::HashMap;
use tiny_skia::Transform;

pub const SIZE: (f32, f32) = (640.0, 740.0);
pub const LEAST: (f32, f32) = (480.0, 480.0);
/// The sections stand in the upper part, which also moves the window.
const HEAD: f32 = 86.0;
const SIDE: f32 = 36.0;
const LINE: f32 = 52.0;
const AROUND: f32 = 44.0;
const ROW: f32 = 34.0;
const TITLE: Style = Style { size: 21.0, line: 26.25, weight: 620 };
const HINT: Style = Style { size: 13.0, line: 18.2, weight: 400 };
const TAB: Style = Style { size: 13.5, line: 19.6, weight: 550 };
const NOTE: Style = Style { size: 12.5, line: 18.1, weight: 400 };
/// The buttons of the window: how wide and how high.
pub const CAPTION: (f32, f32) = (46.0, 32.0);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    Tab(bool),
    Enter,
    Space,
    Escape,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
}

/// Something that can be used, and where it is in the window.
#[derive(Clone, Debug)]
struct Spot {
    id: String,
    name: String,
    r: Rect,
    act: Act,
}

struct Open {
    id: String,
    choices: Vec<Choice>,
    used: Option<usize>,
    active: usize,
    at: f64,
    closed: Option<f64>,
    r: Rect,
    scroll: f32,
    /// What was behind it, out of focus.
    behind: Option<Layer>,
}

/// What a part of the page is drawn on. Its places are counted from its own top.
struct Pen {
    to: Layer,
    /// Where that top is in the window.
    top: f32,
    /// Only finds out how high everything is.
    blind: bool,
    /// It is on its way in or out, so nobody can use it yet.
    inert: bool,
}

impl Pen {
    fn sees(&self, y: f32, h: f32) -> bool {
        !self.blind && y + h > 0.0 && y < self.to.px.height() as f32 / self.to.k
    }
}

/// The piece of the page an item is in.
#[derive(Clone)]
struct Area {
    path: String,
    x: f32,
    w: f32,
}

pub struct Settings {
    pub facts: Facts,
    pub letters: Type,
    size: (f32, f32),
    sheet: Layer,
    dark: bool,
    solid: bool,
    ink: Rgba,
    pub large: bool,
    spots: Vec<Spot>,
    /// How far down each section and each fold begins.
    places: HashMap<String, f32>,
    folds: HashMap<String, Way>,
    switches: HashMap<String, Way>,
    warm: HashMap<String, f32>,
    over: Option<String>,
    down: Option<String>,
    focus: Option<String>,
    /// The focus came from the keyboard, so it is shown.
    ring: bool,
    list: Option<Open>,
    recording: Option<String>,
    shake: (String, f64),
    fields: HashMap<&'static str, Field>,
    typed: f64,
    hue: Option<(bool, f32)>,
    current: &'static str,
    /// The place that was asked for. It holds its place until the user scrolls, clicks or types.
    target: Option<String>,
    scroll: Way,
    high: f32,
    now: f64,
    dt: f32,
    moving: bool,
    pub out: Vec<(String, Vec<Value>)>,
}

impl Settings {
    pub fn new(k: f32) -> Self {
        Self {
            facts: Facts::default(),
            letters: Type::new(k),
            size: SIZE,
            sheet: Layer::new(SIZE.0, SIZE.1, k),
            dark: false,
            solid: false,
            ink: Rgba::hex(0x8b3dff),
            large: false,
            spots: Vec::new(),
            places: HashMap::new(),
            folds: HashMap::new(),
            switches: HashMap::new(),
            warm: HashMap::new(),
            over: None,
            down: None,
            focus: None,
            ring: false,
            list: None,
            recording: None,
            shake: (String::new(), -9.0),
            fields: HashMap::new(),
            typed: 0.0,
            hue: None,
            current: "model",
            target: None,
            scroll: Way::new(0.0, 0.35, OUT),
            high: 0.0,
            now: 0.0,
            dt: 0.0,
            moving: true,
            out: Vec::new(),
        }
    }

    pub fn look(&mut self, dark: bool, solid: bool, still: bool) {
        (self.dark, self.solid) = (dark, solid);
        set_still(still);
        self.changed();
    }

    pub fn resize(&mut self, w: f32, h: f32, k: f32) {
        self.letters.scale(k);
        self.size = (w, h);
        self.list = None;
        self.changed();
    }

    /// Something it shows is another one now.
    pub fn changed(&mut self) {
        self.ink = Rgba::parse(self.facts.set("ink")).unwrap_or(self.ink);
        self.moving = true;
    }

    pub fn settings(&mut self, v: Value) {
        let was = (self.facts.set("ink").to_owned(), self.facts.set("cursorInk").to_owned());
        self.facts.settings = v;
        if self.hue.is_some() && was != (self.facts.set("ink").to_owned(), self.facts.set("cursorInk").to_owned()) {
            self.hue = None;
        }
        if self.focus.as_deref() != Some("apps") {
            let names: Vec<&str> = self.facts.settings.pointer("/privacy/hiddenApps").and_then(Value::as_array).map_or(vec![], |a| a.iter().filter_map(Value::as_str).collect());
            self.fields.insert("apps", Field::of(&names.join(", ")));
        }
        self.changed();
    }

    /// Goes to a section, or to a fold and opens it.
    pub fn go(&mut self, id: &str, now: f64) {
        if self.facts.owners().contains_key(id) {
            self.fold(id, true, now);
        }
        self.scroll = Way { from: self.scroll.now(now), to: self.scroll.to, at: now, ..self.scroll };
        self.target = Some(id.to_owned());
        self.moving = true;
    }

    fn fold(&mut self, id: &str, open: bool, now: f64) {
        let way = self.folds.entry(id.to_owned()).or_insert(Way::new(0.0, 0.32, OUT));
        (way.time, way.curve) = if open { (0.32, OUT) } else { (0.2, AWAY) };
        way.aim(if open { 1.0 } else { 0.0 }, now);
        self.moving = true;
    }

    fn view(&self) -> f32 {
        self.size.1 - HEAD
    }

    fn warmth(&mut self, id: &str) -> f32 {
        let to = if self.over.as_deref() == Some(id) && self.list.is_none() { 1.0 } else { 0.0 };
        let v = self.warm.entry(id.to_owned()).or_insert(0.0);
        *v += (to - *v).clamp(-self.dt / 0.15, self.dt / 0.15);
        self.moving |= *v != to;
        *v
    }

    fn pressed(&self, id: &str) -> bool {
        self.down.as_deref() == Some(id) && self.over.as_deref() == Some(id)
    }

    /// Notes where something is, and shows whether it has the keyboard.
    fn spot(&mut self, pen: &mut Pen, id: String, name: &str, r: Rect, act: Act, (radius, gap): (f32, f32)) {
        if self.ring && self.focus.as_ref() == Some(&id) && pen.sees(r.y, r.h) {
            let line = look(self.dark).text;
            pen.to.frame(r.inset(-gap - 1.0), radius + gap + 1.0, 2.0, line);
        }
        if !pen.inert {
            self.spots.push(Spot { id, name: name.to_owned(), r: r.moved(0.0, pen.top), act });
        }
    }

    // ---- The parts of a row ----------------------------------------------------------------------------
    fn width(&mut self, c: &Control, room: f32) -> f32 {
        let button = |t: &mut Type, words: &str| t.block(words, BUTTON, 360.0, Fit::End).w + 34.0;
        match c {
            Control::Switch(..) => 42.0,
            Control::Pick(all, used) => {
                let shown = used.and_then(|i| all.get(i)).map_or("", |c| c.text.as_str());
                (self.letters.block(shown, BODY, 219.0, Fit::End).w + 51.0).min(270.0).min(room)
            }
            Control::Button(words, ..) => button(&mut self.letters, words),
            Control::Fixed(words, _) => self.letters.block(words, HINT, 300.0, Fit::End).w,
            Control::Entry => 270f32.min(room),
            Control::Key(words, _) => button(&mut self.letters, words),
        }
    }

    fn button(&mut self, pen: &mut Pen, id: String, name: &str, words: &str, r: Rect, main: bool, act: Act) {
        let l = look(self.dark);
        let (warm, down) = (self.warmth(&id), self.pressed(&id));
        if pen.sees(r.y, r.h) {
            let shape = if down { r.inset(0.8) } else { r };
            pen.to.round(shape, r.h / 2.0, if main { l.solid.fade(1.0 - 0.12 * warm) } else { l.fill.mix(l.strong, warm) });
            let b = self.letters.block(words, BUTTON, r.w, Fit::End);
            self.letters.draw(&mut pen.to, &b, r.x + (r.w - b.w) / 2.0, r.y + (r.h - BUTTON.line) / 2.0, if main { l.on_solid } else { l.text });
        }
        self.spot(pen, id, name, r, act, (r.h / 2.0, 2.0));
    }

    fn entry(&mut self, pen: &mut Pen, id: &'static str, name: &str, hint: &str, r: Rect) {
        let l = look(self.dark);
        let (warm, focused) = (self.warmth(id), self.focus.as_deref() == Some(id));
        if pen.sees(r.y, r.h) {
            pen.to.round(r, r.h / 2.0, l.fill.mix(l.strong, warm));
            let pad = if r.h > 38.0 { 18.0 } else { 16.0 };
            let (text, at, range) = self.fields.get(id).map_or_else(|| (String::new(), 0, (0, 0)), |f| (f.text.clone(), f.at, f.range()));
            let mut inner = Layer::new(r.w - 2.0 * pad + 4.0, 24.0, pen.to.k);
            let (room, y) = (r.w - 2.0 * pad, (24.0 - BODY.line) / 2.0);
            if text.is_empty() {
                let b = self.letters.block(hint, BODY, room, Fit::End);
                self.letters.draw(&mut inner, &b, 1.0, y, l.muted);
            }
            let b = self.letters.block(&text, BODY, 20_000.0, Fit::Wrap);
            // The caret is always to be seen, and as much as possible of what is before it.
            let caret = b.caret(at).0;
            let shift = if focused { (caret - room + 2.0).max(0.0) } else { 0.0 };
            if focused {
                for (from, _, till) in b.marks(range.0, range.1) {
                    inner.round(Rect::new(1.0 + from - shift, 1.0, till - from, 22.0), 3.0, self.ink.fade(0.35));
                }
            }
            self.letters.draw(&mut inner, &b, 1.0 - shift, y, l.text);
            if focused && (self.now - self.typed).rem_euclid(1.06) < 0.53 {
                inner.round(Rect::new(caret - shift + 0.5, 3.0, 1.4, 18.0), 0.0, l.text);
            }
            pen.to.put(&inner.px, r.x + pad - 1.0, r.y + (r.h - 24.0) / 2.0, 1.0);
            if focused {
                pen.to.frame(r.inset(-2.0), r.h / 2.0 + 2.0, 2.0, l.text);
            }
        }
        if !pen.inert {
            self.spots.push(Spot { id: id.into(), name: name.into(), r: r.moved(0.0, pen.top), act: Act::Type });
        }
    }

    fn control(&mut self, pen: &mut Pen, id: String, name: &str, c: Control, r: Rect) {
        let l = look(self.dark);
        match c {
            Control::Switch(on, act) => {
                let to = if on { 1.0 } else { 0.0 };
                let mut way = *self.switches.entry(id.clone()).or_insert(Way::new(to, 0.32, SETTLE));
                way.aim(to, self.now);
                self.switches.insert(id.clone(), way);
                self.moving |= way.moving(self.now);
                if pen.sees(r.y, r.h) {
                    let (at, t) = (way.now(self.now), way.now(self.now).clamp(0.0, 1.0));
                    let off = if self.dark { Rgba::grey(255, 0.22) } else { Rgba(16.0 / 255.0, 24.0 / 255.0, 34.0 / 255.0, 0.24) };
                    pen.to.round(r, 13.0, off.mix(l.solid, t));
                    let (x, y) = (r.x + 13.0 + 16.0 * at, r.y + 13.0);
                    pen.to.dot(x, y + 1.0, 10.4, Rgba(0.0, 0.0, 0.0, 0.2));
                    pen.to.dot(x, y, 10.0, Rgba::hex(0xffffff).mix(l.on_solid, t));
                }
                self.spot(pen, id, name, r, act, (13.0, 2.0));
            }
            Control::Pick(all, used) => {
                let open = self.list.as_ref().is_some_and(|o| o.id == id && o.closed.is_none());
                let warm = if open { 1.0 } else { self.warmth(&id) };
                let mut turn = *self.switches.entry(format!("{id} open")).or_insert(Way::new(0.0, 0.32, SETTLE));
                turn.aim(if open { 180.0 } else { 0.0 }, self.now);
                self.switches.insert(format!("{id} open"), turn);
                self.moving |= turn.moving(self.now);
                if pen.sees(r.y, r.h) {
                    pen.to.round(r, 18.0, l.fill.mix(l.strong, warm));
                    let shown = used.and_then(|i| all.get(i)).map_or("", |c| c.text.as_str());
                    let b = self.letters.block(shown, BODY, r.w - 50.5, Fit::End);
                    self.letters.draw(&mut pen.to, &b, r.x + 16.0, r.y + (36.0 - BODY.line) / 2.0, l.text);
                    pen.to.icon_turned(CHEVRON, r.x + r.w - 27.0, r.y + 10.0, 16.0, turn.now(self.now), l.muted);
                }
                if let Some(o) = self.list.as_mut().filter(|o| o.id == id) {
                    (o.choices, o.used) = (all, used);
                }
                self.spot(pen, id, name, r, Act::List, (18.0, 1.0));
            }
            Control::Button(words, main, act) => {
                let said = if words == "Forget" || words == "Remove" { format!("{words} {name}") } else { words.clone() };
                self.button(pen, id, &said, &words, r, main, act);
            }
            Control::Fixed(words, tone) => {
                if pen.sees(r.y, r.h) {
                    let b = self.letters.block(&words, HINT, 300.0, Fit::End);
                    let c = match tone { Tone::Quiet => l.muted, Tone::Good => l.good, Tone::Bad => l.bad };
                    self.letters.draw(&mut pen.to, &b, r.x, r.y + (36.0 - HINT.line) / 2.0, c);
                }
            }
            Control::Entry => self.entry(pen, "apps", name, "", r),
            Control::Key(words, ask) => {
                let waits = self.recording.as_ref() == Some(&id);
                let away = if self.shake.0 == id { shaken(self.now - self.shake.1) } else { 0.0 };
                self.moving |= self.shake.0 == id && self.now - self.shake.1 < 0.38;
                self.button(pen, id, name, if waits { ask } else { &words }, r.moved(away, 0.0), false, Act::Record);
            }
        }
    }

    /// A name with a hint on the left, and what can be done on the right. Gives back how high it is.
    #[allow(clippy::too_many_arguments)]
    fn row(&mut self, pen: &mut Pen, at: &Area, y: f32, name: &str, hint: &str, with: Vec<Control>, part: Option<f32>, error: &str) -> f32 {
        let l = look(self.dark);
        let gaps = 8.0 * with.len().saturating_sub(1) as f32;
        let room = at.w * 0.54 - 24.0 - gaps;
        let wide: Vec<f32> = with.iter().map(|c| self.width(c, room)).collect();
        let right = wide.iter().sum::<f32>() + gaps;
        let left = if with.is_empty() { at.w } else { at.w - right - 24.0 };
        let b = self.letters.block(name, LIVE, left, Fit::Wrap);
        let mut lines = vec![(b, 0.0, l.text)];
        let mut h = lines[0].0.h;
        if !hint.is_empty() {
            let b = self.letters.block(hint, HINT, left.min(352.0), Fit::Wrap);
            lines.push((b.clone(), h + 1.0, l.muted));
            h += 1.0 + b.h;
        }
        let bar = part.map(|p| {
            let top = h + 10.0;
            h += 20.0;
            (p.clamp(0.0, 1.0), top)
        });
        if !error.is_empty() {
            let b = self.letters.block(error, HINT, left.min(352.0), Fit::Wrap);
            lines.push((b.clone(), h + 1.0, l.bad));
            h += 1.0 + b.h;
        }
        let high = (h + 18.0).max(LINE);
        let top = y + (high - h) / 2.0;
        if pen.sees(y, high) {
            for (b, down, c) in &lines {
                self.letters.draw(&mut pen.to, b, at.x, top + down, *c);
            }
            if let Some((p, down)) = bar {
                let r = Rect::new(at.x, top + down, left.min(352.0), 6.0);
                pen.to.round(r, 3.0, l.strong);
                pen.to.round(Rect { w: r.w * p, ..r }, 3.0, l.solid);
            }
        }
        let mut x = at.x + at.w - right;
        for (i, (c, w)) in with.into_iter().zip(wide).enumerate() {
            let tall = if matches!(c, Control::Switch(..)) { 26.0 } else { 36.0 };
            self.control(pen, format!("{}/{name}/{i}", at.path), name, c, Rect::new(x, y + (high - tall) / 2.0, w, tall));
            x += w + 8.0;
        }
        high
    }

    fn form(&mut self, pen: &mut Pen, at: &Area, y: f32) -> f32 {
        let l = look(self.dark);
        let wide = self.letters.block("Teach", BUTTON, 200.0, Fit::End).w + 34.0;
        let one = (at.w - wide - 16.0) / 2.5;
        let away = if self.shake.0 == "then" { shaken(self.now - self.shake.1) } else { 0.0 };
        self.moving |= self.now - self.shake.1 < 0.38;
        for (id, name, hint, x, w) in [("when", "When I say", "homework", at.x, one), ("then", "Do this", "open Google Classroom", at.x + one + 8.0 + away, one * 1.5)] {
            if pen.sees(y, 90.0) {
                let b = self.letters.block(name, LIVE, w, Fit::End);
                self.letters.draw(&mut pen.to, &b, x, y + 12.0, l.text);
            }
            self.entry(pen, id, name, hint, Rect::new(x, y + 38.3, w, 40.0));
        }
        self.button(pen, "teach".into(), "Teach", "Teach", Rect::new(at.x + at.w - wide, y + 38.3, wide, 40.0), true, Act::Teach);
        82.3
    }

    fn inks(&mut self, pen: &mut Pen, at: &Area, y: f32, cursor: bool) -> f32 {
        let l = look(self.dark);
        let path = if cursor { "cursorInk" } else { "ink" };
        let value = self.facts.set(path).to_lowercase();
        let (mut x, mut top) = (at.x + 4.0, y + 4.0);
        if cursor {
            let b = self.letters.block("Like the accent", HINT, 200.0, Fit::End);
            let (id, r) = ("cursorInk same".to_owned(), Rect::new(x, top - 1.0, b.w + 26.0, 28.0));
            let warm = self.warmth(&id);
            if pen.sees(r.y, r.h) {
                pen.to.round(r, 14.0, l.fill.mix(l.strong, warm));
                self.letters.draw(&mut pen.to, &b, r.x + 13.0, r.y + (28.0 - HINT.line) / 2.0, l.text);
                if value.is_empty() {
                    pen.to.frame(r.inset(-4.0), 18.0, 2.0, l.text);
                }
            }
            self.spot(pen, id, "Like the accent", r, Act::Save(json!({ "cursorInk": "" })), (14.0, 3.0));
            x += r.w + 12.0;
        }
        for (hex, name) in INKS {
            if x + 26.0 > at.x + at.w {
                (x, top) = (at.x + 4.0, top + 38.0);
            }
            let (id, r) = (format!("{path} {hex}"), Rect::new(x, top, 26.0, 26.0));
            let warm = self.warmth(&id);
            if pen.sees(r.y, r.h) {
                let (cx, cy) = (r.x + 13.0, r.y + 13.0);
                self.dot(&mut pen.to, cx, cy, 13.0 + 1.3 * warm, Rgba::parse(hex).unwrap_or(l.text));
                if value == hex {
                    pen.to.ring(cx, cy, 17.0, 2.0, l.text);
                }
            }
            self.spot(pen, id, name, r, Act::Save(page::patch(path, json!(hex))), (13.0, 3.0));
            x += 38.0;
        }
        let r = Rect::new(at.x, top + 26.0 + 16.0, at.w.min(368.0), 10.0);
        let shown = Rgba::parse(&value).unwrap_or(self.ink);
        let hue = self.hue.filter(|h| h.0 == cursor).map_or_else(|| page::hue_of(shown), |h| h.1);
        if pen.sees(r.y, r.h) {
            const ALL: [u32; 7] = [0xf82020, 0xf8f820, 0x20f820, 0x20f8f8, 0x2020f8, 0xf820f8, 0xf82020];
            let stops: Vec<(f32, Rgba)> = ALL.iter().enumerate().map(|(i, &c)| (i as f32 / 6.0, Rgba::hex(c))).collect();
            pen.to.round_gradient(r, 5.0, (r.x, 0.0), (r.x + r.w, 0.0), &stops);
            pen.to.frame(r.inset(0.5), 4.5, 1.0, Rgba(0.0, 0.0, 0.0, 0.12));
            let (cx, cy) = (r.x + 11.0 + (r.w - 22.0) * hue / 359.0, r.y + 5.0);
            pen.to.dot(cx, cy + 1.0, 12.0, Rgba(0.0, 0.0, 0.0, 0.18));
            pen.to.dot(cx, cy, 11.0, Rgba::hex(0xffffff));
            pen.to.dot(cx, cy, 8.0, if self.hue.is_some_and(|h| h.0 == cursor) { Rgba::parse(&page::hue_to_hex(hue)).unwrap_or(shown) } else { shown });
        }
        self.spot(pen, format!("{path} hue"), "Any other colour", Rect::new(r.x, r.y - 7.0, r.w, 24.0), Act::Hue(cursor), (12.0, 0.0));
        r.y + 16.0 - y
    }

    fn dot(&self, to: &mut Layer, x: f32, y: f32, radius: f32, c: Rgba) {
        to.dot(x, y, radius, c);
        to.arc((x, y + 0.5), radius - 0.5, 1.0, (-0.2, 0.2), Rgba::grey(255, 0.4));
        to.ring(x, y, radius - 0.5, 1.0, Rgba(0.0, 0.0, 0.0, 0.12));
    }

    fn items(&mut self, pen: &mut Pen, items: Vec<Item>, at: &Area, from: f32) -> f32 {
        let l = look(self.dark);
        let (mut y, mut before) = (from, false);
        for item in items {
            let lined = matches!(item, Item::Row { .. } | Item::Fold { .. } | Item::Fetch { .. });
            if lined && before {
                if pen.sees(y, 1.0) {
                    pen.to.round(Rect::new(at.x, y, at.w, 1.0), 0.0, if self.dark { Rgba::grey(255, 0.1) } else { Rgba(16.0 / 255.0, 24.0 / 255.0, 34.0 / 255.0, 0.1) });
                }
                y += 1.0;
            }
            before = lined;
            match item {
                Item::Lead(text) => {
                    let inside = at.x > SIDE;
                    let (style, top) = if inside { (Style { line: 18.85, ..HINT }, 8.0) } else { (BODY, 0.0) };
                    let b = self.letters.block(&text, style, at.w.min(504.0), Fit::Wrap);
                    if pen.sees(y, b.h + 16.0) {
                        self.letters.draw(&mut pen.to, &b, at.x, y + top, l.muted);
                    }
                    y += top + b.h + 8.0;
                }
                Item::Row { name, hint, with } => y += self.row(pen, at, y, &name, &hint, with, None, ""),
                Item::Fetch { title, text, part, error, with } => y += self.row(pen, at, y, &title, &text, with, part, &error),
                Item::Form => y += self.form(pen, at, y),
                Item::Inks(cursor) => y += self.inks(pen, at, y, cursor),
                Item::Fold { id, title, now, items } => y += self.folded(pen, at, y, id, &title, now, items),
            }
        }
        y - from
    }

    #[allow(clippy::too_many_arguments)]
    fn folded(&mut self, pen: &mut Pen, at: &Area, y: f32, id: &'static str, title: &str, now: Now, items: Vec<Item>) -> f32 {
        let l = look(self.dark);
        self.places.insert(id.into(), y);
        let way = self.folds.get(id).copied().unwrap_or(Way::new(0.0, 0.32, OUT));
        self.moving |= way.moving(self.now);
        let (e, open) = (way.now(self.now), way.to > 0.0);
        let mut turn = *self.switches.entry(format!("{id} fold")).or_insert(Way::new(0.0, 0.32, SETTLE));
        turn.aim(if open { 180.0 } else { 0.0 }, self.now);
        self.switches.insert(format!("{id} fold"), turn);
        self.moving |= turn.moving(self.now);
        let warm = self.warmth(id);
        if pen.sees(y, LINE) {
            let b = self.letters.block(title, LIVE, at.w * 0.6, Fit::End);
            self.letters.draw(&mut pen.to, &b, at.x, y + (LINE - LIVE.line) / 2.0, l.text);
            pen.to.icon_turned(CHEVRON, at.x + at.w - 18.0, y + 18.0, 16.0, turn.now(self.now), l.muted.mix(l.text, warm));
            let right = at.x + at.w - 28.0;
            match now {
                Now::Words(words, tone) if e < 1.0 => {
                    let b = self.letters.block(&words, HINT, 200.0, Fit::End);
                    let c = if tone == Tone::Bad { l.bad } else { l.muted };
                    self.letters.draw(&mut pen.to, &b, right - b.w, y + (LINE - HINT.line) / 2.0, c.fade(1.0 - e));
                }
                Now::Dot(c) if e < 1.0 => self.dot(&mut pen.to, right - 10.0, y + LINE / 2.0, 10.0, c.fade(1.0 - e)),
                _ => {}
            }
        }
        self.spot(pen, id.into(), title, Rect::new(at.x, y, at.w, LINE), Act::Fold(id.into()), (12.0, -2.0));
        if e <= 0.0 {
            return LINE;
        }
        let inside = Area { path: id.into(), x: at.x + 16.0, w: at.w - 16.0 };
        if e >= 1.0 {
            return LINE + self.items(pen, items, &inside, y + LINE) + 10.0;
        }
        // On its way: as much of it as there is room for.
        let mut part = Pen { to: Layer::new(self.size.0, self.view() + 400.0, pen.to.k), top: 0.0, blind: pen.blind, inert: true };
        let all = self.items(&mut part, items, &inside, 0.0) + 10.0;
        let shown = all * e;
        if pen.sees(y + LINE, shown) {
            let cut = part.to.part(Rect::new(0.0, 0.0, self.size.0, shown.min(self.view() + 400.0).max(1.0)));
            pen.to.put(&cut.px, 0.0, y + LINE, e);
        }
        LINE + shown
    }

    fn sections(&mut self, pen: &mut Pen, scroll: f32) -> f32 {
        let l = look(self.dark);
        let mut y = -scroll;
        for s in self.facts.sections() {
            self.places.insert(s.id.into(), y);
            y += 24.0;
            if pen.sees(y, TITLE.line) {
                let b = self.letters.block(s.title, TITLE, 400.0, Fit::End);
                self.letters.draw(&mut pen.to, &b, SIDE, y, l.text);
            }
            y += TITLE.line + 6.0;
            let at = Area { path: s.id.into(), x: SIDE, w: self.size.0 - 2.0 * SIDE };
            y += self.items(pen, s.items, &at, y) + 14.0;
        }
        for v in self.places.values_mut() {
            *v += scroll;
        }
        y + 44.0 + scroll
    }

    // ---- The whole window ---------------------------------------------------------------------------------
    /// Draws it as it is now. True while something moves.
    pub fn frame(&mut self, now: f64) -> bool {
        self.dt = (now - self.now).clamp(0.0, 0.05) as f32;
        (self.now, self.moving) = (now, false);
        self.letters.tidy();
        let (l, k, (w, h)) = (look(self.dark), self.letters.k, self.size);
        let mut sheet = Layer::new(w, h, k);
        let back = if self.solid { l.opaque } else if self.dark { Rgba::hex(0x0e1218).fade(0.55) } else { Rgba::hex(0xf8fafc).fade(0.62) };
        sheet.round(Rect::new(0.0, 0.0, w + 1.0, h + 1.0), 0.0, back);

        // Whoever was sent to a place has to know first where that is.
        let mut pen = Pen { to: Layer::new(1.0, 1.0, k), top: HEAD, blind: true, inert: true };
        self.high = self.sections(&mut pen, 0.0);
        let most = (self.high - self.view()).max(0.0);
        if let Some(t) = &self.target {
            let gap = if SECTIONS.iter().any(|s| s.0 == t) { 0.0 } else { 20.0 };
            self.scroll.to = (self.places.get(t).copied().unwrap_or(0.0) - gap).clamp(0.0, most);
        }
        let mut scroll = self.scroll.now(now);
        if scroll > most {
            scroll = most;
            self.scroll = Way::new(most, 0.35, OUT);
        }
        self.moving |= self.scroll.moving(now);
        self.spots.clear();
        let mut pen = Pen { to: Layer::new(w, self.view(), k), top: HEAD, blind: false, inert: false };
        self.sections(&mut pen, scroll);
        self.current = self.reading(scroll, most);
        pen.to.fade_top(18.0);
        if most > 0.0 && w > 40.0 {
            // How far one has read.
            let long = (self.view() * self.view() / self.high).max(36.0);
            let r = Rect::new(w - 8.0, 20.0 + (self.view() - 28.0 - long) * scroll / most, 4.0, long);
            pen.to.round(r, 2.0, l.strong);
        }
        sheet.put(&pen.to.px, 0.0, HEAD, 1.0);
        self.head(&mut sheet);
        self.sheet = sheet;
        self.listed();
        self.moving
    }

    fn reading(&self, scroll: f32, most: f32) -> &'static str {
        let known = |id: &str| SECTIONS.iter().find(|s| s.0 == id).map(|s| s.0);
        if let Some(t) = &self.target {
            return known(t).or_else(|| self.facts.owners().get(t.as_str()).copied()).unwrap_or("model");
        }
        if most > 0.0 && scroll >= most - 4.0 {
            return "app";
        }
        SECTIONS.iter().rev().find(|s| self.places.get(s.0).is_some_and(|y| y - scroll < 64.0)).map_or("model", |s| s.0)
    }

    /// The names of the sections, and the buttons of the window.
    fn head(&mut self, sheet: &mut Layer) {
        let l = look(self.dark);
        let mut x = 26.0;
        let mut first = Vec::new();
        for (id, name) in SECTIONS {
            let b = self.letters.block(name, TAB, 120.0, Fit::End);
            let news = id == "app" && self.facts.news();
            let r = Rect::new(x, 46.0, b.w + 22.0 + if news { 13.0 } else { 0.0 }, 30.0);
            let key = format!("go {id}");
            let warm = self.warmth(&key);
            let on = self.current == id;
            if on {
                sheet.round(r, 15.0, l.strong);
            }
            self.letters.draw(sheet, &b, r.x + 11.0, r.y + (30.0 - TAB.line) / 2.0, if on { l.text } else { l.muted.mix(l.text, warm) });
            if news {
                sheet.dot(r.x + 11.0 + b.w + 9.5, r.y + 15.0, 3.5, self.ink);
            }
            if self.ring && self.focus.as_ref() == Some(&key) {
                sheet.frame(r.inset(-1.0), 16.0, 2.0, l.text);
            }
            first.push(Spot { id: key, name: name.into(), r, act: Act::Go(id) });
            x += r.w + 2.0;
        }
        // They are the first ones for the keyboard.
        first.append(&mut self.spots);
        self.spots = first;
        for (i, name) in ["minimise", "maximise", "close"].into_iter().enumerate() {
            let r = Rect::new(self.size.0 - CAPTION.0 * (3 - i) as f32, 0.0, CAPTION.0, CAPTION.1);
            let warm = self.warmth(name);
            sheet.round(r, 0.0, if i == 2 { Rgba::hex(0xc42b1c).fade(warm) } else { l.fill.fade(warm) });
            let c = if i == 2 { l.text.mix(Rgba::hex(0xffffff), warm) } else { l.text };
            let (x, y) = (r.x + 18.0, r.y + 11.0);
            let d = match (i, self.large) {
                (0, _) => "M0 5H10",
                (1, false) => "M1.5 0H8.500A1.5 1.5 0 0 1 10 1.500V8.500A1.5 1.5 0 0 1 8.500 10H1.500A1.5 1.5 0 0 1 0 8.500V1.500A1.5 1.5 0 0 1 1.500 0Z",
                (1, true) => "M0 3.500A1.5 1.5 0 0 1 1.500 2H6.500A1.5 1.5 0 0 1 8 3.500V8.500A1.5 1.5 0 0 1 6.500 10H1.500A1.5 1.5 0 0 1 0 8.500ZM2.500 0H7.500A2.5 2.5 0 0 1 10 2.500V7.500",
                _ => "M0 0L10 10M10 0L0 10",
            };
            if let Some(p) = icon(d) {
                sheet.line(&p, 1.0, c, Transform::from_translate(x, y));
            }
        }
    }

    /// The list of what can be chosen, on top of everything.
    fn listed(&mut self) {
        let Some(mut o) = self.list.take() else { return };
        let l = look(self.dark);
        let e = match o.closed {
            Some(t) => 1.0 - ease(AWAY, (self.now - t) / 0.12),
            None => ease(OUT, (self.now - o.at) / 0.26),
        };
        if e <= 0.0 && o.closed.is_some() {
            return;
        }
        self.moving |= e < 1.0;
        let (r, k) = (o.r, self.letters.k);
        if o.behind.is_none() {
            // Far out of focus nobody can tell a small picture from a large one.
            let mut b = self.sheet.part(r);
            b.px = b.blurred(20.0);
            o.behind = Some(b);
        }
        let all = Rect::new(AROUND, AROUND, r.w, r.h);
        let mut to = Layer::new(r.w + 2.0 * AROUND, r.h + 2.0 * AROUND, k);
        let shade = shadow(&to, all, 21.0, &[(-10.0, 18.0, 15.0, 0.42), (0.0, 3.0, 4.0, 0.12), (0.5, 0.0, 0.0, 0.16)]);
        to.px.data_mut().copy_from_slice(&shade);
        if self.solid {
            to.round(all, 21.0, l.opaque);
        } else {
            if let Some(b) = &o.behind {
                to.photo(&b.px, all, 21.0);
            }
            to.round(all, 21.0, if self.dark { Rgba::hex(0x1e242d).fade(0.78) } else { Rgba::hex(0xfafbfd).fade(0.8) });
        }
        to.round_gradient(all, 21.0, (0.0, all.y), (0.0, all.y + 72.0), &[(0.0, l.sheen), (1.0, l.sheen.fade(0.0))]);
        let mut rows = Layer::new(r.w, r.h - 2.0, k);
        for (i, c) in o.choices.iter().enumerate() {
            let row = Rect::new(6.0, 5.0 + i as f32 * ROW - o.scroll, r.w - 12.0, ROW);
            if row.y + ROW < 0.0 || row.y > r.h {
                continue;
            }
            if i == o.active {
                rows.round(row, 15.0, l.strong);
            }
            if o.used == Some(i) {
                rows.icon(CHECK, row.x + 9.0, row.y + 9.5, 15.0, l.text);
            }
            let note = self.letters.block(&c.note, NOTE, 100.0, Fit::End);
            let taken = if c.note.is_empty() { 0.0 } else { note.w + 14.0 };
            let b = self.letters.block(&c.text, BODY, row.w - 41.0 - taken, Fit::End);
            self.letters.draw(&mut rows, &b, row.x + 28.0, row.y + (ROW - BODY.line) / 2.0, l.text);
            if taken > 0.0 {
                self.letters.draw(&mut rows, &note, row.x + row.w - 13.0 - note.w, row.y + (ROW - NOTE.line) / 2.0, l.muted);
            }
        }
        let long = o.choices.len() as f32 * ROW + 12.0;
        if long > r.h + 0.5 {
            let bar = (r.h - 24.0) * r.h / long;
            rows.round(Rect::new(r.w - 7.0, 11.0 + (r.h - 24.0 - bar) * o.scroll / (long - r.h), 3.0, bar), 1.5, l.strong);
        }
        to.put(&rows.px, AROUND, AROUND + 1.0, 1.0);
        to.rim(all, 21.0, 1.0, &l.rim);
        if e >= 1.0 {
            if !self.solid {
                self.sheet.erase(r, 21.0);
            }
            self.sheet.put(&to.px, r.x - AROUND, r.y - AROUND, 1.0);
        } else {
            self.sheet.put_scaled(&to.px, r.x + r.w / 2.0, r.y + r.h / 2.0 - 7.0 * (1.0 - e), 0.975 + 0.025 * e, e);
        }
        self.list = Some(o);
    }

    pub fn picture(&self) -> &tiny_skia::Pixmap {
        &self.sheet.px
    }

    /// The keyboard writes into one of the fields.
    pub fn writes(&self) -> bool {
        matches!(self.focus.as_deref(), Some("when" | "then" | "apps"))
    }

    pub fn write(&mut self, text: &str) {
        if let Some(f) = self.field_mut() {
            f.insert(text);
        }
    }

    pub fn current(&self) -> &str {
        self.current
    }

    // ---- What the user does -------------------------------------------------------------------------------
    fn at(&self, x: f32, y: f32) -> Option<&Spot> {
        self.spots.iter().rev().find(|s| s.r.holds(x, y) && (y >= HEAD || s.id.starts_with("go ")))
    }

    fn find(&self, id: &str) -> Option<&Spot> {
        self.spots.iter().find(|s| s.id == id)
    }

    fn is_open(&self) -> bool {
        self.list.as_ref().is_some_and(|o| o.closed.is_none())
    }

    /// One of the buttons of the window: 0 to 2. The system wants to know about them.
    pub fn caption(&self, x: f32, y: f32) -> Option<usize> {
        let from = x - (self.size.0 - 3.0 * CAPTION.0);
        ((0.0..CAPTION.1).contains(&y) && from >= 0.0).then_some((from / CAPTION.0) as usize).filter(|i| *i < 3)
    }

    /// A place that moves the window.
    pub fn grip(&self, x: f32, y: f32) -> bool {
        y < HEAD && self.at(x, y).is_none() && !self.is_open()
    }

    /// Whether text can be written there.
    pub fn over_text(&self, x: f32, y: f32) -> bool {
        !self.is_open() && self.at(x, y).is_some_and(|s| s.act == Act::Type)
    }

    pub fn moved(&mut self, x: f32, y: f32) {
        if let Some(cursor) = self.hue_down() {
            return self.slide(cursor, x);
        }
        if let Some(o) = self.list.as_mut().filter(|o| o.closed.is_none()) {
            if o.r.holds(x, y) {
                let i = ((y - o.r.y - 6.0 + o.scroll) / ROW).floor();
                if i >= 0.0 && (i as usize) < o.choices.len() {
                    o.active = i as usize;
                }
            }
            self.moving = true;
            return;
        }
        let over = match self.caption(x, y) {
            Some(i) => Some(["minimise", "maximise", "close"][i].to_owned()),
            None => self.at(x, y).map(|s| s.id.clone()),
        };
        if over != self.over {
            self.over = over;
            self.moving = true;
        }
        if let Some(d) = self.down.clone() && let Some(s) = self.find(&d).filter(|s| s.act == Act::Type).cloned() {
            self.caret(&s, x, true);
        }
    }

    pub fn left(&mut self) {
        self.over = None;
        self.moving = true;
    }

    /// Whether the line of all colours is held, and which one.
    fn hue_down(&self) -> Option<bool> {
        match self.down.as_deref()? {
            "ink hue" => Some(false),
            "cursorInk hue" => Some(true),
            _ => None,
        }
    }

    fn slide(&mut self, cursor: bool, x: f32) {
        if let Some(r) = self.find(if cursor { "cursorInk hue" } else { "ink hue" }).map(|s| s.r) {
            self.hue = Some((cursor, ((x - r.x - 11.0) / (r.w - 22.0) * 359.0).clamp(0.0, 359.0).round()));
            self.moving = true;
        }
    }

    fn caret(&mut self, s: &Spot, x: f32, keep: bool) {
        let pad = if s.r.h > 38.0 { 18.0 } else { 16.0 };
        let id = match s.id.as_str() { "when" => "when", "then" => "then", _ => "apps" };
        let f = self.fields.entry(id).or_default();
        let b = self.letters.block(&f.text, BODY, 20_000.0, Fit::Wrap);
        let shift = if self.focus.as_deref() == Some(id) { (b.caret(f.at).0 - (s.r.w - 2.0 * pad) + 2.0).max(0.0) } else { 0.0 };
        let at = b.byte(x - s.r.x - pad + shift, 0.0, BODY.line);
        f.place(at, keep);
        self.typed = self.now;
        self.moving = true;
    }

    fn give(&mut self, id: Option<String>, ring: bool) {
        if self.focus != id {
            // What was written in it counts once somebody leaves it.
            if self.focus.as_deref() == Some("apps") {
                self.keep_apps();
            }
            self.recording = None;
        }
        (self.focus, self.ring) = (id, ring);
        self.typed = self.now;
        self.moving = true;
    }

    fn keep_apps(&mut self) {
        let Some(f) = self.fields.get("apps") else { return };
        let names: Vec<&str> = f.text.split(',').map(str::trim).filter(|n| !n.is_empty()).collect();
        if self.facts.settings.pointer("/privacy/hiddenApps") != Some(&json!(names)) {
            self.out.push(("settings:set".into(), vec![json!({ "privacy": { "hiddenApps": names } })]));
        }
    }

    pub fn press(&mut self, x: f32, y: f32, twice: bool, now: f64) {
        self.now = now;
        if self.is_open() {
            let hit = self.list.as_ref().is_some_and(|o| o.r.holds(x, y));
            if !hit {
                self.close();
            }
            return;
        }
        self.target = None;
        let s = self.at(x, y).cloned();
        self.down = s.as_ref().map(|s| s.id.clone());
        let again = self.focus.as_ref() == s.as_ref().map(|s| &s.id) && s.is_some();
        self.give(s.as_ref().map(|s| s.id.clone()), false);
        match s {
            Some(s) if s.act == Act::Type => {
                self.caret(&s, x, false);
                if twice && again && let Some(f) = self.field_mut() {
                    f.word(f.at);
                }
            }
            Some(Spot { act: Act::Hue(cursor), .. }) => self.slide(cursor, x),
            _ => {}
        }
    }

    pub fn release(&mut self, x: f32, y: f32, now: f64) {
        self.now = now;
        if self.is_open() && self.down.is_none() {
            let hit = self.list.as_ref().filter(|o| o.r.holds(x, y)).map(|o| o.active);
            if let Some(i) = hit {
                self.choose(i);
            }
            return;
        }
        if let Some(cursor) = self.hue_down() {
            self.commit(cursor);
        }
        let Some(down) = self.down.take() else { return };
        self.moving = true;
        if let Some(s) = self.at(x, y).filter(|s| s.id == down).cloned() {
            self.use_it(&s);
        }
    }

    fn commit(&mut self, cursor: bool) {
        if let Some((_, h)) = self.hue {
            self.out.push(("settings:set".into(), vec![page::patch(if cursor { "cursorInk" } else { "ink" }, json!(page::hue_to_hex(h)))]));
        }
    }

    fn act(&mut self, a: &Act) {
        match a {
            Act::Save(v) => self.out.push(("settings:set".into(), vec![v.clone()])),
            Act::Call(what, with) => self.out.push(((*what).into(), with.clone())),
            Act::Both(all) => all.iter().for_each(|a| self.act(a)),
            _ => {}
        }
    }

    fn use_it(&mut self, s: &Spot) {
        match &s.act {
            Act::Fold(id) => {
                let open = self.folds.get(id).is_some_and(|w| w.to > 0.0);
                self.fold(id, !open, self.now);
            }
            Act::Go(id) => self.go(id, self.now),
            Act::List => self.open(s),
            Act::Record => self.recording = Some(s.id.clone()),
            Act::Teach => self.teach(),
            Act::Type | Act::Hue(_) => {}
            a => self.act(a),
        }
        self.moving = true;
    }

    fn teach(&mut self) {
        let get = |f: &HashMap<&str, Field>, id: &str| f.get(id).map_or(String::new(), |f| f.text.trim().to_owned());
        let (when, then) = (get(&self.fields, "when"), get(&self.fields, "then"));
        if then.is_empty() {
            self.shake = ("then".into(), self.now);
            return self.give(Some("then".into()), false);
        }
        self.out.push(("lesson".into(), vec![json!({ "when": when, "then": then })]));
        self.fields.remove("when");
        self.fields.remove("then");
        self.give(Some("when".into()), false);
    }

    // ---- The list --------------------------------------------------------------------------------------------
    fn choices(&self, id: &str) -> Option<(Vec<Choice>, Option<usize>)> {
        fn within(items: Vec<Item>, path: &str, id: &str) -> Option<(Vec<Choice>, Option<usize>)> {
            items.into_iter().find_map(|i| match i {
                Item::Fold { id: fold, items, .. } => within(items, fold, id),
                Item::Row { name, with, .. } => with.into_iter().enumerate().find_map(|(n, c)| match c {
                    Control::Pick(all, used) if format!("{path}/{name}/{n}") == id => Some((all, used)),
                    _ => None,
                }),
                _ => None,
            })
        }
        self.facts.sections().into_iter().find_map(|s| within(s.items, s.id, id))
    }

    fn open(&mut self, s: &Spot) {
        let Some((choices, used)) = self.choices(&s.id) else { return };
        let mut wide = 0f32;
        for c in &choices {
            let note = if c.note.is_empty() { 0.0 } else { self.letters.block(&c.note, NOTE, 100.0, Fit::End).w + 14.0 };
            wide = wide.max(self.letters.block(&c.text, BODY, 400.0, Fit::End).w + note);
        }
        let w = (wide + 54.0).max(s.r.w).max(172.0).min(370f32.min(self.size.0 - 32.0)).ceil();
        let h = (choices.len() as f32 * ROW + 12.0).min(268.0);
        let below = s.r.y + s.r.h + 7.0;
        let y = if below + h > self.size.1 - 8.0 && s.r.y - 7.0 - h > 8.0 { s.r.y - 7.0 - h } else { below.min(self.size.1 - h - 8.0) };
        let active = used.unwrap_or(0);
        let most = (choices.len() as f32 * ROW + 12.0 - h).max(0.0);
        let scroll = (active as f32 * ROW + 6.0 - (h - ROW) / 2.0).clamp(0.0, most);
        let r = Rect::new((s.r.x + s.r.w - w).max(16.0), y, w, h);
        self.list = Some(Open { id: s.id.clone(), choices, used, active, at: self.now, closed: None, r, scroll, behind: None });
        self.moving = true;
    }

    pub fn close(&mut self) {
        if let Some(o) = &mut self.list && o.closed.is_none() {
            o.closed = Some(self.now);
            self.moving = true;
        }
    }

    fn choose(&mut self, i: usize) {
        let Some(o) = &self.list else { return };
        let act = o.choices.get(i).filter(|_| o.used != Some(i)).map(|c| c.act.clone());
        self.close();
        if let Some(a) = act {
            self.act(&a);
        }
    }

    fn list_go(&mut self, to: impl FnOnce(usize, usize, usize) -> usize) {
        if let Some(o) = &mut self.list && !o.choices.is_empty() {
            let page = ((o.r.h / ROW) as usize).max(1);
            o.active = to(o.active, page, o.choices.len() - 1).min(o.choices.len() - 1);
            let y = o.active as f32 * ROW + 6.0;
            let most = (o.choices.len() as f32 * ROW + 12.0 - o.r.h).max(0.0);
            o.scroll = o.scroll.clamp((y + ROW + 8.0 - o.r.h).max(0.0), (y - 8.0).max(0.0)).min(most);
            self.moving = true;
        }
    }

    // ---- The keyboard and the wheel -----------------------------------------------------------------------------
    pub fn wheel(&mut self, by: f32, now: f64) {
        self.now = now;
        if let Some(o) = self.list.as_mut().filter(|o| o.closed.is_none()) {
            let most = (o.choices.len() as f32 * ROW + 12.0 - o.r.h).max(0.0);
            o.scroll = (o.scroll + by).clamp(0.0, most);
        } else {
            self.target = None;
            let most = (self.high - self.view()).max(0.0);
            let to = (self.scroll.to + by).clamp(0.0, most);
            self.scroll = Way { from: self.scroll.now(now), to, at: now, time: 0.22, curve: OUT };
        }
        self.moving = true;
    }

    pub fn field(&self) -> Option<&Field> {
        self.fields.get(self.focus.as_deref()?)
    }

    pub fn field_mut(&mut self) -> Option<&mut Field> {
        self.typed = self.now;
        self.moving = true;
        let id = self.focus.as_deref()?;
        let id = ["when", "then", "apps"].into_iter().find(|i| *i == id)?;
        Some(self.fields.entry(id).or_default())
    }

    /// Where the caret is, for what an input method shows.
    pub fn caret_at(&mut self) -> (f32, f32) {
        let r = self.focus.clone().and_then(|f| self.find(&f).map(|s| s.r)).unwrap_or_default();
        (r.x + 18.0, r.y + 8.0)
    }

    pub fn records(&self) -> bool {
        self.recording.is_some()
    }

    /// A key while one is asked for, with the names that Electron and browsers give them.
    pub fn record(&mut self, code: &str, ctrl: bool, alt: bool, shift: bool) {
        let Some(id) = self.recording.clone() else { return };
        self.moving = true;
        if code == "Escape" {
            self.recording = None;
            return;
        }
        if id.starts_with("voice/") {
            let fine = matches!(code, "ControlRight" | "Insert" | "Pause" | "ScrollLock") || code.strip_prefix('F').is_some_and(|n| n.parse::<u8>().is_ok_and(|n| (1..=24).contains(&n)));
            if !fine {
                self.shake = (id, self.now);
                return;
            }
            self.act(&Act::Save(page::patch("voice/key", json!(code))));
        } else {
            if code.starts_with("Control") || code.starts_with("Shift") || code.starts_with("Alt") || code.starts_with("Meta") || !(ctrl || alt || shift) {
                return;
            }
            let all: Vec<&str> = [(ctrl, "CommandOrControl"), (alt, "Alt"), (shift, "Shift")].into_iter().filter(|m| m.0).map(|m| m.1).chain([code]).collect();
            self.act(&Act::Save(json!({ "shortcut": all.join("+") })));
        }
        self.recording = None;
    }

    /// A letter that is not written anywhere.
    pub fn letter(&mut self, c: char) {
        if self.is_open() {
            let c: String = c.to_lowercase().collect();
            let Some(o) = &self.list else { return };
            let hits: Vec<usize> = (0..o.choices.len()).filter(|&i| o.choices[i].text.to_lowercase().starts_with(&c)).collect();
            if let Some(i) = hits.iter().find(|&&i| i > o.active).or(hits.first()).copied() {
                self.list_go(|_, _, _| i);
            }
        }
    }

    pub fn key(&mut self, key: Key, now: f64) {
        self.now = now;
        self.moving = true;
        if self.is_open() {
            match key {
                Key::Up => self.list_go(|a, _, _| a.saturating_sub(1)),
                Key::Down => self.list_go(|a, _, _| a + 1),
                Key::PageUp => self.list_go(|a, p, _| a.saturating_sub(p)),
                Key::PageDown => self.list_go(|a, p, _| a + p),
                Key::Home => self.list_go(|_, _, _| 0),
                Key::End => self.list_go(|_, _, n| n),
                Key::Enter | Key::Space => {
                    let i = self.list.as_ref().map_or(0, |o| o.active);
                    self.choose(i);
                }
                Key::Tab(back) => {
                    self.close();
                    self.tab(back);
                }
                Key::Escape => self.close(),
                _ => {}
            }
            return;
        }
        let s = self.focus.clone().and_then(|f| self.find(&f).cloned());
        match (key, s) {
            (Key::Tab(back), _) => self.tab(back),
            (Key::Enter, Some(s)) if s.act == Act::Type => {
                if s.id == "apps" { self.give(None, false) } else { self.teach() }
            }
            (Key::Enter | Key::Space, Some(s)) => self.use_it(&s),
            (Key::Up | Key::Down, Some(s)) if s.act == Act::List => self.open(&s),
            (Key::Left | Key::Right, Some(Spot { act: Act::Hue(cursor), .. })) => {
                let shown = Rgba::parse(self.facts.set(if cursor { "cursorInk" } else { "ink" })).unwrap_or(self.ink);
                let h = self.hue.filter(|h| h.0 == cursor).map_or_else(|| page::hue_of(shown), |h| h.1);
                self.hue = Some((cursor, (h + if key == Key::Left { -1.0 } else { 1.0 }).clamp(0.0, 359.0)));
                self.commit(cursor);
            }
            (Key::Up, _) => self.wheel(-60.0, now),
            (Key::Down, _) => self.wheel(60.0, now),
            (Key::PageUp, _) => self.wheel(60.0 - self.view(), now),
            (Key::PageDown, _) => self.wheel(self.view() - 60.0, now),
            (Key::Home, _) => self.wheel(-self.high, now),
            (Key::End, _) => self.wheel(self.high, now),
            _ => {}
        }
    }

    fn tab(&mut self, back: bool) {
        let n = self.spots.len();
        if n == 0 {
            return;
        }
        let at = self.focus.as_ref().and_then(|f| self.spots.iter().position(|s| s.id == *f));
        let to = match (at, back) {
            (None, false) => 0,
            (None, true) => n - 1,
            (Some(i), false) => (i + 1) % n,
            (Some(i), true) => (i + n - 1) % n,
        };
        let s = self.spots[to].clone();
        self.give(Some(s.id.clone()), true);
        if let Some(f) = self.field_mut() {
            f.all();
        }
        // It comes into view.
        if !s.id.starts_with("go ") {
            let (top, low) = (s.r.y - HEAD - 40.0, s.r.y + s.r.h + 30.0 - self.size.1);
            if top < 0.0 { self.wheel(top, self.now) } else if low > 0.0 { self.wheel(low, self.now) }
        }
    }

    /// The window is in use, or another one.
    pub fn front(&mut self, on: bool) {
        if !on {
            self.close();
            self.recording = None;
            if self.focus.as_deref() == Some("apps") {
                self.keep_apps();
            }
        }
        self.moving = true;
    }

    pub fn edit(&mut self, back: bool, by: Step, delete: bool, keep: bool) {
        if let Some(f) = self.field_mut() {
            if delete { f.delete(back, by) } else { f.go(back, by, keep) }
        }
    }

    // ---- For tests ------------------------------------------------------------------------------------------------
    pub fn names(&self) -> Vec<String> {
        self.spots.iter().map(|s| s.name.clone()).collect()
    }

    /// Uses the first thing with this name, as a click would. In an open list that is a choice.
    pub fn use_named(&mut self, name: &str) -> bool {
        if self.is_open() && let Some(i) = self.list.as_ref().and_then(|o| o.choices.iter().position(|c| c.text == name)) {
            self.choose(i);
            return true;
        }
        let Some(s) = self.spots.iter().find(|s| s.name == name).cloned() else { return false };
        self.give(Some(s.id.clone()), false);
        self.use_it(&s);
        true
    }

    pub fn spot_of(&self, name: &str) -> Option<Rect> {
        self.spots.iter().find(|s| s.name == name).map(|s| s.r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some() -> Settings {
        let mut s = Settings::new(1.0);
        s.facts.state = json!({
            "claude": { "status": "ready", "plan": "pro", "model": "opus", "models": [{ "id": "opus", "name": "Opus 5.6", "efforts": ["low", "high"] }, { "id": "haiku", "name": "Haiku 5.5", "efforts": [] }] },
            "local": { "status": "ready", "total": 5e8, "hears": true }, "speaker": { "status": "ready", "done": 2.7e8 }, "update": { "status": "idle", "version": "0.25.0" }, "installed": true
        });
        s.settings(json!({
            "claude": { "model": "opus", "effort": "low" }, "voice": { "key": "F2", "wake": true, "speak": "answers", "who": "af_heart", "rate": 1.05 },
            "approvals": { "send": "ask", "share": "ask", "delete": "ask", "system": "ask" }, "privacy": { "hiddenApps": ["KeePass"], "history": "off" },
            "capture": { "display": "auto", "rate": 30 }, "control": { "cursorSpeed": "natural", "typingDelayMs": 6, "afterTakeover": "wait" }, "maxSteps": 80,
            "ink": "#8b3dff", "cursorInk": "", "shortcut": "CommandOrControl+Shift+Space", "theme": "system", "motion": "on", "lessons": [], "remember": true
        }));
        run(&mut s, 0.0);
        s
    }
    fn run(s: &mut Settings, from: f64) {
        (0..60).for_each(|i| _ = s.frame(from + i as f64 / 60.0));
    }
    fn click(s: &mut Settings, name: &str, now: f64) {
        let r = s.spot_of(name).unwrap_or_else(|| panic!("no {name} in {:?}", s.names()));
        let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        s.moved(x, y);
        s.press(x, y, false, now);
        s.release(x, y, now);
        run(s, now);
    }

    #[test]
    fn it_comes_to_rest() {
        let mut s = some();
        assert!(!s.frame(1.1), "something still moves");
        assert!(s.names().contains(&"Uninstall".into()));
    }

    #[test]
    fn a_model_is_chosen() {
        let mut s = some();
        click(&mut s, "Model", 2.0);
        assert!(s.is_open());
        s.key(Key::Down, 3.0);
        s.key(Key::Enter, 3.0);
        assert_eq!(s.out, [("settings:set".into(), vec![json!({ "claude": { "model": "haiku" } })])]);
        run(&mut s, 3.1);
        assert!(s.list.is_none());
    }

    #[test]
    fn it_goes_to_a_fold_and_opens_it() {
        let mut s = some();
        s.go("permissions", 2.0);
        run(&mut s, 2.0);
        assert_eq!(s.current, "privacy");
        let y = s.spot_of("Permissions").unwrap().y;
        assert!((y - HEAD - 20.0).abs() < 1.0, "{y}");
        s.wheel(-10_000.0, 4.0);
        run(&mut s, 4.0);
        assert_eq!((s.current, s.scroll.to), ("model", 0.0));
    }

    #[test]
    fn something_is_taught() {
        let mut s = some();
        s.go("teach", 2.0);
        run(&mut s, 2.0);
        click(&mut s, "Teach", 3.0);
        // The first one of that name is the section.
        assert!(s.out.is_empty());
        for (name, text) in [("When I say", "homework"), ("Do this", "open Google Classroom")] {
            click(&mut s, name, 4.0);
            s.field_mut().unwrap().insert(text);
        }
        s.key(Key::Enter, 5.0);
        assert_eq!(s.out, [("lesson".into(), vec![json!({ "when": "homework", "then": "open Google Classroom" })])]);
        assert_eq!(s.field().map(|f| f.text.clone()), None);
        assert_eq!(s.focus.as_deref(), Some("when"));
    }

    #[test]
    fn keys_are_taken() {
        let mut s = some();
        s.go("voice", 2.0);
        run(&mut s, 2.0);
        click(&mut s, "Hold to talk", 3.0);
        assert!(s.records());
        s.record("KeyA", false, false, false);
        assert!(s.records() && s.out.is_empty());
        s.record("F8", false, false, false);
        assert_eq!(s.out.pop().unwrap().1, [json!({ "voice": { "key": "F8" } })]);
        s.go("app", 5.0);
        run(&mut s, 5.0);
        click(&mut s, "Shortcut", 6.0);
        s.record("ControlLeft", true, false, false);
        s.record("G", true, false, true);
        assert_eq!(s.out.pop().unwrap().1, [json!({ "shortcut": "CommandOrControl+Shift+G" })]);
    }

    #[test]
    fn the_tab_key_goes_through_everything() {
        let mut s = some();
        let n = s.spots.len();
        for i in 0..n {
            s.key(Key::Tab(false), 2.0 + i as f64);
            run(&mut s, 2.0 + i as f64);
            let r = s.find(s.focus.as_ref().unwrap()).unwrap().r;
            assert!(r.y >= 40.0 && r.y + r.h <= s.size.1, "{:?} {r:?}", s.focus);
        }
        s.key(Key::Tab(false), 2.0 + n as f64);
        assert_eq!(s.focus.as_deref(), Some("go model"));
    }

    #[test]
    fn a_colour_is_slid_to() {
        let mut s = some();
        s.go("ink", 2.0);
        run(&mut s, 2.0);
        let r = s.spot_of("Any other colour").unwrap();
        s.press(r.x + r.w / 2.0, r.y + 12.0, false, 3.0);
        s.moved(r.x + r.w - 11.0, r.y + 12.0);
        s.release(r.x + r.w - 11.0, r.y + 12.0, 3.0);
        assert_eq!(s.out.pop().unwrap().1, [json!({ "ink": page::hue_to_hex(359.0) })]);
    }
}
