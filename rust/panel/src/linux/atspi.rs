//! Controls on Linux, through AT-SPI, which every toolkit speaks for the sake of screen readers. Each question is a message
//! to the app, so many are sent at a time, and the answers are taken in as they come.
use super::{
    bus::{Bus, DBUS, Later, PROPERTIES, V, boxed, tracing, within},
    x::{X, wayland},
};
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
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const REGISTRY: &str = "org.a11y.atspi.Registry";
const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
const COMPONENT: &str = "org.a11y.atspi.Component";
const MAX_CHILDREN: usize = 250;
const DEEP: u32 = 45;

/// Something in an app: whom to ask, and what for.
pub type At = (String, String);
/// What all apps are children of.
pub const ROOT: (&str, &str) = (REGISTRY, "/org/a11y/atspi/accessible/root");

// Numbers from atspi-constants.h.
pub const ACTIVE: u64 = 1 << 1;
const CHECKED: u64 = 1 << 4;
const EDITABLE: u64 = 1 << 7;
const ENABLED: u64 = 1 << 8;
const EXPANDED: u64 = 1 << 10;
const FOCUSED: u64 = 1 << 12;
const PRESSED: u64 = 1 << 20;
const SELECTED: u64 = 1 << 23;
const SENSITIVE: u64 = 1 << 24;
pub const SHOWING: u64 = 1 << 25;
const SECRET: u32 = 40;
const TEXT: u32 = 61;
const TERMINAL: u32 = 60;
const FRAME: u32 = 23;

fn role(n: u32) -> Option<&'static str> {
    Some(match n {
        7 => "checkbox",
        8 | 33 | 35 | 45 => "menuitem",
        11 | 76 => "combobox",
        32 => "listitem",
        37 => "tab",
        40 | 61 | 77 | 79 => "textbox",
        43 | 62 | 129 => "button",
        44 => "radio",
        51 => "slider",
        52 => "spinner",
        56 => "dataitem",
        57 => "headeritem",
        82 | 95 => "document",
        88 => "link",
        91 => "treeitem",
        _ => return None,
    })
}

/// The line that apps speak on about what is in them.
pub fn bus() -> Option<Arc<Bus>> {
    static ONE: Mutex<(Option<Arc<Bus>>, Option<Instant>)> = Mutex::new((None, None));
    let mut one = ONE.lock().unwrap();
    if one.0.is_some() || one.1.is_some_and(|t| t.elapsed() < Duration::from_secs(5)) {
        return one.0.clone();
    }
    one.1 = Some(Instant::now());
    let session = Bus::shared()?;
    let address = session.ask("org.a11y.Bus", "/org/a11y/bus", "org.a11y.Bus", "GetAddress", &[], 3000)?.first()?.text().to_owned();
    let b = Bus::at(&address);
    if tracing() {
        eprintln!("controls: {address} {}", b.is_some());
    }
    // Browsers and many other apps only answer once somebody has said that they need it.
    session.call("org.a11y.Bus", "/org/a11y/bus", PROPERTIES, "Set", &["org.a11y.Status".into(), "IsEnabled".into(), boxed(true)]).wait(within(300));
    one.0 = b;
    one.0.clone()
}

fn property(b: &Bus, at: &At, of: &str, name: &str) -> Later {
    b.call(&at.0, &at.1, PROPERTIES, "Get", &[of.into(), name.into()])
}
fn first(l: Later, until: Instant) -> Option<V> {
    l.wait(until).and_then(|v| v.into_iter().next())
}

pub fn children_later(b: &Bus, at: &At) -> Later {
    b.call(&at.0, &at.1, ACCESSIBLE, "GetChildren", &[])
}
pub fn children_of(l: Later, until: Instant) -> Vec<At> {
    let v = first(l, until);
    v.iter().flat_map(|v| v.list()).map(|r| (r.at(0).text().to_owned(), r.at(1).text().to_owned())).filter(|r| !r.0.is_empty() && !r.1.ends_with("/null")).collect()
}
pub fn children(b: &Bus, at: (&str, &str)) -> Vec<At> {
    children_of(children_later(b, &(at.0.into(), at.1.into())), within(800))
}
pub fn name_later(b: &Bus, at: &At) -> Later {
    property(b, at, ACCESSIBLE, "Name")
}
pub fn name_of(l: Later, until: Instant) -> String {
    first(l, until).map(|v| v.text().to_owned()).unwrap_or_default()
}
pub fn states_later(b: &Bus, at: &At) -> Later {
    b.call(&at.0, &at.1, ACCESSIBLE, "GetState", &[])
}
pub fn states_of(l: Later, until: Instant) -> u64 {
    first(l, until).map_or(0, |v| v.list().iter().take(2).enumerate().map(|(i, n)| (n.number() as u64) << (32 * i)).sum())
}

fn clean(s: &str) -> String {
    let s = s.replace('\u{fffc}', " ");
    s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(120).collect()
}

// ---- Where things are -----------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
struct Shift {
    dx: f64,
    dy: f64,
    scale: f64,
}

/// How the places an app tells relate to the screen. Most toolkits count from the corner of the screen, some from the corner
/// of their window, some include the shadow, and some count in larger units on a sharp screen.
fn shift_of(told: Rect, whole: Rect, seen: Rect) -> Shift {
    if told.width == 0.0 || told.height == 0.0 {
        return Shift { dx: 0.0, dy: 0.0, scale: 1.0 };
    }
    let off = |w: Rect| (told.width - w.width).abs() + (told.height - w.height).abs();
    let w = if off(whole) < off(seen) { whole } else { seen };
    let ratio = w.width / told.width;
    let scale = if (ratio - 1.0).abs() > 0.15 && (ratio - w.height / told.height).abs() < 0.1 { (ratio * 4.0).round() / 4.0 } else { 1.0 };
    Shift { scale, dx: w.x - told.x * scale, dy: w.y - told.y * scale }
}

/// The same where only the window without its frame is known, or only the one with it. What an app tells is larger by its
/// shadow, or smaller by the bar with its title.
fn loose_shift_of(told: Rect, seen: Rect) -> Shift {
    let s = shift_of(told, seen, seen);
    if s.scale != 1.0 || told.width == 0.0 || told.height == 0.0 {
        return s;
    }
    let (wide, high) = (told.width - seen.width, told.height - seen.height);
    let half = (wide / 2.0).round();
    if wide > 0.0 && wide <= 160.0 && high > 0.0 && high <= 160.0 {
        return Shift { dx: s.dx - half, dy: s.dy - (high / 2.0).round(), ..s };
    }
    if wide <= 0.0 && wide > -20.0 && (-80.0..0.0).contains(&high) {
        return Shift { dx: s.dx - half, dy: s.dy - high + half, ..s };
    }
    s
}

// ---- Controls ---------------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
struct Node {
    at: At,
    role: u32,
    states: u64,
    name: String,
    value: String,
    place: Rect,
    children: Vec<usize>,
}

impl Node {
    fn has(&self, state: u64) -> bool {
        self.states & state != 0
    }
    fn role(&self) -> &'static str {
        match self.role {
            TEXT | TERMINAL if !self.has(EDITABLE) => "other",
            TERMINAL => "textbox",
            n => role(n).unwrap_or("other"),
        }
    }
    fn element(&self, s: Shift) -> Element {
        let r = self.place;
        Element {
            role: self.role().into(),
            name: clean(&self.name),
            value: Some(clean(&self.value)).filter(|v| !v.is_empty() && self.role != SECRET),
            bounds: Rect { x: (r.x * s.scale + s.dx).round(), y: (r.y * s.scale + s.dy).round(), width: (r.width * s.scale).round(), height: (r.height * s.scale).round() },
            enabled: self.has(ENABLED | SENSITIVE),
            focused: self.has(FOCUSED),
            secret: self.role == SECRET,
            ..Element::default()
        }
    }
    /// The same with whether it is on, chosen and open, the way the reader for Windows tells it.
    fn with_state(&self, s: Shift) -> Element {
        let on = if matches!(role(self.role), Some("checkbox" | "radio" | "button" | "menuitem")) { (self.has(CHECKED | PRESSED) as u8).to_string() } else { String::new() };
        Element { state: Some(format!("{on},{},{}", self.has(SELECTED) as u8, self.has(EXPANDED) as u8)), ..self.element(s) }
    }
}

/// Everything about one control, on its way.
struct Asked([Later; 4]);
fn ask(b: &Bus, at: &At) -> Asked {
    Asked([b.call(&at.0, &at.1, ACCESSIBLE, "GetRole", &[]), states_later(b, at), name_later(b, at), b.call(&at.0, &at.1, COMPONENT, "GetExtents", &[V::U(0)])])
}
impl Asked {
    fn wait(self, at: At, until: Instant) -> Node {
        let [r, s, n, p] = self.0;
        let place = first(p, until).map_or(Rect::default(), |v| Rect { x: v.at(0).number(), y: v.at(1).number(), width: v.at(2).number(), height: v.at(3).number() });
        Node { at, role: first(r, until).map_or(0, |v| v.number() as u32), states: states_of(s, until), name: name_of(n, until), place, ..Node::default() }
    }
}

/// What a control holds, for those where it matters, and a better name for those that have none.
fn more(b: &Bus, n: &Node) -> (Option<Later>, Option<Later>) {
    let known = role(n.role);
    let about = (known.is_some() && n.name.is_empty()).then(|| property(b, &n.at, ACCESSIBLE, "Description"));
    // Passwords are never read out, not even masked.
    let value = if n.role == SECRET {
        None
    } else if known == Some("textbox") || n.role == 11 {
        Some(b.call(&n.at.0, &n.at.1, "org.a11y.atspi.Text", "GetText", &[V::I(0), V::I(120)]))
    } else {
        matches!(n.role, 51 | 52).then(|| property(b, &n.at, "org.a11y.atspi.Value", "CurrentValue"))
    };
    (about, value)
}
fn take_more(n: &mut Node, got: (Option<Later>, Option<Later>), until: Instant) {
    if let Some(a) = got.0 {
        n.name = name_of(a, until);
    }
    if let Some(v) = got.1.and_then(|l| first(l, until)) {
        n.value = if v.text().is_empty() && !matches!(v.bare(), V::S(_)) { v.number().to_string() } else { v.text().into() };
    }
}

/// Everything in there that can be seen. The first one is what it began with.
fn walk(b: &Bus, top: Node, limit: usize, until: Instant) -> Vec<Node> {
    enum Job {
        Kids(usize, u32, Later),
        One(usize, u32, At, Asked),
        More(usize, (Option<Later>, Option<Later>)),
    }
    let mut jobs = VecDeque::from([Job::Kids(0, 0, children_later(b, &top.at))]);
    let (mut all, mut found) = (vec![top], 0);
    while let Some(j) = jobs.pop_front() {
        match j {
            Job::Kids(i, depth, l) => {
                for at in children_of(l, until).into_iter().take(MAX_CHILDREN) {
                    let a = ask(b, &at);
                    jobs.push_back(Job::One(i, depth + 1, at, a));
                }
            }
            Job::One(parent, depth, at, a) => {
                let n = a.wait(at, until);
                if !n.has(SHOWING) {
                    continue;
                }
                found += role(n.role).is_some() as usize;
                let i = all.len();
                all[parent].children.push(i);
                let m = more(b, &n);
                if m.0.is_some() || m.1.is_some() {
                    jobs.push_back(Job::More(i, m));
                }
                if found < limit && depth < DEEP && Instant::now() < until {
                    jobs.push_back(Job::Kids(i, depth, children_later(b, &n.at)));
                }
                all.push(n);
            }
            Job::More(i, got) => take_more(&mut all[i], got, until),
        }
    }
    all
}
/// In the order of the page, without the window itself.
fn in_order(all: &[Node]) -> Vec<&Node> {
    fn add<'a>(all: &'a [Node], i: usize, to: &mut Vec<&'a Node>) {
        for c in &all[i].children {
            to.push(&all[*c]);
            add(all, *c, to);
        }
    }
    let mut out = Vec::new();
    add(all, 0, &mut out);
    out
}

// ---- Which app, and which of its windows -------------------------------------------------------------------------------------

struct Reader {
    x: Option<X>,
    /// What got the keyboard last, as far as an app told.
    last: Arc<Mutex<Option<At>>>,
    listens: bool,
    pids: HashMap<String, u32>,
}

impl Reader {
    fn open(&mut self) -> Option<Arc<Bus>> {
        let b = bus()?;
        if !self.listens {
            self.listens = true;
            let to = self.last.clone();
            b.hear("org.a11y.atspi.Event.Object", "StateChanged", move |m| {
                if m.with.first().is_some_and(|v| v.text() == "focused") && m.with.get(1).is_some_and(V::yes) {
                    *to.lock().unwrap() = Some((m.sender.clone(), m.path.clone()));
                }
            });
            b.call(REGISTRY, "/org/a11y/atspi/registry", REGISTRY, "RegisterEvent", &["object:state-changed:focused".into()]);
        }
        Some(b)
    }

    fn frame(&mut self, b: &Bus, pid: u32, title: &str, whole: Rect, seen: Rect) -> Option<Node> {
        let apps = children(b, ROOT);
        let until = within(250);
        let new: Vec<_> = apps.iter().filter(|a| !self.pids.contains_key(&a.0)).map(|a| (a.0.clone(), b.call(DBUS, "/org/freedesktop/DBus", DBUS, "GetConnectionUnixProcessID", &[a.0.as_str().into()]))).collect();
        for (to, l) in new {
            if let Some(v) = first(l, until) {
                self.pids.insert(to, v.number() as u32);
            }
        }
        // Apps in a box of their own have other process numbers inside of it. Those are found by the title.
        let same: Vec<&At> = apps.iter().filter(|a| pid > 0 && self.pids.get(&a.0) == Some(&pid)).collect();
        let sure = !same.is_empty();
        let until = within(350);
        let kids: Vec<Later> = if sure { same } else { apps.iter().collect() }.into_iter().map(|a| children_later(b, a)).collect();
        let tops: Vec<_> = kids.into_iter().flat_map(|l| children_of(l, until).into_iter().take(40)).map(|at| (ask(b, &at), at)).collect();
        let tops: Vec<Node> = tops.into_iter().map(|(a, at)| a.wait(at, until)).collect();
        let named = |n: &Node| !title.is_empty() && clean(&n.name) == title;
        let score = |n: &Node| {
            let near = (n.place.width - seen.width).abs().min((n.place.width - whole.width).abs()) < 4.0;
            named(n) as u32 * 8 + n.has(ACTIVE) as u32 * 4 + near as u32 * 2 + (n.role == FRAME) as u32
        };
        if tracing() {
            eprintln!("controls: process {pid}, {} apps, the same: {sure}, {} windows", apps.len(), tops.len());
        }
        // The first of the best.
        tops.into_iter().filter(|n| sure || named(n)).rev().max_by_key(score)
    }

    fn top(&mut self, b: &Bus, w: Option<&Window>, id: u32) -> Option<(Node, Shift)> {
        // The numbers of X11 are not known on Wayland, and neither is where the frame ends.
        if wayland() {
            let w = w?;
            let n = self.frame(b, w.pid, &clean(&w.title), w.bounds, w.bounds)?;
            let s = loose_shift_of(n.place, w.bounds);
            return Some((n, s));
        }
        let x = self.x.as_ref().filter(|_| id > 0)?;
        let p = x.place(id)?;
        let mut f: Vec<f64> = x.numbers(id, "_GTK_FRAME_EXTENTS").into_iter().map(Into::into).collect();
        f.resize(4, 0.0);
        let whole = Rect { x: p.x.into(), y: p.y.into(), width: p.w.into(), height: p.h.into() };
        let seen = Rect { x: whole.x + f[0], y: whole.y + f[2], width: whole.width - f[0] - f[1], height: whole.height - f[2] - f[3] };
        let title = Some(x.text(id, "_NET_WM_NAME")).filter(|t| !t.is_empty()).unwrap_or_else(|| x.text(id, "WM_NAME"));
        let pid = x.numbers(id, "_NET_WM_PID").first().copied().unwrap_or(0);
        let n = self.frame(b, pid, &clean(&title), whole, seen)?;
        let s = shift_of(n.place, whole, seen);
        Some((n, s))
    }

    fn front(&self) -> u32 {
        self.x.as_ref().and_then(|x| x.numbers(x.root, "_NET_ACTIVE_WINDOW").first().copied()).unwrap_or(0)
    }
    /// The window at a point that takes the click, as the window manager knows it.
    fn window_at(&self, p: Point) -> u32 {
        let Some(x) = &self.x else { return 0 };
        let is = |w: &u32| {
            let holds = x.place(*w).is_some_and(|b| p.x >= b.x as f64 && p.y >= b.y as f64 && p.x < (b.x + b.w) as f64 && p.y < (b.y + b.h) as f64);
            // Those of Glyphs let clicks through where they matter.
            holds && x.viewable(*w) && !x.numbers(*w, "_NET_WM_PID").first().is_some_and(|p| same_program(*p))
        };
        x.clients().into_iter().rev().find(is).unwrap_or(0)
    }

    // ---- What is asked for ---------------------------------------------------------------------------------------------------

    fn read(&mut self, w: &Window, limit: usize) -> Vec<Element> {
        // Without a place, nobody knows where its controls are.
        if w.loose {
            return Vec::new();
        }
        let Some((b, (top, s))) = self.open().and_then(|b| Some((b.clone(), self.top(&b, Some(w), w.id.parse().unwrap_or(0))?))) else { return Vec::new() };
        let all = walk(&b, top, limit, within(700));
        let some = in_order(&all).into_iter().map(|n| n.element(s));
        some.filter(|e| e.role != "other" && (!e.name.is_empty() || e.value.is_some() || e.role == "textbox" || e.role == "document") && e.bounds.width > 2.0 && e.bounds.height > 2.0).take(limit).collect()
    }

    fn focused(&mut self, w: Option<&Window>) -> Option<Element> {
        let b = self.open()?;
        let id = self.front();
        let (top, s) = self.top(&b, w, id)?;
        let last = self.last.lock().unwrap().clone();
        if let Some(at) = last.filter(|l| l.0 == top.at.0) {
            let until = within(200);
            let mut n = ask(&b, &at).wait(at, until);
            if n.has(FOCUSED) && n.has(SHOWING) {
                let m = more(&b, &n);
                take_more(&mut n, m, until);
                return Some(n.with_state(s));
            }
        }
        let all = walk(&b, top, 2000, within(450));
        in_order(&all).into_iter().rfind(|n| n.has(FOCUSED)).map(|n| n.with_state(s))
    }

    fn at(&mut self, p: Point, w: Option<&Window>) -> Option<Element> {
        let b = self.open()?;
        let id = self.window_at(p);
        let (top, s) = self.top(&b, w, id)?;
        let (x, y) = (((p.x - s.dx) / s.scale).round() as i32, ((p.y - s.dy) / s.scale).round() as i32);
        let until = within(450);
        let (mut n, mut holder): (Node, Option<Node>) = (top, None);
        for _ in 0..DEEP {
            let next = first(b.call(&n.at.0, &n.at.1, COMPONENT, "GetAccessibleAtPoint", &[V::I(x), V::I(y), V::U(0)]), until.min(within(200)));
            let at = next.map(|v| (v.at(0).text().to_owned(), v.at(1).text().to_owned())).unwrap_or_default();
            if at.0.is_empty() || at.1.ends_with("/null") || at == n.at || Instant::now() >= until {
                break;
            }
            let soon = until.min(within(200));
            n = ask(&b, &at).wait(at, soon);
            let m = more(&b, &n);
            take_more(&mut n, m, soon);
            if n.role() != "other" {
                holder = Some(n.clone());
            }
        }
        let mut e = n.with_state(s);
        if e.role == "other" {
            e.within = holder.map(|h| Box::new(h.with_state(s)));
        }
        Some(e)
    }
}

/// Whether another process is this program, too.
fn same_program(pid: u32) -> bool {
    std::fs::read_link(format!("/proc/{pid}/exe")).is_ok_and(|p| std::env::current_exe().is_ok_and(|me| me == p))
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
    let mut r = Reader { x: X::open(), last: Arc::default(), listens: false, pids: HashMap::new() };
    // Early, because many apps only look whether somebody needs it when they start.
    r.open();
    tell(&json!({ "t": "ready" }));
    asked(|a| {
        answer(a.id, does(&mut r, &a));
        true
    });
}

/// Windows that belong to the desktop itself.
pub fn is_desktop(name: &str) -> bool {
    re!(r"^(gnome-shell|mutter-x11-frames|gsd-.*|ibus.*|xdg-desktop-portal.*)$").is(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: f64, y: f64, width: f64, height: f64) -> Rect {
        Rect { x, y, width, height }
    }

    #[test]
    fn places_are_brought_into_line() {
        let (whole, seen) = (r(90.0, 90.0, 820.0, 620.0), r(100.0, 100.0, 800.0, 600.0));
        assert_eq!(shift_of(r(100.0, 100.0, 800.0, 600.0), whole, seen), Shift { dx: 0.0, dy: 0.0, scale: 1.0 });
        assert_eq!(shift_of(r(0.0, 0.0, 820.0, 620.0), whole, seen), Shift { dx: 90.0, dy: 90.0, scale: 1.0 });
        assert_eq!(shift_of(r(0.0, 0.0, 400.0, 300.0), whole, seen), Shift { dx: 100.0, dy: 100.0, scale: 2.0 });
        assert_eq!(loose_shift_of(r(0.0, 0.0, 852.0, 652.0), seen), Shift { dx: 74.0, dy: 74.0, scale: 1.0 });
        assert_eq!(loose_shift_of(r(0.0, 0.0, 800.0, 563.0), seen), Shift { dx: 100.0, dy: 137.0, scale: 1.0 });
    }

    #[test]
    fn passwords_stay_unread() {
        let n = Node { role: SECRET, name: "Password".into(), value: "abc".into(), states: FOCUSED | SENSITIVE | SELECTED, ..Node::default() };
        let e = n.with_state(Shift { dx: 0.0, dy: 0.0, scale: 1.0 });
        assert_eq!((e.role.as_str(), e.value, e.secret, e.focused, e.enabled, e.state.as_deref()), ("textbox", None, true, true, true, Some(",1,0")));
        assert_eq!(Node { role: TEXT, ..Node::default() }.role(), "other");
        assert_eq!(Node { role: TERMINAL, states: EDITABLE, ..Node::default() }.role(), "textbox");
        assert_eq!(clean(" a\u{fffc}\n b "), "a b");
    }

    #[test]
    fn a_page_is_read_from_top_to_bottom() {
        let n = |name: &str, children: &[usize]| Node { name: name.into(), children: children.to_vec(), ..Node::default() };
        let all = [n("window", &[1, 2]), n("a", &[3]), n("c", &[]), n("b", &[])];
        assert_eq!(in_order(&all).iter().map(|n| n.name.as_str()).collect::<String>(), "abc");
    }
}
