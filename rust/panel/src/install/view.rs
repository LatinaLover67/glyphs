//! What the installer's window looks like, and how it moves. Knows nothing about installing.
use crate::{
    ease::{AWAY, Curve, OUT, SETTLE, Way, ease, set_still, shaken, still},
    field::Field,
    glow::{Ring, shadow},
    look::{CLOSE, look},
    page::INKS,
    paint::{Layer, Rect, Rgba, icon},
    text::{Fit, Style, Type},
};
use std::collections::HashMap;
use tiny_skia::{Pixmap, Transform};

/// The glass, and the room around it for its shadow.
pub const W: f32 = 400.0;
pub const H: f32 = 500.0;
pub const ROOM: f32 = 34.0;
pub const ROUND: f32 = 27.0;
const SIDE: f32 = 28.0;
const WIDE: f32 = W - 2.0 * SIDE;
/// The part of the privacy policy that is seen at once.
const READ: Rect = Rect::new(SIDE, 60.0, W - SIDE - 10.0, 354.0);

const TITLE: Style = Style { size: 27.0, line: 33.0, weight: 600 };
const WORDS: Style = Style { size: 15.0, line: 22.0, weight: 400 };
const HEAD: Style = Style { size: 16.0, line: 20.0, weight: 600 };
const LABEL: Style = Style { size: 14.5, line: 18.0, weight: 600 };
const SMALL: Style = Style { size: 13.0, line: 18.0, weight: 400 };
const PRESS: Style = Style { size: 15.0, line: 20.0, weight: 600 };
const CHIP: Style = Style { size: 13.5, line: 18.0, weight: 600 };
const ENTRY: Style = Style { size: 14.0, line: 20.0, weight: 400 };
const CAP: Style = Style { size: 25.0, line: 32.0, weight: 600 };

const LESS: &str = "M5.5 10h9";
const BACK: &str = "M12 6l-4 4 4 4";
const TICK: &str = "M4.6 10.6l3.6 3.5 7.2-7.9";
const CURSOR: &str = "M2 2 25.8 9.75 13.7 13.7 9.75 25.8Z";
/// How long the old page takes to leave.
const LEAVES: f64 = 0.125;
pub const KEYS: [(&str, &str); 4] = [("ControlRight", "Right Ctrl"), ("F1", "F1"), ("F8", "F8"), ("Insert", "Insert")];

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Hit {
    Yes,
    No,
    Back,
    Policy,
    Web,
    Browse,
    Where,
    /// One of the switches.
    Turn(usize),
    Ink(usize),
    Key(usize),
    /// What shows how far one has read.
    Bar,
    Less,
    Shut,
}

/// The switches.
pub const DESK: usize = 0;
pub const START: usize = 1;
pub const FRESH: usize = 2;
pub const EXTRA: usize = 3;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum On {
    #[default]
    Say,
    Choose,
    Read,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Stage {
    Logo,
    /// The cursor at work, in the colour that is being chosen.
    Show,
    /// The key that is held to talk.
    Cap,
    Seal,
}
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Middle {
    #[default]
    None,
    Inks,
    Keys,
    Load,
    Extra,
}

/// What it shows at one time: something to look at, words, perhaps something to choose, and at most two buttons.
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub name: &'static str,
    pub on: On,
    pub stage: Option<Stage>,
    pub title: String,
    pub words: String,
    pub middle: Middle,
    pub yes: &'static str,
    pub no: &'static str,
    pub foot: String,
    pub back: bool,
    /// The way to the privacy policy is beside the foot.
    pub policy: bool,
    /// Which of the steps after installing.
    pub step: Option<usize>,
    /// Light goes round the edge.
    pub busy: bool,
}
impl Default for Page {
    fn default() -> Self {
        Self { name: "", on: On::Say, stage: Some(Stage::Logo), title: String::new(), words: String::new(), middle: Middle::None, yes: "", no: "", foot: String::new(), back: false, policy: false, step: None, busy: false }
    }
}

/// How something is on its way.
#[derive(Clone, Copy)]
struct Mix {
    solid: f32,
    low: f32,
    soft: f32,
    size: f32,
}
const REST: Mix = Mix { solid: 1.0, low: 0.0, soft: 0.0, size: 1.0 };
fn comes(t: f64, low: f32, soft: f32, size: f32, time: f64, curve: Curve) -> Mix {
    if t >= time || still() {
        return REST;
    }
    let (e, o) = (ease(curve, t / time), ease(if curve == SETTLE { OUT } else { curve }, t / time));
    Mix { solid: o, low: low * (1.0 - e), soft: soft * (1.0 - o), size: size + (1.0 - size) * e }
}
fn goes(t: f64, low: f32, soft: f32, size: f32, time: f64, curve: Curve) -> Mix {
    let e = ease(curve, t / time);
    Mix { solid: 1.0 - e, low: low * e, soft: soft * e, size: 1.0 + (size - 1.0) * e }
}

/// What a text was before, and since when it is another one.
#[derive(Default)]
struct Swap(String, f64);
const T_TITLE: usize = 0;
const T_WORDS: usize = 1;
const T_FOOT: usize = 2;
const T_CAP: usize = 3;

pub struct View {
    pub letters: Type,
    logo: Pixmap,
    dark: bool,
    glass: bool,
    page: Page,
    /// The page that is leaving, and since when.
    left: Option<(Page, f64)>,
    came: f64,
    stage: (Option<Stage>, f64),
    back: Way,
    dots: Way,
    glow: Way,
    swaps: [Swap; 4],
    ink: (Rgba, Rgba, f64),
    key: String,
    down_since: f64,
    pub turns: [bool; 4],
    /// Whether it may be asked if it should start with the computer.
    pub starts: bool,
    pub place: Field,
    pub place_words: String,
    /// So many steps there are.
    pub steps: usize,
    pub load_words: String,
    /// How much of the bar is filled, and how much it should be.
    pub bar: f64,
    pub wanted: f64,
    /// The bar counts these megabytes, and otherwise a hundred parts.
    pub total: f64,
    count: Vec<(char, char, f64)>,
    counted: f64,
    policy: Vec<String>,
    tall: f32,
    scroll: f32,
    glide: f32,
    pull: Option<(f32, f32)>,
    spots: Vec<(Hit, Rect)>,
    ways: HashMap<(Hit, u8), Way>,
    over: Option<Hit>,
    pressed: Option<Hit>,
    pub focus: Option<Hit>,
    /// The keyboard is used to get around, so it shows where it is.
    pub rim: bool,
    shake: (Option<Hit>, f64),
    ring: Ring,
    shade: Option<((u32, u32), Vec<u8>)>,
    sway: f32,
    shown: f64,
    appears: (bool, f64, f32),
    pop: f64,
    now: f64,
    until: f64,
    out: Layer,
}

impl View {
    pub fn new(k: f32, dark: bool, glass: bool, policy: &str) -> Self {
        let rest = |v: f32, time: f64| Way::new(v, time, OUT);
        let ink = Rgba::hex(0x8b3dff);
        Self {
            letters: Type::new(k),
            logo: Pixmap::decode_png(include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/icon.png"))).expect("our own picture"),
            dark,
            glass,
            page: Page { stage: None, ..Page::default() },
            left: None,
            came: 0.0,
            stage: (None, -9.0),
            back: rest(0.0, 0.26),
            dots: rest(0.0, 0.24),
            glow: rest(0.0, 0.6),
            swaps: Default::default(),
            ink: (ink, ink, -9.0),
            key: "ControlRight".into(),
            down_since: -9.0,
            turns: [false; 4],
            starts: true,
            place: Field::default(),
            place_words: String::new(),
            steps: 3,
            load_words: String::new(),
            bar: 0.0,
            wanted: 0.0,
            total: 0.0,
            count: Vec::new(),
            counted: -9.0,
            policy: policy.lines().map(str::to_owned).collect(),
            tall: 0.0,
            scroll: 0.0,
            glide: 0.0,
            pull: None,
            spots: Vec::new(),
            ways: HashMap::new(),
            over: None,
            pressed: None,
            focus: None,
            rim: false,
            shake: (None, -9.0),
            ring: Ring::default(),
            shade: None,
            sway: 0.0,
            shown: 0.0,
            appears: (true, -9.0, 1.0),
            pop: -9.0,
            now: 0.0,
            until: 0.0,
            out: Layer::new(W + 2.0 * ROOM, H + 2.0 * ROOM, k),
        }
    }

    pub fn scale(&mut self, k: f32) {
        self.letters.scale(k);
        self.shade = None;
        self.out = Layer::new(W + 2.0 * ROOM, H + 2.0 * ROOM, k);
    }
    pub fn picture(&self) -> &Pixmap {
        &self.out.px
    }
    pub fn page(&self) -> &Page {
        &self.page
    }
    /// One page is giving way to the next, and a click is meant for neither.
    pub fn turning(&self) -> bool {
        self.left.is_some()
    }
    pub fn stir(&mut self) {
        self.until = self.until.max(self.now + 1.2);
    }
    pub fn ink(&mut self, to: Rgba) {
        if to != self.ink.1 {
            self.ink = (self.inked(), to, self.now);
        }
        self.stir();
    }
    fn inked(&self) -> Rgba {
        self.ink.0.mix(self.ink.1, ease(OUT, (self.now - self.ink.2) / 0.26))
    }
    /// The cursor soon goes and presses something.
    pub fn demo(&mut self, at: f64) {
        self.shown = at;
    }
    /// The logo is glad.
    pub fn pop(&mut self) {
        self.pop = self.now;
        self.stir();
    }
    pub fn shake(&mut self, what: Hit) {
        self.shake = (Some(what), self.now);
        self.stir();
    }
    /// The whole window comes or goes.
    pub fn appear(&mut self, on: bool, from: f32) {
        self.appears = (on, self.now, from);
        self.stir();
    }
    fn whole(&self) -> (f32, f32) {
        let (on, at, from) = self.appears;
        let t = if still() { 1.0 } else { ((self.now - at) / if on { 0.42 } else { 0.17 }).clamp(0.0, 1.0) };
        if on {
            let e = ease(OUT, t);
            ((e * 1.2).min(1.0), from + (1.0 - from) * e)
        } else {
            let e = (t * t) as f32;
            (1.0 - e, 1.0 - (1.0 - from) * e)
        }
    }
    /// Where the glass is, how round, and how solid.
    pub fn card(&self) -> (Rect, f32, f32) {
        let (solid, z) = self.whole();
        (Rect::new(W / 2.0 * (1.0 - z), H / 2.0 * (1.0 - z), W * z, H * z), ROUND * z, solid)
    }
    pub fn gone(&self) -> bool {
        !self.appears.0 && self.now - self.appears.1 >= if still() { 0.0 } else { 0.17 }
    }

    pub fn show(&mut self, p: Page) {
        let now = self.now;
        if p.stage != self.page.stage {
            self.stage = (self.page.stage, now);
        }
        self.back.aim(p.back as u8 as f32, now);
        self.dots.aim(p.step.is_some() as u8 as f32, now);
        self.glow.time = if p.busy { 0.6 } else { 0.45 };
        self.glow.aim(p.busy as u8 as f32, now);
        self.until = self.until.max(now + 2.4);
        let old = std::mem::replace(&mut self.page, p);
        if self.left.is_some() {
            return;
        }
        if old.name == self.page.name {
            for (i, (was, is)) in [(old.title, &self.page.title), (old.words, &self.page.words), (old.foot, &self.page.foot)].into_iter().enumerate() {
                if was != *is {
                    self.swaps[i] = Swap(was, now);
                }
            }
        } else if old.name.is_empty() || still() {
            self.arrive();
        } else {
            self.left = Some((old, now));
        }
    }
    fn arrive(&mut self) {
        (self.left, self.came) = (None, self.now);
        self.focus = None;
        (self.scroll, self.glide) = (0.0, 0.0);
        self.swaps[..3].iter_mut().for_each(|s| s.1 = -9.0);
        self.count.clear();
    }
    /// Another text in the same place.
    pub fn say(&mut self, words: &str) {
        if self.page.words != words {
            let was = std::mem::replace(&mut self.page.words, words.into());
            // One that is still on its way is replaced without another movement.
            if self.now - self.swaps[T_WORDS].1 > 0.12 {
                self.swaps[T_WORDS] = Swap(was, self.now);
            }
            self.stir();
        }
    }
    pub fn key(&self) -> &str {
        &self.key
    }
    pub fn put_key(&mut self, code: &str, pressed: bool) {
        if self.key != code {
            let was = named(&self.key).to_owned();
            self.swaps[T_CAP] = Swap(was, self.now);
            self.key = code.into();
        }
        if pressed {
            self.down_since = self.now;
        }
        self.stir();
    }

    // ---- Small parts -----------------------------------------------------------------------------------------------

    fn way(&mut self, of: Hit, kind: u8, to: f32, time: f64, curve: Curve) -> f32 {
        let now = self.now;
        let w = self.ways.entry((of, kind)).or_insert(Way::new(to, time, curve));
        w.aim(to, now);
        w.now(now)
    }
    fn warm(&mut self, h: Hit) -> f32 {
        let on = self.over == Some(h) && !self.turning();
        self.way(h, 0, on as u8 as f32, 0.15, OUT)
    }
    fn small(&mut self, h: Hit) -> f32 {
        let on = self.over == Some(h) && self.pressed == Some(h);
        self.way(h, 1, on as u8 as f32, if on { 0.12 } else { 0.32 }, if on { OUT } else { SETTLE })
    }
    fn away(&self, h: Hit) -> f32 {
        if self.shake.0 == Some(h) { shaken(self.now - self.shake.1) } else { 0.0 }
    }

    /// Notes where something is, and shows whether the keyboard is on it.
    fn spot(&mut self, to: &mut Layer, h: Hit, r: Rect, round: f32) {
        self.spots.push((h, r));
        if self.rim && self.focus == Some(h) {
            to.frame(r.inset(-3.5), round + 3.5, 2.0, look(self.dark).text);
        }
    }

    /// Lines of text as they fit. A line that the text itself begins stays one.
    fn lines(&mut self, text: &str, s: Style, width: f32) -> Vec<String> {
        let mut out = Vec::new();
        for part in text.lines() {
            let mut line = String::new();
            for w in part.split_whitespace() {
                let longer = if line.is_empty() { w.to_owned() } else { format!("{line} {w}") };
                if !line.is_empty() && self.letters.block(&longer, s, 4000.0, Fit::Wrap).w > width {
                    out.push(std::mem::replace(&mut line, w.to_owned()));
                } else {
                    line = longer;
                }
            }
            out.push(line);
        }
        out
    }

    /// Lines in the middle. `word` says how solid and how low each word is.
    fn centred(&mut self, to: &mut Layer, lines: &[String], (s, c): (Style, Rgba), y: f32, word: impl Fn(usize) -> (f32, f32)) {
        let mut before = 0;
        for (i, l) in lines.iter().enumerate() {
            let b = self.letters.block(l, s, WIDE, Fit::Wrap);
            self.letters.draw_by(to, &b, (W - b.w) / 2.0, y + i as f32 * s.line, |_| c, |n| word(n + before));
            before += l.split_whitespace().count();
        }
    }

    /// Draws something that is on its way somewhere.
    fn part(&mut self, card: &mut Layer, area: Rect, m: Mix, draw: impl FnOnce(&mut Self, &mut Layer)) {
        if m.solid >= 1.0 && m.low == 0.0 && m.size == 1.0 {
            return draw(self, card);
        }
        let mut t = Layer::new(W, H, card.k);
        draw(self, &mut t);
        if m.solid <= 0.0 {
            return;
        }
        let area = area.inset(-14.0);
        let mut p = t.part(area);
        if m.soft > 0.25 {
            p.px = p.blurred(m.soft);
        }
        if m.size == 1.0 {
            card.put(&p.px, area.x, area.y + m.low, m.solid);
        } else {
            card.put_scaled(&p.px, area.x + area.w / 2.0, area.y + area.h / 2.0 + m.low, m.size, m.solid);
        }
    }

    /// One of the texts of a page. Gives back how high it is.
    fn text(&mut self, card: &mut Layer, n: usize, y: f32, page: &Page, out: Option<f64>) -> f32 {
        let (text, s, width, apart, delay) = match n {
            T_TITLE => (&page.title, TITLE, WIDE, 0.034, 0.02),
            _ => (&page.words, WORDS, 304.0, 0.012, 0.09),
        };
        let c = if n == T_TITLE { look(self.dark).text } else { look(self.dark).muted };
        let lines = self.lines(text, s, width);
        let high = lines.len() as f32 * s.line;
        let area = Rect::new(SIDE, y, WIDE, high.max(s.line));
        let since = self.now - self.came;
        if let Some(t) = out {
            self.part(card, area, goes(t, 4.0, 6.0, 1.0, 0.11, OUT), |v, to| v.centred(to, &lines, (s, c), y, |_| (1.0, 0.0)));
        } else if self.swaps[n].1 > self.came {
            self.swapped(card, area, n, (s, c), y, &lines);
        } else {
            self.centred(card, &lines, (s, c), y, |i| {
                let e = ease(OUT, (since - delay - i.min(40) as f64 * apart) / 0.34);
                (e, 6.0 * (1.0 - e))
            });
        }
        high
    }

    /// First the old text leaves, then the new one comes.
    fn swapped(&mut self, card: &mut Layer, area: Rect, n: usize, (s, c): (Style, Rgba), y: f32, lines: &[String]) {
        let t = self.now - self.swaps[n].1;
        let (old, m) = if t < 0.12 && !still() {
            let was = self.swaps[n].0.clone();
            (Some(self.lines(&was, s, if n == T_WORDS { 304.0 } else { WIDE })), goes(t, -4.0, 5.0, 1.0, 0.12, AWAY))
        } else {
            (None, comes(t - 0.12, 4.0, 5.0, 1.0, 0.24, OUT))
        };
        let lines = old.as_deref().unwrap_or(lines);
        self.part(card, Rect { h: area.h.max(lines.len() as f32 * s.line), ..area }, m, |v, to| v.centred(to, lines, (s, c), y, |_| (1.0, 0.0)));
    }

    fn wide(&mut self, words: &str) -> f32 {
        (self.letters.block(words, PRESS, 360.0, Fit::End).w + 44.0).max(104.0)
    }
    fn button(&mut self, to: &mut Layer, h: Hit, words: &str, r: Rect, main: bool) {
        let l = look(self.dark);
        let (warm, small) = (self.warm(h), self.small(h));
        let shape = Rect::new(r.x + r.w * 0.025 * small, r.y + r.h * 0.025 * small, r.w * (1.0 - 0.05 * small), r.h * (1.0 - 0.05 * small));
        let half = shape.h / 2.0;
        to.round(shape, half, if main { l.solid.mix(l.on_solid, 0.12 * warm) } else { l.fill });
        if !main {
            to.round(shape, half, l.fill.fade(warm));
        }
        let s = if r.h < 40.0 { ENTRY_BUTTON } else { PRESS };
        let b = self.letters.block(words, s, r.w, Fit::End);
        self.letters.draw(to, &b, r.x + (r.w - b.w) / 2.0, r.y + (r.h - s.line) / 2.0 - 0.5, if main { l.on_solid } else { l.text });
        self.spot(to, h, r, r.h / 2.0);
    }
    /// Two buttons beside each other, the main one on the right.
    fn buttons(&mut self, to: &mut Layer, y: f32, no: (Hit, &str), yes: (Hit, &str)) {
        let all: Vec<(Hit, &str)> = [no, yes].into_iter().filter(|b| !b.1.is_empty()).collect();
        let wide: Vec<f32> = all.iter().map(|b| self.wide(b.1)).collect();
        let mut x = (W - wide.iter().sum::<f32>() - 10.0 * (all.len().max(1) - 1) as f32) / 2.0;
        for (&(h, words), w) in all.iter().zip(&wide) {
            self.button(to, h, words, Rect::new(x, y, *w, 40.0), h == Hit::Yes);
            x += w + 10.0;
        }
    }

    fn switch(&mut self, to: &mut Layer, n: usize, x: f32, y: f32) {
        let (h, l) = (Hit::Turn(n), look(self.dark));
        let at = self.way(h, 2, self.turns[n] as u8 as f32, 0.32, SETTLE);
        let t = at.clamp(0.0, 1.0);
        let r = Rect::new(x, y, 42.0, 26.0);
        to.round(r, 13.0, track(self.dark).mix(l.solid, t));
        to.dot(x + 13.0 + 16.0 * at, y + 13.0, 10.0, Rgba::hex(0xffffff).mix(l.on_solid, t));
        self.spot(to, h, r, 13.0);
    }
    /// A name, a hint under it, and the switch on the right. Gives back how high it is.
    fn row(&mut self, to: &mut Layer, y: f32, n: usize, name: &str, hint: &str) -> f32 {
        let l = look(self.dark);
        let hint = if hint.is_empty() { Vec::new() } else { self.lines(hint, SMALL, WIDE - 58.0) };
        let high = if hint.is_empty() { 26.0 } else { 20.0 + 18.0 * hint.len() as f32 };
        let b = self.letters.block(name, LABEL, WIDE - 58.0, Fit::End);
        self.letters.draw(to, &b, SIDE, if hint.is_empty() { y + 4.0 } else { y }, l.text);
        for (i, h) in hint.iter().enumerate() {
            let b = self.letters.block(h, SMALL, WIDE, Fit::End);
            self.letters.draw(to, &b, SIDE, y + 20.0 + 18.0 * i as f32, l.muted);
        }
        self.switch(to, n, W - SIDE - 42.0, y + (high - 26.0) / 2.0);
        high
    }

    // ---- What is seen on top ------------------------------------------------------------------------------------------

    fn top(&mut self, card: &mut Layer, dt: f64) {
        let (old, at) = self.stage;
        let t = self.now - at;
        let area = |s: Stage| match s {
            Stage::Logo => Rect::new(W / 2.0 - 56.0, 58.0, 112.0, 112.0),
            Stage::Show => Rect::new(82.0, 62.0, 236.0, 104.0),
            Stage::Cap => Rect::new(W / 2.0 - 110.0, 70.0, 220.0, 88.0),
            Stage::Seal => Rect::new(W / 2.0 - 42.0, 72.0, 84.0, 84.0),
        };
        if let Some(s) = old.filter(|_| t < 0.13 && !still()) {
            self.part(card, area(s), goes(t, 0.0, 4.0, 0.7, 0.13, AWAY), |v, to| v.staged(to, s));
        }
        let Some(s) = self.page.stage else { return };
        if s == Stage::Show {
            self.shown = (self.shown + dt) % 3.6;
        }
        let m = if s == Stage::Seal { comes(t, 9.0, 9.0, 0.8, 0.4, SETTLE) } else { comes(t - 0.05, 0.0, 4.0, 0.7, 0.26, SETTLE) };
        self.part(card, area(s), m, |v, to| v.staged(to, s));
    }

    fn staged(&mut self, to: &mut Layer, s: Stage) {
        let l = look(self.dark);
        match s {
            Stage::Logo => {
                // Like a cursor on its way: it rises and falls a little while there is work to do.
                let (t, w) = (self.now, self.sway);
                let (y, turn) = ((t * 2.4).sin() as f32 * 5.0 * w, (t * 1.7).sin() as f32 * 4.0 * w);
                let pop = 0.8 + 0.2 * ease(SETTLE, (self.now - self.pop) / 0.62);
                let size = 112.0 * to.k / self.logo.width() as f32 * pop;
                let half = self.logo.width() as f32 / 2.0;
                let place = Transform::from_translate(-half, -half).post_scale(size, size).post_rotate(turn).post_translate(W / 2.0 * to.k, (114.0 + y) * to.k);
                let paint = tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() };
                to.px.draw_pixmap(0, 0, self.logo.as_ref(), &paint, place, None);
            }
            Stage::Show => self.demonstrated(to, 82.0, 62.0),
            Stage::Cap => {
                let name = named(&self.key).to_owned();
                let b = self.letters.block(&name, CAP, 220.0, Fit::End);
                let w = (b.w + 56.0).max(104.0);
                let x = (W - w) / 2.0 + self.away(Hit::Key(0));
                let low = 7.0 * (1.0 - ease(SETTLE, (self.now - self.down_since) / 0.34));
                to.round(Rect::new(x, 78.0, w, 80.0), 21.0, l.strong);
                let r = Rect::new(x, 70.0 + low, w, 80.0);
                to.round(r, 21.0, if self.dark { Rgba::hex(0x323a45) } else { Rgba::hex(0xffffff) });
                to.rim(r, 21.0, 1.0, &[l.rim[0], (1.0, l.rim[2].1)]);
                let t = self.now - self.swaps[T_CAP].1;
                let (words, m) = if t < 0.12 && !still() { (self.swaps[T_CAP].0.clone(), goes(t, -4.0, 5.0, 1.0, 0.12, AWAY)) } else { (name, comes(t - 0.12, 4.0, 5.0, 1.0, 0.24, OUT)) };
                let b = self.letters.block(&words, CAP, 220.0, Fit::End);
                self.part(to, r, m, |v, to| v.letters.draw(to, &b, r.x + (r.w - b.w) / 2.0, r.y + 23.0, l.text));
            }
            Stage::Seal => {
                to.dot(W / 2.0, 114.0, 42.0, l.good);
                // The tick is drawn from its beginning to its end.
                let much = ease(OUT, (self.now - self.stage.1 - 0.2) / 0.34);
                if much > 0.0 && let Some(p) = icon(TICK) {
                    let mut line = Layer::new(W, H, to.k);
                    line.line(&p, 2.2, l.on_good, Transform::from_scale(2.1, 2.1).post_translate(W / 2.0 - 21.0, 93.0));
                    let seen = line.part(Rect::new(W / 2.0 - 21.0, 72.0, 42.0 * much, 84.0));
                    to.put(&seen.px, W / 2.0 - 21.0, 72.0, 1.0);
                }
            }
        }
    }

    /// The cursor goes from one button to the other and presses it.
    fn demonstrated(&mut self, to: &mut Layer, x: f32, y: f32) {
        let (l, ink, t) = (look(self.dark), self.inked(), self.shown);
        let (a, b) = ((62.0, 26.0), (176.0, 68.0));
        let there = t < 1.8;
        let u = t % 1.8;
        let p = ease(OUT, ((u - 0.1) / 0.75).clamp(0.0, 1.0));
        let way = if there { p } else { 1.0 - p };
        let at = (x + a.0 + (b.0 - a.0) * way, y + a.1 + (b.1 - a.1) * way + (way * std::f32::consts::PI).sin() * if there { -10.0 } else { 10.0 });
        let since = u - 0.8;
        let press = if (0.0..=0.3).contains(&since) { (since / 0.3 * std::f64::consts::PI).sin() as f32 } else { 0.0 };
        let (new, old) = (((since - 0.05) / 0.12).clamp(0.0, 1.0) as f32, (1.0 - (since - 0.05) / 0.3).clamp(0.0, 1.0) as f32);
        for (r, much) in [(Rect::new(x + 6.0, y + 6.0, 98.0, 36.0), if there { old } else { new }), (Rect::new(x + 128.0, y + 52.0, 98.0, 36.0), if there { new } else { old })] {
            to.round(r, 18.0, l.fill);
            to.round(r, 18.0, ink.fade(0.85 * much));
        }
        let r = ((since - 0.06) / 0.46).clamp(0.0, 1.0);
        if r > 0.0 && r < 1.0 {
            let wide = ease(OUT, r);
            to.ring(at.0, at.1, 24.5 * (0.12 + 0.88 * wide), 3.0, ink.fade(1.0 - wide));
        }
        let s = 1.571 * (1.0 - 0.2 * press);
        if let Some(p) = icon(CURSOR) {
            let place = |dx: f32, dy: f32| Transform::from_translate(-2.0, -2.0).post_scale(s, s).post_translate(at.0 + dx, at.1 + dy);
            for (soft, dark) in [(2.0, 0.16), (5.0, 0.1), (8.0, 0.05)] {
                to.line(&p, soft, Rgba(0.0, 0.0, 0.0, dark), place(0.0, 2.0));
            }
            if let Some(p) = p.transform(place(0.0, 0.0)) {
                to.path(&p, ink);
                to.path_gradient(&p, at, (at.0 + 37.0, at.1 + 37.0), &[(0.0, Rgba::grey(255, 0.5)), (0.55, Rgba::grey(255, 0.0))]);
                to.line(&p, 2.0 * s, Rgba::hex(0xffffff), Transform::identity());
            }
        }
    }

    // ---- What can be chosen ---------------------------------------------------------------------------------------------

    fn inks(&mut self, to: &mut Layer, y: f32) {
        let text = look(self.dark).text;
        for (i, (hex, _)) in INKS.iter().enumerate() {
            let (x, y) = (92.0 + 54.0 * (i % 5) as f32, y + 16.0 + 50.0 * (i / 5) as f32);
            let c = Rgba::parse(hex).unwrap_or(self.ink.1);
            let h = Hit::Ink(i);
            let on = self.way(h, 2, (c == self.ink.1) as u8 as f32, 0.32, SETTLE);
            let radius = 16.0 * (1.0 + 0.1 * self.warm(h));
            if on > 0.0 {
                to.ring(x, y, 20.0 * (0.8 + 0.2 * on), 2.0, text.fade(on.min(1.0)));
            }
            to.dot(x, y, radius, c);
            to.round_gradient(Rect::new(x - radius + 1.0, y - radius + 1.0, 2.0 * radius - 2.0, 2.0 * radius - 2.0), radius - 1.0, (0.0, y - radius), (0.0, y + radius), &[(0.0, Rgba::grey(255, 0.35)), (0.55, Rgba::grey(255, 0.0))]);
            to.ring(x, y, radius - 0.5, 1.0, Rgba(0.0, 0.0, 0.0, 0.12));
            self.spot(to, h, Rect::new(x - 21.0, y - 21.0, 42.0, 42.0), 21.0);
        }
    }

    fn keys(&mut self, to: &mut Layer, y: f32) {
        let l = look(self.dark);
        let all: Vec<_> = KEYS.iter().map(|k| self.letters.block(k.1, CHIP, 200.0, Fit::End)).collect();
        let mut x = (W - all.iter().map(|b| b.w + 38.0).sum::<f32>()) / 2.0 + 4.0;
        for (i, b) in all.iter().enumerate() {
            let (h, r) = (Hit::Key(i), Rect::new(x, y, b.w + 30.0, 34.0));
            let warm = self.warm(h);
            to.round(r, 17.0, l.fill);
            to.round(r, 17.0, l.fill.fade(warm));
            let on = self.way(h, 2, (KEYS[i].0 == self.key) as u8 as f32, 0.2, OUT);
            if on > 0.0 {
                to.frame(r.inset(0.75), 16.25, 1.5, l.text.fade(on));
            }
            self.letters.draw(to, b, x + 15.0, y + 7.5, l.text);
            self.spot(to, h, r, 17.0);
            x += r.w + 8.0;
        }
    }

    fn load(&mut self, to: &mut Layer, y: f32) {
        let l = look(self.dark);
        let r = Rect::new(W / 2.0 - 132.0, y + 10.0, 264.0, 4.0);
        to.round(r, 2.0, l.strong);
        to.round(Rect { w: r.w * self.bar.clamp(0.0, 1.0) as f32, ..r }, 2.0, self.inked());
        // Digits that are still rolling are let finish.
        if self.now - self.counted >= 0.13 {
            self.counted = self.now;
            let mb = |b: f64| (b / 1e6).round();
            let say = if self.total > 0.0 { format!("{} of {} MB", mb(self.bar * self.total), mb(self.total)) } else { format!("{}%", (self.bar * 100.0 + 0.001).floor()) };
            self.counts(&say);
        }
        let words = self.load_words.clone();
        let b = self.letters.block(&words, SMALL, WIDE, Fit::End);
        let all = self.count.clone();
        let cells: Vec<f32> = all.iter().map(|c| self.cell(c.0)).collect();
        let mut x = (W - cells.iter().sum::<f32>() - if words.is_empty() { 0.0 } else { b.w }) / 2.0;
        let y = y + 26.0;
        if !words.is_empty() {
            self.letters.draw(to, &b, x, y, l.muted);
            x += b.w;
        }
        for (&(new, old, at), w) in all.iter().zip(&cells) {
            let t = if still() { 9.0 } else { self.now - at };
            let (e, gone) = (ease(SETTLE, t / 0.24), ease(AWAY, t / 0.16));
            for (c, low, solid) in [(new, 12.0 * (1.0 - e), ease(OUT, t / 0.24)), (old, -12.0 * gone, 1.0 - gone)] {
                if c != '\0' && solid > 0.0 {
                    let b = self.letters.block(c.encode_utf8(&mut [0; 4]), SMALL, 40.0, Fit::Wrap);
                    self.letters.draw(to, &b, x + (w - b.w) / 2.0, y + low, l.muted.fade(solid));
                }
            }
            x += w;
        }
    }
    fn cell(&mut self, c: char) -> f32 {
        match c {
            '0'..='9' => 8.0,
            ' ' => 3.6,
            c => self.letters.block(c.encode_utf8(&mut [0; 4]), SMALL, 40.0, Fit::Wrap).w,
        }
    }
    /// Numbers change digit by digit. They are counted from the end, so that 9 becomes 10 without everything moving over.
    fn counts(&mut self, say: &str) {
        let (new, now) = (say.chars().collect::<Vec<_>>(), self.now);
        let (n, was) = (new.len(), std::mem::take(&mut self.count));
        let mut changed = 0;
        self.count = new
            .into_iter()
            .enumerate()
            .map(|(i, c)| match (i + was.len()).checked_sub(n).map(|j| was[j]) {
                Some(o) if o.0 == c => o,
                o => {
                    changed += 1;
                    (c, o.map_or('\0', |o| o.0), now + 0.028 * (changed - 1) as f64)
                }
            })
            .collect();
    }

    // ---- The pages ----------------------------------------------------------------------------------------------------------

    /// How far the n-th part of the page is: it comes a little after the one before, and all leave together.
    fn mix(&self, n: usize, first: f64, apart: f64, out: Option<f64>) -> Mix {
        match out {
            Some(t) => goes(t, 4.0, 6.0, 1.0, 0.11, OUT),
            None => comes(self.now - self.came - first - n as f64 * apart, 8.0, 8.0, 1.0, 0.32, OUT),
        }
    }

    fn says(&mut self, card: &mut Layer, p: &Page, out: Option<f64>) {
        let l = look(self.dark);
        let mut y = 188.0;
        y += self.text(card, T_TITLE, y, p, out) + 9.0;
        y += self.text(card, T_WORDS, y, p, out) + 24.0;
        if p.middle != Middle::None && p.middle != Middle::Extra {
            let m = self.mix(0, 0.13, 0.055, out);
            self.part(card, Rect::new(SIDE, y, WIDE, 84.0), m, |v, to| match p.middle {
                Middle::Inks => v.inks(to, y),
                Middle::Keys => v.keys(to, y),
                _ => v.load(to, y),
            });
        }
        // From the bottom upwards
        let way = "Privacy policy";
        let policy = if p.policy { self.letters.block(way, SMALL, 200.0, Fit::End).w + 7.0 } else { 0.0 };
        let foot = if p.foot.is_empty() { Vec::new() } else { self.lines(&p.foot, SMALL, WIDE - policy) };
        let high = (18.0 * foot.len() as f32 + 2.0).max(20.0);
        let bottom = H - 24.0 - high;
        let press = bottom - 14.0 - if p.yes.is_empty() && p.no.is_empty() { 0.0 } else { 40.0 };
        if p.middle == Middle::Extra {
            let m = self.mix(1, 0.13, 0.055, out);
            self.part(card, Rect::new(SIDE, press - 80.0, WIDE, 60.0), m, |v, to| {
                let hint = "Also what it downloaded, and the connection to Claude.";
                v.row(to, press - 24.0 - 56.0, EXTRA, "Remove my settings, too", hint);
            });
        }
        let m = self.mix(2, 0.13, 0.055, out);
        self.part(card, Rect::new(SIDE, press, WIDE, 40.0), m, |v, to| v.buttons(to, press, (Hit::No, p.no), (Hit::Yes, p.yes)));
        let m = self.mix(3, 0.13, 0.055, out);
        let area = Rect::new(SIDE, bottom, WIDE, high);
        self.part(card, area, m, |v, to| {
            let wide = foot.iter().map(|f| v.letters.block(f, SMALL, WIDE, Fit::Wrap).w).fold(0.0, f32::max);
            if out.is_none() && !p.policy && v.swaps[T_FOOT].1 > v.came {
                v.swapped(to, area, T_FOOT, (SMALL, l.muted), bottom + 2.0, &foot);
            } else {
                let shift = policy / 2.0;
                for (i, f) in foot.iter().enumerate() {
                    let b = v.letters.block(f, SMALL, WIDE, Fit::Wrap);
                    v.letters.draw(to, &b, (W - b.w) / 2.0 - shift, bottom + 2.0 + 18.0 * i as f32, l.muted);
                }
            }
            if p.policy {
                let b = v.letters.block(way, SMALL, 200.0, Fit::End);
                let x = (W + wide - policy) / 2.0 + 7.0;
                v.letters.draw(to, &b, x, bottom + 1.0, l.text);
                let r = Rect::new(x, bottom + 18.0, b.w, 1.0);
                to.round(r, 0.0, l.text.fade(0.35));
                let warm = v.warm(Hit::Policy);
                to.round(Rect { w: b.w * warm, ..r }, 0.0, l.text);
                v.spot(to, Hit::Policy, Rect::new(x, bottom, b.w, 20.0), 4.0);
            }
        });
    }

    fn chooses(&mut self, card: &mut Layer, out: Option<f64>) {
        let l = look(self.dark);
        let rule = |to: &mut Layer, y: f32| to.round(Rect::new(SIDE, y, WIDE, 1.0), 0.0, l.text.fade(0.1));
        let m = self.mix(0, 0.0, 0.04, out);
        self.part(card, Rect::new(SIDE, 23.0, WIDE, 20.0), m, |v, to| v.centred(to, &["Options".into()], (HEAD, l.text), 23.0, |_| (1.0, 0.0)));
        let m = self.mix(1, 0.0, 0.04, out);
        self.part(card, Rect::new(SIDE, 76.0, WIDE, 92.0), m, |v, to| {
            let b = v.letters.block("Folder", LABEL, WIDE, Fit::End);
            v.letters.draw(to, &b, SIDE, 77.0, l.text);
            let b = v.letters.block("Browse", ENTRY_BUTTON, WIDE, Fit::End).w + 32.0;
            v.entry(to, Rect::new(SIDE + v.away(Hit::Where), 104.0, WIDE - b - 8.0, 38.0));
            v.button(to, Hit::Browse, "Browse", Rect::new(W - SIDE - b, 104.0, b, 38.0), false);
            let words = v.place_words.clone();
            let b = v.letters.block(&words, SMALL, WIDE, Fit::End);
            v.letters.draw(to, &b, SIDE, 149.0, l.muted);
        });
        let m = self.mix(2, 0.0, 0.04, out);
        self.part(card, Rect::new(SIDE, 182.0, WIDE, 42.0), m, |v, to| {
            rule(to, 182.0);
            v.row(to, 198.0, DESK, "Shortcut on the desktop", "");
        });
        // With settings of its own, the app knows already whether it should.
        if self.starts {
            let m = self.mix(3, 0.0, 0.04, out);
            self.part(card, Rect::new(SIDE, 239.0, WIDE, 118.0), m, |v, to| {
                rule(to, 239.0);
                v.row(to, 253.0, START, "Start with the computer", super::flow::WAITS);
                rule(to, 304.0);
                v.row(to, 318.0, FRESH, "Update automatically", "It looks on GitHub for new versions.");
            });
        }
        let m = self.mix(4, 0.0, 0.04, out);
        self.part(card, Rect::new(SIDE, 402.0, WIDE, 40.0), m, |v, to| v.buttons(to, 402.0, (Hit::No, ""), (Hit::Yes, "Done")));
    }

    fn entry(&mut self, to: &mut Layer, r: Rect) {
        let l = look(self.dark);
        let on = self.focus == Some(Hit::Where);
        to.round(r, 13.0, l.fill);
        if on {
            to.frame(r.inset(0.75), 12.25, 1.5, l.text);
        }
        let room = r.w - 24.0;
        let mut inner = Layer::new(room + 4.0, 24.0, to.k);
        let (text, at, range) = (self.place.text.clone(), self.place.at, self.place.range());
        let b = self.letters.block(&text, ENTRY, 20_000.0, Fit::Wrap);
        let caret = b.caret(at).0;
        // The end of a path says more than its beginning.
        let shift = if on { (caret - room + 2.0).max(0.0) } else { (b.w - room).max(0.0) };
        if on {
            for (from, _, till) in b.marks(range.0, range.1) {
                inner.round(Rect::new(1.0 + from - shift, 1.0, till - from, 22.0), 3.0, self.ink.1.fade(0.35));
            }
        }
        self.letters.draw(&mut inner, &b, 1.0 - shift, 2.0, l.text);
        if on && self.now.rem_euclid(1.06) < 0.53 {
            inner.round(Rect::new(caret - shift + 0.5, 3.0, 1.4, 18.0), 0.0, l.text);
        }
        to.put(&inner.px, r.x + 11.0, r.y + 7.0, 1.0);
        self.spots.push((Hit::Where, r));
    }
    /// Puts the caret where the mouse is.
    pub fn caret(&mut self, x: f32, keep: bool) {
        let Some(r) = self.spots.iter().find(|s| s.0 == Hit::Where).map(|s| s.1) else { return };
        let b = self.letters.block(&self.place.text.clone(), ENTRY, 20_000.0, Fit::Wrap);
        let room = r.w - 24.0;
        let shift = if self.focus == Some(Hit::Where) { (b.caret(self.place.at).0 - room + 2.0).max(0.0) } else { (b.w - room).max(0.0) };
        let at = b.byte(x - r.x - 12.0 + shift, 0.0, ENTRY.line);
        self.focus = Some(Hit::Where);
        self.place.place(at, keep);
        self.stir();
    }

    fn reads(&mut self, card: &mut Layer, out: Option<f64>) {
        let l = look(self.dark);
        let m = self.mix(0, 0.0, 0.04, out);
        self.part(card, Rect::new(SIDE, 23.0, WIDE, 20.0), m, |v, to| v.centred(to, &["Privacy policy".into()], (HEAD, l.text), 23.0, |_| (1.0, 0.0)));
        let m = self.mix(1, 0.0, 0.04, out);
        self.part(card, READ, m, |v, to| {
            let mut inner = Layer::new(READ.w, READ.h, to.k);
            let mut y = -v.scroll;
            for line in v.policy.clone() {
                let (head, point) = (line.strip_prefix("# "), line.strip_prefix("- "));
                let s = if head.is_some() { LABEL } else { SMALL };
                y += if head.is_some() { 16.0 } else if point.is_some() { 5.0 } else { 7.0 };
                let x = if point.is_some() { 14.0 } else { 0.0 };
                let b = v.letters.block(head.or(point).unwrap_or(&line), s, READ.w - 22.0 - x, Fit::Wrap);
                if y < READ.h && y + b.h > 0.0 {
                    if point.is_some() {
                        inner.dot(4.0, y + 9.5, 2.0, l.muted);
                    }
                    v.letters.draw(&mut inner, &b, x, y, if head.is_some() { l.text } else { l.muted });
                }
                y += b.h;
            }
            v.tall = y + v.scroll + 8.0;
            // The text fades out where there is more of it.
            let most = v.most();
            let (above, below) = ((v.scroll / 25.0).min(1.0), ((most - v.scroll) / 25.0).clamp(0.0, 1.0));
            let (row, high) = (inner.px.width() as usize * 4, inner.px.height() as f32);
            for (i, p) in inner.px.data_mut().chunks_exact_mut(row).enumerate() {
                let at = i as f32 / high;
                let a = (1.0 - above * (1.0 - at / 0.08).max(0.0)) * (1.0 - below * ((at - 0.9) / 0.1).max(0.0));
                if a < 1.0 {
                    p.iter_mut().for_each(|v| *v = (*v as f32 * a) as u8);
                }
            }
            to.put(&inner.px, READ.x, READ.y, 1.0);
            if most > 0.0 {
                let bar = (READ.h * READ.h / v.tall).max(28.0);
                let r = Rect::new(READ.x + READ.w - 9.0, READ.y + (READ.h - bar) * v.scroll / most, 4.0, bar);
                let warm = v.warm(Hit::Bar);
                to.round(r, 2.0, track(v.dark).mix(l.muted, 0.8 * warm));
                v.spots.push((Hit::Bar, r.inset(-5.0)));
            }
        });
        let m = self.mix(2, 0.0, 0.04, out);
        self.part(card, Rect::new(SIDE, 432.0, WIDE, 40.0), m, |v, to| v.buttons(to, 432.0, (Hit::Web, "On the website"), (Hit::Yes, "Done")));
    }
    fn most(&self) -> f32 {
        (self.tall - READ.h).max(0.0)
    }
    /// Moves the text by this much, or to its end.
    pub fn wheel(&mut self, by: f32) {
        self.glide = (self.glide + by).clamp(0.0, self.most());
        if still() {
            self.scroll = self.glide;
        }
        self.stir();
    }

    fn sheet(&mut self, card: &mut Layer, p: &Page, out: Option<f64>) {
        match p.on {
            On::Say => self.says(card, p, out),
            On::Choose => self.chooses(card, out),
            On::Read => self.reads(card, out),
        }
    }

    /// Close, minimise and back. What is drawn on them moves, too.
    fn corner(&mut self, to: &mut Layer, h: Hit, d: &str, x: f32) {
        let (l, r) = (look(self.dark), Rect::new(x, 14.0, 38.0, 38.0));
        let (warm, small, over) = (self.warm(h), self.small(h), self.over == Some(h));
        let stir = self.way(h, 2, over as u8 as f32, if over { 0.32 } else { 0.26 }, if over { SETTLE } else { OUT });
        to.round(r.inset(0.95 * small), 19.0, l.fill.fade(warm));
        let (dx, dy, turn) = match h {
            Hit::Shut => (0.0, 0.0, 90.0 * stir),
            Hit::Less => (0.0, 3.0 * stir, 0.0),
            _ => (-2.5 * stir, 0.0, 0.0),
        };
        to.icon_turned(d, x + 9.0 + dx, 23.0 + dy, 20.0, turn, l.muted.mix(l.text, warm));
        self.spot(to, h, r, 19.0);
    }

    /// The next picture. False when nothing moves anymore.
    pub fn frame(&mut self, now: f64) -> bool {
        let dt = (now - self.now).clamp(0.0, 0.05);
        self.now = now;
        self.letters.tidy();
        if let Some((_, at)) = self.left
            && (now - at >= LEAVES || still())
        {
            self.arrive();
        }
        let near = |much: f64| 1.0 - much.powf(dt * 60.0);
        self.sway += ((self.page.busy && !still()) as u8 as f32 - self.sway) * near(0.95) as f32;
        self.bar += (self.wanted - self.bar) * near(0.86);
        if (self.wanted - self.bar).abs() < 0.004 || still() {
            self.bar = self.wanted;
        }
        self.scroll += (self.glide - self.scroll) * near(0.82) as f32;
        if (self.glide - self.scroll).abs() < 0.5 {
            self.scroll = self.glide;
        }

        let (k, l) = (self.letters.k, look(self.dark));
        let all = Rect::new(0.0, 0.0, W, H);
        let mut card = Layer::new(W, H, k);
        card.round(all, ROUND, if self.glass { l.tint } else { l.opaque });
        card.round_gradient(all, ROUND, (0.0, 0.0), (0.0, 72.0), &[(0.0, l.sheen), (1.0, l.sheen.fade(0.0))]);
        let glow = self.glow.now(now);
        if glow > 0.0 {
            let ink = self.inked();
            self.ring.glow(&mut card, ROUND, ink, if still() { 0.42 } else { now }, glow);
        }
        self.spots.clear();
        self.top(&mut card, dt);
        if let Some((old, at)) = self.left.take() {
            self.sheet(&mut card, &old, Some(now - at));
            self.left = Some((old, at));
            self.spots.clear();
        } else {
            let p = self.page.clone();
            self.sheet(&mut card, &p, None);
        }

        // ---- How far one is, and the corners
        let dots = self.dots.now(now);
        if dots > 0.0 {
            let step = self.page.step.unwrap_or(9);
            let wide: Vec<f32> = (0..self.steps).map(|i| self.way(Hit::Bar, 10 + i as u8, if i == step { 20.0 } else { 6.0 }, 0.38, OUT)).collect();
            let mut x = (W - wide.iter().sum::<f32>() - 7.0 * (wide.len() - 1) as f32) / 2.0;
            let ink = self.inked();
            for (i, w) in wide.into_iter().enumerate() {
                let on = self.way(Hit::Bar, 20 + i as u8, (i <= step && step < 9) as u8 as f32, 0.26, OUT);
                let r = Rect::new(x, 30.0, w, 6.0);
                card.round(r, 3.0, track(self.dark).fade(dots));
                card.round(r, 3.0, ink.fade(on * dots));
                x += w + 7.0;
            }
        }
        let back = self.back.now(now);
        if back > 0.0 {
            let m = Mix { solid: back, low: 0.0, soft: 4.0 * (1.0 - back), size: 0.7 + 0.3 * back };
            self.part(&mut card, Rect::new(14.0, 14.0, 38.0, 38.0), m, |v, to| v.corner(to, Hit::Back, BACK, 14.0));
            if !self.page.back {
                self.spots.retain(|s| s.0 != Hit::Back);
            }
        }
        self.corner(&mut card, Hit::Less, LESS, W - 90.0);
        self.corner(&mut card, Hit::Shut, CLOSE, W - 52.0);
        card.rim(all, ROUND, 1.0, &l.rim);

        // ---- Onto its shadow
        let size = (self.out.px.width(), self.out.px.height());
        if self.shade.as_ref().is_none_or(|s| s.0 != size) {
            self.shade = Some((size, shadow(&self.out, all.moved(ROOM, ROOM), ROUND, &[(-2.0, 9.0, 12.0, 0.36), (0.0, 2.0, 2.5, 0.12), (0.5, 0.0, 0.0, 0.16)])));
        }
        let (solid, zoom) = self.whole();
        if let Some((_, s)) = &self.shade {
            self.out.px.data_mut().copy_from_slice(s);
        }
        self.out.put(&card.px, ROOM, ROOM, 1.0);
        if solid < 1.0 || zoom < 1.0 {
            let mut to = Layer::new(W + 2.0 * ROOM, H + 2.0 * ROOM, k);
            to.put_scaled(&self.out.px, W / 2.0 + ROOM, H / 2.0 + ROOM, zoom, solid);
            self.out = to;
        }
        let busy = self.page.busy || self.glow.moving(now) || self.sway > 0.01 || self.page.stage == Some(Stage::Show);
        !still() && busy || now < self.until || self.bar != self.wanted || self.scroll != self.glide
    }

    // ---- The mouse and the keyboard ----------------------------------------------------------------------------------------

    pub fn at(&self, x: f32, y: f32) -> Option<Hit> {
        self.spots.iter().rev().find(|s| s.1.holds(x, y)).map(|s| s.0)
    }
    pub fn moved(&mut self, x: f32, y: f32) {
        let on = self.at(x, y);
        if on != self.over {
            self.over = on;
            self.stir();
        }
        if let Some((from, was)) = self.pull {
            let bar = (READ.h * READ.h / self.tall.max(1.0)).max(28.0);
            self.scroll = (was + (y - from) / (READ.h - bar) * self.most()).clamp(0.0, self.most());
            self.glide = self.scroll;
            self.stir();
        } else if self.pressed == Some(Hit::Where) {
            self.caret(x, true);
        }
    }
    pub fn left(&mut self) {
        self.over = None;
        self.stir();
    }
    /// False where there is nothing, so that the window can be moved there.
    pub fn press(&mut self, x: f32, y: f32) -> bool {
        self.rim = false;
        self.pressed = self.at(x, y);
        match self.pressed {
            Some(Hit::Bar) => self.pull = Some((y, self.scroll)),
            Some(Hit::Where) => self.caret(x, false),
            _ if self.focus == Some(Hit::Where) => self.focus = None,
            _ => {}
        }
        self.stir();
        self.pressed.is_some()
    }
    /// What was pressed and let go.
    pub fn release(&mut self, x: f32, y: f32) -> Option<Hit> {
        self.pull = None;
        self.stir();
        let h = self.pressed.take()?;
        (self.at(x, y) == Some(h) && !matches!(h, Hit::Bar | Hit::Where)).then_some(h)
    }
    /// The keyboard goes on to the next thing.
    pub fn tab(&mut self, back: bool) {
        let mut all: Vec<Hit> = self.spots.iter().map(|s| s.0).filter(|h| *h != Hit::Bar).collect();
        // From the left to the right, but the main button of a page is where one begins.
        let first = all.iter().position(|h| *h == Hit::Yes).unwrap_or(0);
        all.dedup();
        let now = self.focus.and_then(|f| all.iter().position(|h| *h == f));
        let n = all.len();
        if n > 0 {
            let at = match now {
                Some(i) => (i + if back { n - 1 } else { 1 }) % n,
                None => (first + if back { n - 1 } else { 1 }) % n,
            };
            self.focus = Some(all[at]);
            self.rim = true;
            self.stir();
        }
    }
    /// What the space bar or Enter uses.
    pub fn focused(&self) -> Option<Hit> {
        self.focus.filter(|f| self.spots.iter().any(|s| s.0 == *f))
    }
    /// What Enter uses when nothing was chosen with the keyboard.
    pub fn main(&self) -> Option<Hit> {
        [Hit::Yes, Hit::No].into_iter().find(|h| self.spots.iter().any(|s| s.0 == *h))
    }
}

const ENTRY_BUTTON: Style = Style { size: 14.0, line: 19.0, weight: 600 };

fn track(dark: bool) -> Rgba {
    if dark { Rgba::grey(255, 0.22) } else { Rgba::hex(0x101822).fade(0.24) }
}

pub fn named(code: &str) -> &str {
    match code {
        "ControlRight" => "Right Ctrl",
        "AltRight" => "Right Option",
        "ScrollLock" => "Scroll Lock",
        c => c,
    }
}

/// Only pictures are taken without movement.
pub fn quiet(on: bool) {
    set_still(on);
}
