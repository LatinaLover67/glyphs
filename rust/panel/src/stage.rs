//! How the panel behaves, whatever system it is on. The window itself is a [Stage], and each system has its own.
//!
//! It talks in lines of JSON. In: {"state":…}, {"look":{"dark":true,"ink":"#8b3dff"}}, {"shown":true,"focus":true}, {"level":0.4},
//! {"aside":true}, {"protect":true}, {"ping":1}. Out: {"do":"agent:send","with":["Open YouTube"]}, the same names the app's own
//! windows use, and "ready", "at" (where it is, and where else it takes clicks), "aside", "pong", "protect", "files:raw" and "files:end" about itself.
use crate::{
    field::Step,
    paint::Rgba,
    panel::{Hit, Panel, Shown, WINDOW},
    state::State,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{io::Write, sync::OnceLock, time::Instant};
use tiny_skia::Pixmap;

pub type Done = Result<(), String>;

/// The window that a system has for the panel. Everything is in pixels of the screen, and keys have the numbers of Windows.
pub trait Stage {
    /// Its left, upper, right and lower edge.
    fn frame(&self) -> [i32; 4];
    /// So many of its units are one point of the panel. A Mac counts in points, however sharp the screen is.
    fn unit(&self, k: f32) -> f32 {
        k
    }
    fn go(&mut self, x: i32, y: i32) -> Done;
    /// Another size and place at once.
    fn fit(&mut self, x: i32, y: i32, w: i32, h: i32) -> Done;
    /// The part of the screen around this point that windows may use.
    fn free(&self, x: i32, y: i32) -> Option<[i32; 4]>;
    fn mouse(&self) -> Option<(i32, i32)>;
    /// The left button is down, wherever the mouse is.
    fn pressed(&self) -> bool;
    fn held(&self, key: i32) -> bool;
    /// A step goes over a whole word.
    fn word(&self) -> bool {
        self.held(0x11)
    }
    /// Above all other windows, once more.
    fn raise(&mut self);
    fn show(&mut self, on: bool);
    fn paint(&mut self, picture: &Pixmap, solid: f32) -> Done;
    /// The system blurs what is behind it.
    fn glass(&self) -> bool;
    /// It takes clicks everywhere, also where nothing of it is to be seen.
    fn whole(&self) -> bool {
        false
    }
    fn shape(&mut self, s: &Shown, k: f32, strength: f32) -> Done;
    /// Says where it takes clicks. False where the system cannot be told. Then it is asked about the mouse instead.
    fn boxes(&mut self, _: &[[i32; 4]]) -> bool {
        false
    }
    /// Lets all clicks through, or none.
    fn through(&mut self, on: bool);
    /// The mouse belongs to it for as long as a button is down.
    fn hold(&mut self, on: bool);
    fn beam(&mut self, on: bool);
    /// Lets the system drag it, where only that can.
    fn drag(&mut self) -> bool {
        false
    }
    fn copy(&mut self, text: &str);
    /// Pictures and recordings of the screen may not show it. False when that does not work.
    fn protect(&mut self, on: bool) -> bool;
    /// Waits until the screen shows what was drawn last.
    fn settle(&mut self);
    /// Nothing of it is on the screen for a moment, so nothing has to be left out of pictures.
    fn unseen(&mut self, _: bool) {}
    /// The keyboard goes back to the app in front.
    fn back(&mut self) {}
    /// As if the user had closed it.
    fn close(&mut self) -> bool;
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Look {
    dark: Option<bool>,
    ink: Option<String>,
    /// The name of the key that can be held to talk.
    key: Option<String>,
    /// Nothing may move.
    still: Option<bool>,
    /// Nothing may be see-through.
    solid: Option<bool>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct News {
    state: Option<State>,
    look: Option<Look>,
    pub shown: Option<bool>,
    focus: bool,
    level: Option<f32>,
    /// For the length of one action it fades, and clicks go to what is behind.
    aside: Option<bool>,
    /// For the length of one picture it is not to be seen at all.
    lift: Option<bool>,
    /// Pictures and recordings of the screen may not show it.
    protect: Option<bool>,
    /// What is typed next is not meant for it.
    back: bool,
    ping: Option<f64>,
    /// Only the app's own tests ask for something here.
    test: Option<Vec<String>>,
}
/// What a system may only be asked after everything else, because it answers right away.
#[derive(Debug, PartialEq)]
pub enum Then {
    Front,
    Paste,
    Files,
}

/// What it says goes here when it is part of the main program, and to whoever started it when it is one of its own.
pub type Ear = Box<dyn Fn(&str, Value) + Send + Sync>;
pub static EAR: OnceLock<Ear> = OnceLock::new();

pub fn say(what: &str, with: Value) {
    if let Some(ear) = EAR.get() {
        return ear(what, with);
    }
    let mut out = std::io::stdout().lock();
    // Without the app there is nobody to talk to, and that is fine.
    let _ = writeln!(out, "{}", json!({ "do": what, "with": with }));
    let _ = out.flush();
}

pub struct App<S> {
    pub sys: S,
    pub panel: Panel,
    start: Instant,
    shown: Shown,
    pub visible: bool,
    pub moving: bool,
    pub drawn: f64,
    /// Clicks go to what is behind.
    through: bool,
    pub drag: Option<((i32, i32), [i32; 4], bool)>,
    pub pick: bool,
    /// Text in the conversation is being marked.
    pub mark: bool,
    pub high: u16,
    /// It is meant to be seen. While it leaves, it is still visible.
    pub wanted: bool,
    /// The keyboard writes into this window, and into its field.
    pub front: bool,
    pub entry: bool,
    typing: bool,
    aside: bool,
    lifted: bool,
    /// Where it is has to be looked at again.
    pub check: bool,
    told: Value,
    wrote: f64,
    pub then: Vec<Then>,
}
impl<S: Stage> App<S> {
    pub fn new(sys: S, k: f32) -> Self {
        Self {
            sys,
            panel: Panel::new(k, false, Rgba::hex(0x8b3dff), 0.0),
            start: Instant::now(),
            shown: Shown::default(),
            visible: false,
            moving: false,
            drawn: 0.0,
            through: true,
            drag: None,
            pick: false,
            mark: false,
            high: 0,
            wanted: false,
            front: false,
            entry: false,
            typing: false,
            aside: false,
            lifted: false,
            check: false,
            told: Value::Null,
            wrote: -9.0,
            then: Vec::new(),
        }
    }

    pub fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }
    pub fn k(&self) -> f32 {
        self.panel.letters.k
    }

    fn dots(&self) -> f32 {
        self.sys.unit(self.k())
    }

    pub fn draw(&mut self) -> Done {
        let now = self.now();
        self.drawn = now;
        if self.panel.left(now) && self.visible {
            self.visible = false;
            self.sys.show(false);
        }
        if !self.visible {
            self.moving = false;
            return Ok(());
        }
        self.panel.state.glass = self.sys.glass();
        let s = self.panel.frame(now);
        self.moving = s.moving;
        let solid = if self.lifted {
            0.0
        } else if self.aside {
            0.25
        } else {
            1.0
        };
        self.sys.paint(self.panel.picture(), solid)?;
        if s != self.shown || self.check {
            let k = self.k();
            self.sys.shape(&s, k, if self.panel.solid { 0.0 } else { s.opacity * solid })?;
            let grown = s.rect.y != self.shown.rect.y;
            self.shown = s;
            // It grows upwards. Near the top of the screen it has to come down for that.
            if self.drag.is_none() && (self.check || grown) {
                let [x, y, ..] = self.sys.frame();
                self.go(x, y)?;
            }
            self.check = false;
        }
        self.tell();
        Ok(())
    }

    /// Where something in it is, in pixels of the screen.
    fn on_screen(&self, r: crate::paint::Rect) -> [i32; 4] {
        let ([left, top, ..], k) = (self.sys.frame(), self.dots());
        [left + (r.x * k).floor() as i32, top + (r.y * k).floor() as i32, (r.w * k).ceil() as i32, (r.h * k).ceil() as i32]
    }

    /// Tells the app where it is and whether the keyboard writes into it, when that changed.
    fn tell(&mut self) {
        let mut all = Vec::new();
        let mut clicks = Vec::new();
        if self.wanted && self.visible {
            if self.sys.whole() {
                let [left, top, right, bottom] = self.sys.frame();
                clicks.push([left, top, right - left, bottom - top]);
            }
            all.push(self.on_screen(self.shown.rect));
            if self.shown.menu.h > 0.0 {
                all.push(self.on_screen(self.shown.menu));
            }
        }
        let now = json!([all, self.front, clicks]);
        if now != self.told {
            say("at", now.clone());
            self.told = now;
        }
    }

    /// After anything that may have given the field the keyboard, or taken it away.
    fn attend(&mut self) {
        let on = self.front && self.entry;
        self.panel.focused = on;
        if on != self.typing {
            self.typing = on;
            say("panel:typing", json!([on]));
        }
        self.panel.typed();
        self.moving = true;
        self.tell();
    }

    fn show(&mut self, on: bool) {
        let now = self.now();
        if on {
            self.sys.raise();
        }
        if on == self.wanted {
            return;
        }
        self.wanted = on;
        if on {
            self.panel.arrive(now);
            (self.visible, self.check) = (true, true);
            self.sys.show(true);
        } else {
            self.panel.leave(now);
            self.panel.close_menu(now);
            (self.drag, self.pick, self.mark) = (None, false, false);
            self.sys.hold(false);
            // The system says so while this is borrowed, so nobody would hear it.
            self.front = false;
            self.attend();
        }
        self.moving = true;
    }

    /// All of it again, for another sharpness. It stays on the spot it stands on.
    fn scale(&mut self, k: f32) -> Done {
        let [left, _, right, bottom] = self.sys.frame();
        self.panel.scale(k);
        let u = self.dots();
        let (w, h) = ((WINDOW.0 * u).ceil() as i32, (WINDOW.1 * u).ceil() as i32);
        let (x, y) = ((left + right - w) / 2, bottom - h);
        self.sys.fit(x, y, w, h)?;
        if let Some((from, r, _)) = &mut self.drag {
            *from = self.sys.mouse().unwrap_or(*from);
            *r = [x, y, x + w, y + h];
        }
        (self.moving, self.check) = (true, true);
        Ok(())
    }

    pub fn news(&mut self, n: News) {
        let now = self.now();
        if let Some(l) = n.look {
            self.panel.dark = l.dark.unwrap_or(self.panel.dark);
            self.panel.ink = l.ink.and_then(|i| Rgba::parse(&i)).unwrap_or(self.panel.ink);
            self.panel.key = l.key.unwrap_or(std::mem::take(&mut self.panel.key));
            self.panel.solid = l.solid.unwrap_or(self.panel.solid);
            if let Some(still) = l.still {
                self.panel.still(still);
            }
            self.panel.refresh();
            self.check = true;
        }
        if let Some(s) = n.state {
            self.panel.show(s, now);
        }
        if let Some(v) = n.level {
            self.panel.heard = self.panel.heard.max(v);
        }
        if let Some(on) = n.shown {
            self.show(on);
        }
        if n.focus {
            self.entry = true;
            self.panel.at_rest();
            self.then.push(Then::Front);
            self.attend();
        }
        if let Some(on) = n.protect {
            let done = self.sys.protect(on);
            say("protect", json!([on, done]));
        }
        if let Some(on) = n.aside {
            self.aside = on;
            self.check = true;
            if on {
                self.panel.close_menu(now);
                (self.drag, self.pick, self.mark) = (None, false, false);
                self.sys.hold(false);
            }
            self.aim();
            if let Err(e) = self.draw() {
                eprintln!("aside: {e}");
            }
            if on {
                self.sys.settle();
                say("aside", json!([]));
            }
        }
        if let Some(on) = n.lift {
            self.lifted = on;
            self.check = true;
            if !on {
                self.sys.unseen(false);
            }
            if let Err(e) = self.draw() {
                eprintln!("lift: {e}");
            }
            if on {
                self.sys.unseen(true);
                say("aside", json!([]));
            }
        }
        if n.back {
            self.sys.back();
        }
        if n.ping.is_some() {
            say("pong", json!([]));
        }
        if let Some(t) = n.test {
            let t: Vec<&str> = t.iter().map(String::as_str).collect();
            let answer = self.test(&t);
            say("test", json!([answer]));
        }
        self.moving = true;
    }

    fn test(&mut self, what: &[&str]) -> Value {
        match what {
            ["press", label] => match self.panel.find(label) {
                Some((_, h)) => {
                    self.act(h);
                    json!(true)
                }
                None => json!(false),
            },
            ["where", label] => json!(self.panel.find(label).map(|(r, _)| self.on_screen(r))),
            ["field"] => json!(self.panel.rect(&Hit::Entry).map(|r| self.on_screen(r))),
            ["type", text] => {
                self.panel.field.insert(text);
                self.written();
                json!(true)
            }
            ["close"] => json!(self.sys.close()),
            ["say", what] => {
                say(what, json!([]));
                json!(true)
            }
            ["move", x, y] => {
                let ([left, top, ..], by) = (self.sys.frame(), |v: &str| (v.parse::<f32>().unwrap_or(0.0) * self.dots()).round() as i32);
                let (x, y) = (left + by(x), top + by(y));
                json!(self.go(x, y).is_ok())
            }
            ["send"] => {
                self.send();
                json!(true)
            }
            ["seen"] => json!({ "hint": self.panel.hint(), "typed": self.panel.field.text, "buttons": self.panel.labels(), "marked": self.panel.chosen_text(), "front": self.front, "typing": self.typing }),
            ["picture", to] => json!(self.panel.picture().save_png(to).is_ok()),
            _ => Value::Null,
        }
    }

    /// The panel stays within the part of the screen that is free.
    fn go(&mut self, x: i32, y: i32) -> Done {
        let (k, c) = (self.dots(), self.shown.rect);
        let px = |v: f32| (v * k).round() as i32;
        let (mut x, mut y) = (x, y);
        if c.h > 0.0
            && let Some([left, top, right, bottom]) = self.sys.free(x + px(c.x + c.w / 2.0), y + px(c.y + c.h - 20.0))
        {
            x = x.min(right - px(c.x + c.w + 12.0)).max(left - px(c.x - 12.0));
            y = y.min(bottom - px(c.y + c.h + 4.0)).max(top - px(c.y - 8.0));
        }
        let [left, top, ..] = self.sys.frame();
        if (left, top) != (x, y) {
            self.sys.go(x, y)?;
        }
        self.tell();
        Ok(())
    }

    /// Takes clicks where the panel is, and lets them through elsewhere.
    pub fn aim(&mut self) {
        let k = self.dots();
        let part = |r: crate::paint::Rect| [(r.x * k).floor() as i32, (r.y * k).floor() as i32, (r.w * k).ceil() as i32, (r.h * k).ceil() as i32];
        let takes = !self.aside && self.wanted;
        let all: Vec<_> = [self.shown.rect, self.shown.menu].into_iter().filter(|r| takes && r.h > 0.0).map(part).collect();
        let told = self.sys.boxes(&all);
        let Some((x, y)) = self.sys.mouse() else { return };
        let [left, top, ..] = self.sys.frame();
        let (x, y) = ((x - left) as f32 / k, (y - top) as f32 / k);
        let on_it = self.shown.rect.holds(x, y) || self.shown.menu.holds(x, y);
        // The list closes when something else is clicked, wherever that is.
        if self.panel.menu() && !on_it && self.sys.pressed() {
            self.panel.close_menu(self.now());
            self.moving = true;
        }
        if told {
            return;
        }
        // A quick hand gets ahead of the panel while dragging it.
        let over = takes && (self.drag.is_some() || self.pick || self.mark || on_it);
        if over == self.through {
            self.through = !over;
            self.sys.through(!over);
        }
        if !over {
            self.gone();
        }
    }

    /// The mouse is no longer over it.
    pub fn gone(&mut self) {
        if self.panel.hover(None, self.now()) {
            self.moving = true;
        }
    }

    /// Something else took the mouse away in the middle of something.
    pub fn lose(&mut self) {
        (self.drag, self.pick, self.mark) = (None, false, false);
    }

    /// The keyboard writes into this window now, or no longer.
    pub fn focus(&mut self, on: bool) {
        self.front = on && self.wanted;
        if !self.front {
            self.panel.close_menu(self.now());
            self.panel.at_rest();
        }
        self.attend();
    }

    /// Something is being dragged over it, or no longer.
    pub fn offered(&mut self, on: bool) {
        self.panel.offered = on;
        self.panel.typed();
        self.moving = true;
    }

    pub fn paste(&mut self, text: &str) {
        self.entry = true;
        self.panel.field.insert(text);
        self.written();
        self.attend();
    }

    /// What there is to do again and again while it is seen. `k` is how sharp the screen is. True while something moves.
    pub fn tick(&mut self, k: f32) -> bool {
        let since = self.now() - self.drawn;
        if self.visible {
            if k > 0.0
                && k != self.k()
                && let Err(e) = self.scale(k)
            {
                eprintln!("scale: {e}");
            }
            self.aim();
        }
        let due = self.moving && since > 0.0150 || self.panel.blinks() && since > 0.26 || self.visible && self.panel.due(self.now());
        if due && let Err(e) = self.draw() {
            eprintln!("draw: {e}");
        }
        self.moving
    }

    pub fn act(&mut self, h: Hit) {
        let now = self.now();
        self.moving = true;
        let s = &self.panel.state;
        match h {
            Hit::Talk => say("voice:toggle", json!([])),
            Hit::Files => {
                self.then.push(Then::Files);
                self.then.push(Then::Front);
            }
            Hit::Send => self.send(),
            Hit::New => say("agent:new", json!([])),
            Hit::Model if self.panel.menu() => self.panel.close_menu(now),
            Hit::Model => {
                self.panel.open_menu(now);
                // So that the arrow keys work in it.
                self.then.push(Then::Front);
            }
            Hit::Choice(i) => {
                if let Some(id) = self.panel.choices().get(i).map(|m| m.id.clone()).filter(|id| *id != s.claude.model) {
                    say("settings:set", json!([{ "claude": { "model": id } }]));
                }
                self.panel.close_menu(now);
            }
            Hit::Settings => say("settings:open", json!([])),
            Hit::Update if !s.update.error.is_empty() => say("settings:open", json!(["updates"])),
            Hit::Update if s.update.status != "installing" => say("update:install", json!([])),
            Hit::Close => say("panel:hide", json!([])),
            Hit::Pause => say("agent:pause", json!([])),
            Hit::Stop => say("agent:stop", json!([])),
            Hit::Resume => say("agent:resume", json!([])),
            Hit::Connect => say("claude:connect", json!([])),
            Hit::Cancel => say("claude:cancel", json!([])),
            Hit::Allow(yes) => say("agent:approve", json!([s.approval.as_ref().map(|a| &a.id), yes])),
            Hit::Option(i) => say("agent:answer", json!([s.question.as_ref().map(|q| &q.id), s.question.as_ref().and_then(|q| q.options.get(i))])),
            Hit::Remove(i) => say("files:remove", json!([s.files.get(i).map(|f| &f.id)])),
            Hit::Fix(f) => match f.as_str() {
                "model" => say("claude:connect", json!([])),
                "undo" => say("agent:send", json!(["Undo what you just did"])),
                "quicker" => say("claude:quicker", json!([])),
                "hush" => say("voice:hush", json!([])),
                _ => say("settings:open", json!([f])),
            },
            Hit::Entry | Hit::Log | Hit::Detail | Hit::Pane | Hit::Update => {}
        }
    }

    fn send(&mut self) {
        if self.panel.field.text.trim().is_empty() && self.panel.state.files.is_empty() {
            return;
        }
        let now = self.now();
        if !self.panel.state.ready() {
            return self.panel.refuse(now);
        }
        let text = self.panel.send(now);
        match &self.panel.state.question {
            Some(q) if self.panel.state.files.is_empty() => say("agent:answer", json!([q.id, text])),
            _ => say("agent:send", json!([text])),
        }
        // What is typed from here on is meant for another window.
        self.entry = false;
        self.attend();
    }

    /// After every change to the text.
    fn written(&mut self) {
        self.panel.typed();
        self.moving = true;
        // Everything is made ready meanwhile, so that it can begin at once.
        if !self.panel.field.text.trim().is_empty() && self.now() - self.wrote > 5.0 {
            self.wrote = self.now();
            say("panel:writing", json!([]));
        }
    }

    /// First what is open closes, then the task stops, then what was written goes, and then the panel.
    fn escape(&mut self) {
        let s = &self.panel.state;
        if self.panel.menu() {
            self.panel.close_menu(self.now());
        } else if s.running() {
            say("agent:stop", json!([]));
        } else if !self.panel.field.text.is_empty() {
            self.panel.field.all();
            self.panel.field.insert("");
            self.panel.typed();
        } else if !s.files.is_empty() {
            for f in &s.files {
                say("files:remove", json!([f.id]));
            }
        } else {
            say("panel:hide", json!([]));
        }
    }

    /// The places of the mouse are counted from the corner of the window, at 100%.
    pub fn mouse_down(&mut self, (x, y): (f32, f32), twice: bool) {
        let now = self.now();
        let h = self.panel.hit(x, y);
        if self.panel.menu() && !matches!(h, Some(Hit::Choice(_) | Hit::Pane | Hit::Model)) {
            self.panel.close_menu(now);
        }
        self.panel.press(h.clone());
        self.moving = true;
        self.sys.hold(true);
        if h != Some(Hit::Log) {
            self.panel.choose(None, false);
        }
        match h {
            Some(Hit::Entry) => {
                self.entry = true;
                self.then.push(Then::Front);
                if !self.panel.state.ready() {
                    self.panel.refuse(now);
                }
                if self.panel.field.text.is_empty() {
                    self.take();
                } else {
                    let at = self.panel.point(x, y);
                    if twice { self.panel.field.word(at) } else { self.panel.field.place(at, self.sys.held(0x10)) }
                    self.pick = !twice;
                }
            }
            Some(Hit::Log) => {
                let spot = self.panel.spot(x, y).filter(|_| self.panel.over_text(x, y));
                match spot {
                    Some(s) if twice => self.panel.choose_word(s),
                    _ => self.panel.choose(spot, self.sys.held(0x10)),
                }
                self.mark = !twice && spot.is_some();
                // The keyboard belongs to the task while there is one.
                if spot.is_some() && !self.panel.state.running() {
                    self.then.push(Then::Front);
                }
            }
            Some(Hit::Detail | Hit::Pane | Hit::Choice(_)) => {}
            _ => self.take(),
        }
        self.attend();
    }

    /// Takes hold of the panel, to drag it.
    fn take(&mut self) {
        if !self.sys.drag() {
            self.drag = self.sys.mouse().map(|p| (p, self.sys.frame(), false));
        }
    }

    pub fn mouse_move(&mut self, (x, y): (f32, f32)) {
        if self.pick {
            let at = self.panel.point(x, y);
            self.panel.field.place(at, true);
            self.panel.typed();
        } else if self.mark {
            let s = self.panel.spot(x, y);
            self.panel.choose(s, true);
        } else if let Some((from, r, moved)) = &mut self.drag {
            let (px, py) = self.sys.mouse().unwrap_or(*from);
            let (dx, dy) = (px - from.0, py - from.1);
            // A click is never perfectly still.
            *moved |= dx * dx + dy * dy >= 16;
            let (moved, x, y) = (*moved, r[0] + dx, r[1] + dy);
            if moved {
                let _ = self.go(x, y);
            }
        } else {
            let h = self.panel.hit(x, y);
            let writing = h == Some(Hit::Entry) || h == Some(Hit::Log) && self.panel.over_text(x, y);
            self.sys.beam(writing);
            if !self.panel.hover(h, self.now()) {
                return;
            }
        }
        self.moving = true;
    }

    pub fn mouse_up(&mut self, (x, y): (f32, f32)) -> Option<Hit> {
        let moved = self.drag.take().is_some_and(|d| d.2);
        (self.pick, self.mark) = (false, false);
        self.moving = true;
        let down = self.panel.hit(x, y).filter(|h| !moved && self.panel.is_down(h));
        self.panel.press(None);
        self.sys.hold(false);
        down
    }

    pub fn key(&mut self, vk: u16) -> bool {
        let (ctrl, shift, now) = (self.sys.held(0x11), self.sys.held(0x10), self.now());
        self.moving = true;
        if vk == 0x1b {
            self.escape();
            return true;
        }
        if self.panel.menu() {
            match vk {
                0x26 => self.panel.menu_go(|i, _| Some(i.saturating_sub(1))),
                0x28 => self.panel.menu_go(|i, _| Some(i + 1)),
                0x24 => self.panel.menu_go(|_, _| Some(0)),
                0x23 => self.panel.menu_go(|_, all| Some(all.len())),
                0x0d | 0x20 => _ = self.panel.menu_pick().map(|h| self.act(h)),
                0x09 => self.panel.close_menu(now),
                _ => return false,
            }
            return true;
        }
        if vk == 0x09 {
            self.entry = self.panel.tab(shift);
            self.attend();
            return true;
        }
        if ctrl && vk == 0x43 {
            let marked = self.panel.chosen_text();
            self.sys.copy(if marked.is_empty() { self.panel.field.selected() } else { &marked });
            return true;
        }
        if ctrl && vk == 0x56 {
            self.then.push(Then::Paste);
            return true;
        }
        if !self.entry {
            if let Some(h) = self.panel.at_tab().filter(|_| matches!(vk, 0x0d | 0x20)) {
                self.act(h);
            }
            return true;
        }
        let by = if self.sys.word() { Step::Word } else { Step::Letter };
        let f = &mut self.panel.field;
        match vk {
            0x25 => f.go(true, by, shift),
            0x27 => f.go(false, by, shift),
            0x24 => f.go(true, Step::All, shift),
            0x23 => f.go(false, Step::All, shift),
            0x26 | 0x28 => self.panel.line(vk == 0x26, shift),
            0x08 => f.delete(true, by),
            0x2e => f.delete(false, by),
            0x0d if shift => f.insert("\n"),
            0x0d => self.send(),
            0x41 if ctrl => f.all(),
            0x58 if ctrl => {
                self.sys.copy(f.selected());
                if !f.selected().is_empty() {
                    f.insert("");
                }
            }
            0x5a if ctrl => f.undo(shift),
            0x59 if ctrl => f.undo(true),
            _ => return false,
        }
        self.written();
        true
    }

    /// A sign from the keyboard, in the halves that Windows sends.
    pub fn unit(&mut self, unit: u16) {
        // What lies beyond the first 65,536 signs comes in two halves.
        if (0xd800..0xdc00).contains(&unit) {
            self.high = unit;
            return;
        }
        let pair = [self.high, unit];
        let units = if (0xdc00..0xe000).contains(&unit) { &pair[..] } else { &pair[1..] };
        let text: String = char::decode_utf16(units.iter().copied()).flatten().collect();
        self.write(&text);
    }

    pub fn write(&mut self, text: &str) {
        for c in text.chars().filter(|c| !c.is_control()) {
            if self.panel.menu() {
                // The next one that begins with this letter.
                self.panel.menu_go(|at, all| (1..=all.len()).map(|i| (at + i) % all.len()).find(|&i| all[i].starts_with(c.to_ascii_lowercase())));
                self.moving = true;
            } else if self.entry {
                self.panel.field.insert(c.encode_utf8(&mut [0; 4]));
                self.written();
            }
        }
    }

    /// Where the caret is, and how high it is, for what an input method shows there.
    pub fn caret(&mut self) -> [i32; 3] {
        let ((x, y), k) = (self.panel.caret(), self.dots());
        [(x * k) as i32, (y * k) as i32, (24.0 * k) as i32]
    }
}
