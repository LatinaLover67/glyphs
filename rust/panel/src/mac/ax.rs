//! What stands on the controls of other apps, as the Mac tells it to screen readers. It needs the permission for
//! Accessibility, which the app asks for in the usual way of the system.
use super::cf::{self, *};
use crate::{
    mind::{
        calls::Point,
        js::re,
        ui::{Element, Rect, Window},
    },
    wire::{Ask, answer, asked, tell},
};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    ptr::null,
    time::{Duration, Instant},
};

const ROLES: [(&str, &str); 20] = [
    ("AXButton", "button"), ("AXCheckBox", "checkbox"), ("AXComboBox", "combobox"), ("AXPopUpButton", "combobox"), ("AXTextField", "textbox"),
    ("AXTextArea", "textbox"), ("AXSearchField", "textbox"), ("AXLink", "link"), ("AXMenuItem", "menuitem"), ("AXMenuBarItem", "menuitem"),
    ("AXMenuButton", "button"), ("AXRadioButton", "radio"), ("AXSlider", "slider"), ("AXIncrementor", "spinner"), ("AXTab", "tab"),
    ("AXCell", "dataitem"), ("AXRow", "listitem"), ("AXDisclosureTriangle", "button"), ("AXWebArea", "document"), ("AXStaticText", "other"),
];
/// The name of these is often only written on them.
fn labelled(role: &str) -> bool {
    matches!(role, "button" | "listitem" | "treeitem" | "dataitem" | "link" | "tab" | "menuitem")
}

/// Asked for in one message, because each one is a way to the app and back.
const ASKED: [&str; 14] = [
    "AXRole", "AXSubrole", "AXTitle", "AXDescription", "AXPlaceholderValue", "AXValue", "AXEnabled", "AXFocused", "AXPosition", "AXSize", "AXSelected", "AXExpanded", "AXVisibleChildren", "AXChildren",
];
// Where each of them is in the answer.
const ROLE: usize = 0;
const SUBROLE: usize = 1;
const TITLE: usize = 2;
const DESCRIPTION: usize = 3;
const PLACEHOLDER: usize = 4;
const VALUE: usize = 5;
const ENABLED: usize = 6;
const FOCUSED: usize = 7;
const POSITION: usize = 8;
const SIZE: usize = 9;
const SELECTED: usize = 10;
const EXPANDED: usize = 11;
const VISIBLE: usize = 12;
const CHILDREN: usize = 13;

/// How long an app may take for one answer, and all of them together.
const PATIENCE: f32 = 0.25;
const ENOUGH: Duration = Duration::from_millis(700);

fn attribute(of: Ref, name: &str) -> Option<Own> {
    let mut to: Ref = null();
    // SAFETY: what it gives is ours. After an error nothing is there.
    let e = unsafe { AXUIElementCopyAttributeValue(of, words(name).of(), &mut to) };
    if e != 0 && tracing() && name != "AXParent" {
        eprintln!("controls: {name} gives {e}");
    }
    Own::new(to).filter(|_| e == 0)
}
fn tracing() -> bool {
    std::env::var_os("GLYPHS_TRACE").is_some()
}

fn line(r: Ref) -> String {
    cf::text(r).split_whitespace().collect::<Vec<_>>().join(" ").chars().take(120).collect()
}
fn or(a: String, b: impl FnOnce() -> String) -> String {
    if a.is_empty() { b() } else { a }
}

/// Everything about a control. What it does not have is of another kind, and reads as nothing.
struct About {
    all: Vec<Ref>,
    _own: Own,
}
impl About {
    fn at(&self, i: usize) -> Ref {
        self.all.get(i).copied().unwrap_or(null())
    }
    fn on(&self, i: usize) -> bool {
        cf::yes(self.at(i)) == Some(true)
    }
    fn element(&self) -> Element {
        let ([x, y], [width, height]) = (cf::pair(self.at(POSITION), 1), cf::pair(self.at(SIZE), 2));
        let sub = cf::text(self.at(SUBROLE));
        let secret = sub == "AXSecureTextField";
        let role = match sub.as_str() {
            "AXOutlineRow" => "treeitem",
            "AXTabButton" => "tab",
            _ => {
                let role = cf::text(self.at(ROLE));
                ROLES.iter().find(|r| r.0 == role).map_or("other", |r| r.1)
            }
        };
        Element {
            role: role.into(),
            name: or(line(self.at(TITLE)), || or(line(self.at(DESCRIPTION)), || line(self.at(PLACEHOLDER)))),
            value: if secret { None } else { Some(line(self.at(VALUE))).filter(|v| !v.is_empty()) },
            bounds: Rect { x, y, width, height },
            // A large text field does not say whether it can be used, and it can.
            enabled: cf::yes(self.at(ENABLED)) != Some(false),
            focused: self.on(FOCUSED),
            secret,
            ..Element::default()
        }
    }
    /// On, chosen and open, the way the reader for Windows tells it.
    fn state(&self, role: &str) -> String {
        let on = matches!(role, "checkbox" | "radio" | "tab").then(|| cf::number(self.at(VALUE)).unwrap_or(self.on(VALUE) as u8 as f64).to_string());
        format!("{},{},{}", on.unwrap_or_default(), self.on(SELECTED) as u8, self.on(EXPANDED) as u8)
    }
    fn children(&self) -> Vec<Ref> {
        let seen = cf::all(self.at(VISIBLE));
        if seen.is_empty() { cf::all(self.at(CHILDREN)) } else { seen }
    }
    /// What it says when it is nothing but text.
    fn text(&self) -> String {
        if cf::text(self.at(ROLE)) == "AXStaticText" { or(line(self.at(VALUE)), || line(self.at(TITLE))) } else { String::new() }
    }
}

#[derive(Default)]
struct Found {
    all: Vec<Element>,
    limit: usize,
    until: Option<Instant>,
}

struct Reader {
    names: Own,
    woken: HashSet<i32>,
}
impl Reader {
    fn new() -> Reader {
        let names: Vec<Own> = ASKED.iter().map(|n| words(n)).collect();
        Reader { names: cf::list(&names.iter().map(Own::of).collect::<Vec<_>>()), woken: HashSet::new() }
    }

    fn about(&self, of: Ref) -> Option<About> {
        let mut to: Ref = null();
        // SAFETY: what it gives is ours, and what is in it lives as long as that.
        let ok = unsafe { AXUIElementCopyMultipleAttributeValues(of, self.names.of(), 0, &mut to) } == 0;
        let own = Own::new(to).filter(|_| ok)?;
        Some(About { all: cf::all(own.of()), _own: own })
    }

    /// The first thing written on a control, a few levels down.
    fn written(&self, a: &About, deep: u32) -> String {
        for child in a.children().into_iter().take(8) {
            let Some(c) = self.about(child) else { continue };
            let found = or(c.text(), || if deep < 3 { self.written(&c, deep + 1) } else { String::new() });
            if !found.is_empty() {
                return found;
            }
        }
        String::new()
    }

    fn one(&self, of: Ref) -> Option<Element> {
        let a = self.about(of)?;
        let mut e = a.element();
        if e.name.is_empty() && labelled(&e.role) {
            e.name = self.written(&a, 0);
        }
        e.state = Some(a.state(&e.role));
        Some(e)
    }
    /// With its name, its state, and what it belongs to.
    fn whole(&self, of: Ref) -> Option<Element> {
        let mut e = self.one(of)?;
        if e.role == "other" {
            let mut at = attribute(of, "AXParent");
            for _ in 0..8 {
                let Some(up) = at else { break };
                match self.one(up.of()) {
                    Some(p) if p.role == "document" => break,
                    Some(p) if p.role != "other" => {
                        e.within = Some(Box::new(p));
                        break;
                    }
                    _ => at = attribute(up.of(), "AXParent"),
                }
            }
        }
        Some(e)
    }

    /// Browsers, and apps made from one, only tell what is on their pages once somebody has said that they need it.
    fn wake(&mut self, app: Ref, pid: i32) {
        if !self.woken.insert(pid) {
            return;
        }
        // SAFETY: both only set a switch in the app.
        let set = |name: &str| unsafe { AXUIElementSetAttributeValue(app, words(name).of(), cf::on()) } == 0;
        if !set("AXManualAccessibility") && re!(r"chrome|chromium|microsoft edge|brave|opera|vivaldi|\/arc\.app", "i").is(&cf::path_of(pid)) {
            set("AXEnhancedUserInterface");
        }
    }

    /// It says the first text that it comes across.
    fn walk(&self, of: Ref, deep: u32, to: &mut Found) -> String {
        if to.all.len() >= to.limit || deep > 40 || to.until.is_none_or(|u| Instant::now() > u) {
            return String::new();
        }
        let Some(a) = self.about(of) else { return String::new() };
        let e = a.element();
        let ours = (e.role != "other" && e.bounds.width > 2.0 && e.bounds.height > 2.0).then_some(to.all.len());
        let nameless = e.name.is_empty() && labelled(&e.role);
        if ours.is_some() {
            to.all.push(e);
        }
        let mut text = a.text();
        for child in a.children() {
            let t = self.walk(child, deep + 1, to);
            if text.is_empty() {
                text = t;
            }
        }
        if let Some(i) = ours.filter(|_| nameless) {
            to.all[i].name.clone_from(&text);
        }
        text
    }

    fn read(&mut self, w: &Window, limit: usize) -> Vec<Element> {
        // SAFETY: it is ours, whatever that program is.
        let Some(app) = Own::new(unsafe { AXUIElementCreateApplication(w.pid as i32) }) else { return Vec::new() };
        // SAFETY: a plain setting.
        unsafe { AXUIElementSetMessagingTimeout(app.of(), PATIENCE) };
        self.wake(app.of(), w.pid as i32);
        let mut to = Found { limit, until: Some(Instant::now() + ENOUGH), ..Found::default() };
        let root = attribute(app.of(), "AXFocusedWindow").or_else(|| attribute(app.of(), "AXMainWindow"));
        // One that has no window in use still says which it has, the front one first.
        let root = root.or_else(|| cf::all(attribute(app.of(), "AXWindows")?.of()).first().and_then(|w| Own::shared(*w)));
        if let Some(root) = &root {
            self.walk(root.of(), 0, &mut to);
        }
        if tracing() {
            // SAFETY: a plain question.
            eprintln!("controls: process {}, allowed: {}, a window: {}, {} controls", w.pid, unsafe { AXIsProcessTrusted() } != 0, root.is_some(), to.all.len());
        }
        let told = |e: &Element| !e.name.is_empty() || e.value.is_some() || matches!(e.role.as_str(), "textbox" | "document");
        to.all.into_iter().filter(told).collect()
    }

    /// The program of that window, or the whole computer, which only answers to programs with windows of their own.
    fn whose(w: Option<&Window>) -> Option<Own> {
        // SAFETY: it is ours, and gets a plain setting.
        unsafe {
            let all = Own::new(w.map_or_else(|| AXUIElementCreateSystemWide(), |w| AXUIElementCreateApplication(w.pid as i32)))?;
            AXUIElementSetMessagingTimeout(all.of(), PATIENCE);
            Some(all)
        }
    }
    fn focused(&self, w: Option<&Window>) -> Option<Element> {
        let all = Self::whose(w)?;
        let one = attribute(all.of(), "AXFocusedUIElement").or_else(|| attribute(attribute(all.of(), "AXFocusedApplication")?.of(), "AXFocusedUIElement"))?;
        self.whole(one.of())
    }
    fn at(&self, p: Point, w: Option<&Window>) -> Option<Element> {
        let all = Self::whose(w)?;
        let mut to: Ref = null();
        // SAFETY: what it gives is ours.
        let e = unsafe { AXUIElementCopyElementAtPosition(all.of(), p.x as f32, p.y as f32, &mut to) };
        if e != 0 && tracing() {
            eprintln!("controls: the place gives {e}");
        }
        let ok = e == 0;
        self.whole(Own::new(to).filter(|_| ok)?.of())
    }
}

fn does(r: &mut Reader, a: &Ask) -> Result<Value, String> {
    let w = a.as_a::<Window>("window").ok();
    match a.t.as_str() {
        "read" => Ok(json!({ "elements": r.read(&w.unwrap_or_default(), a.number("limit") as usize) })),
        "at" => Ok(json!(r.at(Point { x: a.number("x"), y: a.number("y") }, w.as_ref()))),
        "focused" => Ok(json!(r.focused(w.as_ref()))),
        t => Err(format!("There is no {t}.")),
    }
}

/// A program of its own, because an app that hangs would hang whoever asks it.
pub fn run() {
    let mut r = Reader::new();
    tell(&json!({ "t": "ready" }));
    asked(|a| {
        answer(a.id, does(&mut r, &a));
        true
    });
}
