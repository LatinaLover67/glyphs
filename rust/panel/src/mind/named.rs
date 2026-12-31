//! Clicking something by its name, and what Claude is told about the screen in words.
use super::{
    js::{first, len, re},
    ui::{Element, Elements},
    view::{OWN, Sight, is_coarse},
};

const CLICKABLE: [&str; 13] =
    ["button", "link", "menuitem", "tab", "checkbox", "radio", "splitbutton", "headeritem", "combobox", "listitem", "treeitem", "dataitem", "textbox"];

fn words(name: &str) -> String {
    re!(r"[^\p{L}\p{N}]+", "gu").put_all(&name.to_lowercase(), " ").trim().into()
}

fn within(a: &Element, b: &Element) -> bool {
    let (a, b) = (a.bounds, b.bounds);
    a.x >= b.x - 1.0 && a.y >= b.y - 1.0 && a.x + a.width <= b.x + b.width + 1.0 && a.y + a.height <= b.y + b.height + 1.0
}

/// Arrows, dots and capitals around a name make no difference. A name of nothing but signs has to be the same.
pub fn same_name(a: &str, b: &str) -> bool {
    let (p, q) = (words(a), words(b));
    if p.is_empty() && q.is_empty() { a.trim() == b.trim() } else { p == q }
}

/// Every control with this name that can be clicked now. A link inside a button of the same name is one of them, not
/// two.
pub fn called<'a>(elements: &'a Elements, name: &str) -> Vec<&'a (String, Element)> {
    let all: Vec<_> = elements.iter().filter(|(_, e)| e.enabled && !e.secret && CLICKABLE.contains(&e.role.as_str()) && same_name(&e.name, name)).collect();
    let inner = |i: usize| all.iter().enumerate().any(|(k, o)| k != i && within(&all[i].1, &o.1) && (!within(&o.1, &all[i].1) || k < i));
    let apart: Vec<_> = (0..all.len()).filter(|i| !inner(*i)).map(|i| all[i]).collect();
    let exact: Vec<_> = apart.iter().copied().filter(|(_, e)| e.name.trim() == name.trim()).collect();
    if exact.len() == 1 { exact } else { apart }
}

/// Each one once, in their order.
fn once<'a>(all: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let mut out = Vec::new();
    for s in all {
        if !out.contains(&s) {
            out.push(s);
        }
    }
    out
}

/// For Claude, when the name was wrong.
pub fn names_of(elements: &Elements) -> Vec<&str> {
    let good = |e: &&(String, Element)| e.1.enabled && !e.1.secret && CLICKABLE.contains(&e.1.role.as_str()) && !e.1.name.trim().is_empty() && len(&e.1.name) <= 40;
    let mut all = once(elements.iter().filter(good).map(|e| e.1.name.trim()));
    all.truncate(14);
    all
}

/// Claude works from the picture, so this is only what the picture cannot show. `before` pictures were taken on the way.
pub fn describe(o: &Sight, note: &str, before: usize) -> String {
    // Small print is easily misread in a picture that had to be shrunk.
    let coarse = is_coarse(o.view, o.image);
    let mut names = once(o.elements.iter().filter(|(_, e)| coarse && e.enabled && !e.name.is_empty() && len(&e.name) <= 40).map(|(_, e)| e.name.as_str()));
    names.truncate(60);
    let hidden: Vec<&str> = o.hidden.iter().map(String::as_str).filter(|h| *h != OWN).collect();
    let mut out = Vec::new();
    if before > 0 {
        let first = if before == 1 { "picture was".into() } else { format!("{before} pictures were") };
        out.push(format!("The first {first} taken on the way, one at each look, in that order. The last one is the screen as it is now, and only that one counts for x and y."));
    }
    // Only this one: a list of all windows made it wander.
    match &o.front {
        Some(w) if !w.title.is_empty() => out.push(format!("The window in front is \"{}\".", first(&w.title, 80))),
        Some(_) => {}
        None => out.push("No window is in front.".into()),
    }
    if !names.is_empty() {
        out.push(format!("Names of the controls in the front window: {}.", names.join(", ")));
    }
    if !note.is_empty() {
        out.push(note.into());
    }
    if !hidden.is_empty() {
        out.push(format!("Blacked out because the user marked it private: {}.", hidden.join(", ")));
    }
    if hidden.len() < o.hidden.len() {
        out.push("The black box without anything in it is your own panel. If what you need may be behind it, call look: that image comes without it.".into());
    }
    if o.front.as_ref().is_some_and(|w| w.protected) {
        out.push("The front window runs as administrator and does not accept input from you. End the task and tell the user.".into());
    }
    out.join("\n")
}
