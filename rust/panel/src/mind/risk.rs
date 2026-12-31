//! Decides which actions need the user's yes. Claude is asked to say what an action leads to, but its word can only make
//! this stricter. The checks run on what is really about to happen: which control is under the pointer, which app is in
//! front, what is typed.
use super::{
    bars::is_search_bar,
    js::{len, re},
    keys::Combo,
    ui::Element,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Send,
    Purchase,
    Share,
    Delete,
    System,
    Credentials,
}

impl Category {
    pub fn read(s: &str) -> Option<Category> {
        Some(match s {
            "send" => Category::Send,
            "purchase" => Category::Purchase,
            "share" => Category::Share,
            "delete" => Category::Delete,
            "system" => Category::System,
            "credentials" => Category::Credentials,
            _ => return None,
        })
    }
    fn reason(self) -> &'static str {
        match self {
            Category::Send => "This will send or post something as you.",
            Category::Purchase => "This looks like it spends money.",
            Category::Share => "This may give someone else access.",
            Category::Delete => "This may remove something for good.",
            Category::System => "This changes your system or an app’s permissions.",
            Category::Credentials => "This involves card or sign-in details.",
        }
    }
    /// The most serious one first.
    fn severity(self) -> u8 {
        match self {
            Category::Credentials => 0,
            Category::Purchase => 1,
            Category::Delete => 2,
            Category::Send => 3,
            Category::Share => 4,
            Category::System => 5,
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Act {
    Click { target: Option<Element> },
    Drag { target: Option<Element> },
    Type { text: String, focused: Option<Element> },
    Keys { combos: Vec<Combo>, focused: Option<Element> },
    Open { name: String },
}

#[derive(Clone, Debug, Deserialize)]
pub struct Input {
    /// The program and title of the window that will get it.
    pub app: String,
    pub title: String,
    /// What Claude said it leads to.
    #[serde(default)]
    pub declared: Option<String>,
    /// Everything there is has just been selected.
    #[serde(default)]
    pub selected: bool,
    #[serde(flatten)]
    pub act: Act,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "action", rename_all = "lowercase")]
pub enum Verdict {
    Allow,
    Ask { category: Category, reason: String },
    Refuse { reason: String },
}

const PURCHASE: &str = r"\b(buy|purchase|pay|checkout|check out|order now|place (your |the )?order|(confirm|complete|submit) (the |your )?(order|payment|purchase)|subscribe|donate|place (a )?bid|send money|transfer (money|funds)|upgrade( now| plan)?)\b";
const DELETE: &str = r"\b(delete|erase|empty (the )?(recycle bin|trash|bin)|discard|uninstall|format|wipe|factory reset|permanently|move to (trash|bin|recycle bin)|don.?t save|close account|deactivate)\b";
const SEND: &str = r"\b(send|reply all|post|publish|tweet|submit|comment|place call|start call|call now)\b";
const SHARE: &str = r"\b(share|invite|grant access|make public|anyone with the link|give access|upload)\b";
const SYSTEM: &str = r"\b(install|run anyway|run as administrator|allow|authori[sz]e|grant|turn off|disable|sign out|log ?out|shut ?down|restart|reboot|i agree|accept (all|terms)|agree and)\b";
const MESSAGING_APP: &str = r"^(slack|discord|teams|ms-teams|whatsapp|telegram(?:-desktop)?|signal(?:-desktop)?|evolution|geary|messages|messenger|outlook|olk|mail|thunderbird(?:-bin)?|spark|zoom|skype|wechat|line)(\.exe|\.root\.exe)?$";
const MESSAGING_SITE: &str = r"\b(gmail|inbox|outlook|whatsapp|messenger|slack|discord|telegram|microsoft teams|linkedin|instagram|facebook|reddit|bluesky|direct messages|compose|chatgpt|claude|gemini)\b|\/ X$";
const TERMINAL: &str = r"^(cmd|powershell|pwsh|windowsterminal|wt|conhost|bash|wsl|mintty|alacritty|terminal|iterm2?|warp|kitty|hyper|ghostty|konsole|tilix|guake|yakuake|x?term|urxvt|foot|kgx|ptyxis|terminator|(?:gnome|mate|xfce4|deepin|cosmic)-terminal(?:-server)?|regedit)(\.exe)?$";

/// File managers of all three systems.
pub fn is_files(app: &str) -> bool {
    re!(r"^(explorer(\.exe)?|finder|nautilus|nemo|caja|thunar|dolphin|pcmanfm(-qt)?|io\.elementary\.files)$", "i").is(app)
}

fn is_terminal(name: &str) -> bool {
    re!(TERMINAL, "i").is(name)
}

fn is_shutdown(title: &str) -> bool {
    title.eq_ignore_ascii_case("shut down windows")
}

pub fn is_messaging(app: &str, title: &str) -> bool {
    re!(MESSAGING_APP, "i").is(app) || re!(MESSAGING_SITE, "i").is(title)
}

fn has_card_number(text: &str) -> bool {
    re!(r"\d(?:[ -]?\d){12,18}", "g").all(text).iter().any(|m| {
        let digits = m.all().bytes().rev().filter(u8::is_ascii_digit).map(|b| (b - b'0') as u32);
        let sum: u32 = digits.enumerate().map(|(i, d)| if i % 2 == 0 { d } else if d * 2 > 9 { d * 2 - 9 } else { d * 2 }).sum();
        sum.is_multiple_of(10)
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Selection {
    pub selected: bool,
    pub replaced: bool,
}

/// Follows "select all" through a row of keys: is everything still selected at the end, and did a key replace it on the way?
pub fn follow(combos: &[Combo], mut selected: bool) -> Selection {
    let mut replaced = false;
    for c in combos {
        let (command, key) = (c.has("ctrl") || c.has("meta"), c.key.as_str());
        if command && key == "a" {
            selected = true;
        } else if command && len(key) == 1 && key != "x" && key != "v" {
            // Copying, saving or making it bold leaves the selection as it is.
        } else {
            let writes = command || len(key) == 1 || ["delete", "backspace", "enter", "space", "tab"].contains(&key);
            replaced |= selected && writes && !["home", "end", "left", "right", "up", "down", "pageup", "pagedown"].contains(&key);
            selected = false;
        }
    }
    Selection { selected, replaced }
}

/// Would this wipe a whole text? Replacing what stands in a one-line field, such as a file name, is ordinary.
pub fn wipes(input: &Input) -> bool {
    let line = |f: &Option<Element>| f.as_ref().is_some_and(|f| (f.role == "textbox" || f.role == "combobox") && f.bounds.height <= 60.0);
    match &input.act {
        Act::Type { focused, .. } => !line(focused) && input.selected,
        Act::Keys { combos, focused } => !line(focused) && follow(combos, input.selected).replaced,
        _ => false,
    }
}

fn ask(category: Category) -> Verdict {
    because(category, category.reason())
}

fn because(category: Category, reason: &str) -> Verdict {
    Verdict::Ask { category, reason: reason.into() }
}

/// The most serious one first. Text fields and list rows carry content, not commands: a mail titled "Pay rent" is not a
/// button to pay. Long names are usually content as well, such as a whole card that can be clicked.
fn on_label(target: Option<&Element>) -> Option<Category> {
    let t = target.filter(|t| ["button", "link", "menuitem", "splitbutton", "checkbox", "radio", "tab", "other", "combobox"].contains(&t.role.as_str()) && len(&t.name) <= 60)?;
    if re!(PURCHASE, "i").is(&t.name) {
        Some(Category::Purchase)
    } else if re!(DELETE, "i").is(&t.name) {
        Some(Category::Delete)
    } else if re!(SEND, "i").is(&t.name) {
        Some(Category::Send)
    } else if re!(SHARE, "i").is(&t.name) {
        Some(Category::Share)
    } else {
        re!(SYSTEM, "i").is(&t.name).then_some(Category::System)
    }
}

fn runs(input: &Input) -> Option<Verdict> {
    if is_terminal(&input.app) {
        Some(because(Category::System, "This runs a command on your computer."))
    } else {
        input.title.eq_ignore_ascii_case("run").then(|| because(Category::System, "This runs a program from the Run box."))
    }
}

const WIPED: &str = "Everything here is selected, so this replaces all of it.";

fn on_key(c: &Combo, focused: Option<&Element>, input: &Input) -> Option<Verdict> {
    let (app, title, key) = (input.app.as_str(), input.title.as_str(), c.key.as_str());
    let desktop = || title.is_empty() || title.eq_ignore_ascii_case("program manager");
    if key == "f4" && c.has("alt") && (app.is_empty() || (is_files(app) && desktop())) {
        return Some(Verdict::Refuse { reason: "No window is in front, so there is nothing to close. This would bring up the menu to shut down the computer.".into() });
    }
    if key == "enter" {
        if is_shutdown(title) {
            return Some(because(Category::System, "This can shut down your computer."));
        }
        if let Some(v) = runs(input).or_else(|| on_label(focused).map(ask)) {
            return Some(v);
        }
        // Looking something up on Reddit or in Gmail sends nothing.
        if is_messaging(app, title) && !c.has("shift") && !focused.is_some_and(is_search_bar) {
            return Some(because(Category::Send, "Enter here can send the message."));
        }
    }
    let role = focused.map_or("", |f| f.role.as_str());
    if key == "space" && role != "textbox" && let Some(c) = on_label(focused) {
        return Some(ask(c));
    }
    let deletes = key == "delete" || (key == "backspace" && c.has("meta"));
    (deletes && (is_files(app) || c.has("shift")) && role != "textbox" && role != "document").then(|| ask(Category::Delete))
}

fn seen(input: &Input) -> Verdict {
    let found = match &input.act {
        Act::Click { target } if is_shutdown(&input.title) && target.as_ref().is_some_and(|t| t.name.eq_ignore_ascii_case("ok")) => Some(because(Category::System, "This can shut down your computer.")),
        Act::Click { target } => on_label(target.as_ref()).map(ask),
        Act::Drag { target } => target.as_ref().filter(|t| re!("recycle bin|trash|^bin$", "i").is(&t.name)).map(|_| ask(Category::Delete)),
        Act::Type { text, focused } => {
            if focused.as_ref().is_some_and(|f| f.secret) {
                Some(Verdict::Refuse { reason: "This is a password field. Ask the user to type it themselves, then continue.".into() })
            } else if has_card_number(text) {
                Some(ask(Category::Credentials))
            } else if wipes(input) {
                Some(because(Category::Delete, WIPED))
            } else if text.contains(['\r', '\n']) {
                runs(input).or_else(|| is_messaging(&input.app, &input.title).then(|| because(Category::Send, "A new line here can send the message.")))
            } else {
                None
            }
        }
        Act::Keys { .. } if wipes(input) => Some(because(Category::Delete, WIPED)),
        Act::Keys { combos, focused } => combos.iter().find_map(|c| on_key(c, focused.as_ref(), input)),
        Act::Open { name } => (is_terminal(name) || re!(r"\b(registry editor|command prompt|powershell|terminal)\b", "i").is(name)).then(|| because(Category::System, "This opens a tool that can run commands.")),
    };
    found.unwrap_or(Verdict::Allow)
}

pub fn assess(input: &Input) -> Verdict {
    let seen = seen(input);
    match (&seen, input.declared.as_deref().and_then(Category::read)) {
        (Verdict::Allow, Some(declared)) => ask(declared),
        // Both apply: the more serious one stays, so that a "send" that is really a payment asks as a payment.
        (Verdict::Ask { category, .. }, Some(declared)) if declared.severity() < category.severity() => ask(declared),
        _ => seen,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mind::keys::sequence;

    fn button(name: &str) -> Option<Element> {
        Some(Element { role: "button".into(), name: name.into(), ..Element::default() })
    }
    fn on(app: &str, act: Act) -> Verdict {
        assess(&Input { app: app.into(), title: "Untitled".into(), declared: None, selected: false, act })
    }

    #[test]
    fn what_needs_a_yes() {
        assert_eq!(on("chrome.exe", Act::Click { target: button("Next") }), Verdict::Allow);
        assert_eq!(on("chrome.exe", Act::Click { target: button("Pay now") }), ask(Category::Purchase));
        assert!(matches!(on("cmd.exe", Act::Keys { combos: sequence("enter").unwrap(), focused: None }), Verdict::Ask { category: Category::System, .. }));
        let secret = Element { secret: true, ..Element::default() };
        assert!(matches!(on("chrome.exe", Act::Type { text: "x".into(), focused: Some(secret) }), Verdict::Refuse { .. }));
        assert_eq!(on("notepad.exe", Act::Type { text: "4111 1111 1111 1111".into(), focused: None }), ask(Category::Credentials));
        assert!(matches!(on("notepad.exe", Act::Keys { combos: sequence("ctrl+a, delete").unwrap(), focused: None }), Verdict::Ask { category: Category::Delete, .. }));
        assert!(matches!(on("explorer.exe", Act::Keys { combos: sequence("delete").unwrap(), focused: None }), Verdict::Ask { category: Category::Delete, .. }));
    }

    #[test]
    fn what_is_declared_only_makes_it_stricter() {
        let mut i = Input { app: "chrome.exe".into(), title: String::new(), declared: Some("send".into()), selected: false, act: Act::Click { target: button("Pay") } };
        assert_eq!(assess(&i), ask(Category::Purchase));
        i.act = Act::Click { target: button("Next") };
        assert_eq!(assess(&i), ask(Category::Send));
        i.declared = Some("none".into());
        assert_eq!(assess(&i), Verdict::Allow);
    }
}
