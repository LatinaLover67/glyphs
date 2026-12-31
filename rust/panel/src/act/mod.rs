//! The mouse and the keyboard on macOS and Linux: a program of its own, and the only one that touches them. On Windows
//! that is the helper in Blood.
//!
//! The kill switch is in here as well, on the same thread as what moves the mouse. When the user acts, nothing more is sent,
//! even if the rest of the app is busy or hangs.
mod doing;
use crate::{
    mind::{
        calls::{Button, Point},
        ui::{Rect, Window},
    },
    wire::{Ask, asked, tell},
};
use doing::{Doing, Oops};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    sync::mpsc::{Receiver, TryRecvError, channel},
    time::Duration,
};

pub type Done = Result<(), String>;

/// What the user did, not us.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Kind {
    #[default]
    Move,
    Button,
    Wheel,
    Key,
    /// A key or a button, where the system does not say which.
    Some,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Did {
    pub kind: Kind,
    pub at: Point,
    pub escape: bool,
    /// Where the mouse was before, if that is known.
    pub from: Option<Point>,
    /// The system's own number of the key.
    pub code: Option<i32>,
}

/// What the system allowed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Granted {
    pub ok: bool,
    pub why: String,
}

/// How a system does it. All places are in its own numbers: pixels on Linux, points on macOS.
pub trait Driver {
    fn move_to(&mut self, to: Point) -> Done;
    fn button(&mut self, b: Button, down: bool, at: Point, count: u32) -> Done;
    /// In notches. More than nothing scrolls the content down and to the right.
    fn wheel(&mut self, dx: f64, dy: f64, at: Point) -> Done;
    fn key(&mut self, key: &str, down: bool) -> Done;
    /// Whatever keyboard is in use.
    fn character(&mut self, c: char) -> Done;
    /// Whether it is on the keyboard, where that matters.
    fn can(&mut self, _: char) -> bool {
        true
    }
    fn cursor(&mut self) -> Point;
    /// From front to back, ours as well.
    fn windows(&mut self) -> Vec<Window>;
    fn focus(&mut self, id: &str) -> bool;
    /// Only reports what is not from here.
    fn watch(&mut self, on: bool) -> Done;
    /// To be called often. Waits so long for something to happen.
    fn pump(&mut self, wait: Duration, to: &mut Vec<Did>);
    /// How long to do nothing now, so that the user can be heard. None where our own actions do not drown them out.
    fn rest(&mut self, _typing: bool) -> Option<u64> {
        None
    }
    /// So long such a rest has to be at least, for the user to be heard in it.
    fn gap(&mut self) -> u64 {
        100
    }
    /// During such a rest: whether the user is there turns out any moment, so it is worth waiting for.
    fn unsure(&self) -> bool {
        false
    }
    /// Lends the clipboard for what cannot be typed. What comes back undoes it.
    fn lend(&mut self, _: &str) -> Option<Box<dyn FnOnce()>> {
        None
    }
    /// What this system lets an app do.
    fn access(&mut self) -> Value {
        json!({ "way": "open", "ready": true, "places": true })
    }
    /// Asks the system for what it needs. That may bring up its own question, if `ask` says so. Whatever comes of it is told
    /// by `granted`, once. `over` is the window that the question belongs to.
    fn connect(&mut self, _ask: bool, _over: &str) {}
    fn granted(&mut self) -> Option<Granted> {
        Some(Granted { ok: true, why: String::new() })
    }
    /// Where the part that looks at the screen finds it. From then on somebody is looking.
    fn screen(&mut self) -> Result<Value, String> {
        Ok(Value::Null)
    }
    fn blind(&mut self) {}
    /// Gives back at once what the system has lent.
    fn forget(&mut self) {}
    /// What has to be looked after while nobody wants anything. Says when it has to be done again.
    fn tick(&mut self) -> Duration {
        Duration::from_secs(3600)
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Op {
    Click { at: Point, button: Button, count: u32, modifiers: Vec<String> },
    Move { at: Point },
    Drag { from: Point, to: Point, duration_ms: f64 },
    Scroll { at: Point, dx: f64, dy: f64 },
    Type { text: String, delay_ms: u64 },
    Keys { combos: Vec<crate::mind::keys::Combo>, delay_ms: u64 },
}

fn said(id: u64, r: Result<Value, Oops>) {
    if id == 0 {
        if let Err(e) = r {
            tell(&json!({ "t": "fault", "message": e.message }));
        }
        return;
    }
    tell(&match r {
        Ok(v) => json!({ "id": id, "ok": true, "value": v }),
        Err(e) => json!({ "id": id, "ok": false, "code": e.why, "message": e.message, "typed": e.typed }),
    });
}

/// Does what the app asks for, one after the other. While something is being done, or the user thinks about a question of the
/// system, everything that only takes a moment still gets its answer.
pub struct Host {
    d: Doing,
    from: Receiver<Ask>,
    gone: bool,
    /// Who waits for the user's answer to a question of the system.
    asking: Vec<u64>,
}

impl Host {
    /// Everything that has come in by now.
    fn hear(&mut self, wait: Option<Duration>) {
        let mut wait = wait;
        loop {
            let next = match wait.take() {
                Some(w) => self.from.recv_timeout(w).map_err(|e| match e {
                    std::sync::mpsc::RecvTimeoutError::Timeout => TryRecvError::Empty,
                    std::sync::mpsc::RecvTimeoutError::Disconnected => TryRecvError::Disconnected,
                }),
                None => self.from.try_recv(),
            };
            match next {
                Ok(a) => self.does(&a),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    self.gone = true;
                    self.d.sleep();
                    return;
                }
            }
        }
    }

    fn does(&mut self, a: &Ask) {
        let ok = |v: Value| Ok::<Value, Oops>(v);
        let r = match a.t.as_str() {
            "arm" => self.d.arm().map(|()| Value::Null),
            "disarm" => {
                self.d.disarm(Oops::disarmed());
                ok(Value::Null)
            }
            "sleep" => {
                self.d.sleep();
                ok(Value::Null)
            }
            "zones" => {
                self.d.zones = a.as_a::<Vec<Rect>>("rects").unwrap_or_default();
                self.d.focused = a.yes("focused");
                ok(Value::Null)
            }
            "talk-key" => {
                self.d.talk_key = a.number("code") as i32;
                ok(Value::Null)
            }
            "windows" => ok(json!(self.d.driver.windows())),
            "cursor" => ok(json!(self.d.driver.cursor())),
            "focus" => ok(json!(self.d.driver.focus(&a.text("window")))),
            "access" => ok(self.d.driver.access()),
            "connect" => {
                if self.asking.is_empty() {
                    self.d.driver.connect(a.yes("ask"), &a.text("over"));
                }
                self.asking.push(a.id);
                return self.granted();
            }
            "screen" => self.d.driver.screen().map_err(Oops::failed),
            "blind" => {
                self.d.driver.blind();
                ok(Value::Null)
            }
            "forget" => {
                self.d.driver.forget();
                ok(Value::Null)
            }
            "op" => match a.as_a::<Op>("op") {
                Err(e) => Err(Oops::failed(e)),
                Ok(_) if self.d.running => Err(Oops::failed("Another action is still running.")),
                Ok(op) => self.run(&op).map(|()| Value::Null),
            },
            t => Err(Oops::failed(format!("There is no {t}."))),
        };
        said(a.id, r);
    }

    fn granted(&mut self) {
        if self.asking.is_empty() {
            return;
        }
        if let Some(g) = self.d.driver.granted() {
            for id in std::mem::take(&mut self.asking) {
                said(id, Ok(json!({ "ok": g.ok, "why": g.why })));
            }
        }
    }

    /// One moment. True while there is something to look after.
    fn turn(&mut self, wait: Duration) -> bool {
        let mut did = Vec::new();
        if self.d.watching || !self.asking.is_empty() {
            self.d.driver.pump(wait, &mut did);
            did.iter().for_each(|e| self.d.user(e));
            self.granted();
            self.hear(None);
            return true;
        }
        false
    }
}

/// Until the app is gone.
pub fn run(driver: Box<dyn Driver>) {
    let (to, from) = channel();
    std::thread::spawn(move || asked(|a| to.send(a).is_ok()));
    tell(&json!({ "t": "ready" }));
    let mut h = Host { d: Doing::new(driver, Box::new(|v| tell(&v))), from, gone: false, asking: Vec::new() };
    while !h.gone {
        if !h.turn(Duration::from_millis(4)) {
            let next = h.d.driver.tick();
            h.hear(Some(next));
        }
    }
}
