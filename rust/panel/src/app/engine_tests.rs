//! Whole tasks, with a made-up screen and a Claude that says what it is told to.
use super::{
    cut::Cut,
    engine::Engine,
    live::{Fix, Live, Phase, Role, State},
    ports::*,
    trouble::{Kind, Trouble},
};
use crate::mind::{
    calls::Point,
    clock::now,
    lessons::Lesson,
    prefs::Prefs,
    quick::System,
    routines::Routines,
    story::{Given, Move, Turn},
    talk::{self, Reply},
    timers::{Answer, Timers},
    ui::{Element, Rect, Window},
    view::{Settling, Sight},
};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex, OnceLock, Weak},
    time::Duration,
};

/// What Claude says.
enum Says {
    /// Word for word.
    Raw(String),
    Text(&'static str),
    Do {
        text: &'static str,
        calls: Value,
        done: &'static str,
        /// So many moves are handed over early.
        early: usize,
        /// And then the line goes dead.
        breaks: bool,
    },
    Fails(Kind),
    Hangs,
}
use Says::*;

fn does(calls: Value) -> Says {
    Do { text: "", calls, done: "", early: 0, breaks: false }
}
fn ends(calls: Value, done: &'static str) -> Says {
    Do { text: "", calls, done, early: 0, breaks: false }
}
fn raw(say: &str, moves: Value) -> Says {
    Raw(json!({"say": say, "do": moves}).to_string())
}

fn el(name: &str, x: f64, role: &str) -> Element {
    Element { role: role.into(), name: name.into(), bounds: Rect { x, y: 100.0, width: 80.0, height: 30.0 }, enabled: true, ..Element::default() }
}
fn holding(name: &str, x: f64, role: &str, value: &str) -> Element {
    Element { value: Some(value.into()), ..el(name, x, role) }
}

type Act = Arc<dyn Fn(&Fake, &Op) -> Result<(), NotDone> + Send + Sync>;
type Asked = Arc<dyn Fn(&System) -> Result<(String, Option<System>), String> + Send + Sync>;

#[derive(Clone, Default)]
struct Planned {
    names: Vec<&'static str>,
    rest: &'static str,
    fails: bool,
    seek: Option<(&'static str, &'static str, bool)>,
}

struct Seen_ {
    script: Vec<Says>,
    ops: Vec<Op>,
    /// How much was done by the time each answer was complete.
    early: Vec<usize>,
    /// The same for each picture on the way.
    passed: Vec<usize>,
    requests: Vec<String>,
    behinds: Vec<bool>,
    statuses: Vec<String>,
    opened: Vec<String>,
    lessons: Vec<Lesson>,
    troubles: Vec<Kind>,
    told: Vec<System>,
    elements: Vec<(String, Element)>,
    front: Window,
    focused: Option<Element>,
    armed: bool,
    ever_armed: bool,
    watching: u32,
    rested: u32,
    observed: u32,
    timers: Timers,
    /// So many pictures are out of date by the end of the wait.
    too_early: u32,
}

struct Fake {
    s: Mutex<Seen_>,
    engine: OnceLock<Weak<Engine>>,
    prefs: Prefs,
    routines: Option<Arc<Mutex<Routines>>>,
    act: Mutex<Option<Act>>,
    system: Option<Asked>,
    plan: Planned,
    screen: Rect,
    view: Rect,
    no_apps: bool,
    still: bool,
    timers: bool,
    drift: f64,
}

const ROOM: Rect = Rect { x: 0.0, y: 0.0, width: 1000.0, height: 500.0 };

impl Fake {
    fn engine(&self) -> Arc<Engine> {
        self.engine.get().unwrap().upgrade().unwrap()
    }
    fn set(&self, id: &str, e: Element) {
        let all = &mut self.s.lock().unwrap().elements;
        match all.iter_mut().find(|x| x.0 == id) {
            Some(x) => x.1 = e,
            None => all.push((id.into(), e)),
        }
    }
    fn unset(&self, id: &str) {
        self.s.lock().unwrap().elements.retain(|e| e.0 != id);
    }
    fn focus(&self, e: Option<Element>) {
        self.s.lock().unwrap().focused = e;
    }
    fn sight(&self) -> Sight {
        let s = self.s.lock().unwrap();
        Sight { screen: crate::mind::view::Screen { id: "1".into(), index: 1, count: 1, label: String::new(), bounds: ROOM }, view: ROOM, elements: s.elements.clone(), windows: vec![("w1".into(), s.front.clone())], front: Some(s.front.clone()), ..Sight::default() }
    }
}

impl World for Fake {
    fn prefs(&self) -> Prefs {
        self.prefs.clone()
    }
    fn settled(&self) {}
    fn think(&self, turns: &[(u64, Turn)], taught: &[String], cut: &Cut, withdraw: &Cut, on_next: &mut dyn FnMut(&str), on_move: &mut dyn FnMut(&Move)) -> Result<Reply, Trouble> {
        let (says, n) = {
            let mut s = self.s.lock().unwrap();
            s.requests.push(json!(talk::tell(turns.iter().map(|t| &t.1), true, taught)).to_string());
            (if s.script.is_empty() { Text("Done.") } else { s.script.remove(0) }, s.requests.len())
        };
        let (mut early, mut breaks) = (0, false);
        let reply = match says {
            Hangs => {
                while cut.sleep(10).is_ok() && !withdraw.is() {}
                return Err(Kind::Aborted.into());
            }
            Fails(k) => return Err(k.into()),
            Raw(s) => talk::read(&s),
            Text(t) => Reply { text: t.into(), ..Reply::default() },
            Do { text, calls, done, early: e, breaks: b } => {
                (early, breaks) = (e, b);
                let calls = calls.as_array().unwrap().iter().enumerate().map(|(i, c)| Move { id: format!("{n}-{i}"), name: c[0].as_str().unwrap().into(), args: c[1].clone() }).collect();
                Reply { calls, next: if text.is_empty() { "Go on".into() } else { text.into() }, done: (!done.is_empty()).then(|| done.into()), ..Reply::default() }
            }
        };
        if !reply.next.is_empty() {
            on_next(&reply.next);
        }
        reply.calls.iter().take(early).for_each(on_move);
        if breaks {
            return Err(Kind::Offline.into());
        }
        let mut s = self.s.lock().unwrap();
        let made = s.ops.len();
        s.early.push(made);
        Ok(reply)
    }
    fn rest(&self) {
        self.s.lock().unwrap().rested += 1;
    }
    fn trouble(&self, t: &Trouble) {
        self.s.lock().unwrap().troubles.push(t.kind);
    }
    fn watch(&self) -> Result<(), String> {
        self.s.lock().unwrap().watching += 1;
        Ok(())
    }
    fn unwatch(&self) {}
    fn observe(&self, o: Looking, _: &Cut) -> Result<Seen, Off> {
        let mut sight = self.sight();
        let mut s = self.s.lock().unwrap();
        if o.passing {
            let made = s.ops.len();
            s.passed.push(made);
            sight.images = vec![format!("data:image/jpeg;base64,way{}", s.passed.len())];
            return Ok(Seen { sight, later: None });
        }
        s.observed += 1;
        s.behinds.push(o.behind);
        (sight.screen.bounds, sight.view, sight.image, sight.images) = (self.screen, self.view, (1000.0, 500.0), vec!["data:,x".into()]);
        // The controls come a little later, as they do in truth.
        let (tx, later) = std::sync::mpsc::channel();
        tx.send(std::mem::take(&mut sight.elements)).unwrap();
        Ok(Seen { sight, later: Some(later) })
    }
    fn controls(&self, _: &Cut) -> Result<Sight, Off> {
        Ok(self.sight())
    }
    fn settle(&self, how: Settling, _: &Cut) -> Result<bool, Off> {
        let late = &mut self.s.lock().unwrap().too_early;
        if how.kept.is_some() && *late > 0 {
            *late -= 1;
            return Ok(false);
        }
        Ok(!self.still)
    }
    fn drift(&self, _: Point) -> f64 {
        self.drift
    }
    fn control_at(&self, p: Point) -> Option<Element> {
        self.routines.as_ref()?;
        self.s.lock().unwrap().elements.iter().map(|e| &e.1).find(|e| p.x >= e.bounds.x && p.x <= e.bounds.x + e.bounds.width).cloned()
    }
    fn focused(&self) -> Option<Element> {
        self.s.lock().unwrap().focused.clone()
    }
    fn front(&self) -> Option<Window> {
        Some(self.s.lock().unwrap().front.clone())
    }
    fn arm(&self) -> Result<(), String> {
        let mut s = self.s.lock().unwrap();
        (s.armed, s.ever_armed) = (true, true);
        Ok(())
    }
    fn disarm(&self) {
        self.s.lock().unwrap().armed = false;
    }
    fn sleep(&self) {
        self.disarm();
    }
    fn perform(&self, op: &Op, _: &str, _: &Cut) -> Result<(), NotDone> {
        {
            let mut s = self.s.lock().unwrap();
            assert!(s.armed, "acted while locked");
            s.ops.push(op.clone());
        }
        let act = self.act.lock().unwrap().clone();
        act.map_or(Ok(()), |f| f(self, op))
    }
    fn focus_window(&self, _: &str) -> bool {
        true
    }
    fn plan(&self, _: &str, _: Option<&str>) -> Option<Openings> {
        let (p, me) = (&self.plan, self.engine.get()?.clone());
        let things = p.names.iter().map(|n| {
            let (name, fails, me) = (n.to_string(), p.fails, me.clone());
            Opening {
                name: name.clone(),
                open: Arc::new(move || {
                    let _ = &me;
                    Opened { ok: !fails, name: name.clone(), message: "It would not open.".into() }
                }),
                seek: p.seek.map(|(what, site, anew)| Seek { what: what.into(), site: site.into(), anew }),
            }
        });
        Some(Openings { things: things.collect(), rest: p.rest.into() })
    }
    fn open(&self, name: &str) -> Opened {
        self.s.lock().unwrap().opened.push(name.into());
        Opened { ok: !self.no_apps, name: name.into(), message: if self.no_apps { "Not found.".into() } else { format!("Opening {name}.") } }
    }
    fn system(&self, what: &System) -> Result<(String, Option<System>), String> {
        self.s.lock().unwrap().told.push(what.clone());
        self.system.as_ref().unwrap()(what)
    }
    fn has_system(&self) -> bool {
        self.system.is_some()
    }
    fn teach(&self, l: &Lesson) {
        self.s.lock().unwrap().lessons.push(l.clone());
    }
    fn routines(&self, f: &mut dyn FnMut(&mut Routines)) {
        if let Some(r) = &self.routines {
            f(&mut r.lock().unwrap());
        }
    }
    fn timer(&self, text: &str) -> Option<Answer> {
        if self.timers { self.s.lock().unwrap().timers.hear(text, now()) } else { None }
    }
    fn no_timer(&self, id: &str) {
        self.s.lock().unwrap().timers.drop(id);
    }
    fn over(&self, _: Over) {}
    fn say(&self, _: &str, _: Aloud) {}
    fn hush(&self) {}
    fn write(&self, _: Entry) {}
}

/// What is different from the usual.
struct With {
    prefs: Value,
    routines: Option<Arc<Mutex<Routines>>>,
    system: Option<Asked>,
    plan: Planned,
    screen: Rect,
    view: Rect,
    title: &'static str,
    app: &'static str,
    signed_out: bool,
    until: i64,
    no_apps: bool,
    still: bool,
    timers: bool,
    drift: f64,
}

impl Default for With {
    fn default() -> With {
        With {
            prefs: json!({}),
            routines: None,
            system: None,
            plan: Planned::default(),
            screen: ROOM,
            view: ROOM,
            title: "Untitled",
            app: "demo.exe",
            signed_out: false,
            until: 0,
            no_apps: false,
            still: false,
            timers: false,
            drift: 0.0,
        }
    }
}

struct Rig {
    e: Arc<Engine>,
    w: Arc<Fake>,
}

fn rig(script: Vec<Says>) -> Rig {
    with(script, With::default())
}

fn with(script: Vec<Says>, o: With) -> Rig {
    let front = Window { id: "9".into(), title: o.title.into(), app: o.app.into(), name: "Demo".into(), pid: 1, bounds: ROOM, focused: true, ..Window::default() };
    let w = Arc::new(Fake {
        s: Mutex::new(Seen_ {
            script,
            ops: vec![],
            early: vec![],
            passed: vec![],
            requests: vec![],
            behinds: vec![],
            statuses: vec![],
            opened: vec![],
            lessons: vec![],
            troubles: vec![],
            told: vec![],
            elements: vec![("e1".into(), el("File", 100.0, "button")), ("e2".into(), el("Send", 300.0, "button")), ("e3".into(), el("Body", 500.0, "textbox"))],
            front,
            focused: None,
            armed: false,
            ever_armed: false,
            watching: 0,
            rested: 0,
            observed: 0,
            timers: Timers::new(vec![]),
            too_early: 0,
        }),
        engine: OnceLock::new(),
        prefs: Prefs::default().with(&o.prefs).unwrap(),
        routines: o.routines,
        act: Mutex::default(),
        system: o.system,
        plan: o.plan,
        screen: o.screen,
        view: o.view,
        no_apps: o.no_apps,
        still: o.still,
        timers: o.timers,
        drift: o.drift,
    });
    let mut state = State::default();
    state.claude.status = if o.signed_out { "signed-out" } else { "ready" };
    state.claude.until = o.until;
    let seen = Arc::downgrade(&w);
    let live = Arc::new(Live::new(state, move |s| {
        if let Some(w) = seen.upgrade().filter(|_| !s.status.is_empty()) {
            w.s.lock().unwrap().statuses.push(s.status.clone());
        }
    }));
    let mut e = Engine::new(w.clone(), live, "win32");
    e.hasty = true;
    let e = Arc::new(e);
    w.engine.set(Arc::downgrade(&e)).unwrap();
    Rig { e, w }
}

impl Rig {
    fn until(&self, what: &str, ok: impl Fn(&Rig) -> bool) {
        for _ in 0..2000 {
            if ok(self) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("never happened: {what} ({:?}, {:?})", self.phase(), self.texts());
    }
    fn idle(&self) {
        self.until("idle", |r| !r.e.running() && r.phase() == Phase::Idle);
    }
    fn at(&self, p: Phase) {
        self.until("a phase", |r| r.phase() == p);
    }
    fn go(&self, text: &str) {
        self.e.send(text, vec![], false);
        self.idle();
    }
    fn start(&self, text: &str) {
        self.e.send(text, vec![], false);
    }
    fn on(&self, f: impl Fn(&Fake, &Op) -> Result<(), NotDone> + Send + Sync + 'static) {
        *self.w.act.lock().unwrap() = Some(Arc::new(f));
    }
    fn see<T>(&self, f: impl FnOnce(&Seen_) -> T) -> T {
        f(&self.w.s.lock().unwrap())
    }
    fn phase(&self) -> Phase {
        self.e.live.see(|s| s.phase)
    }
    fn texts(&self) -> Vec<String> {
        self.e.live.see(|s| s.messages.iter().map(|m| m.text.clone()).collect())
    }
    fn last(&self) -> String {
        self.texts().pop().unwrap_or_default()
    }
    fn fix(&self) -> Option<Fix> {
        self.e.live.see(|s| s.messages.last().and_then(|m| m.fix))
    }
    fn role(&self) -> Role {
        self.e.live.see(|s| s.messages.last().unwrap().role)
    }
    fn ops(&self) -> usize {
        self.see(|s| s.ops.len())
    }
    fn did(&self) -> Vec<String> {
        self.see(|s| {
            s.ops
                .iter()
                .map(|o| match o {
                    Op::Type { text } => text.clone(),
                    Op::Keys { combos } => combos.iter().map(|c| c.modifiers.iter().chain([&c.key]).cloned().collect::<Vec<_>>().join("+")).collect::<Vec<_>>().join(" "),
                    Op::Click { at, .. } => format!("click {}", at.x),
                    Op::Scroll { dy, .. } => format!("scroll {dy}"),
                    Op::Drag { .. } => "drag".into(),
                    Op::Move { .. } => "move".into(),
                })
                .collect()
        })
    }
    fn asked(&self) -> usize {
        self.see(|s| s.requests.len())
    }
    /// Everything Claude was told in one request.
    fn told(&self, i: usize) -> String {
        self.see(|s| s.requests[i].clone())
    }
    fn says(&self, yes: bool) {
        self.at(Phase::Approval);
        let id = self.e.live.see(|s| s.approval.as_ref().unwrap().id.clone());
        self.e.approve(&id, yes);
    }
}

/// Whether these come one after the other.
fn has(all: &str, parts: &[&str]) -> bool {
    let mut from = 0;
    parts.iter().all(|p| {
        all[from..].find(p).is_some_and(|i| {
            from += i + p.len();
            true
        })
    })
}

#[test]
fn a_plain_task() {
    let r = rig(vec![Do { text: "Open the File menu.", calls: json!([["click", {"element": "e1", "why": "Open it"}]]), done: "", early: 0, breaks: false }, Text("The menu is open.")]);
    r.go("open the file menu");
    assert_eq!((r.did(), r.see(|s| (s.observed, s.armed, s.rested))), (vec!["click 140".to_string()], (2, false, 1)));
    assert_eq!(r.texts(), ["open the file menu", "The menu is open."]);
    assert_eq!(r.e.live.see(|s| s.task.as_ref().unwrap().steps), 2);
    assert!(r.see(|s| s.statuses.iter().any(|s| s == "Open the File menu.")));
}

#[test]
fn looks() {
    let click = || does(json!([["click", {"element": "e1"}]]));
    let r = rig(vec![click(), does(json!([["look", {}]])), click(), Text("Done.")]);
    r.go("press what is behind the panel");
    assert_eq!(r.see(|s| s.behinds.clone()), [false, false, true, false]);
    // Several in one answer come together, in their order, before the screen as it is now.
    let (drag, look) = (json!(["drag", {"from": {"x": 800, "y": 500}, "to": {"x": 200, "y": 500}}]), json!(["look", {}]));
    let r = rig(vec![does(json!([drag, look, drag, look, drag])), does(json!([look, look])), Text("Lyon.")]);
    r.go("where is this");
    assert_eq!((r.see(|s| s.passed.clone()), r.asked()), (vec![1, 2, 3], 3));
    assert!(has(&r.told(1), &["way1", "way2", "The first 2 pictures were taken on the way"]));
    assert!(has(&r.told(2), &["The first picture was taken on the way"]));
    let many = rig(vec![does((0..24).map(|i| if i % 2 == 1 { look.clone() } else { drag.clone() }).collect()), Text("Lyon.")]);
    many.go("where is this");
    assert_eq!(many.see(|s| s.passed.len()), 8);
}

#[test]
fn a_click_by_name() {
    let next = || json!(["click", {"called": "Next", "why": "Go on"}]);
    let r = rig(vec![does(json!([["click", {"element": "e1"}], next()])), Text("Done.")]);
    r.on(|w, _| {
        w.set("n", el("Next →", 700.0, "button"));
        Ok(())
    });
    r.go("guess and go on");
    assert_eq!((r.did(), r.asked()), (vec!["click 140".into(), "click 740".into()], 2));
    let none = rig(vec![does(json!([next(), ["press_keys", {"keys": "enter"}]])), Text("Done.")]);
    none.go("go on");
    assert_eq!(none.ops(), 0);
    assert!(has(&none.told(1), &["nothing called", "Next", "can be clicked here. These can: File, Send, Body"]));
    let two = rig(vec![does(json!([next()])), Text("Done.")]);
    two.w.set("a", el("Next", 500.0, "button"));
    two.w.set("b", el("Next", 700.0, "button"));
    two.go("go on");
    assert_eq!(two.ops(), 0);
    assert!(has(&two.told(1), &["there are 2 things called"]));
    // The page after it has a button in the same place, but Claude has never seen that one.
    let after = with(vec![does(json!([next(), ["click", {"x": 740, "y": 230}]])), Text("Done.")], With { drift: 0.3, routines: Some(Arc::default()), ..With::default() });
    after.w.set("n", el("Next", 300.0, "button"));
    after.w.unset("e2");
    after.on(|w, _| {
        w.unset("n");
        w.set("pay", el("Pay", 700.0, "button"));
        Ok(())
    });
    after.go("go on");
    assert_eq!(after.ops(), 1);
    let ask = rig(vec![does(json!([["click", {"called": "Send"}]])), Text("Done.")]);
    ask.start("send it");
    ask.says(false);
    ask.idle();
    assert_eq!(ask.ops(), 0);
}

#[test]
fn moves_are_made_while_the_answer_is_written() {
    let r = rig(vec![Do { text: "", calls: json!([["click", {"element": "e1"}], ["press_keys", {"keys": "ctrl+end"}], ["type_text", {"text": "tea"}]]), done: "", early: 2, breaks: false }, Text("Done.")]);
    r.go("add tea");
    assert_eq!((r.see(|s| s.early.clone()), r.did()), (vec![2, 3], vec!["click 140".into(), "ctrl+end".into(), "tea".into()]));
    assert_eq!(r.see(|s| s.observed), 2);
    // One that needs a yes waits for it, and what follows waits, too.
    let r = rig(vec![Do { text: "", calls: json!([["click", {"element": "e2"}], ["type_text", {"text": "x"}]]), done: "", early: 2, breaks: false }, Text("Not sent.")]);
    r.start("send it");
    r.says(false);
    r.idle();
    assert_eq!(r.ops(), 0);
    assert!(has(&r.told(1), &["declined", "Not run"]));
    // When the line goes dead after the first moves, they are not made again.
    let dead = || Do { text: "Open the File menu", calls: json!([["click", {"element": "e1"}]]), done: "", early: 1, breaks: true };
    let r = rig(vec![dead(), Text("Done.")]);
    r.go("go");
    assert_eq!((r.ops(), r.see(|s| s.observed), r.last()), (1, 2, "Done.".into()));
    assert!(has(&r.told(1), &["You did: Open the File menu"]));
    let never = rig((0..9).map(|_| dead()).collect());
    never.go("go");
    assert_eq!((never.ops(), never.role()), (3, Role::Error));
}

#[test]
fn claude_thinks_ahead_while_the_screen_comes_to_rest() {
    let waits = |id: &str| does(json!([["click", {"element": id}], ["wait", {"seconds": 2}]]));
    let next = || Do { text: "", calls: json!([["click", {"element": "e3"}]]), done: "", early: 1, breaks: false };
    let good = rig(vec![waits("e1"), next(), Text("Done.")]);
    good.go("go");
    assert_eq!((good.asked(), good.ops()), (3, 2));
    // What it wanted from a picture that came too early is not done, whether it was said already or not.
    for early in [next(), ends(json!([["click", {"element": "e3"}]]), "It is on."), Text("It is on."), Hangs] {
        let r = rig(vec![waits("e1"), early, Text("Done.")]);
        r.w.s.lock().unwrap().too_early = 1;
        r.go("go");
        assert_eq!((r.asked(), r.ops(), r.last()), (3, 1, "Done.".into()));
        assert!(has(&r.told(2), &["Nothing of your last answer was done"]));
    }
    // On a screen that never rests it soon gives up on that.
    let r = rig(vec![waits("e1"), next(), waits("e3"), next(), waits("e1"), next(), Text("Done.")]);
    r.w.s.lock().unwrap().too_early = 9;
    r.go("go");
    assert_eq!((r.asked(), r.ops(), r.see(|s| s.too_early)), (7, 4, 7));
    // A wait that something follows is waited out.
    let r = rig(vec![does(json!([["wait", {"seconds": 2}], ["click", {"element": "e3"}]])), Text("Done.")]);
    r.w.s.lock().unwrap().too_early = 1;
    r.go("go");
    assert_eq!((r.asked(), r.ops(), r.see(|s| s.too_early)), (2, 1, 1));
}

#[test]
fn several_clicks_only_while_their_places_look_the_same() {
    let clicks = || vec![does(json!([["click", {"x": 100, "y": 100}], ["click", {"x": 200, "y": 200}]])), Text("Done.")];
    let same = rig(clicks());
    same.go("go");
    assert_eq!(same.ops(), 2);
    let other = with(clicks(), With { drift: 0.3, ..With::default() });
    other.go("go");
    assert_eq!(other.ops(), 1);
    assert!(has(&other.told(1), &["Not clicked yet"]));
    // A button that is still the same one may look different. A file may be another one.
    for (width, role, made) in [(80.0, "button", 2), (200.0, "button", 2), (200.0, "listitem", 1)] {
        let r = with(vec![does(json!([["click", {"x": 140, "y": 230}], ["click", {"x": 340, "y": 230}]])), Text("Done.")], With { drift: 0.3, routines: Some(Arc::default()), ..With::default() });
        r.w.set("e1", el("One", 100.0, "button"));
        r.w.set("e2", Element { bounds: Rect { x: 300.0, y: 100.0, width, height: 30.0 }, ..el("Two", 300.0, role) });
        r.go("press one and two");
        assert_eq!(r.ops(), made, "{role} {width}");
    }
}

#[test]
fn the_last_moves_can_bring_the_answer_along() {
    let last = || ends(json!([["click", {"element": "e1"}]]), "It is on.");
    let good = rig(vec![last()]);
    good.go("turn it on");
    assert_eq!((good.asked(), good.see(|s| s.observed), good.last()), (1, 1, "It is on.".into()));
    let missed = with(vec![last(), Text("Now it is.")], With { still: true, ..With::default() });
    missed.go("turn it on");
    assert_eq!((missed.asked(), missed.last()), (2, "Now it is.".into()));
    let failed = rig(vec![last(), Text("It would not.")]);
    failed.on(|_, _| Err(NotDone { why: Why::Blocked, message: "no".into(), typed: 0 }));
    failed.go("turn it on");
    assert_eq!(failed.last(), "It would not.");
    let typed = with(vec![ends(json!([["type_text", {"text": "tea"}]]), "Added.")], With { still: true, ..With::default() });
    typed.go("type tea");
    assert_eq!(typed.asked(), 1);
}

#[test]
fn small_things_take_no_claude_and_keep_to_the_rules() {
    let r = with(vec![], With { signed_out: true, ..With::default() });
    r.go("Hey Glyphs, please scroll down.");
    r.go("press ctrl + s");
    assert_eq!((r.did(), r.last()), (vec!["scroll 6".into(), "ctrl+s".into()], "Pressed.".into()));
    assert_eq!((r.asked(), r.see(|s| (s.observed, s.watching, s.armed))), (0, (0, 0, false)));
    let r = rig(vec![]);
    r.w.focus(Some(el("Send", 300.0, "button")));
    r.start("press enter");
    r.says(false);
    r.idle();
    r.w.focus(Some(Element { secret: true, ..el("Password", 300.0, "textbox") }));
    r.go("type \"hunter2\"");
    assert_eq!(r.ops(), 0);
}

#[test]
fn what_has_consequences_waits_for_a_yes_with_everything_locked() {
    let r = rig(vec![does(json!([["click", {"element": "e2", "effect": "none"}]])), Text("Sent.")]);
    r.start("send it");
    r.at(Phase::Approval);
    r.e.live.see(|s| assert_eq!(s.approval.as_ref().unwrap().action, "Click “Send” in Demo"));
    assert_eq!((r.see(|s| s.armed), r.ops()), (false, 0));
    r.e.approve("another", true);
    std::thread::sleep(Duration::from_millis(20));
    assert_eq!(r.phase(), Phase::Approval);
    r.says(true);
    r.idle();
    assert_eq!(r.ops(), 1);
    let r = rig(vec![does(json!([["type_text", {"text": "hunter2"}]])), Text("Please type it.")]);
    r.w.focus(Some(Element { secret: true, ..el("Password", 0.0, "textbox") }));
    r.go("log me in");
    assert_eq!(r.ops(), 0);
    assert!(has(&r.told(1), &["password field"]));
    // Everything works again after a question was cut short.
    let r = rig(vec![does(json!([["click", {"element": "e2"}]])), does(json!([["click", {"element": "e1"}]])), Text("Done.")]);
    r.start("send it");
    r.at(Phase::Approval);
    r.go("actually open the file menu");
    assert_eq!(r.did(), ["click 140"]);
}

#[test]
fn a_new_message_steers() {
    let r = rig(vec![Hangs, Text("Using the blue one.")]);
    r.start("pick the red one");
    r.until("a request", |r| r.asked() == 1);
    r.go("no, the blue one");
    assert!(has(&r.told(1), &["User: pick the red one", "User: no, the blue one"]));
    assert_eq!(r.last(), "Using the blue one.");
    // It opens nothing by itself, and a lesson for later is not part of it.
    let r = rig(vec![Hangs, Text("Done.")]);
    r.start("fill in the form");
    r.until("a request", |r| r.asked() == 1);
    r.go("when I say work, open slack");
    assert_eq!(r.see(|s| (s.lessons.clone(), s.opened.len())), (vec![Lesson { when: "work".into(), then: "open slack".into() }], 0));
    assert!(!r.told(1).contains("open slack"));
}

#[test]
fn it_stops_from_everywhere() {
    for setup in [Phase::Thinking, Phase::Approval, Phase::Question, Phase::Paused, Phase::User] {
        let r = rig(vec![match setup {
            Phase::Approval => does(json!([["click", {"element": "e2"}]])),
            Phase::Question => does(json!([["ask_user", {"question": "Which?"}]])),
            _ => Hangs,
        }]);
        r.start("go");
        match setup {
            Phase::Approval | Phase::Question => r.at(setup),
            _ => r.until("a request", |r| r.asked() == 1),
        }
        if setup == Phase::Paused {
            r.e.pause();
            r.at(setup);
        } else if setup == Phase::User {
            r.e.user_took_over();
            r.at(setup);
        }
        r.e.stop("Stopped.");
        r.idle();
        assert_eq!((r.ops(), r.see(|s| s.armed), r.last()), (0, false, "Stopped".into()), "{setup:?}");
        assert!(r.e.live.see(|s| s.approval.is_none() && s.question.is_none()));
    }
    let r = rig(vec![Do { text: "", calls: json!([["click", {"element": "e1"}], ["press_keys", {"keys": "enter"}]]), done: "", early: 2, breaks: false }]);
    r.on(|w, _| {
        w.engine().stop("Stopped.");
        Ok(())
    });
    r.go("go");
    assert_eq!((r.ops(), r.see(|s| s.armed)), (1, false));
}

#[test]
fn a_takeover_lasts_until_it_is_handed_back() {
    let r = rig(vec![Hangs, does(json!([["click", {"element": "e1"}]])), Text("Done.")]);
    r.start("go");
    r.until("a request", |r| r.asked() == 1);
    r.e.user_took_over();
    r.at(Phase::User);
    std::thread::sleep(Duration::from_millis(40));
    assert_eq!((r.asked(), r.see(|s| s.armed)), (1, false));
    r.e.resume();
    r.idle();
    assert_eq!(r.ops(), 1);
    assert!(has(&r.told(1), &["took over for a while"]));
    // Nothing begins while the user is speaking.
    let r = rig(vec![does(json!([["click", {"element": "e1"}]])), Text("Done.")]);
    r.e.hold(true);
    r.start("go");
    std::thread::sleep(Duration::from_millis(40));
    assert_eq!(r.ops(), 0);
    r.e.hold(false);
    r.idle();
    assert_eq!(r.ops(), 1);
}

#[test]
fn a_question_waits_for_its_answer() {
    let r = rig(vec![does(json!([["ask_user", {"question": "Red or blue?", "options": ["Red", "Blue"]}]])), Text("Blue it is.")]);
    r.start("paint");
    r.at(Phase::Question);
    r.go("blue");
    assert!(has(&r.told(1), &["answered: blue"]));
    assert_eq!(r.texts(), ["paint", "Red or blue?", "blue", "Blue it is."]);
    // A file that came with it reaches Claude right after it.
    let r = rig(vec![Raw(r#"{"ask":"Which list?"}"#.into()), Text("Done.")]);
    r.start("sort my list");
    r.at(Phase::Question);
    r.e.send("this one", vec![Given::Text { name: "list.txt".into(), text: "pears".into() }], false);
    r.idle();
    assert!(r.told(1).contains("pears"));
    assert_eq!(r.see(|s| s.observed), 2);
}

#[test]
fn opening_takes_no_claude() {
    let plan = |names: &[&'static str], rest, fails| With { plan: Planned { names: names.into(), rest, fails, seek: None }, ..With::default() };
    let r = with(vec![], With { signed_out: true, ..plan(&["Gmail", "YouTube", "Spotify"], "", false) });
    r.go("open gmail, youtube and spotify");
    assert_eq!((r.asked(), r.see(|s| (s.watching, s.observed, s.ever_armed)), r.last()), (0, (0, 0, false), "Opened Gmail, YouTube and Spotify.".into()));
    let r = with(vec![Text("Written.")], plan(&["Google Docs"], "write a poem", false));
    r.go("open google docs and write a poem");
    assert!(has(&r.told(0), &["User: write a poem\\n(Google Docs was just opened for this.)"]));
    let r = with(vec![Text("Found it.")], plan(&["Thing"], "", true));
    r.go("open thing");
    assert!(has(&r.told(0), &["User: open thing"]));
    let r = with(vec![Text("On Thursday.")], plan(&["Notepad"], "", false));
    r.e.send("Open Notepad", vec![Given::Text { name: "n.txt".into(), text: "Hand in on Thursday".into() }], false);
    r.idle();
    assert!(r.told(0).contains("Hand in on Thursday"));
    r.e.live.see(|s| assert_eq!((s.messages[0].files[0].name.as_str(), json!(s).to_string().contains("Hand in")), ("n.txt", false)));
}

#[test]
fn what_was_taught() {
    let r = rig(vec![]);
    r.go("When I say homework, open Google Classroom");
    assert_eq!((r.asked(), r.see(|s| s.lessons.len()), r.fix(), r.last()), (0, 1, Some(Fix::Memory), "Got it. When you say “homework”, I will do this: open Google Classroom.".into()));
    let prefs = json!({"lessons": [{"when": "tidy up", "then": "close every window except the browser"}, {"when": "", "then": "never close my music"}]});
    let r = with(vec![Text("Done.")], With { prefs, ..With::default() });
    r.go("Tidy up, please.");
    assert!(has(&r.told(0), &["The user taught you this, so follow it:\\n- never close my music", "User: close every window except the browser"]));
    assert_eq!(r.texts()[0], "Tidy up, please.");
}

#[test]
fn when_claude_fails() {
    let once = rig(vec![Fails(Kind::Stopped), Text("Hello.")]);
    once.go("hi");
    assert_eq!(once.last(), "Hello.");
    let twice = rig(vec![Fails(Kind::Offline), Fails(Kind::Offline), Text("Hello.")]);
    twice.go("hi");
    assert_eq!((twice.asked(), twice.see(|s| s.troubles.len())), (2, 2));
    assert!(twice.last().contains("cannot be reached"));
    let out = with(vec![], With { signed_out: true, ..With::default() });
    out.go("hi");
    assert_eq!((out.asked(), out.see(|s| s.watching), out.fix()), (0, 0, Some(Fix::Model)));
    let full = with(vec![], With { until: now() + 60_000, ..With::default() });
    full.go("hi");
    assert!(full.asked() == 0 && full.last().starts_with("Your Claude limit is used up until "));
    let during = rig(vec![raw("Look around", json!([["key", "tab"]])), Fails(Kind::Limit)]);
    during.go("hi");
    assert_eq!((during.asked(), during.last(), during.see(|s| s.armed)), (2, "Your Claude limit is used up for now.".into(), false));
    let odd = rig(vec![Raw("{}".into()), Raw("{}".into()), Raw("{}".into())]);
    odd.go("sort the list");
    assert!(odd.asked() == 3 && odd.last().contains("could not be used"));
}

#[test]
fn places_and_errors() {
    let r = rig(vec![raw("Open the File menu", json!([["click", 403.2, 270]])), Raw(r#"{"done":"The menu is open."}"#.into())]);
    r.go("open the file menu");
    assert_eq!(r.see(|s| s.ops.clone()), [Op::Click { at: Point { x: 210.0, y: 125.0 }, button: Default::default(), count: 1, modifiers: vec![] }]);
    assert!(has(&r.told(1), &["You did: Open the File menu"]));
    let beside = with(
        vec![raw("Click it", json!([["click", 960, 1069]])), Text("Done.")],
        With { screen: Rect { width: 1366.0, height: 768.0, ..ROOM }, view: Rect { width: 1920.0, height: 1080.0, ..ROOM }, ..With::default() },
    );
    beside.go("go");
    assert_eq!(beside.ops(), 0);
    assert!(has(&beside.told(1), &["outside the screen"]));
    let bad = rig(vec![does(json!([["click", {"element": "e99"}], ["click", {"element": "e1"}]])), Text("Sorry.")]);
    bad.go("go");
    assert_eq!(bad.ops(), 0);
    assert!(has(&bad.told(1), &["not in the latest list", "Not run"]));
    let partly = rig(vec![does(json!([["type_text", {"text": "hello world", "submit": true}]])), Text("Checked.")]);
    partly.on(|_, _| Err(NotDone { why: Why::User, message: "x".into(), typed: 4 }));
    partly.go("type");
    assert_eq!(partly.ops(), 1);
    assert!(has(&partly.told(1), &["4 characters had already been typed"]));
}

#[test]
fn words_that_are_typed() {
    // A field that has the cursor is not clicked, because that would undo what is selected in it.
    for (on, count, want) in [(Some("Body"), 1, vec!["shopping"]), (Some("To"), 1, vec!["click 540", "shopping"]), (None, 1, vec!["click 540", "shopping"]), (Some("Body"), 3, vec!["click 540", "shopping"])] {
        let r = rig(vec![does(json!([["click", {"element": "e3", "count": count}], ["type_text", {"text": "shopping"}]])), Text("Done.")]);
        r.w.focus(on.map(|n| el(n, if n == "Body" { 500.0 } else { 300.0 }, "textbox")));
        r.go("call it shopping");
        assert_eq!(r.did(), want, "{on:?} {count}");
    }
    // The same words again are held back once, then allowed.
    let add = || raw("Add coffee", json!([["key", "ctrl+end"], ["type", "coffee"]]));
    let once = rig(vec![add(), add(), Text("Done.")]);
    once.go("add coffee");
    assert_eq!(once.did(), ["ctrl+end", "coffee"]);
    assert!(has(&once.told(2), &["was typed here already"]));
    let insists = rig(vec![add(), add(), add(), add(), Text("Done.")]);
    insists.go("add coffee three times");
    assert_eq!(insists.did().iter().filter(|d| *d == "coffee").count(), 3);
    // Typing over a whole text is stopped once. Then the user decides.
    let over = || raw("Add tea", json!([["key", "ctrl+a"], ["type", "tea"]]));
    let r = rig(vec![over(), over(), Text("Done.")]);
    r.w.focus(Some(Element { bounds: Rect { width: 900.0, height: 400.0, ..ROOM }, ..el("Text editor", 0.0, "document") }));
    r.start("add tea to the list");
    r.says(false);
    r.idle();
    assert!(has(&r.told(1), &["press ctrl+end first"]) && !r.did().contains(&"tea".to_string()));
}

#[test]
fn what_a_key_did_is_said() {
    for (keys, on, said) in [("ctrl+s", "document", "Saved, unless"), ("alt+f4", "document", "That is closed now"), ("ctrl+end", "document", "text cursor is at the end now"), ("ctrl+end", "list", "")] {
        let r = rig(vec![raw("Go on", json!([["key", keys]])), Text("Done.")]);
        r.w.focus(Some(el("Something", 0.0, on)));
        r.go("go on with it");
        assert!(r.told(1).contains(said) && (on == "document" || !r.told(1).contains("text cursor")), "{keys} {on}: {}", r.told(1));
    }
    let none = with(vec![raw("Open the sound settings", json!([["open", "sound"]])), Text("Done.")], With { no_apps: true, ..With::default() });
    none.go("change where the sound comes out");
    assert_eq!((none.did(), none.see(|s| s.opened.clone())), (vec!["meta".into(), "sound".into(), "enter".into()], vec!["sound".into()]));
    assert!(has(&none.told(1), &["Searched the Start menu"]));
    let r = with(vec![does(json!([["press_keys", {"keys": "delete"}]])), Text("It stays.")], With { app: "explorer.exe", ..With::default() });
    r.w.focus(Some(el("lists", 100.0, "listitem")));
    r.start("get rid of it");
    r.at(Phase::Approval);
    r.e.live.see(|s| assert!(s.approval.as_ref().unwrap().detail.as_ref().unwrap().starts_with("“lists”")));
    r.says(false);
    r.idle();
    assert_eq!(r.ops(), 0);
}

#[test]
fn going_in_circles() {
    let r = rig((0..7).map(|i| raw(&format!("Press it, try {i}"), json!([["click", 1344.0 + 1.92 * (i % 2) as f64, 756]]))).collect());
    r.start("go");
    r.at(Phase::Question);
    assert_eq!(r.ops(), 6);
    assert!(!r.told(2).contains("a different way") && r.told(3).contains("done exactly this 3 times"));
    r.e.stop("Stopped.");
    r.idle();
    let on = rig((0..7).map(|_| raw("Scroll down", json!([["scroll", 960, 540, "down", 5]]))).chain([Text("Done.")]).collect());
    on.go("read it all");
    assert_eq!(on.ops(), 7);
}

type Kept = Arc<Mutex<Routines>>;

/// A window with one switch. It goes on and off with every click.
fn lamp(script: Vec<Says>, m: &Kept, on: bool) -> Rig {
    let r = with(script, With { routines: Some(m.clone()), ..With::default() });
    let switch = |on: bool| Element { state: Some(if on { "1" } else { "0" }.into()), ..el("Dark mode", 100.0, "button") };
    r.w.set("e1", switch(on));
    r.on(move |w, op| {
        if let Op::Click { .. } = op {
            let on = w.s.lock().unwrap().elements[0].1.state.as_deref() == Some("1");
            w.set("e1", switch(!on));
        }
        Ok(())
    });
    r
}
fn dark() -> Vec<Says> {
    vec![ends(json!([["click", {"element": "e1", "why": "Switch it on"}]]), "Dark mode is on.")]
}

#[test]
fn memory_what_worked_is_done_again() {
    let m = Kept::default();
    lamp(dark(), &m, false).go("Turn on dark mode");
    assert_eq!(m.lock().unwrap().all.len(), 1);
    let again = lamp(vec![], &m, false);
    again.go("hey glyphs, turn on dark mode please");
    assert_eq!((again.ops(), again.asked(), again.see(|s| (s.observed, s.armed)), again.last()), (1, 0, (0, false), "Done.".into()));
    assert_eq!(m.lock().unwrap().all[0].used, 2);
    // A switch that is on already is not switched off again.
    let on = lamp(vec![Text("It is on already.")], &m, true);
    on.go("Turn on dark mode");
    assert_eq!((on.ops(), on.asked()), (0, 1));
    // "Wrong" forgets it.
    let b = lamp(vec![Text("Sorry.")], &m, false);
    b.go("Turn on dark mode");
    b.go("no, that is wrong");
    assert!(m.lock().unwrap().all.is_empty());
}

#[test]
fn memory_claude_goes_on_where_something_is_different() {
    let m = Kept::default();
    let kept = |script| with(script, With { routines: Some(m.clone()), ..With::default() });
    let one = kept(vec![does(json!([["click", {"element": "e1", "why": "Open File"}]])), ends(json!([["click", {"element": "e2", "why": "Next"}]]), "Set.")]);
    one.w.set("e2", el("Next page", 300.0, "button"));
    one.go("Set up the page");
    assert_eq!(m.lock().unwrap().all[0].steps.len(), 2);
    let two = kept(vec![Text("The page is gone.")]);
    two.w.unset("e2");
    two.go("Set up the page");
    assert_eq!(two.ops(), 1);
    assert!(has(&two.told(0), &["steps are done already", "File"]));
    // What has consequences is never done from memory, also when it is allowed for good.
    let m = Kept::default();
    let kept = |script| with(script, With { routines: Some(m.clone()), prefs: json!({"approvals": {"send": "allow"}}), ..With::default() });
    kept(vec![does(json!([["click", {"element": "e1"}]])), Text("Pressed.")]).go("press file");
    let two = kept(vec![Text("Shall I?")]);
    two.go("press send");
    assert_eq!(two.ops(), 0);
    assert!(has(&two.told(0), &["consequences"]));
}

#[test]
fn memory_keeps_only_the_users_own_words() {
    let m = Kept::default();
    let say = |text: &str| with(vec![does(json!([["type_text", {"text": text}]])), Text("Done.")], With { routines: Some(m.clone()), ..With::default() });
    say("tea").go("Add tea to the list");
    say("Dear Sam, thank you").go("Write a thank you note to Sam");
    assert_eq!(m.lock().unwrap().all.len(), 1);
    // Nothing is kept of a task that failed or was undone.
    let click = || does(json!([["click", {"element": "e1"}]]));
    for script in [vec![click(), Text("I could not find it.")], vec![click(), does(json!([["press_keys", {"keys": "ctrl+z"}]])), Text("Done.")]] {
        with(script, With { routines: Some(m.clone()), ..With::default() }).go("Open the file menu");
        assert_eq!(m.lock().unwrap().all.len(), 1);
    }
}

/// Two files. The chosen one gets the name that is typed, once Enter is pressed.
fn folder(script: Vec<Says>, m: &Kept, names: [&str; 2]) -> Rig {
    let r = with(script, With { routines: Some(m.clone()), ..With::default() });
    let file = |i: usize, name: &str| holding("Name", 600.0 + 100.0 * i as f64, "textbox", name);
    for (i, n) in names.iter().enumerate() {
        r.w.set(&format!("f{i}"), file(i, n));
    }
    let now = Mutex::new((0, String::new()));
    r.on(move |w, op| {
        let mut now = now.lock().unwrap();
        match op {
            Op::Click { at, .. } => {
                now.0 = usize::from(at.x > 700.0);
                let e = w.s.lock().unwrap().elements.iter().find(|e| e.0 == format!("f{}", now.0)).unwrap().1.clone();
                w.focus(Some(e));
            }
            Op::Type { text } => now.1.clone_from(text),
            Op::Keys { combos } if combos.last().unwrap().key == "enter" => {
                w.set(&format!("f{}", now.0), file(now.0, &now.1));
                w.focus(Some(file(now.0, &now.1)));
            }
            _ => {}
        }
        Ok(())
    });
    r
}
fn files(r: &Rig) -> Vec<String> {
    r.see(|s| s.elements.iter().filter_map(|e| e.1.value.clone()).collect())
}

#[test]
fn memory_with_other_names() {
    let m = Kept::default();
    let renamed = does(json!([["click", {"element": "f0", "why": "Choose report"}], ["press_keys", {"keys": "f2"}], ["type_text", {"text": "summary.txt", "why": "Rename it"}], ["press_keys", {"keys": "enter"}]]));
    let one = folder(vec![renamed, Text("It is called summary now.")], &m, ["report.txt", "notes.txt"]);
    one.go("rename report to summary");
    assert_eq!(files(&one), ["summary.txt", "notes.txt"]);
    let two = folder(vec![], &m, ["report.txt", "notes.txt"]);
    two.go("Please rename the notes to Big Ideas");
    assert_eq!((files(&two), two.asked(), two.last()), (vec!["report.txt".into(), "Big Ideas.txt".into()], 0, "Done.".into()));
    assert_eq!(m.lock().unwrap().all.iter().map(|r| (r.ask.clone(), r.used)).collect::<Vec<_>>(), [("rename report to summary".into(), 2)]);
    // A file that is not there, or of another kind, is for Claude.
    for names in [["report.txt", "other.txt"], ["report.txt", "notes.md"], ["notes.txt", "notes.txt"]] {
        let r = folder(vec![Text("I need to look.")], &m, names);
        r.go("rename notes to ideas");
        assert_eq!((r.ops(), r.asked()), (0, 1), "{names:?}");
    }
    let wrong = folder(vec![Text("Sorry.")], &m, ["report.txt", "notes.txt"]);
    wrong.go("rename notes to ideas");
    wrong.go("no, wrong");
    assert!(m.lock().unwrap().all[0].stiff);
}

#[test]
fn what_windows_can_be_told_goes_back_exactly() {
    let system: Asked = Arc::new(|w| {
        Ok(match w {
            System::Volume { to } => (format!("The volume is at {to}%."), Some(System::Volume { to: 55 })),
            _ => ("Done.".into(), None),
        })
    });
    let r = with(vec![], With { system: Some(system), ..With::default() });
    r.go("Set the volume to 30");
    assert_eq!(r.last(), "The volume is at 30%.");
    r.go("undo");
    assert_eq!(r.see(|s| s.told.clone()), [System::Volume { to: 30 }, System::Volume { to: 55 }]);
    assert!(r.last().starts_with("Undone: Set the volume to 30"));
    r.go("take that back");
    assert!(r.last().contains("nothing of mine"));
    let r = with(vec![], With { system: Some(Arc::new(|_| Err("No speakers.".into()))), ..With::default() });
    r.go("mute");
    assert_eq!(r.last(), "No speakers.");
    r.go("undo");
    assert_eq!(r.did(), ["ctrl+z"]);
}

#[test]
fn undo_tells_claude_every_step() {
    let r = with(
        vec![
            does(json!([["click", {"element": "e1", "why": "Switch it off"}], ["type_text", {"text": "tea", "why": "Write tea"}], ["click", {"element": "e2", "why": "Send it"}]])),
            Text("Sent."),
            does(json!([["click", {"element": "e1", "why": "Switch it on again"}]])),
            Text("It is on again."),
        ],
        With { routines: Some(Kept::default()), prefs: json!({"approvals": {"send": "allow"}}), ..With::default() },
    );
    r.w.set("e1", Element { state: Some("1,,".into()), ..el("Night light", 100.0, "button") });
    r.w.focus(Some(holding("Body", 500.0, "textbox", "milk")));
    r.go("switch it off, write tea and send it");
    assert_eq!(r.fix(), Some(Fix::Undo));
    r.go("Undo what you just did");
    assert!(has(&r.told(2), &["Night light", "which was on", "Typed ", "tea", "which held ", "milk", "Send", "cannot be taken back"]));
    assert!(r.last().starts_with("It is on again. I cannot take this back: Clicked \"Send\""), "{}", r.last());
    assert_eq!(r.fix(), None);
    r.e.new_conversation();
    r.go("undo what you did");
    assert!(r.last().contains("nothing of mine"));
    // Nothing from a private app gets into it.
    let r = with(vec![dark().remove(0), Text("I had a look.")], With { routines: Some(Kept::default()), prefs: json!({"privacy": {"hiddenApps": ["demo"]}}), ..With::default() });
    r.w.set("e1", Element { state: Some("0".into()), ..holding("Secret plan", 100.0, "button", "hush") });
    r.go("turn on dark mode");
    r.go("undo what you did");
    let told = r.told(1);
    let steps = &told[told.find("These were your steps").unwrap()..told.find("Take them back").unwrap()];
    assert!(!["Secret plan", "hush", "Untitled"].iter().any(|s| steps.contains(s)), "{steps}");
}

#[test]
fn a_folder_made_in_a_window() {
    let field = |w: &Fake, op: &Op| {
        if matches!(op, Op::Keys { combos } if combos[0].key == "n") {
            w.focus(Some(holding("Name", 900.0, "textbox", "New folder")));
        }
        Ok(())
    };
    let r = with(vec![], With { app: "explorer.exe", system: Some(Arc::new(|_| Ok(("Gone.".into(), None)))), ..With::default() });
    r.on(field);
    r.go("make a folder called Holiday");
    assert_eq!(r.did(), ["ctrl+shift+n", "Holiday", "enter"]);
    r.go("undo");
    assert_eq!(r.ops(), 3);
    assert!(matches!(&r.see(|s| s.told.clone())[..], [System::UnfolderHere { window, name, .. }] if window == "9" && name == "Holiday"));
    r.w.set("e9", el("holiday", 900.0, "listitem"));
    r.go("Make a new folder called Holiday here");
    assert!(r.last().contains("already") && r.ops() == 3);
    let none = with(vec![Text("This is no place for a folder.")], With { app: "explorer.exe", ..With::default() });
    none.go("make a folder called Holiday");
    assert_eq!(none.asked(), 1);
    // Its own undo could take back something of the user.
    let r = with(
        vec![does(json!([["press_keys", {"keys": "f2"}], ["type_text", {"text": "ideas"}]])), Text("Renamed."), does(json!([["press_keys", {"keys": "ctrl+z"}]])), Text("By hand, then.")],
        With { app: "explorer.exe", ..With::default() },
    );
    r.go("call it ideas");
    r.go("undo what you did");
    assert_eq!(r.ops(), 2);
    assert!(has(&r.told(3), &["also reaches what the user did"]));
}

#[test]
fn reminders_disturb_nothing() {
    let r = with(vec![does(json!([["click", {"element": "e1"}]])), Text("Finished.")], With { timers: true, ..With::default() });
    r.on(|w, _| {
        w.engine().send("remind me tomorrow at 5 to call Mom", vec![], false);
        Ok(())
    });
    r.go("click file");
    let list = |r: &Rig| r.see(|s| s.timers.list().iter().map(|t| t.what.clone()).collect::<Vec<_>>());
    assert_eq!((list(&r), r.asked(), r.last()), (vec!["call Mom".into()], 2, "Finished.".into()));
    r.start("set a timer for 10 minutes");
    assert_eq!((r.e.running(), r.fix(), list(&r).len()), (false, Some(Fix::Timers), 2));
    r.go("undo");
    assert_eq!(list(&r), ["call Mom"]);
    // A task whose time has come asks before it sends, also when that is allowed for good.
    let later = with(vec![does(json!([["click", {"element": "e2"}]])), Text("Sent.")], With { prefs: json!({"approvals": {"send": "allow"}}), ..With::default() });
    later.e.begin("press send");
    later.says(true);
    later.idle();
    assert_eq!((later.ops(), later.texts()), (1, vec!["Sent.".to_string()]));
}

/// A website with a search bar. `after` is the title once something was looked up.
fn website(o: With, holds: &'static str, after: Option<&'static str>, script: Vec<Says>) -> Rig {
    let r = with(script, With { app: "chrome.exe", ..o });
    r.w.set("bar", el("Address and search bar", 0.0, "textbox"));
    r.w.set("search", holding("Search", 400.0, "combobox", holds));
    r.on(move |w, op| {
        match op {
            Op::Click { .. } => w.focus(Some(holding("Search", 400.0, "combobox", holds))),
            Op::Type { text } => w.focus(Some(holding("Search", 400.0, "combobox", text))),
            Op::Keys { combos } if combos[0].key == "enter" => {
                if let Some(t) = after {
                    w.s.lock().unwrap().front.title = t.into();
                }
            }
            _ => {}
        }
        Ok(())
    });
    r
}

#[test]
fn a_website_is_searched_with_its_own_search_bar() {
    let of = |what, anew, rest| With { title: "YouTube - Google Chrome", plan: Planned { names: vec!["YouTube"], rest, fails: false, seek: Some((what, "YouTube", anew)) }, ..With::default() };
    let r = website(of("funny cats", true, ""), "", Some("funny cats - YouTube - Google Chrome"), vec![]);
    r.go("search for funny cats on youtube in chrome");
    assert_eq!((r.did(), r.asked(), r.last()), (vec!["click 440".into(), "funny cats".into(), "enter".into()], 0, "Looked up “funny cats” on YouTube.".into()));
    // A page that is in front already is not opened again, and old words are replaced.
    let r = website(of("dogs", false, "play the first one"), "cats", Some("dogs - YouTube - Google Chrome"), vec![Text("It plays.")]);
    r.go("search for dogs and play the first one");
    assert_eq!(r.did(), ["click 440", "ctrl+a", "dogs", "enter"]);
    assert!(has(&r.told(0), &["play the first one", "The results for “dogs” on YouTube are on the screen"]) && !r.told(0).contains("just opened"));
    // When it does nothing, Claude goes on.
    let r = website(of("dogs", false, ""), "", None, vec![Text("Here they are.")]);
    r.go("search for dogs");
    assert!(has(&r.told(0), &["look for “dogs” on YouTube with the search bar of the site itself"]));
    let off = website(With { prefs: json!({"capture": {"readControls": false}}), ..of("dogs", false, "") }, "", None, vec![Text("Here they are.")]);
    off.go("search for dogs");
    assert_eq!((off.ops(), off.asked()), (0, 1));
}
