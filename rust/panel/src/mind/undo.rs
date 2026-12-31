//! What was done in a task, in words that Claude can take back later, and with the exact opposite where there is one.
//! Only the last few tasks, only in memory, and gone with the conversation.
use super::{
    calls::{Button, Call},
    js::{re, squeeze},
    quick::System,
    risk::Category,
    routines::{Touched, short},
};
use serde::{Deserialize, Serialize};

/// The opposite of something: keys for that very window, a word to the system, or a reminder that goes away again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Back {
    Keys { keys: Vec<String>, window: String },
    System { system: System },
    Timer { timer: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Deed {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back: Option<Back>,
    /// Sent or paid. Nothing brings that back.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gone: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Done {
    pub ask: String,
    pub deeds: Vec<Deed>,
    pub at: i64,
}

/// "that" may also mean the last thing the user typed. "task" can only mean Glyphs.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Undo {
    Bare,
    That,
    Task,
}

const THAT_MS: i64 = 10 * 60_000;
const BARE_MS: i64 = 2 * 60_000;
const MOST: usize = 5;
const MOST_DEEDS: usize = 60;

pub fn read(text: &str) -> Option<Undo> {
    let t = squeeze(&re!(r"[^a-z\s]+", "g").put_all(&text.to_lowercase().replace(['’', '\''], ""), " "));
    let t = re!(r"^(?:(?:hey|hi|ok|okay|no|glyphs|please|pls|just|now|can you|could you|would you)\s)+|(?:\s(?:please|pls|now|again|thanks|thank you))+$", "g").put_all(&t, "");
    if t == "undo" {
        Some(Undo::Bare)
    } else if ["undo it", "undo this", "undo that"].contains(&t.as_str()) {
        Some(Undo::That)
    } else {
        (re!("^(?:undo|reverse|revert|take back) (?:(?:everything|all|all of it|all of that|the whole thing|the (?:last |whole )?task|the last thing)|(?:what|everything|all|the last thing|whatever|everything that|all that) (?:that )?you (?:just )?(?:did|changed)(?: (?:there|just))?)$").is(&t)
            || re!("^(?:take|put|change|turn|set|make) (?:it|that|everything|this|them)(?: all)? back(?: (?:to )?(?:how|the way|like|what) it was(?: before)?| (?:to )?normal)?$").is(&t))
        .then_some(Undo::Task)
    }
}

/// One step, with what was there before it. None when it changed nothing.
pub fn deed_of(call: &Call, t: Option<&Touched>, category: Option<Category>) -> Option<Deed> {
    if t.is_none() && !matches!(call, Call::Drag { .. }) {
        return None;
    }
    let c = t.and_then(|t| t.control.as_ref());
    let front = t.and_then(|t| t.front.as_ref()).filter(|f| !f.name.is_empty());
    let place = front.map_or(String::new(), |f| format!(" in {}{}", f.name, if f.title.is_empty() { String::new() } else { format!(" (window \"{}\")", short(&f.title, 60)) }));
    let name = c.filter(|c| !c.name.is_empty()).map_or(String::new(), |c| format!(" \"{}\"", short(&c.name, 80)));
    let held = c.filter(|c| !c.secret).and_then(|c| c.value.as_deref()).filter(|v| !v.is_empty()).map_or(String::new(), |v| format!(", which held \"{}\"", short(v, 80)));
    let why = if call.why().is_empty() { String::new() } else { format!(", to {}", short(call.why(), 80)) };
    let text = match call {
        Call::Click { button, .. } => {
            let state = match c.and_then(|c| c.state.as_deref()).unwrap_or("").as_bytes().first() {
                Some(b'1') => ", which was on",
                Some(b'0') => ", which was off",
                _ => "",
            };
            let role = c.map_or(String::new(), |c| format!(" ({})", c.role));
            let name = if name.is_empty() { " something without a name" } else { &name };
            format!("{}{name}{role}{state}{held}{place}{why}", if *button == Button::Right { "Right-clicked" } else { "Clicked" })
        }
        Call::TypeText { text, .. } => format!("Typed \"{}\"{}{held}{place}", short(text, 160), if name.is_empty() { String::new() } else { format!(" into{name}") }),
        Call::PressKeys { keys, .. } => format!("Pressed {}{}{place}{why}", keys.said(), if held.is_empty() { String::new() } else { format!(" in a field{held}") }),
        Call::OpenApp { name, .. } => format!("Opened {name}"),
        Call::Drag { .. } => format!("Dragged something{why}"),
        _ => return None,
    };
    Some(Deed { text, back: None, gone: matches!(category, Some(Category::Send | Category::Purchase)) })
}

/// The last few tasks that changed something.
#[derive(Default)]
pub struct Past(Vec<Done>);

impl Past {
    pub fn add(&mut self, ask: &str, mut deeds: Vec<Deed>, at: i64) {
        if !deeds.is_empty() {
            let deeds = deeds.split_off(deeds.len().saturating_sub(MOST_DEEDS));
            self.0.push(Done { ask: ask.into(), deeds, at });
        }
        self.0.drain(..self.0.len().saturating_sub(MOST));
    }

    /// The task that is meant, which then counts as taken back.
    pub fn take(&mut self, kind: Undo, now: i64) -> Option<Done> {
        let ago = now - self.0.last()?.at;
        let meant = match kind {
            Undo::Task => true,
            Undo::That => ago < THAT_MS,
            Undo::Bare => ago < BARE_MS,
        };
        if meant { self.0.pop() } else { None }
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

/// What Claude is asked to do about it.
pub fn ask_back(d: &Done) -> String {
    let of = if d.ask.is_empty() { String::new() } else { format!(" (\"{}\")", short(&d.ask, 200)) };
    let steps: Vec<String> = d.deeds.iter().map(|d| format!("- {}{}", d.text, if d.gone { " [this cannot be taken back, so leave it]" } else { "" })).collect();
    format!(
        "Undo what you did in the last task{of}. These were your steps, the newest last:\n{}\nTake them back, the newest first, until everything is the way it was before: with the undo of the app itself in the same window where that is certain to hit only your own steps, but never in a file manager such as File Explorer or Finder, because its undo also reaches what the user did in other folders. Otherwise by hand, such as switching something back, giving a file its old name, or closing what you opened. Undo nothing that is not in this list, and leave alone what the user has changed since. Say plainly what could not be taken back.",
        steps.join("\n")
    )
}

/// Added to the answer by Glyphs itself, whatever Claude says.
pub fn stays(deeds: &[Deed]) -> String {
    let gone: Vec<String> = deeds.iter().filter(|d| d.gone).map(|d| re!(", to .*$").put(&d.text, "")).collect();
    if gone.is_empty() { String::new() } else { format!(" I cannot take this back: {}.", gone.join("; ")) }
}
