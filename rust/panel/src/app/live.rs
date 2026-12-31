//! Everything the interface needs to draw itself. It is sent whole, so a window can open at any moment and be right.
use super::brain;
use crate::mind::{calls::Task as Step, clock, clock::now, risk::Category, story::Given};
use serde::Serialize;
use std::sync::{
    Mutex,
    atomic::{AtomicU64, Ordering},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    #[default]
    Idle,
    Thinking,
    Acting,
    /// Giving way because the user moved the mouse. It goes on by itself.
    Yielding,
    /// The user took over, and has to hand it back.
    User,
    Paused,
    Approval,
    Question,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Agent,
    Notice,
    Error,
}

/// The button below a message: a part of Settings, or something that can be done about it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Fix {
    Model,
    Permissions,
    Voice,
    Memory,
    Quicker,
    Undo,
    Timers,
    Hush,
}

/// What is shown of a file.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Chip {
    pub id: String,
    pub name: String,
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thumb: Option<String>,
}

impl Chip {
    pub fn of(f: &Given) -> Chip {
        let (kind, thumb) = match f {
            Given::Text { .. } => ("text", None),
            Given::Image { thumb, .. } => ("image", Some(thumb.clone())),
            Given::Pdf { .. } => ("pdf", None),
        };
        Chip { id: uid(), name: f.name().into(), kind, thumb }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Message {
    pub id: String,
    pub role: Role,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix: Option<Fix>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<Chip>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Approval {
    pub id: String,
    pub category: Category,
    /// Click “Send” in Outlook
    pub action: String,
    /// What exactly would be typed or sent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Question {
    pub id: String,
    pub text: String,
    pub options: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Voice {
    /// off, starting, listening or transcribing
    pub status: &'static str,
    /// Listens for "Hey Glyphs" and for nothing else. Only while Glyphs is out of sight.
    pub waiting: bool,
    pub speaking: bool,
    pub caption: String,
}

/// Something that has to be downloaded once. In bytes.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Local {
    /// unsupported, absent, downloading or ready
    pub status: &'static str,
    pub hears: bool,
    pub done: u64,
    pub total: u64,
    pub error: String,
}

/// New versions of Glyphs itself.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Update {
    /// off (this copy was not installed), idle, checking, found (waits for the user), loading, ready (waits for a good
    /// moment) or installing
    pub status: &'static str,
    pub version: String,
    pub next: String,
    pub done: u64,
    pub total: u64,
    pub error: String,
    pub checked: i64,
    /// The system asks for a password for it, so it never happens by itself.
    pub by_hand: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Watching {
    pub active: bool,
    pub screen: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Going {
    pub steps: u32,
    pub started_at: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct State {
    pub phase: Phase,
    /// One short line: what is happening right now.
    pub status: String,
    pub messages: Vec<Message>,
    /// Given, but not sent yet.
    pub files: Vec<Chip>,
    pub plan: Vec<Step>,
    pub approval: Option<Approval>,
    pub question: Option<Question>,
    pub voice: Voice,
    pub local: Local,
    pub speaker: Local,
    pub claude: brain::State,
    pub update: Update,
    /// Put here by the installer, so there is a way to uninstall it as well.
    pub installed: bool,
    /// The system blurs what is behind the panel.
    pub glass: bool,
    pub watching: Watching,
    pub task: Option<Going>,
}

impl State {
    /// Claude is connected and not at its limit.
    pub fn can_think(&self) -> bool {
        self.claude.status == "ready" && self.claude.until < now()
    }
}

/// When the limit is over, the way one would say it: "3:40 PM", or "Friday 3:40 PM" when that is not today.
pub fn say_when(until: i64, now: i64) -> String {
    let (at, today) = (clock::read(until), clock::read(now));
    let time = clock::time(until);
    if (at.year, at.month, at.date) == (today.year, today.month, today.date) {
        return time;
    }
    let day = clock::DAYS[at.weekday as usize];
    format!("{}{} {time}", day[..1].to_uppercase(), &day[1..])
}

pub fn uid() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    format!("m{:x}-{:x}", now(), NEXT.fetch_add(1, Ordering::Relaxed))
}

type Changed = Box<dyn Fn(&State) + Send + Sync>;

/// The one copy of it. Whoever changes it tells everybody.
pub struct Live {
    s: Mutex<State>,
    changed: Changed,
}

impl Live {
    pub fn new(s: State, changed: impl Fn(&State) + Send + Sync + 'static) -> Live {
        Live { s: Mutex::new(s), changed: Box::new(changed) }
    }
    pub fn see<T>(&self, f: impl FnOnce(&State) -> T) -> T {
        f(&self.s.lock().unwrap())
    }
    pub fn change(&self, f: impl FnOnce(&mut State)) {
        let mut s = self.s.lock().unwrap();
        f(&mut s);
        (self.changed)(&s);
    }
    pub fn phase(&self, phase: Phase, status: &str) {
        self.change(|s| {
            s.phase = phase;
            s.status = status.into();
        });
    }
    pub fn say(&self, role: Role, text: &str, fix: Option<Fix>, files: Vec<Chip>) {
        self.change(|s| {
            s.messages.push(Message { id: uid(), role, text: text.into(), fix, files });
            let over = s.messages.len().saturating_sub(80);
            s.messages.drain(..over);
        });
    }
}
