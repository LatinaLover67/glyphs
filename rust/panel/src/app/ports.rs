//! What a task needs from the rest of the app. It knows nothing of windows and devices, so it can be tested without.
//! All positions are those of the desktop.
use super::{
    cut::{Broken, Cut},
    trouble::{Kind, Trouble},
};
use crate::mind::{
    calls::{Button, Point},
    keys::Combo,
    lessons::Lesson,
    prefs::Prefs,
    quick::System,
    routines::Routines,
    story::{Move, Turn},
    talk::Reply,
    timers::Answer,
    ui::{Element, Elements, Rect, Window},
    view::{Settling, Sight},
};
use serde::Serialize;
use std::sync::{Arc, mpsc};

/// Why something came to an end.
#[derive(Clone, Debug, PartialEq)]
pub enum Off {
    /// Somebody stepped in.
    Cut,
    Trouble(Trouble),
    /// In words for the user and for Claude.
    Said(String),
}

impl From<Broken> for Off {
    fn from(_: Broken) -> Off {
        Off::Cut
    }
}
impl From<Trouble> for Off {
    fn from(t: Trouble) -> Off {
        if t.kind == Kind::Aborted { Off::Cut } else { Off::Trouble(t) }
    }
}
impl From<Kind> for Off {
    fn from(k: Kind) -> Off {
        Trouble::from(k).into()
    }
}
impl From<String> for Off {
    fn from(s: String) -> Off {
        Off::Said(s)
    }
}

/// A picture, and the controls, which are still being read while Claude already looks at it.
#[derive(Default)]
pub struct Seen {
    pub sight: Sight,
    pub later: Option<mpsc::Receiver<Elements>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Looking {
    pub screen: Option<f64>,
    /// Also what our own panel covers.
    pub behind: bool,
    /// Only a picture on the way, without the controls. `drift` still compares with the one before.
    pub passing: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Click { at: Point, button: Button, count: u32, modifiers: Vec<String> },
    Move { at: Point },
    Drag { from: Point, to: Point },
    Scroll { at: Point, dx: f64, dy: f64 },
    Type { text: String },
    Keys { combos: Vec<Combo> },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Why {
    User,
    Disarmed,
    Blocked,
    Failed,
}

impl Why {
    pub fn word(self) -> &'static str {
        match self {
            Why::User => "user",
            Why::Disarmed => "disarmed",
            Why::Blocked => "blocked",
            Why::Failed => "failed",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct NotDone {
    pub why: Why,
    pub message: String,
    /// So many letters were typed all the same.
    pub typed: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Opened {
    pub ok: bool,
    pub name: String,
    pub message: String,
}

/// What is to be looked up there, with the search bar of the site. `anew`: in a certain browser, so not in the page
/// that is there.
#[derive(Clone, Debug, PartialEq)]
pub struct Seek {
    pub what: String,
    pub site: String,
    pub anew: bool,
}

#[derive(Clone)]
pub struct Opening {
    pub name: String,
    pub open: Arc<dyn Fn() -> Opened + Send + Sync>,
    pub seek: Option<Seek>,
}

#[derive(Clone, Default)]
pub struct Openings {
    pub things: Vec<Opening>,
    /// What is left to do then.
    pub rest: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Drawing {
    Circle { x: f64, y: f64, rx: f64, ry: f64, label: Option<String> },
    Box { x: f64, y: f64, width: f64, height: f64, label: Option<String> },
    Arrow { x1: f64, y1: f64, x2: f64, y2: f64, label: Option<String> },
    Text { x: f64, y: f64, text: String },
}

/// For the agent's cursor and what it draws.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum Over {
    Cursor { x: f64, y: f64, ms: f64, label: String },
    Press { x: f64, y: f64, count: u32, button: Button },
    Typing { text: String },
    /// working, yielding, asking or off
    Mode { mode: &'static str },
    Target { rect: Option<Rect> },
    Draw { shapes: Vec<Drawing>, replace: bool },
    Clear,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Aloud {
    Answer,
    Narration,
    Prompt,
}

/// A line of the history, when the user wants one.
#[derive(Clone, Copy, Debug, Default)]
pub struct Entry<'a> {
    /// task, action, approval, answer, error or stop
    pub kind: &'static str,
    pub text: &'a str,
    pub app: &'a str,
    pub outcome: &'a str,
    pub picture: Option<&'a str>,
}

pub trait World: Send + Sync {
    fn prefs(&self) -> Prefs;

    // ---- Claude ----------------------------------------------------------------------------------------------
    /// Once it is known whether somebody is signed in.
    fn settled(&self);
    /// `on_move` gets each move while the answer is still being written. `withdraw`: the picture is no longer true.
    fn think(&self, turns: &[(u64, Turn)], taught: &[String], cut: &Cut, withdraw: &Cut, on_next: &mut dyn FnMut(&str), on_move: &mut dyn FnMut(&Move)) -> Result<Reply, Trouble>;
    fn rest(&self);
    /// Hears about every request that failed, also when a second try made up for it.
    fn trouble(&self, _: &Trouble) {}

    // ---- Seeing ----------------------------------------------------------------------------------------------
    fn watch(&self) -> Result<(), String>;
    fn unwatch(&self);
    fn observe(&self, o: Looking, cut: &Cut) -> Result<Seen, Off>;
    /// The same without a picture, in a fraction of the time.
    fn controls(&self, cut: &Cut) -> Result<Sight, Off>;
    /// Comes back once the screen has reacted and is at rest again. False when nothing changed at all.
    fn settle(&self, s: Settling, cut: &Cut) -> Result<bool, Off>;
    /// How much the area around a point has changed since the last picture, 0 to 1.
    fn drift(&self, at: Point) -> f64;
    fn control_at(&self, at: Point) -> Option<Element>;
    fn focused(&self) -> Option<Element>;
    fn front(&self) -> Option<Window>;

    // ---- Doing -----------------------------------------------------------------------------------------------
    /// Nothing is done with the mouse and the keyboard unless it is armed.
    fn arm(&self) -> Result<(), String>;
    fn disarm(&self);
    fn sleep(&self);
    fn perform(&self, op: &Op, label: &str, cut: &Cut) -> Result<(), NotDone>;
    fn focus_window(&self, id: &str) -> bool;
    /// What the user's words ask to open, as far as there is no doubt about it. `here` is the website in front.
    fn plan(&self, request: &str, here: Option<&str>) -> Option<Openings>;
    /// An app, website or settings page by the name Claude gives it.
    fn open(&self, name: &str) -> Opened;
    /// Volume, dark mode and the like. What undoes it comes back, or words for the user when it did not work.
    fn system(&self, what: &System) -> Result<(String, Option<System>), String>;
    fn has_system(&self) -> bool {
        true
    }

    // ---- Remembering -----------------------------------------------------------------------------------------
    fn teach(&self, l: &Lesson);
    fn routines(&self, f: &mut dyn FnMut(&mut Routines));
    /// None when it is about something else.
    fn timer(&self, text: &str) -> Option<Answer>;
    fn no_timer(&self, id: &str);

    // ---- Telling ---------------------------------------------------------------------------------------------
    fn over(&self, e: Over);
    fn can_draw(&self) -> bool {
        true
    }
    fn say(&self, text: &str, how: Aloud);
    fn hush(&self);
    /// Makes sure that the user sees a question, also when an app fills the screen. What comes back makes it as it was.
    fn reveal(&self) -> Box<dyn FnOnce() + Send> {
        Box::new(|| {})
    }
    fn write(&self, e: Entry);
}
