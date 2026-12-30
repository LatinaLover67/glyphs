//! The panel: what is where, and how it moves. Knows nothing about the system it runs on.
use crate::{
    field::Field,
    paint::{Layer, Rect, Rgba, blur, cover},
    state::State,
    text::{Block, Fit, Style, Type},
};
use std::{collections::HashMap, rc::Rc};

/// The window. The panel stands at its lower edge, and the room around it is for the shadow.
pub const WINDOW: (f32, f32) = (508.0, 680.0);
pub const ROOM: f32 = 32.0;
const W: f32 = WINDOW.0 - 2.0 * ROOM;
const ROUND: f32 = 27.0;
const LOG: f32 = 340.0;

const MIC: &str = "M10 2.5a2.6 2.6 0 0 0-2.6 2.6v4.4a2.6 2.6 0 0 0 5.2 0V5.1A2.6 2.6 0 0 0 10 2.5ZM4.8 9.2a5.2 5.2 0 0 0 10.4 0M10 14.4v3.1";
const GEAR: &str = "M8.62 4.26L8.76 2.20A7.9 7.9 0 0 1 11.24 2.20L11.38 4.26A5.9 5.9 0 0 1 13.08 4.97L13.08 4.97L14.64 3.61A7.9 7.9 0 0 1 16.39 5.36L15.03 6.92A5.9 5.9 0 0 1 15.74 8.62L15.74 8.62L17.80 8.76A7.9 7.9 0 0 1 17.80 11.24L15.74 11.38A5.9 5.9 0 0 1 15.03 13.08L15.03 13.08L16.39 14.64A7.9 7.9 0 0 1 14.64 16.39L13.08 15.03A5.9 5.9 0 0 1 11.38 15.74L11.38 15.74L11.24 17.80A7.9 7.9 0 0 1 8.76 17.80L8.62 15.74A5.9 5.9 0 0 1 6.92 15.03L6.92 15.03L5.36 16.39A7.9 7.9 0 0 1 3.61 14.64L4.97 13.08A5.9 5.9 0 0 1 4.26 11.38L4.26 11.38L2.20 11.24A7.9 7.9 0 0 1 2.20 8.76L4.26 8.62A5.9 5.9 0 0 1 4.97 6.92L4.97 6.92L3.61 5.36A7.9 7.9 0 0 1 5.36 3.61L6.92 4.97A5.9 5.9 0 0 1 8.62 4.26ZM10 7.5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5Z";
const SEND: &str = "M10 16V4.5M5.2 9.2 10 4.4l4.8 4.8";
const CHEVRON: &str = "m6 8 4 4 4-4";
const CHECK: &str = "m4.5 10.5 3.7 3.7 7.3-8";
const CLOSE: &str = "m5.5 5.5 9 9M14.5 5.5l-9 9";
const PLUS: &str = "M10 4.5v11M4.5 10h11";
const CLIP: &str = "m16.8 9.3-6.62 6.62a4.32 4.32 0 0 1-6.11-6.11l6.62-6.62a2.88 2.88 0 0 1 4.08 4.08l-6.62 6.62a1.44 1.44 0 0 1-2.04-2.04l6.11-6.11";
const DOC: &str = "M5 2.5h6.5L15 6v11.5H5V2.5ZM11.5 2.5V6H15M7.8 10h4.4M7.8 13.2h4.4";
const PAUSE: &str = "M7.2 5v10M12.8 5v10";
#[cfg(test)]
pub const ICONS: [&str; 10] = [MIC, GEAR, SEND, CHEVRON, CHECK, CLOSE, PLUS, CLIP, DOC, PAUSE];

const BODY: Style = Style { size: 14.0, line: 20.3, weight: 400 };
const SMALL: Style = Style { size: 13.0, line: 18.85, weight: 400 };
const LIVE: Style = Style { weight: 550, ..BODY };
const BUTTON: Style = Style { weight: 600, ..BODY };
const ENTRY: Style = Style { size: 15.0, line: 22.0, weight: 400 };

/// What can be pressed.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Hit {
    Talk,
    Files,
    Entry,
    Send,
    New,
    Model,
    Settings,
    Close,
    Pause,
    Stop,
    Resume,
    Connect,
    Allow(bool),
    Option(usize),
    Remove(usize),
    Fix(String),
    Log,
}

struct Look {
    tint: Rgba,
    opaque: Rgba,
    text: Rgba,
    muted: Rgba,
    fill: Rgba,
    strong: Rgba,
    solid: Rgba,
    on_solid: Rgba,
    good: Rgba,
    on_good: Rgba,
    bad: Rgba,
    sheen: Rgba,
    rim: [(f32, Rgba); 4],
}

fn look(dark: bool) -> Look {
    let ink = |a: f32| Rgba(16.0 / 255.0, 24.0 / 255.0, 34.0 / 255.0, a);
    let white = |a: f32| Rgba::grey(255, a);
    if dark {
        Look {
            tint: Rgba::hex(0x0e1218).fade(0.72),
            opaque: Rgba::hex(0x151a21),
            text: Rgba::hex(0xf5f8fb),
            muted: Rgba::hex(0xd5dce3),
            fill: white(0.09),
            strong: white(0.16),
            solid: Rgba::hex(0xffffff),
            on_solid: Rgba::hex(0x10161d),
            good: Rgba::hex(0x5fd9aa),
            on_good: Rgba::hex(0x06281b),
            bad: Rgba::hex(0xffa396),
            sheen: white(0.07),
            rim: [(0.0, white(0.5)), (0.34, white(0.12)), (0.7, white(0.08)), (1.0, white(0.28))],
        }
    } else {
        Look {
            tint: Rgba::hex(0xf8fafc).fade(0.72),
            opaque: Rgba::hex(0xf4f6f9),
            text: Rgba::hex(0x10161d),
            muted: Rgba::hex(0x36424e),
            fill: ink(0.07),
            strong: ink(0.12),
            solid: Rgba::hex(0x10161d),
            on_solid: Rgba::hex(0xffffff),
            good: Rgba::hex(0x0a7350),
            on_good: Rgba::hex(0xffffff),
            bad: Rgba::hex(0xa51d16),
            sheen: white(0.5),
            rim: [(0.0, white(0.95)), (0.34, white(0.4)), (0.7, ink(0.12)), (1.0, white(0.7))],
        }
    }
}

// ---- Movement -----------------------------------------------------------------------------------
type Curve = [f64; 4];
const OUT: Curve = [0.22, 1.0, 0.36, 1.0];
const AWAY: Curve = [0.5, 0.0, 0.9, 0.5];
const SETTLE: Curve = [0.3, 1.36, 0.5, 1.0];

/// The same curves as in CSS.
fn ease([x1, y1, x2, y2]: Curve, x: f64) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let at = |a: f64, b: f64, t: f64| 3.0 * a * t * (1.0 - t).powi(2) + 3.0 * b * t * t * (1.0 - t) + t.powi(3);
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..24 {
        let mid = (low + high) / 2.0;
        if at(x1, x2, mid) < x { low = mid } else { high = mid }
    }
    at(y1, y2, (low + high) / 2.0) as f32
}

/// A number on its way to another one.
#[derive(Clone, Copy)]
struct Glide {
    from: f32,
    to: f32,
    at: f64,
}

impl Glide {
    const TIME: f64 = 0.38;
    fn still(v: f32) -> Self {
        Self { from: v, to: v, at: -9.0 }
    }
    fn now(&self, now: f64) -> f32 {
        self.from + (self.to - self.from) * ease(OUT, (now - self.at) / Self::TIME)
    }
    fn aim(&mut self, to: f32, now: f64) {
        if (to - self.to).abs() > 0.01 {
            *self = Self { from: self.now(now), to, at: now };
        }
    }
    fn moving(&self, now: f64) -> bool {
        self.from != self.to && now - self.at < Self::TIME
    }
}

/// One part of the panel, such as the conversation or the bar. A part keeps its picture, so only what changed is drawn again.
#[derive(Default)]
struct Part {
    id: String,
    seen: Option<Layer>,
    hits: Vec<(Rect, Hit)>,
    h: f32,
    /// How far its lower edge is from the panel's.
    low: Option<Glide>,
    since: f64,
    gone: Option<(Layer, f32, f64)>,
    stale: bool,
}

/// A pixel of the light around the edge: which one, its place on the wheel, and how much of it is covered.
type Dot = (u32, u8, u8);

const PARTS: usize = 7;
const P_LOG: usize = 0;
const P_CONNECT: usize = 1;
const P_ASK: usize = 2;
const P_OPTIONS: usize = 3;
const P_STATUS: usize = 4;
const P_FILES: usize = 5;
const P_BAR: usize = 6;

/// Where the panel is in its window, for the glass behind it.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Shown {
    pub rect: Rect,
    pub radius: f32,
    pub opacity: f32,
    /// It wants to be drawn again right away.
    pub moving: bool,
}

pub struct Panel {
    pub state: State,
    pub field: Field,
    pub ink: Rgba,
    pub dark: bool,
    pub focused: bool,
    /// How loud the microphone is, from 0 to 1.
    pub heard: f32,
    pub letters: Type,
    parts: [Part; PARTS],
    height: Glide,
    came: f64,
    leaving: Option<f64>,
    over: Option<Hit>,
    down: Option<Hit>,
    warm: HashMap<Hit, f32>,
    hits: Vec<(Rect, Hit)>,
    said: HashMap<String, Vec<f64>>,
    begun: HashMap<String, f64>,
    scroll: f32,
    rows: Glide,
    tall: f32,
    live: [(String, f64); 2],
    sent: Option<(String, f64)>,
    hint: [(String, f64); 2],
    done: Option<f64>,
    level: f32,
    last: f64,
    glow: Glide,
    ring: Option<((u32, u32), Vec<Dot>)>,
    shadow: Option<((u32, u32), Vec<u8>)>,
    clip: Option<((u32, u32), tiny_skia::Mask)>,
    /// The bare glass, for this size and look.
    plate: Option<((u32, u32, bool, bool), tiny_skia::Pixmap)>,
    sheet: Layer,
    began: bool,
}

impl Panel {
    pub fn new(k: f32, dark: bool, ink: Rgba, now: f64) -> Self {
        Self {
            state: State::default(),
            field: Field::default(),
            ink,
            dark,
            focused: false,
            heard: 0.0,
            letters: Type::new(k),
            parts: Default::default(),
            height: Glide::still(54.0),
            came: now,
            leaving: None,
            over: None,
            down: None,
            warm: HashMap::new(),
            hits: Vec::new(),
            said: HashMap::new(),
            begun: HashMap::new(),
            scroll: 0.0,
            rows: Glide::still(0.0),
            tall: 0.0,
            live: Default::default(),
            sent: None,
            hint: Default::default(),
            done: None,
            level: 0.0,
            last: now,
            glow: Glide::still(0.0),
            ring: None,
            shadow: None,
            clip: None,
            plate: None,
            sheet: Layer::new(WINDOW.0, WINDOW.1, k),
            began: false,
        }
    }

    pub fn scale(&mut self, k: f32) {
        if k == self.letters.k {
            return;
        }
        self.letters.scale(k);
        (self.ring, self.shadow, self.clip, self.plate) = (None, None, None, None);
        self.sheet = Layer::new(WINDOW.0, WINDOW.1, k);
        self.refresh();
    }

    pub fn refresh(&mut self) {
        for p in &mut self.parts {
            p.stale = true;
        }
    }

    pub fn arrive(&mut self, now: f64) {
        (self.came, self.leaving) = (now, None);
    }
    pub fn leave(&mut self, now: f64) {
        self.leaving = Some(now);
    }
    pub fn left(&self, now: f64) -> bool {
        self.leaving.is_some_and(|t| now - t > 0.14)
    }

    pub fn show(&mut self, s: State, now: f64) {
        let was = std::mem::replace(&mut self.state, s);
        for m in &self.state.messages {
            let words = m.text.split_whitespace().count();
            let seen = self.said.entry(m.id.clone()).or_default();
            let from = seen.len();
            if !self.began {
                seen.resize(words, -9.0);
                self.begun.insert(m.id.clone(), -9.0);
            } else {
                self.begun.entry(m.id.clone()).or_insert(now);
                seen.truncate(words);
                for i in from..words {
                    seen.push(now + (i - from).min(60) as f64 * 0.009);
                }
            }
        }
        let ids: Vec<&String> = self.state.messages.iter().map(|m| &m.id).collect();
        self.said.retain(|k, _| ids.contains(&k));
        self.begun.retain(|k, _| ids.contains(&k));
        if was.messages.len() != self.state.messages.len() {
            self.scroll = 0.0;
        }
        // For a moment after a task ended by itself, not after a stop or an error.
        if self.state.running() {
            self.done = None;
        } else if was.running() && self.state.messages.last().is_some_and(|m| m.role == "agent") {
            self.done = Some(now);
        }
        self.began = true;
        self.refresh();
    }

    // ---- The mouse ------------------------------------------------------------------------------
    pub fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        self.hits.iter().rev().find(|(r, _)| r.holds(x, y)).map(|(_, h)| h.clone())
    }
    /// Whether that changed anything.
    pub fn hover(&mut self, h: Option<Hit>) -> bool {
        let new = h != self.over;
        if new {
            self.over = h;
            self.refresh();
        }
        new
    }
    pub fn press(&mut self, h: Option<Hit>) {
        self.down = h;
        self.refresh();
    }
    pub fn is_down(&self, h: &Hit) -> bool {
        self.down.as_ref() == Some(h)
    }
    pub fn wheel(&mut self, by: f32) {
        self.scroll = (self.scroll + by).clamp(0.0, (self.tall - LOG).max(0.0));
        self.parts[P_LOG].stale = true;
    }
    pub fn typed(&mut self) {
        self.parts[P_BAR].stale = true;
    }
    /// Where in the text a click falls.
    pub fn point(&mut self, x: f32, y: f32) -> usize {
        let Some(r) = self.hits.iter().find(|(_, h)| *h == Hit::Entry).map(|(r, _)| *r) else { return 0 };
        let b = self.entry(r.w);
        b.byte(x - r.x - 6.0, y - r.y - 8.0 + (b.h - self.entry_room(&b)).max(0.0), ENTRY.line)
    }
    /// Takes what was typed, and lets it fall away.
    pub fn send(&mut self, now: f64) -> String {
        let text = self.field.take();
        if !text.is_empty() {
            self.sent = Some((text.clone(), now));
        }
        self.typed();
        text
    }

    fn warmth(&mut self, h: &Hit, dt: f32) -> f32 {
        let to = if self.over.as_ref() == Some(h) { 1.0 } else { 0.0 };
        let v = self.warm.entry(h.clone()).or_insert(0.0);
        *v += (to - *v).clamp(-dt / 0.14, dt / 0.14);
        *v
    }
    fn pressed(&self, h: &Hit) -> bool {
        self.down.as_ref() == Some(h) && self.over.as_ref() == Some(h)
    }

    fn entry(&mut self, w: f32) -> Rc<Block> {
        let text = self.field.text.clone();
        self.letters.block(&text, ENTRY, w - 12.0, Fit::Wrap)
    }
    fn entry_room(&self, b: &Block) -> f32 {
        b.h.min(116.0)
    }

    // ---- The parts ------------------------------------------------------------------------------
    fn id(&self, part: usize) -> String {
        let s = &self.state;
        let on = |yes: bool, id: &str| if yes { id.to_owned() } else { String::new() };
        match part {
            P_LOG => on(!s.messages.is_empty() || !s.plan.is_empty(), "log"),
            P_CONNECT => on(!s.ready(), "connect"),
            P_ASK => s.approval.as_ref().map_or(String::new(), |a| format!("ask {}", a.id)),
            P_OPTIONS => s.question.as_ref().filter(|q| !q.options.is_empty()).map_or(String::new(), |q| format!("options {}", q.id)),
            P_STATUS => on(s.running() || self.listening() || self.done.is_some(), "status"),
            P_FILES => on(!s.files.is_empty(), "files"),
            _ => "bar".into(),
        }
    }
    fn listening(&self) -> bool {
        !matches!(self.state.voice.status.as_str(), "" | "off")
    }
    fn recording(&self) -> bool {
        matches!(self.state.voice.status.as_str(), "listening" | "starting")
    }

    fn sheet(&self, h: f32) -> Layer {
        Layer::new(W, h, self.letters.k)
    }

    /// A button with words in it. Gives back where it ends.
    #[allow(clippy::too_many_arguments)]
    fn button(&mut self, to: &mut Layer, hits: &mut Vec<(Rect, Hit)>, x: f32, y: f32, words: &str, main: bool, small: bool, h: Hit, dt: f32) -> f32 {
        let l = look(self.dark);
        let (style, pad, tall) = if small { (Style { weight: 600, ..SMALL }, 13.0, 28.0) } else { (BUTTON, 17.0, 36.0) };
        let b = self.letters.block(words, style, 360.0, Fit::End);
        let r = Rect::new(x, y, b.w + 2.0 * pad, tall);
        let (warm, down) = (self.warmth(&h, dt), self.pressed(&h));
        let shape = if down { r.inset(0.6) } else { r };
        let c = if main { l.solid.fade(1.0 - 0.12 * warm) } else { l.fill.mix(l.strong, warm) };
        to.round(shape, tall / 2.0, c);
        self.letters.draw(to, &b, x + pad, y + (tall - style.line) / 2.0, if main { l.on_solid } else { l.text });
        hits.push((r, h));
        x + r.w
    }

    #[allow(clippy::too_many_arguments)]
    fn round_button(&mut self, to: &mut Layer, hits: &mut Vec<(Rect, Hit)>, x: f32, y: f32, d: &str, h: Hit, dt: f32) {
        let l = look(self.dark);
        let (warm, down) = (self.warmth(&h, dt), self.pressed(&h));
        let r = Rect::new(x, y, 38.0, 38.0);
        let shape = if down { r.inset(1.2) } else { r };
        let on = h == Hit::Talk && self.recording();
        let (back, front) = if on {
            (self.ink, Rgba::hex(0xffffff))
        } else if h == Hit::Send {
            (l.solid, l.on_solid)
        } else {
            (l.fill.fade(warm), l.muted.mix(l.text, warm))
        };
        to.round(shape, 19.0, back);
        to.icon(d, x + 9.0, y + 9.0, 20.0, front);
        hits.push((r, h));
    }

    fn log(&mut self, now: f64) -> (Layer, Vec<(Rect, Hit)>, bool) {
        let l = look(self.dark);
        let most = self.letters.block("0", BODY, 99.0, Fit::Wrap).w * 44.0;
        let (messages, plan) = (self.state.messages.clone(), self.state.plan.clone());
        let mut tall = 20.0;
        let mut rows = Vec::new();
        for m in &messages {
            let user = m.role == "user";
            let style = if m.role == "notice" { SMALL } else { BODY };
            let b = self.letters.block(m.text.trim_end(), style, (if user { most - 26.0 } else { most }).min(W - 44.0), Fit::Wrap);
            let named: Vec<_> = m.files.iter().map(|f| f.name.clone()).collect();
            let files = (!named.is_empty()).then(|| self.letters.block(&named.join(", "), SMALL, most - 26.0, Fit::End));
            let mut h = if m.text.is_empty() { 0.0 } else { b.h };
            h += files.as_ref().map_or(0.0, |f| f.h);
            if user {
                h += 14.0;
            }
            if m.fix.is_some() {
                h += 2.0 + style.line;
            }
            rows.push((tall, h, b, files));
            tall += h + 11.0;
        }
        if plan.is_empty() {
            tall -= 11.0;
        }
        let plan_at = tall + 4.0;
        if !plan.is_empty() {
            tall = plan_at + plan.len() as f32 * (SMALL.line + 6.0) - 6.0 + 2.0;
        }
        tall += 6.0;
        if self.tall > 0.0 && (tall - self.tall).abs() > 0.5 {
            let left = self.rows.now(now) + tall - self.tall;
            self.rows = Glide { from: if left > 0.0 { left } else { 0.0 }, to: 0.0, at: now };
        }
        self.tall = tall;
        let h = tall.min(LOG);
        let mut to = self.sheet(h);
        let mut hits = vec![(Rect::new(0.0, 0.0, W, h), Hit::Log)];
        let up = h - tall + self.rows.now(now) + self.scroll;
        let mut moving = self.rows.moving(now);
        for (m, (y, rh, b, files)) in messages.iter().zip(rows) {
            let y = y + up;
            if y > h || y + rh < 0.0 {
                continue;
            }
            let user = m.role == "user";
            let begun = self.begun.get(&m.id).copied().unwrap_or(-9.0);
            let come = if m.role == "agent" { 1.0 } else { ease(OUT, (now - begun) / 0.34) };
            moving |= m.role != "agent" && now - begun < 0.34;
            let (mut x, mut ty) = (22.0, y + 8.0 * (1.0 - come));
            if user {
                let w = b.w.max(files.as_ref().map_or(0.0, |f| f.w)) + 26.0;
                x = W - 22.0 - w;
                to.round_each(Rect::new(x, ty, w, rh), [16.0, 16.0, 5.0, 16.0], l.fill.fade(come));
                x += 13.0;
                ty += 7.0;
            }
            if let Some(f) = files {
                self.letters.draw(&mut to, &f, x, ty, l.muted.fade(come));
                ty += f.h;
            }
            let c = match m.role.as_str() {
                "notice" => l.muted,
                "error" => l.bad,
                _ => l.text,
            }
            .fade(come);
            if m.role == "agent" {
                let times = self.said.get(&m.id).cloned().unwrap_or_default();
                moving |= times.iter().any(|t| now - t < 0.34);
                self.letters.draw_by(&mut to, &b, x, ty, |_| c, |i| {
                    let e = times.get(i).map_or(1.0, |t| ease(OUT, (now - t) / 0.34));
                    (e, 3.0 * (1.0 - e))
                });
            } else {
                self.letters.draw(&mut to, &b, x, ty, c);
            }
            if let Some(fix) = &m.fix {
                let words = match fix.as_str() {
                    "model" => "Connect Claude",
                    "permissions" => "Open permissions",
                    "voice" => "Open voice settings",
                    "teach" => "See what you taught me",
                    "quicker" => "Switch to the quick one",
                    "undo" => "Undo",
                    "timers" => "See all of them",
                    _ => "Stop the sound",
                };
                let w = self.letters.block(words, SMALL, 300.0, Fit::End);
                let at = ty + b.h + 2.0;
                self.letters.draw(&mut to, &w, x, at, l.text.fade(come));
                to.round(Rect::new(x, at + 16.5, w.w, 1.0), 0.5, l.muted.fade(0.7 * come));
                hits.push((Rect::new(x, at, w.w, SMALL.line), Hit::Fix(fix.clone())));
            }
        }
        for (i, s) in plan.iter().enumerate() {
            let y = plan_at + up + i as f32 * (SMALL.line + 6.0);
            let (doing, cy) = (s.status == "doing", y + 9.5);
            match s.status.as_str() {
                "done" => to.icon(CHECK, 22.0, cy - 6.5, 13.0, l.muted),
                "doing" => {
                    to.dot(28.5, cy, 5.5, self.ink.fade(0.3));
                    to.dot(28.5, cy, 2.5, self.ink);
                }
                _ => to.ring(28.5, cy, 3.1, 1.2, l.muted),
            }
            let style = if doing { Style { weight: 550, ..SMALL } } else { SMALL };
            let b = self.letters.block(&s.title, style, W - 66.0, Fit::End);
            self.letters.draw(&mut to, &b, 44.0, y, if doing { l.text } else { l.muted });
        }
        if tall > LOG {
            to.fade_top(20.0);
            // Where one is in it, but only for someone who looks.
            if self.scroll > 0.0 {
                let bar = (LOG / tall * (LOG - 30.0)).max(24.0);
                let at = 24.0 + (LOG - 30.0 - bar) * (1.0 - self.scroll / (tall - LOG));
                to.round(Rect::new(W - 7.0, at, 4.0, bar), 2.0, l.strong);
            }
        }
        (to, hits, moving)
    }

    fn ask(&mut self, dt: f32) -> (Layer, Vec<(Rect, Hit)>, bool) {
        let l = look(self.dark);
        let a = self.state.approval.clone().unwrap_or_default();
        let head = self.letters.block(&format!("{}?", a.action), Style { size: 16.0, line: 20.8, weight: 620 }, W - 44.0, Fit::Wrap);
        let why = self.letters.block(&a.reason, BODY, W - 44.0, Fit::Wrap);
        let what = a.detail.as_ref().map(|d| self.letters.block(d, BODY, W - 70.0, Fit::Wrap));
        let room = what.as_ref().map_or(0.0, |b| (b.h + 18.0).min(120.0) + 11.0);
        let mut to = self.sheet(16.0 + head.h + 3.0 + why.h + room + 14.0 + 36.0 + 6.0);
        let mut hits = Vec::new();
        let mut y = 16.0;
        self.letters.draw(&mut to, &head, 22.0, y, l.text);
        y += head.h + 3.0;
        self.letters.draw(&mut to, &why, 22.0, y, l.muted);
        y += why.h;
        if let Some(b) = what {
            let r = Rect::new(22.0, y + 11.0, W - 44.0, room - 11.0);
            let mut inside = Layer::new(r.w, r.h, self.letters.k);
            inside.round(Rect::new(0.0, 0.0, r.w, r.h), 12.0, l.fill);
            self.letters.draw(&mut inside, &b, 13.0, 9.0, l.text);
            to.put(&inside.px, r.x, r.y, 1.0);
        }
        y += room + 14.0;
        let x = self.button(&mut to, &mut hits, 22.0, y, "Allow", true, false, Hit::Allow(true), dt);
        self.button(&mut to, &mut hits, x + 8.0, y, "Don’t allow", false, false, Hit::Allow(false), dt);
        (to, hits, false)
    }

    fn connect(&mut self, dt: f32) -> (Layer, Vec<(Rect, Hit)>, bool) {
        let l = look(self.dark);
        let head = self.letters.block("Connect your Claude plan", Style { size: 16.0, line: 20.8, weight: 620 }, W - 44.0, Fit::Wrap);
        let why = self.letters.block("It does the thinking for Glyphs. What you ask, the files you give it, and pictures of your screen during a task go to Anthropic.", BODY, W - 44.0, Fit::Wrap);
        let mut to = self.sheet(16.0 + head.h + 3.0 + why.h + 14.0 + 36.0 + 6.0);
        let mut hits = Vec::new();
        self.letters.draw(&mut to, &head, 22.0, 16.0, l.text);
        self.letters.draw(&mut to, &why, 22.0, 19.0 + head.h, l.muted);
        let y = 33.0 + head.h + why.h;
        self.button(&mut to, &mut hits, 22.0, y, "Connect", true, false, Hit::Connect, dt);
        (to, hits, false)
    }

    fn options(&mut self, dt: f32) -> (Layer, Vec<(Rect, Hit)>, bool) {
        let list = self.state.question.clone().unwrap_or_default().options;
        let mut places = Vec::new();
        let (mut x, mut y) = (22.0, 6.0);
        for o in &list {
            let w = self.letters.block(o, BUTTON, 360.0, Fit::End).w + 34.0;
            if x > 22.0 && x + w > W - 22.0 {
                (x, y) = (22.0, y + 44.0);
            }
            places.push((x, y));
            x += w + 8.0;
        }
        let mut to = self.sheet(y + 42.0);
        let mut hits = Vec::new();
        for (i, (o, (x, y))) in list.iter().zip(places).enumerate() {
            self.button(&mut to, &mut hits, x, y, o, false, false, Hit::Option(i), dt);
        }
        (to, hits, false)
    }

    fn status(&mut self, now: f64, dt: f32) -> (Layer, Vec<(Rect, Hit)>, bool) {
        let l = look(self.dark);
        let s = self.state.clone();
        let mut to = self.sheet(40.0);
        let mut hits = Vec::new();
        let (y, mid) = (10.0 + (30.0 - LIVE.line) / 2.0, 25.0);
        if !s.running() && !self.listening() {
            let e = ease(SETTLE, (now - self.done.unwrap_or(-9.0)) / 0.4);
            to.dot(32.0, mid, 10.0 * e, l.good.fade(e.min(1.0)));
            to.icon(CHECK, 32.0 - 6.5 * e, mid - 6.5 * e, 13.0 * e, l.on_good.fade(e.min(1.0)));
            let b = self.letters.block("Done", LIVE, 200.0, Fit::End);
            self.letters.draw(&mut to, &b, 54.0, y, l.text);
            return (to, hits, e != 1.0);
        }
        let caption = !s.voice.caption.is_empty();
        let words = match s.voice.status.as_str() {
            "starting" => "Starting the microphone".into(),
            _ if caption => s.voice.caption.clone(),
            "transcribing" => "Writing that down".into(),
            _ if self.listening() => "Listening".into(),
            _ => s.status.clone(),
        };
        let mut right = W - 22.0;
        let waiting = matches!(s.phase.as_str(), "user" | "paused");
        if waiting {
            let label = if s.phase == "user" { "Hand back" } else { "Resume" };
            let w = self.letters.block(label, Style { weight: 600, ..SMALL }, 200.0, Fit::End).w + 26.0;
            self.button(&mut to, &mut hits, right - w, mid - 14.0, label, true, true, Hit::Resume, dt);
            right -= w + 12.0;
        } else if let Some(t) = s.task.filter(|t| t.steps > 0 && s.phase != "idle") {
            let b = self.letters.block(&format!("Step {}", t.steps), Style { size: 12.5, line: 18.1, weight: 400 }, 99.0, Fit::End);
            self.letters.draw(&mut to, &b, right - b.w, mid - 9.05, l.muted);
            right -= b.w + 12.0;
        }
        if self.recording() {
            self.wave(&mut to, right - 72.0, mid - 11.0, now);
            right -= 84.0;
        }
        if self.live[1].0 != words {
            self.live.swap(0, 1);
            self.live[0].1 = now;
            // What is being said grows, it does not change.
            let jump = !caption && !self.live[0].0.is_empty();
            self.live[1] = (words, if jump { now } else { -9.0 });
            if !jump {
                self.live[0].0.clear();
            }
        }
        let busy = s.phase == "thinking" || matches!(s.voice.status.as_str(), "transcribing" | "starting");
        let (style, fit) = if caption { (BODY, Fit::Start) } else { (LIVE, Fit::End) };
        let gone = ease(AWAY, (now - self.live[0].1) / 0.12);
        if gone < 1.0 && !self.live[0].0.is_empty() {
            let b = self.letters.block(&self.live[0].0.clone(), LIVE, right - 22.0, Fit::End);
            self.letters.draw(&mut to, &b, 22.0, y - 4.0 * gone, l.text.fade(1.0 - gone));
        }
        let come = ease(OUT, (now - self.live[1].1 - 0.07) / 0.24);
        let b = self.letters.block(&self.live[1].0.clone(), style, right - 22.0, fit);
        if busy && !caption {
            // One soft-edged highlight sweeping through the letters.
            let wide = b.w * 2.6;
            let from = 22.0 - (wide - b.w) * (1.0 - (now / 1.7).fract() as f32);
            self.letters.draw_by(&mut to, &b, 22.0, y + 4.0 * (1.0 - come), |x| {
                let t = (x - from) / wide;
                l.muted.fade(0.62).mix(l.text, (1.0 - (t - 0.5).abs() / 0.12).clamp(0.0, 1.0)).fade(come)
            }, |_| (1.0, 0.0));
        } else {
            self.letters.draw(&mut to, &b, 22.0, y + 4.0 * (1.0 - come), l.text.fade(come));
        }
        (to, hits, busy || self.recording() || come < 1.0 || gone < 1.0)
    }

    /// The microphone is open: two soft lines that swell with your voice.
    fn wave(&mut self, to: &mut Layer, x: f32, y: f32, now: f64) {
        let time = (now % 1000.0) as f32;
        for (k, speed, solid, width) in [(0.21f32, 6.0f32, 0.4, 1.2), (0.15, -5.0, 1.0, 1.8)] {
            let mut p = tiny_skia::PathBuilder::new();
            for i in 1..72 {
                let f = i as f32;
                let up = (f * k + time * speed).sin() * (std::f32::consts::PI * f / 72.0).sin().powi(2) * (1.2 + self.level * 8.0);
                if i == 1 { p.move_to(x + f, y + 11.0 + up) } else { p.line_to(x + f, y + 11.0 + up) }
            }
            if let Some(p) = p.finish() {
                to.line(&p, width, self.ink.fade(solid), tiny_skia::Transform::identity());
            }
        }
    }

    fn files(&mut self, dt: f32) -> (Layer, Vec<(Rect, Hit)>, bool) {
        let l = look(self.dark);
        let list = self.state.files.clone();
        let mut places = Vec::new();
        let (mut x, mut y) = (14.0, 12.0);
        for f in &list {
            let b = self.letters.block(&f.name, SMALL, 184.0 - 73.0, Fit::End);
            let w = b.w + 9.0 + 17.0 + 7.0 + 7.0 + 21.0;
            if x > 14.0 && x + w > W - 14.0 {
                (x, y) = (14.0, y + 40.0);
            }
            places.push((x, y, w, b));
            x += w + 6.0;
        }
        let mut to = self.sheet(y + 34.0);
        let mut hits = Vec::new();
        for (i, (x, y, w, b)) in places.into_iter().enumerate() {
            to.round(Rect::new(x, y, w, 34.0), 11.0, l.fill);
            to.icon(DOC, x + 9.0, y + 8.5, 17.0, l.muted);
            self.letters.draw(&mut to, &b, x + 33.0, y + 7.6, l.text);
            let h = Hit::Remove(i);
            let warm = self.warmth(&h, dt);
            let r = Rect::new(x + w - 28.0, y + 5.0, 24.0, 24.0);
            to.round(r, 12.0, l.strong.fade(warm));
            to.icon(CLOSE, r.x + 5.0, r.y + 5.0, 14.0, l.muted.mix(l.text, warm));
            hits.push((r, h));
        }
        (to, hits, false)
    }

    fn bar(&mut self, now: f64, dt: f32) -> (Layer, Vec<(Rect, Hit)>, bool) {
        let l = look(self.dark);
        let s = self.state.clone();
        let (running, ready) = (s.running(), s.ready());
        let has_log = !s.messages.is_empty() || !s.plan.is_empty();
        let sending = !self.field.text.trim().is_empty() || !s.files.is_empty();
        let waiting = matches!(s.phase.as_str(), "user" | "paused");
        let model = s.claude.models.iter().find(|m| m.id == s.claude.model).filter(|_| ready && !running);
        let name = model.map(|m| self.letters.block(m.name.split(' ').next().unwrap_or(""), Style { size: 13.5, line: 19.6, weight: 550 }, 120.0, Fit::End));
        let model_w = name.as_ref().map_or(0.0, |b| b.w + 10.0 + 3.0 + 16.0 + 8.0);
        let stop = self.letters.block("Stop", BUTTON, 99.0, Fit::End);
        let stop_w = 14.0 + 10.0 + 8.0 + stop.w + 16.0;

        // The rightmost control is always the one that matters now.
        let mut list: Vec<(Hit, f32)> = Vec::new();
        if sending {
            if model.is_some() { list.push((Hit::Model, model_w)); }
            list.push((Hit::Send, 38.0));
        } else if running {
            if !waiting && !matches!(s.phase.as_str(), "approval" | "question") { list.push((Hit::Pause, 38.0)); }
            list.push((Hit::Stop, stop_w));
        } else {
            if has_log { list.push((Hit::New, 38.0)); }
            if model.is_some() { list.push((Hit::Model, model_w)); }
            list.push((Hit::Settings, 38.0));
            list.push((Hit::Close, 38.0));
        }
        let wide: f32 = list.iter().map(|c| c.1 + 2.0).sum::<f32>() - 2.0;
        let (left, right) = (8.0 + 38.0 + 2.0 + 38.0 + 2.0, W - 8.0 - wide);
        let field = Rect::new(left, 8.0, right - 2.0 - left, 0.0);
        let typed = self.entry(field.w);
        let room = self.entry_room(&typed);
        let field = Rect { h: room + 16.0, ..field };
        let mut to = self.sheet(field.h + 16.0);
        let mut hits = vec![(field, Hit::Entry)];
        let y = 8.0 + field.h - 38.0;
        self.round_button(&mut to, &mut hits, 8.0, y, MIC, Hit::Talk, dt);
        self.round_button(&mut to, &mut hits, 48.0, y, CLIP, Hit::Files, dt);

        let hint = if !self.field.text.is_empty() || self.sent.as_ref().is_some_and(|t| now - t.1 < 0.3) { "" }
            else if !ready { "Connect Claude to start" }
            else if !s.files.is_empty() { "What about it?" }
            else if s.question.is_some() { "Type your answer" }
            else if running { "Change direction" }
            else if self.recording() { "Speak now" }
            else if has_log { "What next?" }
            else { "What should I do?" };
        if self.hint[1].0 != hint {
            self.hint.swap(0, 1);
            self.hint[0].1 = now;
            self.hint[1] = (hint.into(), if self.last == self.came { -9.0 } else { now });
        }
        let gone = ease(AWAY, (now - self.hint[0].1) / 0.12);
        let come = ease(OUT, (now - self.hint[1].1 - 0.07) / 0.24);
        for (i, solid, low) in [(0, if self.field.text.is_empty() { 1.0 - gone } else { 0.0 }, -4.0 * gone), (1, come, 4.0 * (1.0 - come))] {
            if solid > 0.0 && !self.hint[i].0.is_empty() {
                let b = self.letters.block(&self.hint[i].0.clone(), ENTRY, field.w - 8.0, Fit::End);
                self.letters.draw(&mut to, &b, field.x + 6.0, field.y + 8.0 + low, l.muted.fade(solid));
            }
        }
        if !self.field.text.is_empty() || self.focused {
            let mut inside = Layer::new(field.w, field.h, self.letters.k);
            let (cx, cy) = typed.caret(self.field.at);
            let over = (typed.h - room).max(0.0);
            // The caret stays in sight, and that is usually the end.
            let up = over.min(cy);
            let (a, b) = self.field.range();
            if a != b {
                let (from, till) = (typed.caret(a), typed.caret(b));
                let mut row = from.1;
                while row <= till.1 + 0.5 {
                    let x0 = if row == from.1 { from.0 } else { 0.0 };
                    let x1 = if row + 0.5 >= till.1 { till.0 } else { typed.w };
                    inside.round(Rect::new(6.0 + x0, 8.0 + row - up, (x1 - x0).max(3.0), ENTRY.line), 3.0, self.ink.fade(0.32));
                    row += ENTRY.line;
                }
            }
            self.letters.draw(&mut inside, &typed, 6.0, 8.0 - up, l.text);
            if self.focused && a == b && (now * 1.0 / 0.53) as i64 % 2 == 0 {
                inside.round(Rect::new(6.0 + cx, 8.0 + cy - up + 2.0, 1.2, 18.0), 0.6, l.text);
            }
            if over > 0.0 {
                inside.wipe(Rect::new(0.0, 0.0, field.w, 6.0));
                inside.wipe(Rect::new(0.0, field.h - 6.0, field.w, 6.0));
            }
            to.put(&inside.px, field.x, field.y, 1.0);
        }
        let mut falling = false;
        if let Some((text, at)) = self.sent.clone() {
            falling = now - at < 0.42;
            if falling {
                let b = self.letters.block(&text, ENTRY, field.w - 12.0, Fit::Wrap);
                let place = field.y + field.h - 8.0 - b.h;
                self.letters.draw_by(&mut to, &b, field.x + 6.0, place, |_| l.text, |i| {
                    let e = ease(AWAY, (now - at - i.min(12) as f64 * 0.012) / 0.26);
                    (1.0 - e, 9.0 * e)
                });
            } else {
                self.sent = None;
            }
        }

        let mut x = right;
        for (h, w) in list {
            match h {
                Hit::Model => {
                    let b = name.clone().expect("measured above");
                    let warm = self.warmth(&h, dt);
                    let c = l.muted.mix(l.text, warm);
                    to.round(Rect::new(x, y, w, 38.0), 19.0, l.fill.fade(warm));
                    self.letters.draw(&mut to, &b, x + 10.0, y + 9.2, c);
                    to.icon(CHEVRON, x + w - 24.0, y + 11.0, 16.0, l.muted);
                    hits.push((Rect::new(x, y, w, 38.0), h));
                }
                Hit::Stop => {
                    let warm = self.warmth(&h, dt);
                    let r = Rect::new(x, y, w, 38.0);
                    to.round(if self.pressed(&h) { r.inset(1.0) } else { r }, 19.0, l.strong.mix(l.solid, warm));
                    to.round(Rect::new(x + 14.0, y + 14.0, 10.0, 10.0), 3.0, self.ink);
                    self.letters.draw(&mut to, &stop, x + 32.0, y + 8.85, l.text.mix(l.on_solid, warm));
                    hits.push((r, h));
                }
                _ => {
                    let d = match h {
                        Hit::Send => SEND,
                        Hit::Pause => PAUSE,
                        Hit::New => PLUS,
                        Hit::Settings => GEAR,
                        _ => CLOSE,
                    };
                    self.round_button(&mut to, &mut hits, x, y, d, h, dt);
                }
            }
            x += w + 2.0;
        }
        (to, hits, falling || come < 1.0 || gone < 1.0)
    }

    // ---- One picture ----------------------------------------------------------------------------
    pub fn frame(&mut self, now: f64) -> Shown {
        self.letters.tidy();
        let k = self.letters.k;
        let dt = (now - self.last).clamp(0.0, 0.05) as f32;
        self.level += (self.heard - self.level) * (dt * 16.0).min(1.0);
        self.heard *= (1.0 - dt * 5.0).max(0.0);
        let cooling: Vec<Hit> = self.warm.iter().filter(|(h, v)| **v != if self.over.as_ref() == Some(*h) { 1.0 } else { 0.0 }).map(|(h, _)| h.clone()).collect();
        if self.done.is_some_and(|t| now - t > 1.9) {
            self.done = None;
        }
        let mut moving = !cooling.is_empty() || self.done.is_some();
        if moving {
            self.parts[P_CONNECT..].iter_mut().for_each(|p| p.stale = true);
        }

        // What changed is drawn anew, and what left keeps its last picture for a moment.
        for i in 0..PARTS {
            let id = self.id(i);
            if id != self.parts[i].id {
                let p = &mut self.parts[i];
                if let (Some(seen), Some(low)) = (p.seen.take(), p.low) {
                    p.gone = Some((seen, low.now(now), now));
                }
                *p = Part { id: id.clone(), since: if self.last == self.came { -9.0 } else { now }, stale: true, gone: p.gone.take(), ..Part::default() };
                if i == P_LOG {
                    (self.tall, self.rows, self.scroll) = (0.0, Glide::still(0.0), 0.0);
                }
            }
            if id.is_empty() || !self.parts[i].stale {
                continue;
            }
            let (layer, hits, more) = match i {
                P_LOG => self.log(now),
                P_CONNECT => self.connect(dt),
                P_ASK => self.ask(dt),
                P_OPTIONS => self.options(dt),
                P_STATUS => self.status(now, dt),
                P_FILES => self.files(dt),
                _ => self.bar(now, dt),
            };
            let p = &mut self.parts[i];
            p.h = layer.px.height() as f32 / k;
            (p.seen, p.hits, p.stale) = (Some(layer), hits, more);
            moving |= more;
        }
        if self.focused && self.field.at == self.field.from {
            self.parts[P_BAR].stale = true; // the caret blinks
        }

        let mut low = 0.0;
        for p in self.parts.iter_mut().rev() {
            if p.seen.is_some() {
                p.low.get_or_insert(Glide::still(low)).aim(low, now);
                moving |= p.low.is_some_and(|g| g.moving(now));
                low += p.h;
            }
        }
        if self.last == self.came {
            self.height = Glide::still(low);
        }
        self.height.aim(low, now);
        moving |= self.height.moving(now);
        let h = (self.height.now(now) * k).round() / k;
        let rect = Rect::new(ROOM, WINDOW.1 - ROOM - h, W, h);

        // The parts, on a sheet of their own, so that nothing sticks out of the panel.
        let mut body = Layer::new(W, h, k);
        self.hits.clear();
        for p in &mut self.parts {
            if let Some((layer, at, since)) = &p.gone {
                let e = ease(OUT, (now - since) / 0.11);
                if e < 1.0 {
                    let y = h - at - layer.px.height() as f32 / k + 4.0 * e;
                    body.put(&layer.blurred(6.0 * e), 0.0, y, 1.0 - e);
                    moving = true;
                } else {
                    p.gone = None;
                }
            }
            let (Some(layer), Some(at)) = (&p.seen, &p.low) else { continue };
            let y = h - at.now(now) - p.h;
            let e = ease(OUT, (now - p.since - 0.04) / 0.32);
            if e < 1.0 {
                body.put(&layer.blurred(8.0 * (1.0 - e)), 0.0, y + 8.0 * (1.0 - e), e);
                moving = true;
            } else {
                body.put(&layer.px, 0.0, y, 1.0);
            }
            self.hits.extend(p.hits.iter().map(|(r, hit)| (r.moved(rect.x, rect.y + y), hit.clone())));
        }

        let l = look(self.dark);
        let size = (body.px.width(), body.px.height());
        let all = Rect::new(0.0, 0.0, W, h);
        let kind = (size.0, size.1, self.dark, self.state.glass);
        if self.plate.as_ref().is_none_or(|p| p.0 != kind) {
            let mut bare = Layer::new(W, h, k);
            bare.round(all, ROUND, if self.state.glass { l.tint } else { l.opaque });
            if self.state.glass {
                bare.round_gradient(all, ROUND, (0.0, 0.0), (0.0, 72.0), &[(0.0, l.sheen), (1.0, l.sheen.fade(0.0))]);
            }
            self.plate = Some((kind, bare.px));
        }
        if self.clip.as_ref().is_none_or(|c| c.0 != size) {
            let whole = tiny_skia::IntSize::from_wh(size.0, size.1).expect("a size above zero");
            self.clip = Some((size, tiny_skia::Mask::from_vec(cover(size.0, size.1, all, ROUND, k), whole).expect("the right size")));
        }
        let mut card = Layer { px: self.plate.as_ref().expect("made above").1.clone(), k };
        body.px.apply_mask(&self.clip.as_ref().expect("made above").1);
        card.put(&body.px, 0.0, 0.0, 1.0);
        let grip = if self.over.is_some() { 0.8 } else { 0.4 };
        card.round(Rect::new(W / 2.0 - 16.0, 5.0, 32.0, 4.0), 2.0, l.muted.fade(grip));
        self.glow.aim(if matches!(self.state.phase.as_str(), "thinking" | "acting") { 1.0 } else { 0.0 }, now);
        let glow = self.glow.now(now);
        if glow > 0.004 {
            self.glowing(&mut card, size, now, glow);
            moving = true;
        }
        card.rim(all, ROUND, 1.0, &l.rim);

        // Coming is soft, leaving about twice as fast.
        let (opacity, down, small) = if let Some(t) = self.leaving {
            let e = ease(AWAY, (now - t) / 0.13);
            moving |= !self.left(now);
            (1.0 - e, 8.0 * e, 1.0 - 0.015 * e)
        } else {
            let e = ease(OUT, (now - self.came) / 0.42);
            moving |= e < 1.0;
            (e, 14.0 * (1.0 - e), 0.97 + 0.03 * e)
        };
        self.shade(rect, size, opacity, down);
        if small == 1.0 {
            self.sheet.put(&card.px, rect.x, rect.y, opacity);
        } else {
            let (cx, cy) = ((rect.x + W / 2.0) * k, (rect.y + h / 2.0 + down) * k);
            let place = tiny_skia::Transform::from_translate(-(size.0 as f32) / 2.0, -(size.1 as f32) / 2.0).post_scale(small, small).post_translate(cx, cy);
            let paint = tiny_skia::PixmapPaint { opacity, quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() };
            self.sheet.px.draw_pixmap(0, 0, card.px.as_ref(), &paint, place, None);
        }
        self.last = now;
        let shrink = (W * (1.0 - small) / 2.0, h * (1.0 - small) / 2.0);
        Shown { rect: Rect::new(rect.x + shrink.0, rect.y + shrink.1 + down, W * small, h * small), radius: ROUND * small, opacity, moving }
    }

    pub fn picture(&self) -> &tiny_skia::Pixmap {
        &self.sheet.px
    }

    /// The caret wants to blink even when nothing else moves.
    pub fn blinks(&self) -> bool {
        self.focused && self.leaving.is_none()
    }

    /// The soft shadow, only outside of the panel: under the glass it would make it dirty.
    fn shade(&mut self, r: Rect, size: (u32, u32), opacity: f32, down: f32) {
        let k = self.letters.k;
        let (w, h) = (self.sheet.px.width(), self.sheet.px.height());
        if self.shadow.as_ref().is_none_or(|s| s.0 != size) {
            let mut far = cover(w, h, r.inset(8.0).moved(0.0, 12.0), ROUND - 8.0, k);
            blur(&mut far, w as usize, h as usize, 1, 12.0 * k);
            let mut near = cover(w, h, r.moved(0.0, 2.0), ROUND, k);
            blur(&mut near, w as usize, h as usize, 1, 2.5 * k);
            let line = cover(w, h, r.inset(-0.5), ROUND + 0.5, k);
            let inside = cover(w, h, r, ROUND, k);
            let mut ready = vec![0u8; far.len() * 4];
            for (i, p) in ready.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let c = |v: u8, a: f32| 1.0 - v as f32 / 255.0 * a;
                let all = 1.0 - c(far[i], 0.38) * c(near[i], 0.14) * c(line[i], 0.3);
                let a = all * (255 - inside[i]) as f32;
                *p = [(a * 0.031) as u8, (a * 0.055) as u8, (a * 0.086) as u8, (a + 0.5) as u8];
            }
            self.shadow = Some((size, ready));
        }
        let shadow = &self.shadow.as_ref().expect("made above").1;
        let to = self.sheet.px.data_mut();
        if opacity >= 1.0 && down == 0.0 {
            to.copy_from_slice(shadow);
            return;
        }
        to.fill(0);
        let (low, much) = ((down * k).round() as usize * w as usize * 4, (opacity * 256.0) as u32);
        for (t, f) in to[low..].iter_mut().zip(shadow) {
            *t = (*f as u32 * much / 256) as u8;
        }
    }

    /// The light that runs around the edge while Glyphs works: a sharp line and a soft bloom from one turning wheel of colour.
    fn glowing(&mut self, card: &mut Layer, size: (u32, u32), now: f64, opacity: f32) {
        let k = self.letters.k;
        if self.ring.as_ref().is_none_or(|r| r.0 != size) {
            let (w, h) = size;
            let all = Rect::new(0.0, 0.0, w as f32 / k, h as f32 / k);
            let full = cover(w, h, all, ROUND, k);
            let hollow = |by: f32| {
                let inner = cover(w, h, all.inset(by), ROUND - by, k);
                full.iter().zip(inner).map(|(a, b)| a.saturating_sub(b)).collect::<Vec<u8>>()
            };
            let (sharp, mut bloom) = (hollow(1.5), hollow(7.0));
            blur(&mut bloom, w as usize, h as usize, 1, 7.0 * k);
            let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
            let mut dots = Vec::new();
            for i in 0..sharp.len() {
                let a = 1.0 - (1.0 - sharp[i] as f32 / 255.0) * (1.0 - bloom[i] as f32 / 255.0 * 0.9);
                let a = a * full[i] as f32 / 255.0;
                if a > 0.01 {
                    let (x, y) = ((i as u32 % w) as f32 - cx, (i as u32 / w) as f32 - cy);
                    let turn = x.atan2(-y) / std::f32::consts::TAU; // from the top, clockwise
                    dots.push((i as u32, (turn.rem_euclid(1.0) * 256.0) as u8, (a * 255.0) as u8));
                }
            }
            self.ring = Some((size, dots));
        }
        let ink = self.ink;
        let (a, c, d) = (ink.turn(-48.0, 1.0, 0.0), ink.turn(42.0, 1.0, 0.08), ink.turn(-80.0, 0.7, 0.0).fade(0.6));
        let stops = [(0.0, a.fade(0.0)), (0.08, a.fade(0.0)), (0.2, a), (0.3, ink), (0.39, c), (0.52, c.fade(0.0)), (0.7, d.fade(0.0)), (0.82, d), (0.94, d.fade(0.0)), (1.0, d.fade(0.0))];
        let wheel: Vec<Rgba> = (0..256)
            .map(|i| {
                let t = i as f32 / 256.0;
                let n = stops.iter().rposition(|s| s.0 <= t).unwrap_or(0).min(stops.len() - 2);
                stops[n].1.mix(stops[n + 1].1, (t - stops[n].0) / (stops[n + 1].0 - stops[n].0))
            })
            .collect();
        let turned = ((now / 3.8).fract() * 256.0) as f32;
        let (whole, part) = (turned as i32, turned.fract());
        let data = card.px.data_mut();
        for &(i, turn, cover) in &self.ring.as_ref().expect("made above").1 {
            // Between two steps of the wheel, so that it turns smoothly.
            let at = (turn as i32 - whole).rem_euclid(256) as usize;
            let c = wheel[at].mix(wheel[(at + 255) % 256], part);
            let a = c.3 * cover as f32 / 255.0 * opacity;
            let p = &mut data[i as usize * 4..i as usize * 4 + 4];
            for (n, v) in [c.0, c.1, c.2, 1.0].into_iter().enumerate() {
                p[n] = (v * 255.0 * a + p[n] as f32 * (1.0 - a) + 0.5) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel(json: &str) -> Panel {
        let mut p = Panel::new(1.0, false, Rgba::hex(0x8b3dff), 0.0);
        p.show(serde_json::from_str(json).unwrap(), 0.0);
        p
    }
    fn settle(p: &mut Panel, from: f64) -> Shown {
        (0..90).map(|i| p.frame(from + i as f64 / 60.0)).last().unwrap()
    }
    const READY: &str = r#""claude":{"status":"ready","model":"o","models":[{"id":"o","name":"Opus 5.6"}]},"glass":true"#;

    #[test]
    fn it_grows_with_what_it_says_and_comes_to_rest() {
        let mut p = panel(&format!("{{{READY}}}"));
        let small = settle(&mut p, 0.0);
        assert_eq!(small.rect, Rect::new(32.0, 680.0 - 32.0 - 54.0, 444.0, 54.0));
        assert!(!small.moving && small.opacity == 1.0);
        p.show(serde_json::from_str(&format!(r#"{{{READY},"phase":"thinking","status":"Looking","messages":[{{"id":"1","role":"user","text":"Hello"}}]}}"#)).unwrap(), 2.0);
        let first = p.frame(2.02);
        assert!(first.rect.h < 80.0 && first.moving);
        let big = settle(&mut p, 2.0);
        assert!(big.rect.h > 130.0 && big.moving, "the light keeps running: {big:?}");
    }

    #[test]
    fn buttons_are_where_they_are_drawn() {
        let mut p = panel(&format!("{{{READY}}}"));
        settle(&mut p, 0.0);
        let y = 680.0 - 32.0 - 27.0;
        assert_eq!(p.hit(32.0 + 27.0, y), Some(Hit::Talk));
        assert_eq!(p.hit(508.0 - 32.0 - 27.0, y), Some(Hit::Close));
        assert_eq!(p.hit(508.0 - 32.0 - 67.0, y), Some(Hit::Settings));
        assert_eq!(p.hit(250.0, y), Some(Hit::Entry));
        assert_eq!(p.hit(10.0, 10.0), None);
        p.field.insert("Open YouTube");
        p.typed();
        settle(&mut p, 2.0);
        assert_eq!(p.hit(508.0 - 32.0 - 27.0, y), Some(Hit::Send));
        assert_eq!(p.send(4.0), "Open YouTube");
        settle(&mut p, 4.0);
        assert_eq!(p.hit(508.0 - 32.0 - 27.0, y), Some(Hit::Close));
    }

    #[test]
    fn asking_shows_both_answers() {
        let mut p = panel(&format!(r#"{{{READY},"phase":"approval","approval":{{"id":"a","action":"Send the mail","reason":"It goes to Dana","detail":"Hello"}}}}"#));
        settle(&mut p, 0.0);
        let found: Vec<_> = p.hits.iter().map(|h| h.1.clone()).collect();
        assert!(found.contains(&Hit::Allow(true)) && found.contains(&Hit::Allow(false)) && found.contains(&Hit::Stop) && !found.contains(&Hit::Pause));
    }

    #[test]
    fn a_long_conversation_scrolls_instead_of_growing() {
        let rows: Vec<String> = (0..40).map(|i| format!(r#"{{"id":"{i}","role":"agent","text":"Line {i}"}}"#)).collect();
        let mut p = panel(&format!(r#"{{{READY},"messages":[{}]}}"#, rows.join(",")));
        let s = settle(&mut p, 0.0);
        assert!((s.rect.h - 394.0).abs() < 1.0, "{s:?}");
        p.wheel(1e6);
        assert!(p.scroll > 500.0 && p.scroll < 2000.0);
        settle(&mut p, 2.0);
    }
}
