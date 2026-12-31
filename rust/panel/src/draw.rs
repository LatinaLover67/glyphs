//! What lies over other people's windows: the agent's cursor with its trail, the marks that say "this screen is being watched",
//! and drawings. Each part is a small picture of its own, because most of the screen stays empty.
//!
//! Places are in units of one screen, as the app counts them. `k` pixels are one unit.
use crate::{
    ease::{Curve, OUT, SETTLE, ease, set_still, still},
    paint::{Layer, Rect, Rgba, blur, icon, rounded},
    panel::shadow,
    text::{Fit, Style, Type},
};
use serde::Deserialize;
use std::rc::Rc;
use tiny_skia::{Path, PathBuilder, Pixmap, Transform};

const EASE: Curve = [0.25, 0.1, 0.25, 1.0];
const EASE_IN: Curve = [0.42, 0.0, 1.0, 1.0];
const EASE_OUT: Curve = [0.0, 0.0, 0.58, 1.0];
const IN_OUT: Curve = [0.42, 0.0, 0.58, 1.0];

/// Where a screen is, in pixels, and how large its units are.
#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
pub struct Place {
    pub id: i64,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub scale: f32,
}

#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Working,
    Yielding,
    Asking,
    Off,
}

#[derive(Deserialize, Clone, Copy)]
pub struct Spot {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Shape {
    Circle { x: f32, y: f32, rx: f32, ry: f32, label: Option<String> },
    Box { x: f32, y: f32, width: f32, height: f32, label: Option<String> },
    Arrow { x1: f32, y1: f32, x2: f32, y2: f32, label: Option<String> },
    Text { x: f32, y: f32, text: String },
}

#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum Event {
    Cursor { x: f32, y: f32, ms: f64, #[serde(default)] label: String, on: Place },
    Press { x: f32, y: f32, count: u32, on: Place },
    Typing { text: String },
    Mode { mode: Mode },
    Target { rect: Option<Spot>, on: Option<Place> },
    Draw { shapes: Vec<Shape>, replace: bool, on: Place },
    Clear {},
    Style { ink: String, still: bool },
}

/// One picture on the screen. The place is in pixels of the whole desktop.
#[derive(Clone)]
pub struct Patch {
    /// The screen, how far up it lies, and which one of these it is.
    pub key: (i64, u8, u32),
    pub x: i32,
    pub y: i32,
    pub opacity: f32,
    pub image: Rc<Pixmap>,
}

/// Goes from one value to another.
#[derive(Clone, Copy)]
struct Way {
    from: f32,
    to: f32,
    at: f64,
    time: f64,
    curve: Curve,
}

impl Way {
    fn new(v: f32, time: f64, curve: Curve) -> Self {
        Self { from: v, to: v, at: -99.0, time, curve }
    }
    fn now(&self, now: f64) -> f32 {
        self.from + (self.to - self.from) * ease(self.curve, (now - self.at) / self.time)
    }
    fn aim(&mut self, to: f32, now: f64) {
        if to != self.to {
            (self.from, self.to, self.at) = (self.now(now), to, now);
        }
    }
    fn moving(&self, now: f64) -> bool {
        !still() && self.from != self.to && now - self.at < self.time
    }
}

struct Flight {
    from: (f32, f32),
    bend: (f32, f32),
    to: (f32, f32),
    at: f64,
    time: f64,
}

#[derive(Clone, Copy)]
struct Step {
    x: f32,
    y: f32,
    at: f64,
    n: u32,
}

struct Plate {
    text: Style,
    fit: Fit,
    room: (f32, f32),
    widest: f32,
}

/// A box of smoked glass with words on it. The picture has `ROOM` on every side for the shadow.
struct Words {
    image: Rc<Pixmap>,
    w: f32,
    h: f32,
}

struct Stroke {
    lines: Vec<Vec<(f32, f32)>>,
    long: f32,
    frame: Rect,
    at: f64,
    image: Option<Rc<Pixmap>>,
    done: bool,
    gone: Option<f64>,
}

struct Note {
    words: Words,
    x: f32,
    y: f32,
    at: f64,
    gone: Option<f64>,
}

struct Pulse {
    frame: Rect,
    wide: f32,
    image: Rc<Pixmap>,
}

struct Screen {
    place: Place,
    letters: Type,
    marks: Way,
    near: Way,
    corners: [Option<Rc<Pixmap>>; 4],
    pos: (f32, f32),
    placed: bool,
    flight: Option<Flight>,
    trail: Vec<Step>,
    steps: u32,
    /// Whether the cursor is there, and how much of it can be seen while the user has the mouse.
    seen: Way,
    hide: Option<f64>,
    arrow: Option<(f32, Rc<Pixmap>)>,
    pressed: f64,
    rings: Vec<(f32, f32, f64, u32)>,
    said: String,
    typing: bool,
    came: f64,
    /// For which words and which look it was made.
    label: Option<((String, bool, bool, bool, u8), Words)>,
    target: Option<Rect>,
    pulse: Option<Pulse>,
    since: f64,
    strokes: Vec<Stroke>,
    notes: Vec<Note>,
}

const TRAIL: f64 = 0.52;
/// So many steps of the trail share one picture. A long way across the screen would be one that is nearly all empty.
const SHARE: u32 = 4;
const ROOM: f32 = 24.0;
/// Around the corner marks and around the cursor.
const GLOW: f32 = 22.0;
const SOFT: f32 = 18.0;
const NOTE_ROOM: f32 = 46.0;
const LEAVES: f64 = 0.14;
const LABEL: Plate = Plate { text: Style { size: 13.0, line: 17.55, weight: 550 }, fit: Fit::End, room: (12.0, 5.0), widest: 250.0 };
const NOTE: Plate = Plate { text: Style { size: 14.0, line: 20.3, weight: 520 }, fit: Fit::Wrap, room: (14.0, 7.0), widest: 300.0 };
const BODY: &str = "M2 2 25.8 9.75 13.7 13.7 9.75 25.8Z";

fn white(a: f32) -> Rgba {
    Rgba(1.0, 1.0, 1.0, a)
}

/// The same picture, out of focus. `sigma` in pixels.
fn unsharp(p: &Pixmap, sigma: f32) -> Rc<Pixmap> {
    let mut out = p.clone();
    let (w, h) = (p.width() as usize, p.height() as usize);
    blur(out.data_mut(), w, h, 4, sigma);
    Rc::new(out)
}

fn smoke(letters: &mut Type, text: &str, on: &Plate, corners: [f32; 4], caret: Option<Rgba>) -> Words {
    let Plate { text: s, fit, room: (px, py), widest } = *on;
    let extra = if caret.is_some() { 4.0 } else { 0.0 };
    let mut b = letters.block(text, s, widest - 2.0 * px - extra, fit);
    // Lines of about the same length look better than a last one with a single word.
    if fit == Fit::Wrap && b.h > s.line * 1.5 {
        let (mut low, mut high) = (b.w / 2.0, b.w);
        for _ in 0..6 {
            let mid = (low + high) / 2.0;
            if letters.block(text, s, mid, fit).h > b.h { low = mid } else { high = mid }
        }
        b = letters.block(text, s, high, fit);
    }
    let (w, h) = (b.w + 2.0 * px + extra, b.h + 2.0 * py);
    let mut to = Layer::new(w + 2.0 * ROOM, h + 2.0 * ROOM, letters.k);
    let r = Rect::new(ROOM, ROOM, w, h);
    let round = corners.iter().fold(0.0f32, |a, &b| a.max(b));
    let dark = shadow(&to, r, round, &[(0.0, 4.0, 7.0, 0.26)]);
    to.px.data_mut().copy_from_slice(&dark);
    if let Some(p) = rounded(r, corners) {
        to.path(&p, Rgba(16.0 / 255.0, 21.0 / 255.0, 28.0 / 255.0, 0.86));
        to.path_gradient(&p, (0.0, ROOM), (0.0, ROOM + h), &[(0.0, white(0.1)), (0.6, white(0.0))]);
    }
    if let Some(p) = rounded(r.inset(0.5), corners.map(|c| c - 0.5)) {
        to.line_gradient(&p, 1.0, (0.0, ROOM), (0.0, ROOM + 5.0), &[(0.0, white(0.33)), (0.25, white(0.31)), (1.0, white(0.18))]);
    }
    letters.draw(&mut to, &b, ROOM + px, ROOM + py, Rgba::hex(0xf5f8fb));
    if let Some(c) = caret {
        to.round(Rect::new(ROOM + px + b.w + 2.0, ROOM + py + 2.5, 2.0, s.size), 0.0, c);
    }
    Words { image: Rc::new(to.px), w, h }
}

/// The mark for the top left. The others are the same, turned.
fn corner() -> Option<Path> {
    const H: f32 = 16.0 * 0.552_284_8;
    let mut p = PathBuilder::new();
    p.move_to(GLOW + 1.0, GLOW + 33.0);
    p.line_to(GLOW + 1.0, GLOW + 17.0);
    p.cubic_to(GLOW + 1.0, GLOW + 17.0 - H, GLOW + 17.0 - H, GLOW + 1.0, GLOW + 17.0, GLOW + 1.0);
    p.line_to(GLOW + 33.0, GLOW + 1.0);
    p.finish()
}

fn curve(a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> Vec<(f32, f32)> {
    (0..=32)
        .map(|i| {
            let t = i as f32 / 32.0;
            let u = 1.0 - t;
            (u * u * a.0 + 2.0 * u * t * b.0 + t * t * c.0, u * u * a.1 + 2.0 * u * t * b.1 + t * t * c.1)
        })
        .collect()
}

fn far(a: (f32, f32), b: (f32, f32)) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

impl Stroke {
    fn new(lines: Vec<Vec<(f32, f32)>>, at: f64) -> Self {
        let long = lines.iter().flat_map(|l| l.windows(2)).map(|w| far(w[0], w[1])).sum();
        let all = || lines.iter().flatten();
        let (x, y) = (all().fold(f32::MAX, |m, p| m.min(p.0)) - 5.0, all().fold(f32::MAX, |m, p| m.min(p.1)) - 5.0);
        let (x2, y2) = (all().fold(f32::MIN, |m, p| m.max(p.0)) + 5.0, all().fold(f32::MIN, |m, p| m.max(p.1)) + 5.0);
        Self { frame: Rect::new(x, y, x2 - x, y2 - y), lines, long, at, image: None, done: false, gone: None }
    }

    /// As much of it as the pen has drawn.
    fn picture(&self, much: f32, ink: Rgba, k: f32) -> Option<Rc<Pixmap>> {
        let (mut left, mut p) = (self.long * much, PathBuilder::new());
        for l in &self.lines {
            if left <= 0.0 {
                break;
            }
            p.move_to(l[0].0 - self.frame.x, l[0].1 - self.frame.y);
            for w in l.windows(2) {
                let d = far(w[0], w[1]);
                let t = if d > left { left / d } else { 1.0 };
                p.line_to(w[0].0 + (w[1].0 - w[0].0) * t - self.frame.x, w[0].1 + (w[1].1 - w[0].1) * t - self.frame.y);
                left -= d;
                if left <= 0.0 {
                    break;
                }
            }
        }
        let p = p.finish()?;
        let mut to = Layer::new(self.frame.w, self.frame.h, k);
        // White underneath keeps it readable on any background.
        to.line(&p, 7.0, white(0.9), Transform::identity());
        to.line(&p, 3.5, ink, Transform::identity());
        Some(Rc::new(to.px))
    }
}

/// How long until something has to be drawn again.
struct Next(f64);
impl Next {
    fn within(&mut self, seconds: f64) {
        self.0 = self.0.min(seconds.max(0.0));
    }
}

impl Screen {
    fn new(place: Place) -> Self {
        Self {
            place,
            letters: Type::new(place.scale),
            marks: Way::new(0.0, 0.35, EASE),
            near: Way::new(0.0, 0.5, OUT),
            corners: [None, None, None, None],
            pos: (0.0, 0.0),
            placed: false,
            flight: None,
            trail: Vec::new(),
            steps: 0,
            seen: Way::new(0.0, 0.25, EASE),
            hide: None,
            arrow: None,
            pressed: -9.0,
            rings: Vec::new(),
            said: String::new(),
            typing: false,
            came: -9.0,
            label: None,
            target: None,
            pulse: None,
            since: 0.0,
            strokes: Vec::new(),
            notes: Vec::new(),
        }
    }

    fn size(&self) -> (f32, f32) {
        (self.place.width as f32 / self.place.scale, self.place.height as f32 / self.place.scale)
    }

    /// The colour or the size of things is another one now.
    fn renew(&mut self) {
        self.corners = [None, None, None, None];
        (self.arrow, self.label, self.pulse) = (None, None, None);
        for s in &mut self.strokes {
            s.done = false;
        }
    }

    fn mode(&mut self, m: Mode, now: f64) {
        self.marks.aim(match m { Mode::Off => 0.0, Mode::Yielding => 0.35, _ => 1.0 }, now);
        self.near.aim(if m == Mode::Off { 0.0 } else { 1.0 }, now);
        if m == Mode::Off {
            self.target = None;
            self.hide = self.hide.or(Some(now + 0.26));
            return;
        }
        self.hide = None;
        if self.seen.to > 0.0 {
            self.seen.aim(if m == Mode::Yielding { 0.4 } else { 1.0 }, now);
        }
    }

    fn fly(&mut self, to: (f32, f32), ms: f64, now: f64) {
        if !self.placed || still() || ms <= 0.0 {
            (self.pos, self.placed, self.flight) = (to, true, None);
            return;
        }
        let (from, d) = (self.pos, far(self.pos, to));
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        // A slight arc reads as a hand; a ruler-straight line reads as a script.
        let bend = (40.0 / (d + 1.0)).min(0.12) * if dx > 0.0 { -1.0 } else { 1.0 };
        self.flight = Some(Flight { from, to, bend: (from.0 + dx / 2.0 - dy * bend, from.1 + dy / 2.0 + dx * bend), at: now, time: ms / 1000.0 });
    }

    fn note(&mut self, text: &str, x: f32, y: f32, i: usize, middle: bool, now: f64) {
        let words = smoke(&mut self.letters, text, &NOTE, [16.0; 4], None);
        let (w, h) = self.size();
        let left = if middle { x - words.w / 2.0 } else { x };
        let x = left.min(w - words.w - 8.0).max(8.0);
        let y = y.min(h - words.h - 8.0).max(8.0);
        self.notes.push(Note { words, x, y, at: now + if still() { 0.0 } else { i as f64 * 0.16 + 0.22 }, gone: None });
    }

    fn draw(&mut self, shapes: Vec<Shape>, now: f64) {
        let high = self.size().1;
        for (i, s) in shapes.into_iter().enumerate() {
            let at = now + if still() { 0.0 } else { i as f64 * 0.16 };
            match s {
                Shape::Text { x, y, text } => self.note(&text, x, y, i, false, now),
                Shape::Circle { x, y, rx, ry, label } => {
                    // Slightly off-round, with an overlap where the ends meet, like a pen circle.
                    let line = (0..=72).map(|i| {
                        let part = i as f32 / 72.0;
                        let a = -2.2 + part * std::f32::consts::TAU * 1.06;
                        let drift = 3.0 * (a * 2.0 + 0.6).sin() * (ry / 40.0).min(1.0) + 3.0 * part;
                        (x + a.cos() * (rx + drift), y + a.sin() * (ry + drift))
                    });
                    self.strokes.push(Stroke::new(vec![line.collect()], at));
                    if let Some(l) = label.filter(|l| !l.is_empty()) {
                        let below = y + ry + NOTE_ROOM < high;
                        self.note(&l, x, if below { y + ry + 12.0 } else { y - ry - NOTE_ROOM }, i, true, now);
                    }
                }
                Shape::Box { x, y, width, height, label } => {
                    let (g, r) = (5.0, 7.0);
                    let (l, t, right, low) = (x - g, y - g, x + width + g, y + height + g);
                    let mut line = vec![(l + r, t)];
                    for (corner, end) in [((right, t), (right, t + r)), ((right, low), (right - r, low)), ((l, low), (l, low - r)), ((l, t), (l + r, t))] {
                        let before = match (corner.0 == right, corner.1 == t) {
                            (true, true) => (right - r, t),
                            (true, false) => (right, low - r),
                            (false, false) => (l + r, low),
                            (false, true) => (l, t + r),
                        };
                        line.extend(curve(before, corner, end));
                    }
                    self.strokes.push(Stroke::new(vec![line], at));
                    if let Some(text) = label.filter(|l| !l.is_empty()) {
                        let below = low + NOTE_ROOM < high;
                        self.note(&text, x + width / 2.0, if below { low + 9.0 } else { t - NOTE_ROOM + 6.0 }, i, true, now);
                    }
                }
                Shape::Arrow { x1, y1, x2, y2, label } => {
                    let (dx, dy) = (x2 - x1, y2 - y1);
                    let d = dx.hypot(dy).max(1.0);
                    let c = (x1 + dx / 2.0 - dy * 0.14, y1 + dy / 2.0 + dx * 0.14);
                    let (a, head) = ((y2 - c.1).atan2(x2 - c.0), (d * 0.35).min(18.0));
                    let wing = |o: f32| (x2 - (a + o).cos() * head, y2 - (a + o).sin() * head);
                    self.strokes.push(Stroke::new(vec![curve((x1, y1), c, (x2, y2)), vec![wing(0.5), (x2, y2), wing(-0.5)]], at));
                    if let Some(l) = label.filter(|l| !l.is_empty()) {
                        self.note(&l, x1, if dy > 0.0 { y1 - NOTE_ROOM + 6.0 } else { y1 + 8.0 }, i, true, now);
                    }
                }
            }
        }
    }

    fn clear(&mut self, now: f64) {
        if still() {
            self.strokes.clear();
            self.notes.clear();
            return;
        }
        // What has not begun to show does not have to leave.
        self.strokes.retain(|s| s.at <= now);
        self.notes.retain(|n| n.at <= now);
        self.strokes.iter_mut().for_each(|s| s.gone = s.gone.or(Some(now)));
        self.notes.iter_mut().for_each(|n| n.gone = n.gone.or(Some(now)));
    }

    fn frame(&mut self, now: f64, ink: Rgba, out: &mut Vec<Patch>, next: &mut Next) {
        let (k, (w, h), place) = (self.place.scale, self.size(), self.place);
        self.letters.tidy();
        let mut put = |level: u8, n: u32, x: f32, y: f32, opacity: f32, image: &Rc<Pixmap>| {
            if opacity > 0.004 {
                let at = |v: f32, from: i32| from + (v * k).round() as i32;
                out.push(Patch { key: (place.id, level, n), x: at(x, place.x), y: at(y, place.y), opacity: opacity.min(1.0), image: image.clone() });
            }
        };

        // The corner marks.
        let (solid, away) = (self.marks.now(now), (1.0 - self.near.now(now)) * 12.0);
        if self.marks.moving(now) || self.near.moving(now) {
            next.within(0.0);
        }
        if solid > 0.0 {
            let (left, right) = (9.0 - GLOW + away, w - 43.0 - GLOW - away);
            let (top, low) = (9.0 - GLOW + away, h - 43.0 - GLOW - away);
            for (n, (x, y)) in [(left, top), (right, top), (right, low), (left, low)].into_iter().enumerate() {
                let image = self.corners[n].get_or_insert_with(|| {
                    let size = 34.0 + 2.0 * GLOW;
                    let turn = Transform::from_rotate_at(90.0 * n as f32, size / 2.0, size / 2.0);
                    let line = |c: Rgba| {
                        let mut l = Layer::new(size, size, k);
                        if let Some(p) = corner() {
                            l.line(&p, 2.0, c, turn);
                        }
                        l
                    };
                    let mut to = line(ink.fade(0.55));
                    to.px = to.blurred(7.0);
                    to.put(&line(Rgba(0.0, 0.0, 0.0, 0.5)).blurred(1.0), 0.0, 0.0, 1.0);
                    to.put(&line(ink).px, 0.0, 0.0, 1.0);
                    Rc::new(to.px)
                });
                put(0, n as u32, x, y, solid, image);
            }
        }

        // Where the cursor is, and what it leaves behind.
        if let Some(f) = &self.flight {
            let t = ((now - f.at) / f.time).clamp(0.0, 1.0) as f32;
            let (e, u) = (1.0 - (1.0 - t).powi(3), (1.0 - t).powi(3));
            let on = |a: f32, b: f32, c: f32| u * u * a + 2.0 * u * e * b + e * e * c;
            self.pos = (on(f.from.0, f.bend.0, f.to.0), on(f.from.1, f.bend.1, f.to.1));
            self.steps += 1;
            self.trail.push(Step { x: self.pos.0, y: self.pos.1, at: now, n: self.steps });
            if t >= 1.0 {
                self.flight = None;
            }
        }
        self.trail.retain(|s| now - s.at < TRAIL);
        if self.flight.is_some() || !self.trail.is_empty() {
            next.within(0.0);
        }
        for part in self.trail.windows(2).collect::<Vec<_>>().chunk_by(|a, b| a[1].n / SHARE == b[1].n / SHARE) {
            let all = || part.iter().flat_map(|s| s.iter());
            let (x, y) = (all().fold(f32::MAX, |m, p| m.min(p.x)) - 3.0, all().fold(f32::MAX, |m, p| m.min(p.y)) - 3.0);
            let (x2, y2) = (all().fold(f32::MIN, |m, p| m.max(p.x)) + 3.0, all().fold(f32::MIN, |m, p| m.max(p.y)) + 3.0);
            let mut to = Layer::new(x2 - x, y2 - y, k);
            for s in part {
                let life = (1.0 - (now - s[1].at) / TRAIL) as f32;
                let mut p = PathBuilder::new();
                p.move_to(s[0].x - x, s[0].y - y);
                p.line_to(s[1].x - x, s[1].y - y);
                if let Some(p) = p.finish() {
                    to.line(&p, 0.5 + life * 3.5, ink.fade(life * 0.8), Transform::identity());
                }
            }
            put(1, part[0][1].n / SHARE, x, y, 1.0, &Rc::new(to.px));
        }

        // Drawings, as if by hand.
        let left = |gone: Option<f64>| gone.map_or(1.0, |g| 1.0 - ease(EASE_IN, (now - g) / LEAVES));
        self.strokes.retain(|s| s.gone.is_none_or(|g| now - g < LEAVES));
        self.notes.retain(|n| n.gone.is_none_or(|g| now - g < LEAVES));
        for (n, s) in self.strokes.iter_mut().enumerate() {
            if now < s.at {
                next.within(s.at - now);
                continue;
            }
            if !s.done {
                let much = ease(OUT, (now - s.at) / 0.5);
                s.image = s.picture(much, ink, k);
                s.done = much >= 1.0;
            }
            if !s.done || s.gone.is_some() {
                next.within(0.0);
            }
            if let Some(i) = &s.image {
                put(2, n as u32, s.frame.x, s.frame.y, left(s.gone), i);
            }
        }
        for (i, n) in self.notes.iter().enumerate() {
            if now < n.at {
                next.within(n.at - now);
                continue;
            }
            let e = ease(OUT, (now - n.at) / 0.34);
            if e < 1.0 || n.gone.is_some() {
                next.within(0.0);
            }
            let soft = (1.0 - e) * 8.0;
            let (x, y) = (n.x - ROOM, n.y - ROOM + (1.0 - e) * 8.0);
            if soft * k > 0.4 {
                put(3, i as u32, x, y, e * left(n.gone), &unsharp(&n.words.image, soft * k));
            } else {
                put(3, i as u32, x, y, left(n.gone), &n.words.image);
            }
        }

        // What it asks about.
        if let Some(r) = self.target {
            // Half a period to the widest, and back again.
            let part = (now - self.since).rem_euclid(1.3) / 0.65;
            let wide = if still() { 0.0 } else { (ease(IN_OUT, if part < 1.0 { part } else { 2.0 - part }) * 28.0).round() / 4.0 };
            if self.pulse.as_ref().is_none_or(|p| p.wide != wide || p.frame != r) {
                let mut to = Layer::new(r.w + 20.0, r.h + 20.0, k);
                let at = Rect::new(10.0, 10.0, r.w, r.h);
                if wide > 0.0 {
                    to.frame(at.inset(-wide / 2.0), 11.0 + wide / 2.0, wide, ink.fade(0.24));
                }
                to.frame(at.inset(-0.75), 11.75, 1.5, white(0.85));
                to.frame(at.inset(3.25), 7.75, 1.5, white(0.85));
                to.frame(at.inset(1.25), 9.75, 2.5, ink);
                self.pulse = Some(Pulse { frame: r, wide, image: Rc::new(to.px) });
            }
            if let Some(p) = &self.pulse {
                put(4, 0, r.x - 10.0, r.y - 10.0, 1.0, &p.image);
            }
            if !still() {
                next.within(0.033);
            }
        } else {
            self.pulse = None;
        }

        // The cursor, with what it is doing.
        if let Some(at) = self.hide {
            if now >= at {
                self.hide = None;
                self.seen.aim(0.0, now);
                self.said.clear();
                (self.typing, self.placed) = (false, false);
            } else {
                next.within(at - now);
            }
        }
        let seen = self.seen.now(now);
        if self.seen.moving(now) {
            next.within(0.0);
        }
        if seen > 0.0 {
            let t = (now - self.pressed) / 0.3;
            let small = if still() || !(0.0..1.0).contains(&t) {
                1.0
            } else {
                next.within(0.0);
                if t < 0.35 { 1.0 - 0.2 * ease(SETTLE, t / 0.35) } else { 0.8 + 0.2 * ease(SETTLE, (t - 0.35) / 0.65) }
            };
            if self.arrow.as_ref().is_none_or(|a| a.0 != small) {
                self.arrow = Some((small, Rc::new(arrow(small, ink, k))));
            }
            // The hotspot is exact.
            if let Some((_, i)) = &self.arrow {
                put(5, 0, self.pos.0 - SOFT - 3.0, self.pos.1 - SOFT - 3.0, seen, i);
            }
        }
        if seen > 0.0 && !self.said.is_empty() {
            let (flip, above) = (self.pos.0 > w - 280.0, self.pos.1 > h - 80.0);
            // On, half, off, half.
            let phase = if self.typing && !still() { ((now - self.came).max(0.0) / 0.225) as u64 % 4 } else { 0 } as u8;
            if self.typing && !still() {
                next.within(0.225 - (now - self.came).max(0.0) % 0.225 + 0.002);
            }
            let key = (self.said.clone(), self.typing, flip, above, phase);
            if self.label.as_ref().is_none_or(|l| l.0 != key) {
                let corners = if flip { [15.0, 5.0, 15.0, 15.0] } else { [5.0, 15.0, 15.0, 15.0] };
                let caret = self.typing.then(|| ink.fade([1.0, 0.5, 0.0, 0.5][phase as usize]));
                self.label = Some((key, smoke(&mut self.letters, &self.said, &LABEL, corners, caret)));
            }
            if let Some((_, l)) = &self.label {
                let x = if flip { self.pos.0 - 10.0 - l.w } else { self.pos.0 + 33.0 };
                let y = if above { self.pos.1 - 10.0 - l.h } else { self.pos.1 + 33.0 };
                // New words come into focus.
                let e = if self.typing { 1.0 } else { ease(EASE_OUT, (now - self.came) / 0.22) };
                if e < 1.0 {
                    next.within(0.0);
                    put(5, 1, x - ROOM, y - ROOM, seen * e, &unsharp(&l.image, (1.0 - e) * 5.0 * k));
                } else {
                    put(5, 1, x - ROOM, y - ROOM, seen, &l.image);
                }
            }
        } else {
            self.label = None;
        }

        // Where it clicked.
        self.rings.retain(|r| now - r.2 < 0.46);
        for &(x, y, at, n) in &self.rings {
            next.within(0.0);
            let e = ease(OUT, (now - at) / 0.46);
            let (r, mut to) = (3.0 + 21.0 * e, Layer::new(54.0, 54.0, k));
            to.dot(27.0, 27.0, r, ink.fade(1.0 - 0.9 * e));
            to.ring(27.0, 27.0, r + 0.5, 1.0, white(1.0 - e));
            put(6, n, x - 27.0, y - 27.0, 1.0 - e, &Rc::new(to.px));
        }
    }
}

fn arrow(small: f32, ink: Rgba, k: f32) -> Pixmap {
    let size = 44.0 + 2.0 * SOFT;
    let hot = SOFT + 3.0;
    let s = 44.0 / 28.0 * small;
    let place = Transform::from_scale(s, s).post_translate(hot - 3.0 * small, hot - 3.0 * small);
    let Some(p) = icon(BODY).and_then(|p| p.transform(place)) else { return Layer::new(size, size, k).px };
    let mut body = Layer::new(size, size, k);
    body.path(&p, ink);
    body.line(&p, 2.0 * s, white(1.0), Transform::identity());
    let mut dark = Layer::new(size, size, k);
    let black = Rgba(0.0, 0.0, 0.0, 0.36);
    dark.path(&p, black);
    dark.line(&p, 2.0 * s, Rgba(0.0, 0.0, 0.0, 1.0), Transform::identity());
    // Where the fill and its edge lie on each other it must not get any darker.
    dark.px.data_mut().iter_mut().skip(3).step_by(4).for_each(|a| *a = if *a > 91 { 92 } else { *a });
    let mut to = Layer::new(size, size, k);
    to.put(&dark.blurred(5.0), 0.0, 2.0, 1.0);
    to.put(&body.px, 0.0, 0.0, 1.0);
    let at = |v: f32| v * s + hot - 3.0 * small;
    to.path_gradient(&p, (at(2.0), at(2.0)), (at(25.8), at(25.8)), &[(0.0, white(0.5)), (0.55, white(0.0))]);
    to.px
}

/// All screens.
pub struct Over {
    screens: Vec<Screen>,
    ink: Rgba,
    mode: Mode,
    /// Where the cursor was last.
    last: Option<i64>,
    rings: u32,
}

impl Over {
    pub fn new() -> Self {
        Self { screens: Vec::new(), ink: Rgba::hex(0x8b3dff), mode: Mode::Off, last: None, rings: 0 }
    }

    fn on(&mut self, place: Place) -> &mut Screen {
        let i = match self.screens.iter().position(|s| s.place.id == place.id) {
            Some(i) => i,
            None => {
                self.screens.push(Screen::new(place));
                self.screens.len() - 1
            }
        };
        let s = &mut self.screens[i];
        if s.place != place {
            s.place = place;
            s.letters.scale(place.scale);
            s.renew();
        }
        s
    }

    pub fn take(&mut self, e: Event, now: f64) {
        match e {
            Event::Cursor { x, y, ms, label, on } => {
                if let Some(last) = self.last.filter(|&l| l != on.id) {
                    self.screens.iter_mut().filter(|s| s.place.id == last).for_each(|s| s.mode(Mode::Off, now));
                }
                self.last = Some(on.id);
                let mode = self.mode;
                let s = self.on(on);
                s.hide = None;
                s.seen.aim(if mode == Mode::Yielding { 0.4 } else { 1.0 }, now);
                if mode != Mode::Off {
                    s.mode(mode, now);
                }
                if !label.is_empty() && s.said != label {
                    (s.said, s.came) = (label, now);
                }
                s.typing = false;
                s.fly((x, y), ms, now);
            }
            Event::Press { x, y, count, on } => {
                let first = self.rings + 1;
                self.rings += count.min(3);
                let s = self.on(on);
                s.pressed = now;
                if !still() {
                    s.rings.extend((0..count.min(3)).map(|i| (x, y, now + i as f64 * 0.09, first + i)));
                }
            }
            Event::Typing { text } => {
                for s in &mut self.screens {
                    s.typing = !text.is_empty();
                    if s.typing {
                        (s.said, s.came) = (text.clone(), now);
                    }
                }
            }
            Event::Mode { mode } => {
                self.mode = mode;
                let last = self.last;
                for s in self.screens.iter_mut().filter(|s| mode == Mode::Off || Some(s.place.id) == last) {
                    s.mode(mode, now);
                }
            }
            Event::Target { rect, on } => {
                self.screens.iter_mut().for_each(|s| s.target = None);
                if let (Some(r), Some(on)) = (rect, on) {
                    let s = self.on(on);
                    (s.target, s.since) = (Some(Rect::new(r.x - 5.0, r.y - 5.0, r.width + 10.0, r.height + 10.0)), now);
                }
            }
            Event::Draw { shapes, replace, on } => {
                if replace {
                    self.screens.iter_mut().for_each(|s| s.clear(now));
                }
                self.on(on).draw(shapes, now);
            }
            Event::Clear {} => self.screens.iter_mut().for_each(|s| s.clear(now)),
            Event::Style { ink, still } => {
                set_still(still);
                self.ink = Rgba::parse(&ink).unwrap_or(self.ink);
                self.screens.iter_mut().for_each(Screen::renew);
            }
        }
    }

    /// Everything there is to see now, from the bottom to the top, and how long it can stay like this.
    pub fn frame(&mut self, now: f64) -> (Vec<Patch>, Option<f64>) {
        let (mut out, mut next) = (Vec::new(), Next(f64::INFINITY));
        for s in &mut self.screens {
            s.frame(now, self.ink, &mut out, &mut next);
        }
        (out, next.0.is_finite().then_some(next.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ON: &str = r#""on":{"id":1,"x":0,"y":0,"width":1600,"height":900,"scale":1.0}"#;
    fn over(events: &[&str]) -> Over {
        let mut o = Over::new();
        for e in events {
            o.take(serde_json::from_str(&e.replace("ON", ON)).unwrap(), 0.0);
        }
        o
    }
    fn levels(p: &[Patch]) -> Vec<u8> {
        let mut l: Vec<u8> = p.iter().map(|p| p.key.1).collect();
        l.dedup();
        l
    }

    #[test]
    fn it_flies_with_a_trail_and_comes_to_rest() {
        let mut o = over(&[r##"{"t":"style","ink":"#8b3dff","still":false}"##, r#"{"t":"cursor","x":100,"y":100,"ms":0,"label":"Looking",ON}"#, r#"{"t":"mode","mode":"working"}"#]);
        o.take(serde_json::from_str(&format!(r#"{{"t":"cursor","x":900,"y":500,"ms":300,"label":"Press Send",{ON}}}"#)).unwrap(), 0.0);
        let (mut most, mut wide) = (0, 0);
        for i in 1..15 {
            let (p, next) = o.frame(i as f64 / 60.0);
            assert_eq!(next, Some(0.0));
            most = most.max(p.iter().filter(|p| p.key.1 == 1).count());
            wide = wide.max(p.iter().map(|p| p.image.width()).max().unwrap());
        }
        assert!(most > 1 && wide < 700, "{most} parts, {wide} wide");
        for i in 15..90 {
            o.frame(i as f64 / 60.0);
        }
        let (p, next) = o.frame(2.0);
        assert_eq!((levels(&p), next), (vec![0, 5], None), "nothing is left to do");
        let arrow = p.iter().find(|p| p.key.1 == 5 && p.key.2 == 0).unwrap();
        assert_eq!((arrow.x, arrow.y), (900 - 21, 500 - 21), "the tip is where it clicks");
        // The label stays on the screen at the right edge.
        o.take(serde_json::from_str(&format!(r#"{{"t":"cursor","x":1590,"y":890,"ms":0,"label":"",{ON}}}"#)).unwrap(), 2.0);
        let (p, _) = o.frame(2.1);
        let label = p.iter().find(|p| p.key.1 == 5 && p.key.2 == 1).unwrap();
        assert!(label.x + (label.image.width() as i32) < 1610 && label.y < 860, "{} {}", label.x, label.y);
        o.take(serde_json::from_str(r#"{"t":"mode","mode":"off"}"#).unwrap(), 3.0);
        for i in 0..60 {
            o.frame(3.0 + i as f64 / 60.0);
        }
        let (p, next) = o.frame(4.1);
        assert!(p.is_empty() && next.is_none());
    }

    #[test]
    fn drawings_come_one_after_the_other_and_go() {
        let mut o = over(&[r#"{"t":"draw","replace":true,"shapes":[{"kind":"box","x":100,"y":100,"width":300,"height":40,"label":"Who it goes to"},{"kind":"circle","x":600,"y":850,"rx":80,"ry":30,"label":"Press this when you are ready"},{"kind":"arrow","x1":100,"y1":300,"x2":400,"y2":500},{"kind":"text","x":20,"y":20,"text":"Hello"}],ON}"#]);
        assert_eq!(o.frame(0.05).0.len(), 1);
        for i in 0..90 {
            o.frame(i as f64 / 60.0);
        }
        let (p, next) = o.frame(1.6);
        assert_eq!((p.iter().filter(|p| p.key.1 == 2).count(), p.iter().filter(|p| p.key.1 == 3).count(), next), (3, 3, None));
        let frame = &p[0];
        assert_eq!((frame.x, frame.y, frame.image.width(), frame.image.height()), (90, 90, 320, 60));
        // There is no room below the circle.
        assert!(p.iter().any(|p| p.key.1 == 3 && p.y > 700 && p.y < 820));
        o.take(Event::Clear {}, 2.0);
        assert!(o.frame(2.07).0[0].opacity < 1.0);
        assert!(o.frame(2.2).0.is_empty());
    }

    #[test]
    fn what_it_asks_about_is_framed_until_it_is_answered() {
        let mut o = over(&[r#"{"t":"target","rect":{"x":200,"y":300,"width":120,"height":36},ON}"#]);
        let (p, next) = o.frame(0.1);
        assert_eq!((p.len(), p[0].x, p[0].y, next), (1, 185, 285, Some(0.033)));
        o.take(serde_json::from_str(r#"{"t":"target","rect":null}"#).unwrap(), 1.0);
        assert!(o.frame(1.1).0.is_empty());
    }

    #[test]
    fn without_movement_everything_is_there_at_once() {
        let mut o = over(&[r##"{"t":"style","ink":"#00aa55","still":true}"##, r#"{"t":"draw","replace":true,"shapes":[{"kind":"box","x":10,"y":10,"width":30,"height":40,"label":"Here"}],ON}"#]);
        let (p, next) = o.frame(0.0);
        assert_eq!((p.len(), next), (2, None));
        set_still(false);
    }
}
