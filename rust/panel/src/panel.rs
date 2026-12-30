//! The panel: what is where, and how it moves. Knows nothing about the system it runs on.
use crate::{
    field::Field,
    paint::{Layer, Rect, Rgba, blur, cover, photo},
    state::{File, Model, State},
    text::{Block, Fit, Style, Type},
};
use std::{cell::Cell, collections::HashMap, rc::Rc};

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
const DOWN: &str = "M10 3.5v9M6 8.8l4 4 4-4M4.5 16.3h11";
const UP: &str = "m6 12 4-4 4 4";
#[cfg(test)]
pub const ICONS: [&str; 12] = [MIC, GEAR, SEND, CHEVRON, CHECK, CLOSE, PLUS, CLIP, DOC, PAUSE, DOWN, UP];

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
    Cancel,
    Update,
    Allow(bool),
    Option(usize),
    Remove(usize),
    Fix(String),
    /// A line in the list of models, and the rest of that list.
    Choice(usize),
    Pane,
    Log,
    /// What exactly would be sent or typed.
    Detail,
}

fn fix_words(fix: &str) -> &'static str {
    match fix {
        "model" => "Connect Claude",
        "permissions" => "Open permissions",
        "voice" => "Open voice settings",
        "teach" => "See what you taught me",
        "quicker" => "Switch to the quick one",
        "undo" => "Undo",
        "timers" => "See all of them",
        "hush" => "Stop the sound",
        _ => "Open Settings",
    }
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

thread_local! {
    /// The user wants nothing to move.
    static STILL: Cell<bool> = const { Cell::new(false) };
}
fn still() -> bool {
    STILL.get()
}

/// Says no: a shake that dies out.
fn shaken(t: f64) -> f32 {
    const AT: [f32; 7] = [0.0, -7.0, 6.0, -4.0, 3.0, -1.0, 0.0];
    if still() || !(0.0..0.38).contains(&t) {
        return 0.0;
    }
    let p = ease([0.0, 0.0, 0.58, 1.0], t / 0.38) * 6.0;
    let i = (p as usize).min(5);
    AT[i] + (AT[i + 1] - AT[i]) * (p - i as f32)
}

/// The same curves as in CSS.
fn ease([x1, y1, x2, y2]: Curve, x: f64) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 || still() {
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

/// How tall a line of a message is.
fn b_line(role: &str) -> f32 {
    if role == "notice" { SMALL.line } else { BODY.line }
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
    /// The open list of models. Empty when there is none.
    pub menu: Rect,
    /// It wants to be drawn again right away.
    pub moving: bool,
}

/// The list of models. It opens upwards, over the conversation or the desktop.
struct Menu {
    active: usize,
    at: f64,
    closed: Option<f64>,
    rect: Rect,
    seen: Option<Layer>,
}
/// How long the mouse has to rest on something, in seconds.
const TIP: f64 = 0.65;
/// The room around it for its shadow.
const AROUND: f32 = 44.0;
const ROW: f32 = 34.0;

/// Text in the conversation that can be selected.
struct Said {
    message: usize,
    at: Rect,
    line: f32,
    b: Rc<Block>,
}
/// A message and a byte in it.
pub type Spot = (usize, usize);
/// Where a file goes, how wide it is, and its name.
type Chip = (f32, f32, f32, Rc<Block>);

pub struct Panel {
    pub state: State,
    pub field: Field,
    pub ink: Rgba,
    pub dark: bool,
    /// The caret is in the field.
    pub focused: bool,
    /// The key that can be held to talk.
    pub key: String,
    /// Nothing may be see-through.
    pub solid: bool,
    /// Something is being dragged over it.
    pub offered: bool,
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
    menu: Option<Menu>,
    /// What the mouse rests on, and since when.
    tip: (Option<Hit>, f64),
    /// Where the Tab key is.
    ring_at: Option<Hit>,
    /// Between sending and the first sign of life. Without it the resting buttons would flash by.
    handing: Option<f64>,
    shake: f64,
    texts: Vec<Said>,
    chosen: Option<(Spot, Spot)>,
    detail: (f32, f32),
    entry_up: f32,
    steps: (u32, u32, f64),
    /// Which buttons are on the right, since when, and what was there before.
    side: (u8, f64),
    side_now: Option<(Layer, f32)>,
    side_old: Option<(Layer, f32, f64)>,
    update_since: Option<f64>,
    photos: HashMap<String, Option<tiny_skia::Pixmap>>,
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
            key: "Right Ctrl".into(),
            solid: false,
            offered: false,
            menu: None,
            tip: (None, 0.0),
            ring_at: None,
            handing: None,
            shake: -9.0,
            texts: Vec::new(),
            chosen: None,
            detail: (0.0, 0.0),
            entry_up: 0.0,
            steps: (0, 0, -9.0),
            side: (0, -9.0),
            side_now: None,
            side_old: None,
            update_since: None,
            photos: HashMap::new(),
        }
    }

    pub fn still(&mut self, on: bool) {
        STILL.set(on);
        self.refresh();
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
        if let Some(m) = &mut self.menu {
            m.seen = None;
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
            self.chosen = None;
        }
        if was.messages.len() != self.state.messages.len() || was.phase != self.state.phase {
            self.handing = None;
        }
        let steps = self.state.task.as_ref().map_or(0, |t| t.steps);
        if steps != self.steps.0 {
            self.steps = (steps, self.steps.0, now);
        }
        let all = || self.state.files.iter().chain(self.state.messages.iter().flat_map(|m| &m.files));
        self.photos.retain(|id, _| all().any(|f| &f.id == id));
        for f in all() {
            if let Some(t) = &f.thumb && !self.photos.contains_key(&f.id) {
                self.photos.insert(f.id.clone(), photo(t));
            }
        }
        if !self.state.update.there() {
            self.update_since = None;
        }
        // Nothing to choose from anymore.
        if self.model().is_none() {
            self.close_menu(now);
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
    pub fn hover(&mut self, h: Option<Hit>, now: f64) -> bool {
        let new = h != self.over;
        if new {
            if let (Some(Hit::Choice(i)), Some(m)) = (&h, &mut self.menu) {
                m.active = *i;
            }
            self.tip = (h.clone(), now);
            self.over = h;
            self.refresh();
        }
        new
    }
    pub fn press(&mut self, h: Option<Hit>) {
        self.down = h;
        self.tip.0 = None;
        self.ring_at = None;
        self.refresh();
    }
    pub fn is_down(&self, h: &Hit) -> bool {
        self.down.as_ref() == Some(h)
    }
    pub fn wheel(&mut self, by: f32) {
        if self.over == Some(Hit::Detail) {
            self.detail.0 = (self.detail.0 - by).clamp(0.0, self.detail.1);
            self.parts[P_ASK].stale = true;
        } else {
            self.scroll = (self.scroll + by).clamp(0.0, (self.tall - LOG).max(0.0));
            self.parts[P_LOG].stale = true;
        }
    }
    pub fn typed(&mut self) {
        self.parts[P_BAR].stale = true;
    }
    /// Where in the text a click falls.
    pub fn point(&mut self, x: f32, y: f32) -> usize {
        let Some(r) = self.rect(&Hit::Entry) else { return 0 };
        let b = self.entry(r.w);
        b.byte(x - r.x - 6.0, y - r.y - 8.0 + self.entry_up, ENTRY.line)
    }
    /// One line up or down in what is being typed.
    pub fn line(&mut self, up: bool, keep: bool) {
        let Some(r) = self.rect(&Hit::Entry) else { return };
        let b = self.entry(r.w);
        let (x, y) = b.caret(self.field.at);
        let to = y + if up { -ENTRY.line } else { ENTRY.line };
        let at = if to < -1.0 { 0 } else if to > b.h - 1.0 { self.field.text.len() } else { b.byte(x, to + 1.0, ENTRY.line) };
        self.field.place(at, keep);
    }
    /// Where the caret stands, for what the system shows next to it.
    pub fn caret(&mut self) -> (f32, f32) {
        let Some(r) = self.rect(&Hit::Entry) else { return (0.0, 0.0) };
        let (x, y) = self.entry(r.w).caret(self.field.at);
        (r.x + 6.0 + x, r.y + 8.0 + y - self.entry_up)
    }
    /// Takes what was typed, and lets it fall away.
    pub fn send(&mut self, now: f64) -> String {
        let text = self.field.take();
        if !text.is_empty() {
            self.sent = Some((text.clone(), now));
        }
        self.handing = Some(now);
        self.scroll = 0.0;
        self.typed();
        text
    }
    /// First Claude has to be connected.
    pub fn refuse(&mut self, now: f64) {
        self.shake = now;
        self.parts[P_CONNECT].stale = true;
    }

    // ---- Selecting in the conversation -----------------------------------------------------------
    pub fn spot(&self, x: f32, y: f32) -> Option<Spot> {
        let r = self.rect(&Hit::Log)?;
        let (x, y) = (x - r.x, y - r.y);
        let off = |t: &Said| (t.at.y - y).max(y - t.at.y - t.at.h).max(0.0);
        let t = self.texts.iter().min_by(|a, b| off(a).total_cmp(&off(b)))?;
        Some((t.message, t.b.byte(x - t.at.x, y - t.at.y, t.line)))
    }
    pub fn over_text(&self, x: f32, y: f32) -> bool {
        self.rect(&Hit::Log).is_some_and(|r| self.texts.iter().any(|t| t.at.holds(x - r.x, y - r.y)))
    }
    pub fn choose_word(&mut self, s: Spot) {
        let mut f = Field { text: self.state.messages.get(s.0).map(|m| m.text.trim_end().to_owned()).unwrap_or_default(), ..Field::default() };
        f.word(s.1);
        self.chosen = Some(((s.0, f.range().0), (s.0, f.range().1)));
        self.parts[P_LOG].stale = true;
    }
    pub fn choose(&mut self, s: Option<Spot>, keep: bool) {
        let from = self.chosen.filter(|_| keep).map(|c| c.0).or(s);
        self.chosen = from.zip(s);
        self.parts[P_LOG].stale = true;
    }
    fn chosen_in(&self, i: usize, len: usize) -> Option<(usize, usize)> {
        let (a, b) = self.chosen?;
        let (a, b) = (a.min(b), a.max(b));
        (a != b && a.0 <= i && i <= b.0).then(|| (if a.0 == i { a.1 } else { 0 }, if b.0 == i { b.1 } else { len }))
    }
    pub fn chosen_text(&self) -> String {
        let parts: Vec<&str> = self.state.messages.iter().enumerate().filter_map(|(i, m)| {
            let text = m.text.trim_end();
            let (a, b) = self.chosen_in(i, text.len())?;
            text.get(a..b.min(text.len()))
        }).filter(|t| !t.is_empty()).collect();
        parts.join("\n\n")
    }

    // ---- The keyboard ------------------------------------------------------------------------------
    pub fn rect(&self, h: &Hit) -> Option<Rect> {
        self.hits.iter().find(|(_, o)| o == h).map(|(r, _)| *r)
    }
    /// The next thing that can be pressed. True when that is the field.
    pub fn tab(&mut self, back: bool) -> bool {
        let mut all: Vec<(Rect, Hit)> = self.hits.iter().filter(|(_, h)| !matches!(h, Hit::Log | Hit::Detail | Hit::Pane | Hit::Choice(_))).cloned().collect();
        all.sort_by(|a, b| ((a.0.y + a.0.h) as i32 / 12, a.0.x).partial_cmp(&((b.0.y + b.0.h) as i32 / 12, b.0.x)).unwrap_or(std::cmp::Ordering::Equal));
        let here = if self.focused { Some(&Hit::Entry) } else { self.ring_at.as_ref() };
        let at = here.and_then(|h| all.iter().position(|(_, o)| o == h));
        let n = all.len();
        let next = match at {
            _ if n == 0 => return false,
            None => if back { n - 1 } else { 0 },
            Some(i) => if back { (i + n - 1) % n } else { (i + 1) % n },
        };
        self.ring_at = Some(all[next].1.clone()).filter(|h| *h != Hit::Entry);
        self.ring_at.is_none()
    }
    /// Nothing is chosen by the keyboard anymore.
    pub fn at_rest(&mut self) {
        self.ring_at = None;
        self.tip.0 = None;
    }
    pub fn labels(&self) -> Vec<String> {
        self.hits.iter().map(|(_, h)| self.label(h)).filter(|l| !l.is_empty()).collect()
    }
    pub fn hint(&self) -> &str {
        &self.hint[1].0
    }
    pub fn at_tab(&self) -> Option<Hit> {
        self.ring_at.clone()
    }
    /// What is said on it, or what it is.
    pub fn label(&self, h: &Hit) -> String {
        let s = &self.state;
        match h {
            Hit::Talk => "Talk".into(),
            Hit::Files => "Add files or pictures".into(),
            Hit::Send => "Send".into(),
            Hit::New => "New conversation".into(),
            Hit::Model => "Model".into(),
            Hit::Settings => "Settings".into(),
            Hit::Close => "Close".into(),
            Hit::Pause => "Pause".into(),
            Hit::Stop => "Stop".into(),
            Hit::Resume => if s.phase == "user" { "Hand back" } else { "Resume" }.into(),
            Hit::Connect => if s.claude.status == "absent" { "Connect" } else { "Sign in" }.into(),
            Hit::Cancel => "Cancel".into(),
            Hit::Update => "Update".into(),
            Hit::Allow(yes) => if *yes { "Allow" } else { "Don’t allow" }.into(),
            Hit::Option(i) => s.question.as_ref().and_then(|q| q.options.get(*i)).cloned().unwrap_or_default(),
            Hit::Remove(i) => s.files.get(*i).map(|f| format!("Remove {}", f.name)).unwrap_or_default(),
            Hit::Fix(f) => fix_words(f).into(),
            Hit::Choice(i) => self.choices().get(*i).map(|m| m.name.clone()).unwrap_or_default(),
            Hit::Entry | Hit::Pane | Hit::Log | Hit::Detail => String::new(),
        }
    }
    pub fn find(&self, label: &str) -> Option<(Rect, Hit)> {
        self.hits.iter().rev().find(|(_, h)| self.label(h) == label).cloned()
    }
    fn tip_words(&self, h: &Hit) -> String {
        let u = &self.state.update;
        match h {
            Hit::Talk if self.recording() => "Press when you are done speaking".into(),
            Hit::Talk => format!("Talk. Or hold {} in any app", self.key),
            Hit::Files => "Add files or pictures. Dropping and pasting them works too".into(),
            Hit::Close => "Close. Glyphs waits in the system tray".into(),
            Hit::Stop => "Stop. Esc twice works anywhere".into(),
            Hit::Update if !u.error.is_empty() => format!("{}. Opens Settings", u.error.trim_end_matches('.')),
            Hit::Update if u.status == "installing" => format!("Installing Glyphs {}", u.next),
            Hit::Update if u.status == "loading" => format!("Getting Glyphs {}, {}%. Press to install it as soon as it is here", u.next, (u.part() * 100.0) as u32),
            Hit::Update => format!("Update to Glyphs {}. It takes a few seconds{}", u.next, if self.has_log() { ", and this conversation ends" } else { "" }),
            Hit::Send | Hit::New | Hit::Model | Hit::Settings | Hit::Pause | Hit::Remove(_) => self.label(h),
            _ => String::new(),
        }
    }

    // ---- The list of models --------------------------------------------------------------------------
    /// The one in use, where another one can be chosen now.
    fn model(&self) -> Option<&Model> {
        let c = &self.state.claude;
        c.models.iter().find(|m| m.id == c.model).filter(|_| self.state.ready() && !self.state.running())
    }
    /// The current ones, and an older one only while it is in use. All of them are in Settings.
    pub fn choices(&self) -> Vec<&Model> {
        let c = &self.state.claude;
        c.models.iter().filter(|m| !m.older || m.id == c.model).collect()
    }
    pub fn menu(&self) -> bool {
        self.menu.as_ref().is_some_and(|m| m.closed.is_none())
    }
    pub fn open_menu(&mut self, now: f64) {
        let Some(from) = self.rect(&Hit::Model) else { return };
        let names: Vec<String> = self.choices().iter().map(|m| m.name.clone()).collect();
        let wide = names.iter().map(|n| self.letters.block(n, BODY, 300.0, Fit::End).w).fold(0.0, f32::max);
        let (w, h) = ((wide + 23.0 + 18.0 + 12.0 + 6.0).max(156.0).ceil(), names.len() as f32 * ROW + 12.0);
        let rect = Rect::new((from.x + from.w - w).max(ROOM), from.y - 7.0 - h, w, h);
        let active = self.choices().iter().position(|m| m.id == self.state.claude.model).unwrap_or(0);
        self.menu = Some(Menu { active, at: now, closed: None, rect, seen: None });
        self.tip.0 = None;
        self.refresh();
    }
    pub fn close_menu(&mut self, now: f64) {
        if let Some(m) = &mut self.menu && m.closed.is_none() {
            m.closed = Some(now);
            self.refresh();
        }
    }
    /// Moves the mark, or goes to the next one that begins with a letter.
    pub fn menu_go(&mut self, to: impl FnOnce(usize, &[String]) -> Option<usize>) {
        let names: Vec<String> = self.choices().iter().map(|m| m.name.to_lowercase()).collect();
        if let Some(m) = &mut self.menu && let Some(i) = to(m.active, &names) {
            m.active = i.min(names.len().saturating_sub(1));
            m.seen = None;
        }
    }
    pub fn menu_pick(&self) -> Option<Hit> {
        self.menu.as_ref().map(|m| Hit::Choice(m.active))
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
            P_LOG => on(self.has_log(), "log"),
            P_CONNECT => on(!s.ready(), &format!("connect {}", s.claude.status)),
            P_ASK => s.approval.as_ref().map_or(String::new(), |a| format!("ask {}", a.id)),
            P_OPTIONS => s.question.as_ref().filter(|q| !q.options.is_empty()).map_or(String::new(), |q| format!("options {}", q.id)),
            P_STATUS => on(s.running() || self.listening() || self.done.is_some(), "status"),
            P_FILES => on(!s.files.is_empty(), "files"),
            _ => "bar".into(),
        }
    }
    fn has_log(&self) -> bool {
        !self.state.messages.is_empty() || !self.state.plan.is_empty()
    }
    fn glassy(&self) -> bool {
        self.state.glass && !self.solid
    }
    fn listening(&self) -> bool {
        !matches!(self.state.voice.status.as_str(), "" | "off")
    }
    fn recording(&self) -> bool {
        matches!(self.state.voice.status.as_str(), "listening" | "starting")
    }

    /// Files next to each other, in as many rows as they need, and how much room that takes.
    fn chips(&mut self, list: &[File], wide: f32, button: bool) -> (Vec<Chip>, f32, f32) {
        let (mut places, mut x, mut y, mut most) = (Vec::new(), 0f32, 0f32, 0f32);
        for f in list {
            let left = if self.photos.get(&f.id).is_some_and(|p| p.is_some()) { 36.0 } else { 33.0 };
            let right = if button { 35.0 } else { 11.0 };
            let b = self.letters.block(&f.name, SMALL, 184.0 - left - right, Fit::End);
            let w = left + b.w + right;
            if x > 0.0 && x + w > wide {
                (x, y) = (0.0, y + 40.0);
            }
            places.push((x, y, w, b));
            most = most.max(x + w);
            x += w + 6.0;
        }
        (places, most, y + 34.0)
    }
    fn chip(&mut self, to: &mut Layer, f: &File, x: f32, y: f32, c: &Chip, solid: f32) {
        let l = look(self.dark);
        to.round(Rect::new(x, y, c.2, 34.0), 11.0, l.fill.fade(solid));
        let mut left = 33.0;
        if let Some(Some(p)) = self.photos.get(&f.id) {
            left = 36.0;
            let mut own = Layer::new(24.0, 24.0, to.k);
            own.photo(p, Rect::new(0.0, 0.0, 24.0, 24.0), 7.0);
            to.put(&own.px, x + 5.0, y + 5.0, solid);
        } else {
            to.icon(DOC, x + 9.0, y + 8.5, 17.0, l.muted.fade(solid));
        }
        self.letters.draw(to, &c.3, x + left, y + 7.6, l.text.fade(solid));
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
        for (i, m) in messages.iter().enumerate() {
            let user = m.role == "user";
            let style = if m.role == "notice" { SMALL } else { BODY };
            let b = self.letters.block(m.text.trim_end(), style, (if user { most - 26.0 } else { most }).min(W - 44.0), Fit::Wrap);
            let files = self.chips(&m.files, most - 16.0, false);
            let mut h = if m.text.is_empty() { 0.0 } else { b.h };
            if !m.files.is_empty() {
                h += files.2 + if m.text.is_empty() { 2.0 } else { 7.0 };
            }
            if user {
                h += 14.0;
            }
            // Its button has nothing to do anymore once something else was said.
            let newest = i + 1 == messages.len();
            let idle = match m.fix.as_deref() {
                Some("undo") => self.state.running() || !newest,
                Some("hush") => !(self.state.voice.speaking && newest),
                fix => fix.is_none(),
            };
            if !idle {
                h += 2.0 + SMALL.line;
            }
            rows.push((tall, h, b, files, idle));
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
            if self.scroll > 24.0 {
                // Whoever reads further up stays there.
                self.scroll = (self.scroll + tall - self.tall).clamp(0.0, (tall - LOG).max(0.0));
            } else {
                self.scroll = 0.0;
                self.rows = Glide { from: if left > 0.0 { left } else { 0.0 }, to: 0.0, at: now };
            }
        }
        self.tall = tall;
        let h = tall.min(LOG);
        let mut to = self.sheet(h);
        let mut hits = vec![(Rect::new(0.0, 0.0, W, h), Hit::Log)];
        let up = h - tall + self.rows.now(now) + self.scroll;
        let mut moving = self.rows.moving(now);
        self.texts.clear();
        for (i, (m, (y, rh, b, (chips, chips_w, chips_h), idle))) in messages.iter().zip(rows).enumerate() {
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
                let w = b.w.max(chips_w - 10.0) + 26.0;
                x = W - 22.0 - w;
                to.round_each(Rect::new(x, ty, w, rh), [16.0, 16.0, 5.0, 16.0], l.fill.fade(come));
                x += 13.0;
                ty += 7.0;
            }
            if !chips.is_empty() {
                let right = if user { W - 22.0 - 8.0 } else { x + chips_w };
                for (f, c) in m.files.iter().zip(&chips) {
                    // Every row ends at the right.
                    let row = chips.iter().filter(|o| o.1 == c.1).map(|o| o.0 + o.2).fold(0.0, f32::max);
                    self.chip(&mut to, f, right - row + c.0, ty + 1.0 + c.1, c, come);
                }
                ty += chips_h + if m.text.is_empty() { 2.0 } else { 7.0 };
            }
            let text = m.text.trim_end();
            if !text.is_empty() {
                if let Some((a, z)) = self.chosen_in(i, text.len()) {
                    for (from, top, till) in b.marks(a, z) {
                        to.round(Rect::new(x + from, ty + top, till - from, b_line(&m.role)), 3.0, self.ink.fade(0.32));
                    }
                }
                self.texts.push(Said { message: i, at: Rect::new(x, ty, b.w, b.h), line: b_line(&m.role), b: b.clone() });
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
            if let Some(fix) = m.fix.as_ref().filter(|_| !idle) {
                let words = fix_words(fix);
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
            let over = (b.h + 18.0 - r.h).max(0.0);
            self.detail = (self.detail.0.min(over), over);
            self.letters.draw(&mut inside, &b, 13.0, 9.0 - self.detail.0, l.text);
            if over > 0.0 {
                // It has to be plain to see that there is more.
                let bar = (r.h / (r.h + over) * (r.h - 12.0)).max(20.0);
                inside.round(Rect::new(r.w - 8.0, 6.0 + (r.h - 12.0 - bar) * self.detail.0 / over, 4.0, bar), 2.0, l.muted.fade(0.6));
            }
            to.put(&inside.px, r.x, r.y, 1.0);
            hits.push((r, Hit::Detail));
        }
        y += room + 14.0;
        let x = self.button(&mut to, &mut hits, 22.0, y, "Allow", true, false, Hit::Allow(true), dt);
        self.button(&mut to, &mut hits, x + 8.0, y, "Don’t allow", false, false, Hit::Allow(false), dt);
        (to, hits, false)
    }

    fn connect(&mut self, now: f64, dt: f32) -> (Layer, Vec<(Rect, Hit)>, bool) {
        let l = look(self.dark);
        let c = self.state.claude.clone();
        let mb = |bytes: f64| format!("{} MB", (bytes / 1e6).round());
        let (loading, signing, never) = (c.status == "installing", c.status == "signing-in", c.status == "unsupported");
        let head = match c.status.as_str() {
            "unsupported" => "There is no Claude for this kind of computer.",
            "signing-in" => "Sign in with your browser",
            "installing" => "Getting Claude",
            _ => "Connect your Claude plan",
        };
        let why = match c.status.as_str() {
            "unsupported" => String::new(),
            "signing-in" => "Finish on the page from Anthropic that just opened. The rest happens by itself.".into(),
            "installing" => format!("{} of {}. The sign-in opens after that.", mb(c.done), mb(c.total)),
            _ => {
                let once = if c.status == "absent" && c.total > 0.0 { format!(" Gets {} once.", mb(c.total)) } else { String::new() };
                format!("It does the thinking for Glyphs. What you ask, the files you give it, and pictures of your screen during a task go to Anthropic.{once}")
            }
        };
        let head = self.letters.block(head, Style { size: 16.0, line: 20.8, weight: 620 }, W - 44.0, Fit::Wrap);
        let why = (!never).then(|| self.letters.block(&why, BODY, W - 44.0, Fit::Wrap));
        let error = (!c.error.is_empty() && !loading && !signing && !never).then(|| self.letters.block(&c.error, BODY, W - 44.0, Fit::Wrap));
        let mut tall = 16.0 + head.h + 6.0;
        tall += why.as_ref().map_or(0.0, |b| 3.0 + b.h) + error.as_ref().map_or(0.0, |b| 3.0 + b.h);
        tall += if loading { 17.0 } else { 0.0 } + if never { 0.0 } else { 50.0 };
        let mut to = self.sheet(tall);
        let mut hits = Vec::new();
        self.letters.draw(&mut to, &head, 22.0, 16.0, l.text);
        let mut y = 16.0 + head.h;
        for (b, colour) in [(why, l.muted), (error, l.bad)] {
            if let Some(b) = b {
                self.letters.draw(&mut to, &b, 22.0, y + 3.0, colour);
                y += 3.0 + b.h;
            }
        }
        if loading {
            let part = if c.total > 0.0 { (c.done / c.total).clamp(0.0, 1.0) as f32 } else { 0.0 };
            to.round(Rect::new(22.0, y + 13.0, W - 44.0, 4.0), 2.0, l.strong);
            to.round(Rect::new(22.0, y + 13.0, (W - 44.0) * part, 4.0), 2.0, self.ink);
            y += 17.0;
        }
        if loading || signing {
            self.button(&mut to, &mut hits, 22.0, y + 14.0, "Cancel", false, false, Hit::Cancel, dt);
        } else if !never {
            let words = self.label(&Hit::Connect);
            self.button(&mut to, &mut hits, 22.0 + shaken(now - self.shake), y + 14.0, &words, true, false, Hit::Connect, dt);
        }
        (to, hits, now - self.shake < 0.38)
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
            // Numbers change digit by digit, starting at the first one that differs: the old one leaves upwards, the new one comes from below.
            const METER: Style = Style { size: 12.5, line: 18.1, weight: 400 };
            let cell = self.letters.block("0", METER, 99.0, Fit::End).w;
            let word = self.letters.block("Step", METER, 99.0, Fit::End);
            let (text, old) = (t.steps.to_string(), self.steps.1.to_string());
            let wide = word.w + 3.6 + cell * text.len() as f32;
            let (mut x, y) = (right - wide, mid - 9.05);
            self.letters.draw(&mut to, &word, x, y, l.muted);
            x += word.w + 3.6;
            let first = text.bytes().zip(old.bytes()).take_while(|(a, b)| a == b).count();
            for i in 0..text.len() {
                let since = now - self.steps.2 - i.saturating_sub(first) as f64 * 0.028;
                let (come, gone) = if i < first { (1.0, 1.0) } else { (ease(SETTLE, since / 0.24), ease(AWAY, since / 0.16)) };
                for (c, solid, low) in [(text.get(i..=i), come.min(1.0), 12.7 * (1.0 - come)), (old.get(i..=i), 1.0 - gone, -12.7 * gone)] {
                    if let Some(c) = c.filter(|_| solid > 0.0) {
                        let b = self.letters.block(c, METER, 99.0, Fit::End);
                        self.letters.draw(&mut to, &b, x + (cell - b.w) / 2.0, y + low, l.muted.fade(solid));
                    }
                }
                x += cell;
            }
            right -= wide + 12.0;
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
        if busy && !caption && !still() {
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
        (to, hits, (busy && !still()) || self.recording() || come < 1.0 || gone < 1.0 || now - self.steps.2 < 0.4)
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
        let (places, _, tall) = self.chips(&list, W - 28.0, true);
        let mut to = self.sheet(12.0 + tall);
        let mut hits = Vec::new();
        for (i, (f, c)) in list.iter().zip(&places).enumerate() {
            let (x, y) = (14.0 + c.0, 12.0 + c.1);
            self.chip(&mut to, f, x, y, c, 1.0);
            let h = Hit::Remove(i);
            let warm = self.warmth(&h, dt);
            let r = Rect::new(x + c.2 - 28.0, y + 5.0, 24.0, 24.0);
            to.round(r, 12.0, l.strong.fade(warm));
            to.icon(CLOSE, r.x + 5.0, r.y + 5.0, 14.0, l.muted.mix(l.text, warm));
            hits.push((r, h));
        }
        (to, hits, false)
    }

    /// A disc in the accent colour. While the update is on its way it is a ring that fills.
    fn update(&mut self, to: &mut Layer, x: f32, y: f32, now: f64, dt: f32) -> bool {
        let l = look(self.dark);
        let u = self.state.update.clone();
        let (warm, down) = (self.warmth(&Hit::Update, dt), self.pressed(&Hit::Update));
        let come = ease(SETTLE, (now - *self.update_since.get_or_insert(now)) / 0.4);
        let grow = (0.7 + 0.3 * come) * if down { 0.94 } else { 1.0 };
        let (cx, cy, solid) = (x + 19.0, y + 19.0, come.min(1.0));
        let (busy, failed) = (matches!(u.status.as_str(), "loading" | "installing"), !u.error.is_empty());
        if busy && !failed {
            to.ring(cx, cy, 13.0 * grow, 2.0, l.strong.fade(solid));
            let (from, part) = if u.status == "installing" { (if still() { 0.0 } else { (now / 0.9).fract() as f32 }, 0.25) } else { (0.0, u.part()) };
            if part > 0.0 {
                to.arc(cx, cy, 13.0 * grow, 2.0, from, from + part, self.ink.fade(solid));
            }
        } else {
            to.dot(cx, cy, 14.0 * grow * (1.0 + 0.1 * warm), if failed { l.strong } else { self.ink }.fade(solid));
        }
        let c = if busy || failed { l.text } else { self.ink.lettering() };
        to.icon(DOWN, cx - 8.0 * grow, cy - 8.0 * grow, 16.0 * grow, c.fade(solid));
        come != 1.0 || (u.status == "installing" && !still())
    }

    fn bar(&mut self, now: f64, dt: f32) -> (Layer, Vec<(Rect, Hit)>, bool) {
        let l = look(self.dark);
        let s = self.state.clone();
        let (running, ready) = (s.running(), s.ready());
        let has_log = self.has_log();
        let handing = self.handing.is_some_and(|t| now - t < 1.0);
        let sending = !self.field.text.trim().is_empty() || !s.files.is_empty() || handing;
        let waiting = matches!(s.phase.as_str(), "user" | "paused");
        let model = self.model().map(|m| if m.older { m.name.clone() } else { m.name.split(' ').next().unwrap_or("").to_owned() });
        let name = model.as_ref().map(|m| self.letters.block(m, Style { size: 13.5, line: 19.6, weight: 550 }, 120.0, Fit::End));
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
            if s.update.there() { list.push((Hit::Update, 38.0)); }
            list.push((Hit::Settings, 38.0));
            list.push((Hit::Close, 38.0));
        }
        let kind = if sending { 1 } else if running { 2 } else { 3 };
        if kind != self.side.0 {
            let first = self.side.0 == 0 || self.last == self.came;
            self.side_old = self.side_now.take().filter(|_| !first).map(|(p, w)| (p, w, now));
            self.side = (kind, if first { -9.0 } else { now });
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

        let limit = format!("Limit until {}", s.claude.limit);
        let hint = if !self.field.text.is_empty() || handing { "" }
            else if self.offered { "Drop it here" }
            else if !ready { "Connect Claude to start" }
            else if !s.claude.limit.is_empty() && !running { &limit }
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
            // The caret stays in sight.
            let up = self.entry_up.clamp((cy + ENTRY.line - room).max(0.0), cy).min(over);
            self.entry_up = up;
            let (a, b) = self.field.range();
            if a != b {
                for (from, top, till) in typed.marks(a, b) {
                    inside.round(Rect::new(6.0 + from, 8.0 + top - up, till - from, ENTRY.line), 3.0, self.ink.fade(0.32));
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

        // The buttons on the right change places with those before them.
        let mut side = Layer::new(wide, 38.0, self.letters.k);
        let mut pressable = Vec::new();
        let (mut x, mut more) = (0.0, false);
        for (h, w) in list {
            let r = Rect::new(x, 0.0, w, 38.0);
            match h {
                Hit::Model => {
                    let b = name.clone().expect("measured above");
                    let open = self.menu();
                    let warm = if open { 1.0 } else { self.warmth(&h, dt) };
                    side.round(r, 19.0, l.fill.fade(warm));
                    self.letters.draw(&mut side, &b, x + 10.0, 9.2, l.muted.mix(l.text, warm));
                    side.icon(if open { UP } else { CHEVRON }, x + w - 23.0, 12.0, 14.0, l.muted);
                    pressable.push((r, h));
                }
                Hit::Stop => {
                    let warm = self.warmth(&h, dt);
                    side.round(if self.pressed(&h) { r.inset(1.0) } else { r }, 19.0, l.strong.mix(l.solid, warm));
                    side.round(Rect::new(x + 14.0, 14.0, 10.0, 10.0), 3.0, self.ink);
                    self.letters.draw(&mut side, &stop, x + 32.0, 8.85, l.text.mix(l.on_solid, warm));
                    pressable.push((r, h));
                }
                Hit::Update => {
                    more |= self.update(&mut side, x, 0.0, now, dt);
                    pressable.push((r, h));
                }
                _ => {
                    let d = match h {
                        Hit::Send => SEND,
                        Hit::Pause => PAUSE,
                        Hit::New => PLUS,
                        Hit::Settings => GEAR,
                        _ => CLOSE,
                    };
                    self.round_button(&mut side, &mut pressable, x, 0.0, d, h, dt);
                }
            }
            x += w + 2.0;
        }
        hits.extend(pressable.into_iter().map(|(r, h)| (r.moved(right, y), h)));
        let e = ease(SETTLE, (now - self.side.1 - 0.05) / 0.26);
        if e == 1.0 {
            to.put(&side.px, right, y, 1.0);
        } else {
            to.put_scaled(&side.px, right + wide / 2.0, y + 19.0, 0.7 + 0.3 * e, e);
            more = true;
        }
        if let Some((old, w, at)) = &self.side_old {
            let e = ease(AWAY, (now - at) / 0.13);
            if e < 1.0 {
                to.put_scaled(&old.px, W - 8.0 - w / 2.0, y + 19.0, 1.0 - 0.3 * e, 1.0 - e);
                more = true;
            } else {
                self.side_old = None;
            }
        }
        self.side_now = Some((side, wide));
        (to, hits, falling || more || come < 1.0 || gone < 1.0)
    }

    // ---- One picture ----------------------------------------------------------------------------
    pub fn frame(&mut self, now: f64) -> Shown {
        self.letters.tidy();
        let k = self.letters.k;
        let dt = (now - self.last).clamp(0.0, 0.05) as f32;
        self.level += (self.heard - self.level) * (dt * 16.0).min(1.0);
        self.heard *= (1.0 - dt * 5.0).max(0.0);
        let cooling: Vec<Hit> = self.warm.iter().filter(|(h, v)| **v != if self.over.as_ref() == Some(*h) { 1.0 } else { 0.0 }).map(|(h, _)| h.clone()).collect();
        if self.handing.is_some_and(|t| now - t >= 1.0) {
            self.handing = None;
            self.parts[P_BAR].stale = true;
        }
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
                if i == P_ASK {
                    self.detail = (0.0, 0.0);
                }
                if i == P_LOG {
                    (self.tall, self.rows, self.scroll) = (0.0, Glide::still(0.0), 0.0);
                }
            }
            if id.is_empty() || !self.parts[i].stale {
                continue;
            }
            let (layer, hits, more) = match i {
                P_LOG => self.log(now),
                P_CONNECT => self.connect(now, dt),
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
        let kind = (size.0, size.1, self.dark, self.glassy());
        if self.plate.as_ref().is_none_or(|p| p.0 != kind) {
            let mut bare = Layer::new(W, h, k);
            bare.round(all, ROUND, if self.glassy() { l.tint } else { l.opaque });
            if self.glassy() {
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
            self.glowing(&mut card, size, if still() { 0.0 } else { now }, glow);
            moving |= !still() || self.glow.moving(now);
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
            self.sheet.put_scaled(&card.px, rect.x + W / 2.0, rect.y + h / 2.0 + down, small, opacity);
        }
        if self.offered {
            self.sheet.frame(rect.inset(-1.0), ROUND + 1.0, 2.0, self.ink.fade(opacity));
        }
        if let Some(h) = &self.ring_at {
            match self.rect(h) {
                Some(r) => {
                    let round = (r.h / 2.0).min(if matches!(h, Hit::Fix(_)) { 5.0 } else { 19.0 });
                    self.sheet.frame(r.inset(-1.0), round + 1.0, 2.0, self.ink.fade(opacity));
                }
                None => self.ring_at = None,
            }
        }
        let menu = self.listed(now, &mut moving);
        self.tipped(now, opacity, &mut moving);
        self.last = now;
        let shrink = (W * (1.0 - small) / 2.0, h * (1.0 - small) / 2.0);
        Shown { rect: Rect::new(rect.x + shrink.0, rect.y + shrink.1 + down, W * small, h * small), radius: ROUND * small, opacity, menu, moving }
    }

    /// The open list of models, on top of everything.
    fn listed(&mut self, now: f64, moving: &mut bool) -> Rect {
        let l = look(self.dark);
        let Some(mut m) = self.menu.take() else { return Rect::default() };
        let r = m.rect;
        if m.seen.is_none() {
            let all = Rect::new(AROUND, AROUND, r.w, r.h);
            let mut to = Layer::new(r.w + 2.0 * AROUND, r.h + 2.0 * AROUND, self.letters.k);
            let shade = shadow(&to, all, 21.0, &[(-10.0, 18.0, 15.0, 0.42), (0.0, 3.0, 4.0, 0.12), (0.5, 0.0, 0.0, 0.16)]);
            to.px.data_mut().copy_from_slice(&shade);
            let pane = if self.dark { Rgba::hex(0x1e242d) } else { Rgba::hex(0xfafbfd) };
            to.round(all, 21.0, if self.glassy() { pane.fade(0.96) } else { l.opaque });
            to.round_gradient(all, 21.0, (0.0, all.y), (0.0, all.y + 72.0), &[(0.0, l.sheen), (1.0, l.sheen.fade(0.0))]);
            let names: Vec<(String, bool)> = self.choices().iter().map(|c| (c.name.clone(), c.id == self.state.claude.model)).collect();
            for (i, (name, used)) in names.iter().enumerate() {
                let row = Rect::new(all.x + 6.0, all.y + 6.0 + i as f32 * ROW, r.w - 12.0, ROW);
                if i == m.active {
                    to.round(row, 15.0, l.strong);
                }
                if *used {
                    to.icon(CHECK, row.x + 9.0, row.y + 9.5, 15.0, l.text);
                }
                let b = self.letters.block(name, BODY, 300.0, Fit::End);
                self.letters.draw(&mut to, &b, row.x + 28.0, row.y + (ROW - BODY.line) / 2.0, l.text);
            }
            to.rim(all, 21.0, 1.0, &l.rim);
            m.seen = Some(to);
        }
        let e = match m.closed {
            Some(t) => 1.0 - ease(AWAY, (now - t) / 0.12),
            None => ease(OUT, (now - m.at) / 0.26),
        };
        if e <= 0.0 && m.closed.is_some() {
            return Rect::default();
        }
        *moving |= e < 1.0;
        let seen = m.seen.as_ref().expect("made above");
        if e >= 1.0 {
            self.sheet.put(&seen.px, r.x - AROUND, r.y - AROUND, 1.0);
        } else {
            self.sheet.put_scaled(&seen.px, r.x + r.w / 2.0, r.y + r.h / 2.0 - 7.0 * (1.0 - e), 0.975 + 0.025 * e, e);
        }
        let open = m.closed.is_none();
        self.menu = Some(m);
        if !open {
            return Rect::default();
        }
        self.hits.push((r, Hit::Pane));
        for i in 0..self.choices().len() {
            self.hits.push((Rect::new(r.x + 6.0, r.y + 6.0 + i as f32 * ROW, r.w - 12.0, ROW), Hit::Choice(i)));
        }
        r
    }

    /// Says what a button does, for whoever rests on it.
    fn tipped(&mut self, now: f64, opacity: f32, moving: &mut bool) {
        let (Some(h), since) = self.tip.clone() else { return };
        let e = ease(OUT, (now - since - TIP) / 0.16);
        if e <= 0.0 || self.menu.is_some() || self.down.is_some() {
            return;
        }
        let words = self.tip_words(&h);
        let Some(from) = self.rect(&h).filter(|_| !words.is_empty()) else { return };
        *moving |= e < 1.0;
        let l = look(self.dark);
        let b = self.letters.block(&words, Style { size: 12.5, line: 17.0, weight: 450 }, 270.0, Fit::Wrap);
        let (w, tall) = (b.w + 20.0, b.h + 12.0);
        let x = (from.x + from.w / 2.0 - w / 2.0).clamp(ROOM - 6.0, WINDOW.0 - ROOM + 6.0 - w);
        let mut to = Layer::new(w + 24.0, tall + 24.0, self.letters.k);
        let all = Rect::new(12.0, 12.0, w, tall);
        let shade = shadow(&to, all, 11.0, &[(-2.0, 4.0, 5.0, 0.3), (0.5, 0.0, 0.0, 0.16)]);
        to.px.data_mut().copy_from_slice(&shade);
        to.round(all, 11.0, if self.dark { Rgba::hex(0x2a323d) } else { Rgba::hex(0xfdfdfe) });
        self.letters.draw(&mut to, &b, 22.0, 18.0, l.text);
        self.sheet.put(&to.px, x - 12.0, from.y - 7.0 - tall - 12.0 + 3.0 * (1.0 - e), e * opacity);
    }

    /// Something will happen without anybody doing anything.
    pub fn due(&self, now: f64) -> bool {
        let tip = self.tip.0.is_some() && (self.tip.1 + TIP..self.tip.1 + TIP + 0.3).contains(&now);
        tip || self.handing.is_some_and(|t| now - t >= 1.0)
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
            let ready = shadow(&self.sheet, r, ROUND, &[(-8.0, 12.0, 12.0, 0.38), (0.0, 2.0, 2.5, 0.14), (0.5, 0.0, 0.0, 0.3)]);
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

/// Soft shadows around a box, but not under it. Each one: how much larger than the box, how much lower, how soft, how dark.
fn shadow(on: &Layer, r: Rect, radius: f32, each: &[(f32, f32, f32, f32)]) -> Vec<u8> {
    let (w, h, k) = (on.px.width(), on.px.height(), on.k);
    let all: Vec<(Vec<u8>, f32)> = each
        .iter()
        .map(|&(grow, down, soft, dark)| {
            let mut c = cover(w, h, r.inset(-grow).moved(0.0, down), radius + grow, k);
            if soft > 0.0 {
                blur(&mut c, w as usize, h as usize, 1, soft * k);
            }
            (c, dark)
        })
        .collect();
    let inside = cover(w, h, r, radius, k);
    let mut ready = vec![0u8; inside.len() * 4];
    for (i, p) in ready.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let left: f32 = all.iter().map(|(c, dark)| 1.0 - c[i] as f32 / 255.0 * dark).product();
        let a = (1.0 - left) * (255 - inside[i]) as f32;
        *p = [(a * 0.031) as u8, (a * 0.055) as u8, (a * 0.086) as u8, (a + 0.5) as u8];
    }
    ready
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
    #[test]
    fn a_model_is_chosen_from_the_list() {
        let mut p = panel(r#"{"claude":{"status":"ready","model":"o","models":[{"id":"o","name":"Opus 5.6"},{"id":"h","name":"Haiku 5.5"},{"id":"x","name":"Opus 4.1","older":true}]},"glass":true}"#);
        settle(&mut p, 0.0);
        p.open_menu(2.0);
        let s = settle(&mut p, 2.0);
        assert!(s.menu.h == 80.0 && !s.moving, "{s:?}");
        assert_eq!(p.hit(s.menu.x + 20.0, s.menu.y + 6.0 + 34.0 + 10.0), Some(Hit::Choice(1)));
        assert_eq!(p.label(&Hit::Choice(1)), "Haiku 5.5");
        p.menu_go(|i, _| Some(i + 1));
        assert_eq!(p.menu_pick(), Some(Hit::Choice(1)));
        p.close_menu(4.0);
        assert_eq!(settle(&mut p, 4.0).menu, Rect::default());
    }

    #[test]
    fn claude_is_fetched_and_connected() {
        let mut p = panel(r#"{"claude":{"status":"absent","total":240000000}}"#);
        settle(&mut p, 0.0);
        assert!(p.find("Connect").is_some() && p.find("Model").is_none());
        p.show(serde_json::from_str(r#"{"claude":{"status":"installing","done":60000000,"total":240000000}}"#).unwrap(), 2.0);
        settle(&mut p, 2.0);
        assert!(p.find("Cancel").is_some() && p.find("Connect").is_none());
        p.show(serde_json::from_str(r#"{"claude":{"status":"signed-out","error":"That did not work."}}"#).unwrap(), 4.0);
        settle(&mut p, 4.0);
        assert!(p.find("Sign in").is_some());
    }

    #[test]
    fn an_update_has_its_button() {
        let mut p = panel(&format!(r#"{{{READY},"update":{{"status":"found","next":"0.24.0"}}}}"#));
        settle(&mut p, 0.0);
        let (r, h) = p.find("Update").unwrap();
        assert!(h == Hit::Update && r.x < p.rect(&Hit::Settings).unwrap().x);
        assert_eq!(p.tip_words(&Hit::Update), "Update to Glyphs 0.24.0. It takes a few seconds");
    }

    #[test]
    fn words_in_the_conversation_can_be_selected() {
        let mut p = panel(&format!(r#"{{{READY},"messages":[{{"id":"1","role":"user","text":"Hello there"}},{{"id":"2","role":"agent","text":"Hi you"}}]}}"#));
        settle(&mut p, 0.0);
        let r = p.rect(&Hit::Log).unwrap();
        let from = p.spot(r.x, r.y).unwrap();
        p.choose(Some(from), false);
        let till = p.spot(r.x + r.w, r.y + r.h).unwrap();
        p.choose(Some(till), true);
        assert_eq!(p.chosen_text(), "Hello there\n\nHi you");
        p.choose(None, false);
        assert_eq!(p.chosen_text(), "");
    }

    #[test]
    fn the_tab_key_goes_around() {
        let mut p = panel(&format!("{{{READY}}}"));
        settle(&mut p, 0.0);
        p.focused = true;
        assert!(!p.tab(false));
        assert_eq!(p.at_tab(), Some(Hit::Model));
        p.focused = false;
        assert!(!p.tab(true) || p.at_tab().is_none());
    }

    #[test]
    fn a_long_mail_can_be_read_to_its_end() {
        let mail = "All of this goes out. ".repeat(60);
        let mut p = panel(&format!(r#"{{{READY},"phase":"approval","approval":{{"id":"a","action":"Send","reason":"It goes to Dana","detail":"{mail}"}}}}"#));
        settle(&mut p, 0.0);
        p.hover(Some(Hit::Detail), 2.0);
        p.wheel(-1e6);
        settle(&mut p, 2.0);
        assert!(p.detail.0 == p.detail.1 && p.detail.1 > 100.0, "{:?}", p.detail);
    }
}
