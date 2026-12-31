//! What worked once is done again without thinking. A routine holds the steps of a request, each with what it was done
//! to: a control with a name, in a certain app. Before each step the same thing has to be there in the same state. When
//! it is not, Claude goes on from that point, so a routine is never more than a head start.
use super::{
    calls::{Button, Call, Keys},
    clock,
    js::{first, len, re, squeeze},
    lessons::{core, words},
    pattern::{bare, vary},
    places::read_address,
    ui::{Element, Elements, Window},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// A control as it can be found again.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Spot {
    pub role: String,
    pub name: String,
    /// Switched on, chosen, open. The same click on a switch does the opposite when that differs.
    pub state: String,
    /// A fingerprint of what stood in it, when several have the same name, such as the name fields of files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holds: Option<String>,
    /// What stood in it, when the request named it: "report", and its ending.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ext: Option<String>,
    /// Another name than last time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub says: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "lowercase")]
pub enum Doing {
    Open { name: String },
    Click { app: String, on: Spot, button: Button, count: f64, modifiers: Vec<String> },
    Type { app: String, text: String, submit: bool, into: String },
    Keys { app: String, keys: Vec<String>, into: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    #[serde(flatten)]
    pub does: Doing,
    pub why: String,
    /// Came in the same answer as the step before it, without a look in between.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub along: bool,
}

/// How the last thing it touched looked before and after, as fingerprints: what it was is nobody's business.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Proof {
    pub before: String,
    pub after: String,
    /// The window alone, when what was typed last stood in the control afterwards.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Routine {
    /// The request, without its politeness.
    pub ask: String,
    pub steps: Vec<Step>,
    /// Nothing is left to do after these steps.
    pub whole: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proof: Option<Proof>,
    /// The rules the user had taught for it, as a fingerprint. With others it is a different task.
    pub rules: String,
    pub used: u32,
    pub at: i64,
    /// It went wrong with other names, so it is good for its own ones only.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stiff: bool,
    /// With other names than it was learnt with. Never kept like this.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub varied: bool,
}

const MOST: usize = 200;
const MOST_STEPS: usize = 40;

/// What these mean changes from one time to the next.
const VAGUE: &str = "^(?:it|this|that|these|those|them|they|there|again|another|other|others|different|same|more|else|back|previous|next|last|latest|newest|new|recent|recently|first|second|third|one|ones|today|tonight|tomorrow|yesterday|current|currently|unread|random|undo|redo|instead|also|too|he|she|him|her)$";
/// A request that is over once it is done. Everything else wants to know something, and that takes a look.
const DOES: &str = r"^(?:open|start|launch|turn|switch|set|change|close|play|pause|mute|unmute|enable|disable|go|put|make|create|add|type|write|click|press|select|maximi[sz]e|minimi[sz]e|save|rename|move|zoom|sort|connect|disconnect|activate|deactivate|stop)\b";
const ASKS: &str = r"\b(?:what|whats|which|who|when|where|why|how|whether|if|tell|say|check|find|read|look|explain|list|count|many|much)\b";
const FAILED: &str = r"\b(?:could ?n[o’']?t|cannot|can[’']?t|unable|did ?n[o’']?t|was ?n[o’']?t|is ?n[o’']?t|no longer|not (?:able|possible|there|found|work)|sorry|failed|unfortunately)\b";
/// It went the wrong way and came back. That is not worth repeating.
const BACK: &str = r"^(?:escape|esc|ctrl\+z|alt\+left|meta\+z)$";
/// Nothing like this is ever written down.
const SECRET: &str = r"\b(?:pass ?words?|pass ?codes?|pass ?phrases?|pins?|cvv|cvc|ssn|social security|cards?|iban|account number|tokens?|secrets?|api keys?|codes?)\b|\d(?: ?\d){7,}";

/// Their names are content, such as a mail or a file, so they only count when the request names them.
fn is_content(role: &str) -> bool {
    ["link", "listitem", "treeitem", "dataitem", "document"].contains(&role)
}

/// Numbers in a name are often a count or a time.
fn plain(name: &str) -> String {
    squeeze(&re!(r"\d+", "g").put_all(&name.to_lowercase(), "#"))
}

fn app_of(w: Option<&Window>) -> String {
    w.map_or(String::new(), |w| w.app.to_lowercase())
}

/// What has the keyboard. The name of a text is what it is about, and may be another one next time.
fn field(e: Option<&Element>) -> String {
    e.map_or(String::new(), |e| format!("{}|{}", e.role, if is_content(&e.role) || e.role == "textbox" { String::new() } else { plain(&e.name) }))
}

fn print(s: &str) -> String {
    Sha256::digest(s.as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect()
}

fn looks(e: Option<&Element>) -> String {
    e.map_or(String::new(), |e| [&e.role, &plain(&e.name), e.state.as_deref().unwrap_or(""), e.value.as_deref().unwrap_or("")].join("|"))
}

fn named(text: &str, ask: &str) -> bool {
    let (said, all) = (words(ask), words(&re!(r"\.[a-z]\w{1,3}$", "i").put(text.trim(), "")));
    !all.is_empty() && all.iter().all(|w| said.contains(w))
}

/// The name a request is remembered by, or None when it can mean something else tomorrow.
pub fn ask_of(text: &str) -> Option<String> {
    let ask = core(text);
    let all = words(&ask);
    ((2..=30).contains(&all.len()) && !all.iter().any(|w| re!(VAGUE).is(w)) && !re!(SECRET).is(&ask)).then_some(ask)
}

pub fn rules_of(taught: &[String]) -> String {
    if taught.is_empty() {
        return String::new();
    }
    let mut all: Vec<&String> = taught.iter().collect();
    all.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    print(&all.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n"))
}

/// What a click really hits: a word on a button is the button. None when it has no name to find it by.
pub fn hit(e: Option<&Element>) -> Option<&Element> {
    let c = if e?.role == "other" { e?.within.as_deref()? } else { e? };
    (!c.name.is_empty()).then_some(c)
}

/// Whether this is the control of the step, in the same state as then.
pub fn fits(step: &Step, e: Option<&Element>) -> bool {
    match &step.does {
        Doing::Click { on, .. } => e.is_some_and(|e| meant(on, e) && e.state.as_deref().unwrap_or("") == on.state),
        _ => true,
    }
}

/// The control by its role and name, and by what stands in it where the request says that.
fn meant(on: &Spot, e: &Element) -> bool {
    let name = match &on.says {
        Some(says) => words(&e.name).join(" ") == *says,
        None => plain(&e.name) == on.name,
    };
    e.role == on.role
        && name
        && on.about.as_ref().is_none_or(|about| {
            let is = bare(e.value.as_deref().unwrap_or(""));
            is.said == *about && is.ext == on.ext.as_deref().unwrap_or("")
        })
}

/// Looked up with the bar of the browser, or with the address of the results. Websites have a search bar of their own.
fn past_the_site(r: &Routine) -> bool {
    r.steps.windows(2).any(|s| match (&s[0].does, &s[1].does) {
        (Doing::Keys { keys, .. }, Doing::Type { text, .. }) => {
            re!(r"^(?:(?:ctrl|meta)\+[lk]|alt\+d|ctrl\+e|f6)$", "i").is(keys.last().map_or("", String::as_str)) && !read_address(text).is_some_and(|a| a.is_harmless())
        }
        _ => false,
    })
}

/// Whether these words stand in the control or are its name.
fn shows(e: Option<&Element>, text: &str) -> bool {
    let said = bare(text).said;
    !said.is_empty() && e.is_some_and(|e| [e.value.as_deref().unwrap_or(""), &e.name].iter().any(|v| bare(v).said == said))
}

pub fn typed_last(steps: &[Step]) -> &str {
    steps.iter().rev().find_map(|s| if let Doing::Type { text, .. } = &s.does { Some(text.as_str()) } else { None }).unwrap_or("")
}

/// What a step was done to.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Touched {
    pub front: Option<Window>,
    pub control: Option<Element>,
    /// How many of this role and name there are in the window.
    pub among: Option<usize>,
    /// Fingerprint of the window before it.
    pub scene: Option<String>,
}

/// How everything looks, how the window alone looks, and the control it is about.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Scene {
    pub scene: String,
    pub shape: String,
    pub control: Option<Element>,
}

/// Writes down what is done during a task, as far as it can be done again.
pub struct Trace {
    pub ask: String,
    pub rules: String,
    pub steps: Vec<Step>,
    whole: bool,
    spoiled: bool,
    before: String,
    scene: String,
    after: String,
    shape: String,
}

impl Trace {
    pub fn new(ask: &str, taught: &[String]) -> Trace {
        let none = String::new;
        Trace { ask: ask.into(), rules: rules_of(taught), steps: Vec::new(), whole: true, spoiled: false, before: none(), scene: none(), after: none(), shape: none() }
    }

    /// From here on it takes Claude.
    pub fn cut(&mut self) {
        self.whole = false;
    }

    pub fn add(&mut self, call: &Call, t: Option<&Touched>, along: bool) {
        if let Call::PressKeys { keys, .. } = call {
            self.spoiled |= keys.all().iter().any(|k| re!(BACK, "i").is(k.trim()));
        }
        if matches!(call, Call::Wait { .. } | Call::Look { .. } | Call::SetPlan { .. }) || !self.whole {
            return;
        }
        let acts = matches!(call, Call::Click { .. } | Call::TypeText { .. } | Call::PressKeys { .. } | Call::OpenApp { .. });
        let Some(t) = t else {
            // It turned out not to be needed.
            if !acts {
                self.cut();
            }
            return;
        };
        match self.read(call, t).filter(|_| self.steps.len() < MOST_STEPS) {
            None => self.cut(),
            Some(does) => {
                self.steps.push(Step { does, why: call.why().into(), along });
                self.before = looks(t.control.as_ref());
                self.scene = t.scene.clone().unwrap_or_default();
                self.after.clear();
            }
        }
    }

    fn read(&self, call: &Call, t: &Touched) -> Option<Doing> {
        if call.effect() != "none" {
            return None;
        }
        let app = app_of(t.front.as_ref());
        if let Call::OpenApp { name, .. } = call {
            return Some(Doing::Open { name: name.clone() });
        }
        if app.is_empty() {
            return None;
        }
        let into = field(t.control.as_ref());
        match call {
            Call::Click { button, count, modifiers, .. } => {
                let c = t.control.as_ref().filter(|c| !c.name.is_empty() && c.role != "other" && len(&c.name) <= 60)?;
                if is_content(&c.role) && !named(&c.name, &self.ask) {
                    return None;
                }
                let value = c.value.as_deref().filter(|v| !v.is_empty());
                let many = t.among.unwrap_or(1) > 1;
                // One of several, with nothing to tell it by: next time it could be another file or row.
                if many && value.is_none() {
                    return None;
                }
                let about = value.filter(|v| named(v, &self.ask)).map(bare);
                let on = Spot {
                    role: c.role.clone(),
                    name: plain(&c.name),
                    state: c.state.clone().unwrap_or_default(),
                    holds: value.filter(|_| many).map(print),
                    ext: about.as_ref().map(|b| b.ext.clone()),
                    about: about.map(|b| b.said),
                    says: None,
                };
                Some(Doing::Click { app, on, button: *button, count: *count, modifiers: modifiers.clone() })
            }
            // Only the user's own words. What Claude made up is made up anew, and is kept nowhere.
            Call::TypeText { text, submit, .. } => named(text, &self.ask).then(|| Doing::Type { app, text: text.clone(), submit: *submit, into }),
            Call::PressKeys { keys, .. } => Some(Doing::Keys { app, keys: keys.all(), into }),
            _ => None,
        }
    }

    /// How things look once the screen has settled.
    pub fn settled(&mut self, now: &Scene) {
        if self.whole {
            self.after = now.scene.clone();
            self.shape = if shows(now.control.as_ref(), typed_last(&self.steps)) { now.shape.clone() } else { String::new() };
        }
    }

    /// What is worth keeping, once the task has ended with these words.
    pub fn result(&self, said: &str, now: i64) -> Option<Routine> {
        if self.spoiled || self.steps.is_empty() || re!(FAILED, "i").is(said) {
            return None;
        }
        // Without a difference there is nothing to know it by.
        let known = self.whole && !self.before.is_empty() && !self.after.is_empty() && !self.scene.is_empty() && self.scene != self.after;
        let proof = known.then(|| Proof { before: print(&self.before), after: self.after.clone(), shape: Some(self.shape.clone()).filter(|s| !s.is_empty()) });
        Some(Routine { ask: self.ask.clone(), steps: self.steps.clone(), whole: self.whole, proof, rules: self.rules.clone(), used: 1, at: now, stiff: false, varied: false })
    }
}

/// Which window it is, what can be done in it, and how the control that was touched looks.
fn scene_of(front: Option<&Window>, elements: &Elements, control: Option<&Element>) -> String {
    let mut all = vec![app_of(front), plain(front.map_or("", |f| &f.title)), looks(control)];
    all.extend(elements.iter().filter(|(_, e)| !is_content(&e.role)).take(60).map(|(_, e)| format!("{} {}", e.role, plain(&e.name))));
    print(&all.join("|"))
}

pub fn scene_at(front: Option<&Window>, elements: &Elements, control: Option<&Element>) -> Scene {
    let empty = control.map(|c| Element { name: String::new(), value: Some(String::new()), state: Some(String::new()), ..c.clone() });
    Scene { scene: scene_of(front, elements, control), shape: scene_of(front, elements, empty.as_ref()), control: control.cloned() }
}

/// How many controls look like this one by role and name.
pub fn count(elements: &Elements, e: Option<&Element>) -> usize {
    e.map_or(0, |e| elements.iter().filter(|(_, x)| x.role == e.role && plain(&x.name) == plain(&e.name)).count())
}

pub fn look_of(e: Option<&Element>) -> String {
    print(&looks(e))
}

/// Whether it may say "done" without another look, if everything also looks the way it did then.
pub fn speaks_for_itself(r: &Routine) -> bool {
    r.whole && r.proof.as_ref().is_some_and(|p| !r.varied || p.shape.is_some()) && re!(DOES).is(&r.ask) && !re!(ASKS).is(&r.ask)
}

/// Whether everything looks the way it did when it had worked. With other names, the window has to look the same and the
/// new name has to stand there.
pub fn looked_right(r: &Routine, now: &Scene) -> bool {
    r.proof.as_ref().is_some_and(|p| if r.varied { p.shape.as_deref() == Some(&now.shape) && shows(now.control.as_ref(), typed_last(&r.steps)) } else { now.scene == p.after })
}

/// The same step on the screen as it is now, in the words of the tools. None as long as something is missing.
pub fn find_again(step: &Step, front: Option<&Window>, elements: &Elements, focused: Option<&Element>) -> Option<(&'static str, Value)> {
    let why = &step.why;
    let here = |app: &str| front.is_some() && app_of(front) == app;
    match &step.does {
        Doing::Open { name } => Some(("open_app", json!({"name": name, "why": why}))),
        Doing::Type { app, text, submit, into } => (here(app) && field(focused) == *into).then(|| ("type_text", json!({"text": text, "submit": submit, "why": why}))),
        Doing::Keys { app, keys, into } => (here(app) && field(focused) == *into).then(|| ("press_keys", json!({"keys": keys, "why": why}))),
        Doing::Click { app, on, button, count, modifiers } => {
            if !here(app) {
                return None;
            }
            let held = |e: &Element| on.about.is_some() || on.holds.as_ref().is_none_or(|h| print(e.value.as_deref().unwrap_or("")) == *h);
            let same: Vec<&str> = elements.iter().filter(|(_, e)| e.enabled && meant(on, e) && held(e)).map(|(id, _)| id.as_str()).collect();
            // Of several, nobody knows which one was meant.
            let [id] = same.as_slice() else { return None };
            Some(("click", json!({"element": id, "button": button, "count": count, "modifiers": modifiers, "why": why})))
        }
    }
}

/// All routines, the ones used last at the end. Whoever holds it writes them down when `changed` is set.
#[derive(Default)]
pub struct Routines {
    pub all: Vec<Routine>,
    pub changed: bool,
}

impl Routines {
    pub fn new(all: Vec<Routine>) -> Routines {
        Routines { all: all.into_iter().filter(|r| !past_the_site(r)).collect(), changed: false }
    }

    /// `text` is the request in the user's own words.
    pub fn find(&self, ask: &str, rules: &str, text: &str) -> Option<Routine> {
        let mine = || self.all.iter().filter(|o| o.rules == rules && !o.steps.is_empty());
        if let Some(exact) = mine().find(|o| o.ask == ask) {
            return Some(exact.clone());
        }
        let near: Vec<Routine> = mine().rev().filter_map(|r| vary(r, text)).filter(|r| !(r.varied && r.stiff)).collect();
        near.iter().find(|r| !r.varied).or(near.first()).cloned()
    }

    pub fn keep(&mut self, r: Routine) {
        let used = self.all.iter().find(|o| o.ask == r.ask).map_or(0, |o| o.used);
        self.all.retain(|o| o.ask != r.ask);
        self.all.push(Routine { used: used + 1, ..r });
        self.all.drain(..self.all.len().saturating_sub(MOST));
        self.changed = true;
    }

    /// It worked once more.
    pub fn worked(&mut self, ask: &str) {
        if let Some(i) = self.all.iter().position(|o| o.ask == ask) {
            let r = self.all.remove(i);
            self.all.push(Routine { used: r.used + 1, at: clock::now(), ..r });
            self.changed = true;
        }
    }

    /// Only for its own names from now on.
    pub fn stiffen(&mut self, ask: &str) {
        for r in self.all.iter_mut().filter(|r| r.ask == ask) {
            r.stiff = true;
            self.changed = true;
        }
    }

    pub fn drop(&mut self, ask: &str) {
        let before = self.all.len();
        self.all.retain(|r| r.ask != ask);
        self.changed |= self.all.len() != before;
    }

    pub fn clear(&mut self) {
        self.all.clear();
        self.changed = true;
    }
}

/// Some words, shortened for a line.
pub fn short(s: &str, n: usize) -> String {
    let t = squeeze(s);
    if len(&t) > n { format!("{}…", first(&t, n)) } else { t }
}

impl Keys {
    pub fn said(&self) -> String {
        self.all().join(", ")
    }
}
