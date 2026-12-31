//! The mouse and the keyboard. The helper in Blood is the only thing that touches them; this decides when and where,
//! and gives way to the user.
use super::{
    cut::Cut,
    desktop::{self, Desktop},
    part::{Kind, Part, is_ours},
    ports::{NotDone, Op, Why},
};
use crate::mind::{
    calls::{Button, Point},
    prefs::{Prefs, Speed},
    ui::{Rect, Window},
};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    process::Command,
    sync::{Arc, Mutex, Weak},
    thread::sleep,
    time::{Duration, Instant},
};

/// So long the user may think about a question of the system.
const THINKING_MS: u64 = 130_000;
/// So long a no of the user counts.
const NO: Duration = Duration::from_secs(4);
/// So long the hand of the user has to be at rest.
const QUIET: Duration = Duration::from_millis(450);

/// What the hands do to the rest of the app.
pub trait Around: Send + Sync {
    fn prefs(&self) -> Prefs;
    /// The agent's own cursor flies there.
    fn glide(&self, to: Point, ms: f64, label: &str);
    fn press(&self, at: Point, count: u32, button: Button);
    /// Makes our own panel let the mouse through if it covers one of these. What comes back undoes it.
    fn step_aside(&self, points: &[Point]) -> Box<dyn FnOnce() + Send>;
    /// Where the mouse has to go first, so that the desktop notices that the panel lets it through.
    fn past(&self, _: Point) -> Option<Point> {
        None
    }
    /// Our panel has the keyboard, although another app is in front, and gives it back.
    fn let_go(&self) {}
    /// Waiting for the hand of the user to come to rest.
    fn yields(&self, on: bool);
    /// The user clicked or typed somewhere else.
    fn takeover(&self);
    /// Esc twice.
    fn panic(&self);
    fn crashed(&self);
    /// Which of our windows a question of the desktop belongs to, as Linux names it.
    fn over(&self) -> String {
        String::new()
    }
    fn desktop(&self) -> Desktop {
        desktop::now()
    }
    fn cursor(&self) -> Point {
        desktop::cursor()
    }
}

/// The time grows gently with the distance, like it does with a hand.
pub fn glide_ms(distance: f64, speed: Speed) -> f64 {
    let k = match speed {
        Speed::Slow => 2.2,
        Speed::Natural => 1.0,
        Speed::Fast => 0.45,
        Speed::Instant => 0.0,
    };
    if distance < 4.0 { 0.0 } else { (k * (150.0 + 14.0 * distance.sqrt()).min(620.0)).round() }
}

#[derive(Default)]
struct Known {
    user: Option<Instant>,
    /// When the user last scrolled, which moves what was seen.
    scrolled: Option<Instant>,
    pointer: Option<Point>,
    /// The window of another app that was in front last.
    last: Option<String>,
    zones: Vec<Rect>,
    typing: bool,
    key: u32,
    fault: Option<String>,
    /// The desktop did not let us look, and why.
    refused: Option<(Instant, String)>,
}

pub struct Hands {
    part: Arc<Part>,
    a: Arc<dyn Around>,
    k: Mutex<Known>,
}

fn far(a: Point, b: Point) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}
fn not(why: Why, message: &str) -> NotDone {
    NotDone { why, message: message.into(), typed: 0 }
}

impl Hands {
    pub fn new(helper: PathBuf, dir: PathBuf, a: Arc<dyn Around>) -> Arc<Hands> {
        Hands::with(Kind::new("Input control", move || {
            let mut c = Command::new(&helper);
            c.arg("act");
            // Where the desktop has to agree, what it said is kept there.
            if cfg!(unix) {
                c.arg(&dir);
            }
            c
        }), a)
    }

    pub fn with(mut kind: Kind, a: Arc<dyn Around>) -> Arc<Hands> {
        Arc::new_cyclic(|me: &Weak<Hands>| {
            let (on, gone) = (me.clone(), me.clone());
            kind.on = Box::new(move |m| {
                if let Some(h) = on.upgrade() {
                    h.hear(&m);
                }
            });
            kind.gone = Box::new(move |_| {
                if let Some(h) = gone.upgrade() {
                    h.a.crashed();
                }
            });
            Hands { part: Part::new(kind), a, k: Mutex::default() }
        })
    }

    fn hear(&self, m: &Value) {
        let now = Some(Instant::now());
        match m["t"].as_str() {
            Some("yield") => {
                let mut k = self.k.lock().unwrap();
                k.user = now;
                if m["scrolled"] == true {
                    k.scrolled = now;
                }
            }
            Some("takeover") => {
                self.k.lock().unwrap().user = now;
                self.a.takeover();
            }
            Some("panic") => self.a.panic(),
            Some("fault") => self.k.lock().unwrap().fault = Some(m["message"].as_str().unwrap_or("It did not work.").into()),
            _ => {}
        }
    }

    /// Starts what will be needed soon.
    pub fn prepare(&self) {
        let _ = self.part.open();
    }

    pub fn put(&self, what: Value, most_ms: u64) -> Result<Value, NotDone> {
        let mut m = self.part.put(what, most_ms).map_err(|e| not(Why::Failed, &e))?;
        if m["ok"] == true {
            return Ok(m["value"].take());
        }
        let why = match m["code"].as_str() {
            Some("user") => Why::User,
            Some("disarmed") => Why::Disarmed,
            Some("blocked") => Why::Blocked,
            _ => Why::Failed,
        };
        Err(NotDone { why, message: m["message"].as_str().unwrap_or("It did not work.").into(), typed: m["typed"].as_u64().unwrap_or(0) as usize })
    }

    // ---- Being allowed to --------------------------------------------------------------------------------------

    pub fn arm(&self) -> Result<(), String> {
        self.part.open()?;
        // The system may have to ask the user first.
        if cfg!(unix) {
            let v = self.put(json!({"t": "connect", "ask": true, "over": self.a.over()}), THINKING_MS).map_err(|e| e.message)?;
            if v["ok"] != true {
                return Err(v["why"].as_str().unwrap_or("The system did not allow it.").into());
            }
        }
        self.k.lock().unwrap().fault = None;
        self.part.tell(&json!({"t": "arm"}));
        self.places();
        self.part.tell(&json!({"t": "talk-key", "code": self.k.lock().unwrap().key}));
        // It hears everything in order. So with an answer it has either worked, or it has said what is wrong.
        self.put(json!({"t": "cursor"}), 4000).map_err(|e| e.message)?;
        self.k.lock().unwrap().fault.take().map_or(Ok(()), Err)
    }
    /// Where the pictures of the screen come from, on a desktop that has to be asked. Somebody who has just said no is not
    /// asked again right away.
    pub fn look(&self, ask: bool) -> Result<Value, String> {
        if let Some((_, why)) = self.k.lock().unwrap().refused.as_ref().filter(|r| r.0.elapsed() < NO) {
            return Err(why.clone());
        }
        let v = self.put(json!({"t": "connect", "ask": ask, "over": self.a.over()}), THINKING_MS).map_err(|e| e.message)?;
        if v["ok"] != true {
            let why = v["why"].as_str().filter(|w| !w.is_empty()).unwrap_or("The desktop has not allowed Glyphs to look at the screen.").to_owned();
            if ask {
                self.k.lock().unwrap().refused = Some((Instant::now(), why.clone()));
            }
            return Err(why);
        }
        self.put(json!({"t": "screen"}), 8000).map_err(|e| e.message)
    }
    pub fn blind(&self) {
        self.part.tell(&json!({"t": "blind"}));
    }
    pub fn disarm(&self) {
        self.part.tell(&json!({"t": "disarm"}));
    }
    pub fn sleep(&self) {
        self.part.tell(&json!({"t": "sleep"}));
        self.k.lock().unwrap().pointer = None;
    }
    pub fn end(&self) {
        self.sleep();
        self.part.end();
    }

    fn places(&self) {
        let k = self.k.lock().unwrap();
        self.part.tell(&json!({"t": "zones", "rects": k.zones, "focused": k.typing}));
    }
    /// Where our own controls are, in pixels. Using them is no takeover.
    pub fn zones(&self, rects: Vec<Rect>, typing: bool) {
        {
            let mut k = self.k.lock().unwrap();
            (k.zones, k.typing) = (rects, typing);
        }
        self.places();
    }
    /// The key that is held to talk, which is no takeover either.
    pub fn talk_key(&self, code: u32) {
        self.k.lock().unwrap().key = code;
        self.part.tell(&json!({"t": "talk-key", "code": code}));
    }

    // ---- Windows -----------------------------------------------------------------------------------------------

    /// Those that are open, from front to back, in pixels. Ours as well.
    pub fn windows(&self) -> Vec<Window> {
        let all: Vec<Window> = self.put(json!({"t": "windows"}), 4000).ok().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
        if let Some(f) = all.iter().find(|w| w.focused && !is_ours(w.pid)) {
            self.k.lock().unwrap().last = Some(f.id.clone());
        }
        all
    }
    pub fn focus(&self, id: &str) -> bool {
        self.put(json!({"t": "focus", "window": id}), 4000).is_ok_and(|v| v == true)
    }
    /// What is typed goes to the window in front. If that is ours, the one before it gets the keyboard back.
    fn give_back(&self) {
        if cfg!(target_os = "macos") && self.k.lock().unwrap().typing {
            self.a.let_go();
            let until = Instant::now() + Duration::from_millis(400);
            while self.k.lock().unwrap().typing && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        let all = self.windows();
        if all.iter().any(|w| w.focused && !is_ours(w.pid)) {
            return;
        }
        let last = self.k.lock().unwrap().last.clone();
        let to = all.iter().find(|w| Some(&w.id) == last.as_ref()).or_else(|| all.iter().find(|w| !is_ours(w.pid) && !w.minimized));
        if let Some(w) = to {
            self.focus(&w.id);
        }
    }

    // ---- Doing -------------------------------------------------------------------------------------------------

    fn moved_since(&self, begun: Instant) -> bool {
        self.k.lock().unwrap().user.is_some_and(|u| u > begun)
    }

    /// Lets the hand of the user finish. Says whether it scrolled: then nothing is where it was.
    fn quiet(&self, cut: &Cut) -> bool {
        let busy = || self.k.lock().unwrap().user.is_some_and(|u| u.elapsed() < QUIET);
        if !busy() {
            return false;
        }
        let begun = Instant::now();
        self.a.yields(true);
        while busy() && cut.sleep(60).is_ok() {}
        self.a.yields(false);
        self.k.lock().unwrap().scrolled.is_some_and(|s| s + QUIET >= begun)
    }

    pub fn perform(&self, op: &Op, label: &str, cut: &Cut) -> Result<(), NotDone> {
        let scrolled = self.quiet(cut);
        let interrupted = || Err(not(Why::User, "Interrupted."));
        if cut.is() {
            return interrupted();
        }
        if scrolled {
            return Err(not(Why::User, "The user was scrolling."));
        }
        if matches!(op, Op::Type { .. } | Op::Keys { .. }) {
            self.give_back();
        }
        let control = self.a.prefs().control;
        let points: Vec<Point> = match op {
            Op::Click { at, .. } | Op::Move { at } | Op::Scroll { at, .. } => vec![*at],
            Op::Drag { from, to } => vec![*from, *to],
            Op::Type { .. } | Op::Keys { .. } => Vec::new(),
        };
        if let Some(start) = points.first().copied() {
            let from = self.k.lock().unwrap().pointer;
            let ms = glide_ms(far(start, from.unwrap_or_else(|| self.a.cursor())), control.cursor_speed);
            self.a.glide(start, ms, label);
            self.k.lock().unwrap().pointer = Some(start);
            // The cursor that is seen flies first. The real one only jumps when it is time to act.
            let begun = Instant::now();
            while begun.elapsed().as_secs_f64() * 1000.0 < ms {
                if cut.sleep(16).is_err() || self.moved_since(begun) {
                    return interrupted();
                }
            }
        }
        let past = points.first().and_then(|p| self.a.past(*p));
        let back = if points.is_empty() { None } else { Some(self.a.step_aside(&points)) };
        if let Some(p) = past {
            // Movements within the same picture count as one, and it would not have left.
            let _ = self.run(&Op::Move { at: p }, "", &control);
            sleep(Duration::from_millis(70));
        }
        let done = self.run(op, label, &control);
        if let Some(f) = back {
            f();
        }
        done
    }

    fn run(&self, op: &Op, label: &str, control: &crate::mind::prefs::Control) -> Result<(), NotDone> {
        let screens = self.a.desktop();
        let at = |p: &Point| {
            let p = screens.pixels(*p);
            json!({"x": p.x, "y": p.y})
        };
        let instant = control.cursor_speed == Speed::Instant;
        let (op, most) = match op {
            Op::Click { at: p, button, count, modifiers } => {
                self.a.press(*p, *count, *button);
                (json!({"kind": "click", "at": at(p), "button": button, "count": count, "modifiers": modifiers}), 8000)
            }
            Op::Move { at: p } => (json!({"kind": "move", "at": at(p)}), 8000),
            Op::Scroll { at: p, dx, dy } => (json!({"kind": "scroll", "at": at(p), "dx": dx, "dy": dy}), 8000),
            Op::Drag { from, to } => {
                // It starts and ends gently at any speed, and rests before letting go. So nothing is flung.
                let ms = glide_ms(far(*from, *to), control.cursor_speed).max(if instant { 120.0 } else { 250.0 });
                self.a.glide(*to, ms + 100.0, label);
                self.k.lock().unwrap().pointer = Some(*to);
                (json!({"kind": "drag", "from": at(from), "to": at(to), "durationMs": ms}), ms as u64 + 5000)
            }
            Op::Type { text } => (json!({"kind": "type", "text": text, "delayMs": control.typing_delay_ms}), 5000 + text.chars().count() as u64 * (control.typing_delay_ms as u64 + if cfg!(target_os = "linux") { 240 } else { 25 })),
            Op::Keys { combos } => (json!({"kind": "keys", "combos": combos, "delayMs": if instant { 25 } else { 45 }}), 8000),
        };
        self.put(json!({"t": "op", "op": op}), most).map(drop)
    }
}

/// For whoever waits for something that is not told.
pub fn a_moment(ms: u64) {
    sleep(Duration::from_millis(ms));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{desktop::Display, part::tests::fake};
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

    #[derive(Default)]
    struct Nothing {
        glides: Mutex<Vec<f64>>,
        aside: AtomicU32,
        waited: AtomicBool,
        taken: AtomicBool,
    }
    impl Around for Nothing {
        fn prefs(&self) -> Prefs {
            Prefs::default()
        }
        fn glide(&self, _: Point, ms: f64, _: &str) {
            self.glides.lock().unwrap().push(ms);
        }
        fn press(&self, _: Point, _: u32, _: Button) {}
        fn step_aside(&self, _: &[Point]) -> Box<dyn FnOnce() + Send> {
            self.aside.fetch_add(1, Ordering::SeqCst);
            Box::new(|| {})
        }
        fn yields(&self, _: bool) {
            self.waited.store(true, Ordering::SeqCst);
        }
        fn takeover(&self) {
            self.taken.store(true, Ordering::SeqCst);
        }
        fn panic(&self) {}
        fn crashed(&self) {}
        fn desktop(&self) -> Desktop {
            Desktop(vec![Display { id: "1".into(), primary: true, pixels: Rect { x: 0.0, y: 0.0, width: 2000.0, height: 1000.0 }, scale: 2.0 }])
        }
        fn cursor(&self) -> Point {
            Point::default()
        }
    }

    #[test]
    fn it_flies_acts_in_pixels_and_gives_way() {
        let a = Arc::new(Nothing::default());
        let h = Hands::with(fake("Input control", &["act"]), a.clone());
        let click = |x| Op::Click { at: Point { x, y: 50.0 }, button: Button::Left, count: 1, modifiers: vec![] };
        let cut = Cut::default();
        assert_eq!(h.perform(&click(100.0), "Click", &cut).unwrap_err().why, Why::Disarmed);
        h.arm().unwrap();
        h.perform(&click(100.0), "Click", &cut).unwrap();
        // The stand-in refuses what is not in pixels: see fake-rust.mjs.
        assert_eq!(h.perform(&click(333.0), "Click", &cut).unwrap_err(), NotDone { why: Why::Blocked, message: "at 666,100".into(), typed: 0 });
        assert_eq!((a.glides.lock().unwrap().len(), a.aside.load(Ordering::SeqCst)), (3, 3));
        // The user moves the mouse while it types.
        let e = h.perform(&Op::Type { text: "nudge".into() }, "Type", &cut).unwrap_err();
        assert_eq!((e.why, e.typed), (Why::User, 2));
        h.perform(&Op::Type { text: "x".into() }, "Type", &cut).unwrap();
        assert!(a.waited.load(Ordering::SeqCst) && !a.taken.load(Ordering::SeqCst));
        assert!(h.perform(&Op::Type { text: "takeover".into() }, "Type", &cut).is_err());
        assert!(a.taken.load(Ordering::SeqCst));
        assert_eq!(h.windows()[0].app, "demo.exe");
    }

    #[test]
    fn far_ways_take_longer_but_never_long() {
        assert_eq!([(0.0, Speed::Natural), (100.0, Speed::Natural), (9999.0, Speed::Natural), (500.0, Speed::Instant)].map(|(d, s)| glide_ms(d, s)), [0.0, 290.0, 620.0, 0.0]);
    }
}
