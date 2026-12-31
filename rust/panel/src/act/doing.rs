//! Does what the agent wants with the mouse and the keyboard, and stops the moment the user wants them.
use super::{Did, Driver, Host, Kind, Op};
use crate::mind::{
    calls::{Button, Point},
    ui::Rect,
};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const NUDGE_PX: f64 = 10.0;
const NUDGE_WITHIN: Duration = Duration::from_millis(250);
const DOUBLE_ESC: Duration = Duration::from_millis(500);
/// So soon after the user moved nothing begins. The app may not know yet.
const HOT: Duration = Duration::from_millis(120);
/// So long an app gets to fetch what is pasted.
const PASTE_MS: u64 = 300;

#[derive(Clone, Debug, PartialEq)]
pub struct Oops {
    pub why: &'static str,
    pub message: String,
    pub typed: usize,
}
impl Oops {
    fn new(why: &'static str, message: impl Into<String>) -> Oops {
        Oops { why, message: message.into(), typed: 0 }
    }
    pub fn failed(message: impl Into<String>) -> Oops {
        Oops::new("failed", message)
    }
    pub fn disarmed() -> Oops {
        Oops::new("disarmed", "The agent is not allowed to act right now.")
    }
    fn blocked(message: String) -> Oops {
        Oops::new("blocked", message)
    }
}

struct Nudge {
    from: Point,
    at: Instant,
    moved: bool,
}

pub struct Doing {
    pub driver: Box<dyn Driver>,
    tell: Box<dyn Fn(Value)>,
    armed: bool,
    pub watching: bool,
    pub running: bool,
    stop: Option<Oops>,
    button: Option<Button>,
    held: Vec<String>,
    /// Where our own windows take clicks, and whether the keyboard writes into one of them.
    pub zones: Vec<Rect>,
    pub focused: bool,
    /// Pressing this one means talking to the agent, not taking over.
    pub talk_key: i32,
    nudge: Option<Nudge>,
    escape: Option<Instant>,
    user_at: Option<Instant>,
}

impl Doing {
    pub fn new(driver: Box<dyn Driver>, tell: Box<dyn Fn(Value)>) -> Doing {
        Doing { driver, tell, armed: false, watching: false, running: false, stop: None, button: None, held: Vec::new(), zones: Vec::new(), focused: false, talk_key: -1, nudge: None, escape: None, user_at: None }
    }

    pub fn arm(&mut self) -> Result<(), Oops> {
        if !self.watching {
            self.driver.watch(true).map_err(Oops::failed)?;
            self.watching = true;
        }
        (self.stop, self.armed) = (None, true);
        Ok(())
    }
    pub fn disarm(&mut self, why: Oops) {
        self.armed = false;
        if self.running {
            self.stop = Some(why);
        }
        self.let_go();
    }
    pub fn sleep(&mut self) {
        self.disarm(Oops::disarmed());
        if std::mem::take(&mut self.watching) {
            let _ = self.driver.watch(false);
        }
    }

    /// The user did something.
    pub fn user(&mut self, e: &Did) {
        self.user_at_time(e, Instant::now());
    }
    fn user_at_time(&mut self, e: &Did, now: Instant) {
        if e.kind == Kind::Key && e.code == Some(self.talk_key) {
            return;
        }
        if e.kind == Kind::Key && e.escape {
            if self.escape.take().is_some_and(|t| now - t < DOUBLE_ESC) {
                self.disarm(Oops::new("user", "Stopped with Esc Esc."));
                (self.tell)(json!({ "t": "panic" }));
                return;
            }
            self.escape = Some(now);
        }
        if !self.armed {
            return;
        }
        let (x, y) = (e.at.x, e.at.y);
        let inside = || self.zones.iter().any(|z| x >= z.x && y >= z.y && x < z.x + z.width && y < z.y + z.height);
        let ours = match e.kind {
            Kind::Key => self.focused,
            Kind::Some => self.focused || inside(),
            _ => inside(),
        };
        // One Esc alone only makes the agent give way. The second one stops it.
        let takes = matches!(e.kind, Kind::Button | Kind::Some) || (e.kind == Kind::Key && !e.escape);
        if takes && !ours {
            self.disarm(Oops::new("user", "The user took over."));
            return (self.tell)(json!({ "t": "takeover", "by": if e.kind == Kind::Button { "mouse" } else { "keyboard" } }));
        }
        if e.kind == Kind::Move {
            let n = match self.nudge.take().filter(|n| now - n.at <= NUDGE_WITHIN) {
                Some(n) => n,
                None => Nudge { from: e.from.unwrap_or(e.at), at: now, moved: false },
            };
            // Jitter from a desk that was bumped is no request.
            if !n.moved && (x - n.from.x).hypot(y - n.from.y) < NUDGE_PX {
                self.nudge = Some(n);
                return;
            }
            self.nudge = Some(Nudge { from: e.at, at: now, moved: true });
        }
        self.user_at = Some(now);
        if self.running {
            self.stop = Some(Oops::new("user", "Paused because the user moved."));
        }
        self.let_go();
        (self.tell)(json!({ "t": "yield", "scrolled": e.kind == Kind::Wheel }));
    }

    fn may(&self) -> Result<(), Oops> {
        if !self.armed {
            return Err(Oops::disarmed());
        }
        if self.user_at.is_some_and(|t| t.elapsed() < HOT) {
            return Err(Oops::new("user", "Paused because the user moved."));
        }
        Ok(())
    }

    fn hold(&mut self, modifiers: &[String]) -> Result<(), Oops> {
        for m in modifiers {
            self.held.push(m.clone());
            self.driver.key(m, true).map_err(Oops::blocked)?;
        }
        Ok(())
    }
    fn tap(&mut self, key: &str) -> Result<(), Oops> {
        let down = self.driver.key(key, true);
        // It goes up in any case.
        down.and(self.driver.key(key, false)).map_err(Oops::blocked)
    }
    fn press(&mut self, b: Button, at: Point, count: u32) -> Result<(), Oops> {
        self.button = Some(b);
        self.driver.button(b, true, at, count).map_err(Oops::blocked)
    }
    fn lift(&mut self, at: Point, count: u32) -> Result<(), Oops> {
        match self.button.take() {
            Some(b) => self.driver.button(b, false, at, count).map_err(Oops::blocked),
            None => Ok(()),
        }
    }
    fn go(&mut self, to: Point) -> Result<(), Oops> {
        self.driver.move_to(to).map_err(Oops::blocked)
    }

    /// No button and no key ever stays down on the user's computer.
    fn let_go(&mut self) {
        if let Some(b) = self.button.take() {
            let at = self.driver.cursor();
            let _ = self.driver.button(b, false, at, 1);
        }
        for k in std::mem::take(&mut self.held) {
            let _ = self.driver.key(&k, false);
        }
    }
}

/// Cuts a text into what can be typed and what has to be pasted. Words stay in one piece.
fn portions(text: &str, can: &mut dyn FnMut(char) -> bool) -> Vec<(String, bool)> {
    let mut words: Vec<(String, bool)> = Vec::new();
    let mut blank = None;
    for c in text.chars() {
        if blank == Some(c.is_whitespace()) {
            if let Some(w) = words.last_mut() {
                w.0.push(c);
            }
        } else {
            words.push((c.into(), false));
        }
        blank = Some(c.is_whitespace());
    }
    let mut out: Vec<(String, bool)> = Vec::new();
    for (w, _) in words {
        let paste = w.chars().any(|c| c >= ' ' && !can(c));
        let last = out.last().map(|l| (l.1, l.0.chars().all(|c| c == ' ')));
        match last {
            Some((same, _)) if same == paste => out.last_mut().into_iter().for_each(|l| l.0 += &w),
            // A blank between two such words would otherwise mean pasting twice.
            Some((false, true)) if out.len() > 1 => {
                let blank = out.pop().unwrap_or_default().0;
                out.last_mut().into_iter().for_each(|l| l.0 += &format!("{blank}{w}"));
            }
            _ => out.push((w, paste)),
        }
    }
    out
}

/// These want Shift for pasting, because Ctrl and V mean something else there.
fn is_terminal(name: &str) -> bool {
    crate::mind::js::re!("term|konsole|ptyxis|kgx|console|kitty|alacritty|foot|wezterm|ghostty|tilix|guake|yakuake", "i").is(name)
}

impl Host {
    pub(super) fn run(&mut self, op: &Op) -> Result<(), Oops> {
        self.d.may()?;
        (self.d.running, self.d.stop) = (true, None);
        let done = self.execute(op);
        self.d.running = false;
        self.d.let_go();
        done
    }

    fn pause(&mut self, ms: u64) -> Result<(), Oops> {
        let rest = self.d.driver.rest(false).unwrap_or(0);
        self.pause_for(ms, rest)
    }
    /// Waits, still hears the user and the app meanwhile, and then looks at the kill switch.
    fn pause_for(&mut self, ms: u64, rest: u64) -> Result<(), Oops> {
        let end = Instant::now() + Duration::from_millis(ms.max(rest));
        loop {
            let left = end.saturating_duration_since(Instant::now());
            self.turn(left.min(Duration::from_millis(4)));
            if let Some(s) = self.d.stop.take() {
                return Err(s);
            }
            let now = Instant::now();
            if now >= end && !(rest > 0 && self.d.driver.unsure() && now < end + Duration::from_secs(1)) {
                return Ok(());
            }
        }
    }

    fn execute(&mut self, op: &Op) -> Result<(), Oops> {
        // Such a desktop drowns out the user, and only later tells what is under the mouse.
        let slow = self.d.driver.rest(false).is_some();
        match op {
            Op::Move { at } => {
                self.d.go(*at)?;
                self.pause(15)
            }
            Op::Click { at, button, count, modifiers } => {
                self.d.hold(modifiers)?;
                self.d.go(*at)?;
                self.pause(25)?; // what is under it gets to notice
                if slow {
                    // A nudge of the user in that time is only told later. The click still goes where it belongs.
                    self.d.go(*at)?;
                }
                for i in 1..=*count {
                    self.d.press(*button, *at, i)?;
                    self.pause(22)?;
                    self.d.lift(*at, i)?;
                    if i < *count {
                        self.pause(45)?;
                    }
                }
                Ok(())
            }
            Op::Drag { from, to, duration_ms } => {
                self.d.go(*from)?;
                self.pause(40)?;
                self.d.press(Button::Left, *from, 1)?;
                self.pause(60)?;
                let steps = (duration_ms / 12.0).round().max(8.0) as u32;
                for i in 1..=steps {
                    let t = i as f64 / steps as f64;
                    let e = if t < 0.5 { 2.0 * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(2) / 2.0 };
                    self.d.go(Point { x: from.x + (to.x - from.x) * e, y: from.y + (to.y - from.y) * e })?;
                    self.pause(12)?;
                }
                self.pause(60)?;
                self.d.lift(*to, 1)
            }
            Op::Scroll { at, dx, dy } => {
                if slow {
                    self.d.go(*at)?;
                    self.pause(25)?;
                }
                let n = dx.abs().max(dy.abs()).ceil().max(1.0);
                for _ in 0..n as u32 {
                    self.d.driver.wheel(dx / n, dy / n, *at).map_err(Oops::blocked)?;
                    self.pause(14)?;
                }
                Ok(())
            }
            Op::Type { text, delay_ms } => {
                let text = text.replace("\r\n", "\n").replace('\r', "\n");
                let mut done = 0;
                let all = portions(&text, &mut |c| self.d.driver.can(c));
                for (t, paste) in all {
                    let n = t.chars().count();
                    if paste { self.paste(&t) } else { self.write(&t, *delay_ms) }.map_err(|e| Oops { typed: e.typed + done, ..e })?;
                    done += n;
                }
                Ok(())
            }
            Op::Keys { combos, delay_ms } => {
                for (i, c) in combos.iter().enumerate() {
                    self.d.hold(&c.modifiers)?;
                    self.d.tap(&c.key)?;
                    self.pause(12)?;
                    self.d.let_go();
                    if i + 1 < combos.len() {
                        self.pause(*delay_ms)?;
                    }
                }
                Ok(())
            }
        }
    }

    fn write(&mut self, text: &str, delay_ms: u64) -> Result<(), Oops> {
        let (mut owed, mut gap) = (0, self.d.driver.gap());
        for (i, c) in text.chars().enumerate() {
            let typed = |e: Oops| Oops { typed: i + 1, ..e };
            match c {
                '\n' => self.d.tap("enter"),
                '\t' => self.d.tap("tab"),
                c => self.d.driver.character(c).map_err(Oops::blocked),
            }
            .map_err(typed)?;
            match self.d.driver.rest(true) {
                None => self.pause_for(delay_ms, 0).map_err(typed)?,
                // The same speed, but with all the pauses in one piece, in which the user can be heard.
                Some(rest) => {
                    owed += delay_ms;
                    let rest = rest.max(if owed >= gap { owed } else { 0 });
                    self.pause_for(rest.max(1), rest).map_err(typed)?;
                    if rest > 0 {
                        (owed, gap) = (0, self.d.driver.gap());
                    }
                }
            }
        }
        Ok(())
    }

    fn paste(&mut self, text: &str) -> Result<(), Oops> {
        let front = self.d.driver.windows().into_iter().find(|w| w.focused).unwrap_or_default();
        let back = self.d.driver.lend(text).ok_or_else(|| Oops::blocked("This keyboard cannot write that.".into()))?;
        let mut held = vec!["ctrl".to_owned()];
        if is_terminal(&format!("{} {}", front.app, front.name)) {
            held.push("shift".into());
        }
        let done = self.pause(60).and_then(|()| self.press_paste(&held));
        back();
        done
    }
    fn press_paste(&mut self, held: &[String]) -> Result<(), Oops> {
        self.d.hold(held)?;
        self.d.tap("v")?;
        self.pause(12)?;
        self.d.let_go();
        self.pause(PASTE_MS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{mind::ui::Window, wire::Ask};
    use std::{cell::RefCell, rc::Rc, sync::mpsc::channel};

    #[derive(Default)]
    struct Log {
        did: Vec<String>,
        user: Vec<Did>,
        said: Vec<Value>,
        /// After so many more turns the user does what is in `user`.
        turns: Option<u32>,
    }
    struct Fake(Rc<RefCell<Log>>);
    impl Fake {
        fn did(&self, what: String) -> super::super::Done {
            self.0.borrow_mut().did.push(what);
            Ok(())
        }
    }
    impl Driver for Fake {
        fn move_to(&mut self, to: Point) -> super::super::Done {
            self.did(format!("move {} {}", to.x, to.y))
        }
        fn button(&mut self, b: Button, down: bool, _: Point, n: u32) -> super::super::Done {
            self.did(format!("{b:?} {} {n}", if down { "down" } else { "up" }))
        }
        fn wheel(&mut self, dx: f64, dy: f64, _: Point) -> super::super::Done {
            self.did(format!("wheel {dx} {dy}"))
        }
        fn key(&mut self, key: &str, down: bool) -> super::super::Done {
            self.did(format!("{key} {}", if down { "down" } else { "up" }))
        }
        fn character(&mut self, c: char) -> super::super::Done {
            self.did(c.into())
        }
        fn can(&mut self, c: char) -> bool {
            c.is_ascii()
        }
        fn cursor(&mut self) -> Point {
            Point::default()
        }
        fn windows(&mut self) -> Vec<Window> {
            vec![Window { focused: true, app: "kitty".into(), ..Window::default() }]
        }
        fn focus(&mut self, _: &str) -> bool {
            true
        }
        fn watch(&mut self, on: bool) -> super::super::Done {
            self.did(format!("watch {on}"))
        }
        fn pump(&mut self, wait: Duration, to: &mut Vec<Did>) {
            std::thread::sleep(wait);
            let mut l = self.0.borrow_mut();
            match l.turns {
                Some(0) => {
                    l.turns = None;
                    to.append(&mut l.user);
                }
                Some(n) => l.turns = Some(n - 1),
                None => {}
            }
        }
        fn lend(&mut self, text: &str) -> Option<Box<dyn FnOnce()>> {
            let l = self.0.clone();
            l.borrow_mut().did.push(format!("lend {text}"));
            Some(Box::new(move || l.borrow_mut().did.push("back".into())))
        }
    }

    fn rig() -> (Host, Rc<RefCell<Log>>, std::sync::mpsc::Sender<Ask>) {
        let l = Rc::new(RefCell::new(Log::default()));
        let (to, from) = channel();
        let said = l.clone();
        let d = Doing::new(Box::new(Fake(l.clone())), Box::new(move |v| said.borrow_mut().said.push(v)));
        (Host { d, from, gone: false, asking: Vec::new() }, l, to)
    }
    fn took(l: &Rc<RefCell<Log>>) -> String {
        std::mem::take(&mut l.borrow_mut().did).join(", ")
    }
    const AT: Point = Point { x: 5.0, y: 6.0 };
    fn key(code: i32, escape: bool) -> Did {
        Did { kind: Kind::Key, escape, code: Some(code), ..Did::default() }
    }

    #[test]
    fn it_clicks_types_and_lets_go() {
        let (mut h, l, _to) = rig();
        let click = Op::Click { at: AT, button: Button::Left, count: 2, modifiers: vec!["ctrl".into()] };
        assert_eq!(h.run(&click).unwrap_err().why, "disarmed");
        h.d.arm().unwrap();
        took(&l);
        h.run(&click).unwrap();
        assert_eq!(took(&l), "ctrl down, move 5 6, Left down 1, Left up 1, Left down 2, Left up 2, ctrl up");
        h.run(&Op::Type { text: "a\r\nb".into(), delay_ms: 0 }).unwrap();
        assert_eq!(took(&l), "a, enter down, enter up, b");
        h.run(&Op::Type { text: "hi 你 好 x".into(), delay_ms: 0 }).unwrap();
        assert_eq!(took(&l), "h, i,  , lend 你 好, ctrl down, shift down, v down, v up, ctrl up, shift up, back,  , x");
        h.run(&Op::Scroll { at: AT, dx: 0.0, dy: 3.0 }).unwrap();
        assert_eq!(took(&l), "wheel 0 1, wheel 0 1, wheel 0 1");
    }

    #[test]
    fn the_user_comes_first() {
        let (mut h, l, _to) = rig();
        h.d.arm().unwrap();
        took(&l);
        // A click somewhere else in the middle of a drag.
        l.borrow_mut().user = vec![Did { kind: Kind::Button, at: AT, ..Did::default() }];
        l.borrow_mut().turns = Some(20);
        let e = h.run(&Op::Drag { from: AT, to: Point { x: 100.0, y: 6.0 }, duration_ms: 400.0 }).unwrap_err();
        assert_eq!((e.why, e.message.as_str(), l.borrow().said[0]["t"].as_str()), ("user", "The user took over.", Some("takeover")));
        assert!(took(&l).ends_with("Left up 1"));
        assert_eq!(h.run(&Op::Move { at: AT }).unwrap_err().why, "disarmed");
    }

    #[test]
    fn small_things_only_make_it_wait() {
        let (mut h, l, _to) = rig();
        h.d.arm().unwrap();
        let (now, ms) = (Instant::now(), Duration::from_millis);
        let mv = |x: f64| Did { at: Point { x, y: 0.0 }, ..Did::default() };
        h.d.user_at_time(&mv(0.0), now);
        h.d.user_at_time(&mv(4.0), now + ms(50));
        assert!(l.borrow().said.is_empty());
        h.d.user_at_time(&mv(12.0), now + ms(90));
        assert_eq!(l.borrow().said, [json!({ "t": "yield", "scrolled": false })]);
        // The key to talk, and keys in our own window, are for us.
        h.d.talk_key = 105;
        h.d.user_at_time(&key(105, false), now);
        h.d.focused = true;
        h.d.user_at_time(&key(38, false), now);
        assert_eq!(l.borrow().said.len(), 2);
        assert!(h.d.armed);
        h.d.zones = vec![Rect { x: 0.0, y: 0.0, width: 10.0, height: 10.0 }];
        h.d.user_at_time(&Did { kind: Kind::Button, at: AT, ..Did::default() }, now);
        assert!(h.d.armed);
        // Esc twice ends it, wherever it is pressed.
        h.d.user_at_time(&key(9, true), now + ms(1000));
        assert!(h.d.armed);
        h.d.user_at_time(&key(9, true), now + ms(1300));
        assert!(!h.d.armed && l.borrow().said.last() == Some(&json!({ "t": "panic" })));
    }

    #[test]
    fn it_hears_the_app_while_it_works() {
        let (mut h, l, to) = rig();
        h.d.arm().unwrap();
        to.send(serde_json::from_value(json!({ "id": 0, "t": "disarm" })).unwrap()).unwrap();
        let e = h.run(&Op::Type { text: "abc".into(), delay_ms: 30 }).unwrap_err();
        assert_eq!((e.why, e.typed), ("disarmed", 1));
        drop(to);
        h.hear(None);
        assert!(h.gone && !h.d.watching && took(&l).ends_with("watch false"));
    }

    #[test]
    fn what_has_to_be_pasted_stays_in_one_piece() {
        let p = |t: &str| portions(t, &mut |c| c.is_ascii()).into_iter().map(|(t, p)| format!("{}{t}", if p { "!" } else { "" })).collect::<Vec<_>>();
        assert_eq!(p("ab cd"), ["ab cd"]);
        assert_eq!(p("ab ñu ñi x"), ["ab ", "!ñu ñi", " x"]);
        assert_eq!(p("ñ\nñ"), ["!ñ", "\n", "!ñ"]);
        assert!(p("").is_empty());
    }
}
