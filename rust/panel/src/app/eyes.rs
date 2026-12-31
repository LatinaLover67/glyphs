//! What is on the screen: the picture, the windows and the controls in one. The picture is taken by a program of its
//! own that is only there while it is needed, and the controls are read by the helper in Blood.
use super::{
    cut::Cut,
    desktop::{Desktop, Display, middle},
    later::{Later, after},
    part::{Kind, PATIENCE_MS, Part, is_ours},
    ports::{Looking, Off, Seen},
};
use crate::mind::{
    calls::Point,
    prefs::Prefs,
    ui::{Element, Elements, Rect, Window},
    view::{self, Screen, Settling, Sight, is_coarse, is_hidden, view_of},
};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    process::Command,
    sync::{Arc, Mutex, Weak, mpsc},
    time::Duration,
};

const MAX_ELEMENTS: usize = 110;
/// What the helper is told to do for that. Where it is the app itself, `read` is what looks into files.
const CONTROLS: &str = if cfg!(windows) { "read" } else { "controls" };
/// Squeezed harder, small print would blur, and that is what Claude reads.
const QUALITY: f64 = 0.92;
/// So long Claude waits for the names of the controls, where it may not be able to read them in the picture.
const NAMES_MS: u64 = 150;
/// So long after a glance the task has to begin, or the picture is closed again.
const GLANCE_MS: u64 = 30_000;
/// Between a glance and the task there is only a moment. After that, nothing of it is left in memory.
const LINGER_MS: u64 = 20_000;

/// What the eyes need from the rest of the app.
pub trait Around: Send + Sync {
    fn prefs(&self) -> Prefs;
    fn desktop(&self) -> Desktop;
    fn cursor(&self) -> Point;
    fn windows(&self) -> Vec<Window>;
    /// The name of the screen that is being watched.
    fn watching(&self, screen: Option<String>);
    /// Whether a window of ours lies at that pixel. It gives way before a click, so what it says there means nothing.
    fn covered(&self, _: Point) -> bool {
        false
    }
    /// Where the pictures come from, on a desktop that has to be asked. `ask`: the user may see a question for it.
    fn source(&self, _ask: bool) -> Result<Value, String> {
        Ok(Value::Null)
    }
    /// Nobody looks anymore.
    fn closed(&self) {}
    /// Whether our panel lies on this part of the desktop and nothing can keep it out of the picture.
    fn veils(&self, _: Rect) -> bool {
        false
    }
    /// Takes it off the screen for a moment. What comes back undoes it.
    fn lift(&self) -> Box<dyn FnOnce() + Send> {
        Box::new(|| {})
    }
    /// Only the app itself knows which windows there are, so whoever reads one is told all about it.
    fn tells(&self) -> bool {
        false
    }
}

#[derive(Default)]
struct Now {
    /// A task is going on.
    busy: bool,
    /// The screen that is open.
    display: Option<Display>,
    /// The one Claude asked for.
    pinned: Option<String>,
    named: usize,
    /// Counts up when it is closed, so that one that was still being opened is closed as well.
    closed: u64,
    glancing: Option<Later>,
    lingering: Option<Later>,
}

pub struct Eyes {
    sight: Arc<Part>,
    tree: Arc<Part>,
    a: Arc<dyn Around>,
    s: Mutex<Now>,
    /// Only one at a time opens it.
    opening: Mutex<()>,
    me: Weak<Eyes>,
}

/// A place on the desktop as parts of a screen.
fn part_of(r: Rect, screen: Rect) -> Value {
    json!({"x": (r.x - screen.x) / screen.width, "y": (r.y - screen.y) / screen.height, "width": r.width / screen.width, "height": r.height / screen.height})
}

fn front_of(all: &[Window]) -> Option<Window> {
    all.iter().find(|w| w.focused).or_else(|| all.iter().find(|w| !w.minimized)).cloned()
}

impl Eyes {
    pub fn new(program: PathBuf, helper: PathBuf, a: Arc<dyn Around>) -> Arc<Eyes> {
        let job = |exe: PathBuf, what: &'static str| {
            move || {
                let mut c = Command::new(&exe);
                c.arg(what);
                c
            }
        };
        Eyes::with(Kind::new("The screen", job(program, "see")), Kind::new("The reader of controls", job(helper, CONTROLS)), a)
    }

    pub fn with(mut sight: Kind, tree: Kind, a: Arc<dyn Around>) -> Arc<Eyes> {
        Arc::new_cyclic(|me: &Weak<Eyes>| {
            let gone = me.clone();
            sight.gone = Box::new(move |_| {
                if let Some(e) = gone.upgrade() {
                    let mut s = e.s.lock().unwrap();
                    s.closed += 1;
                    s.display = None;
                    drop(s);
                    e.a.watching(None);
                }
            });
            Eyes { sight: Part::new(sight), tree: Part::new(tree), a, s: Mutex::default(), opening: Mutex::default(), me: me.clone() }
        })
    }

    /// Gets everything ready while the user is still typing or speaking. Nothing is watched yet.
    pub fn prepare(&self) {
        let _ = std::thread::scope(|t| {
            t.spawn(|| self.tree.open());
            if !self.sight.runs() {
                self.linger();
            }
            self.sight.open()
        });
    }

    fn linger(&self) {
        let me = self.me.clone();
        self.s.lock().unwrap().lingering = Some(after(LINGER_MS, move || {
            if let Some(e) = me.upgrade() {
                e.sight.end();
            }
        }));
    }

    /// Opens the picture while the user is still telling what to do, so that the first look takes no time. It stays on
    /// this computer. Nobody sees it before a task begins, and without one it is closed again.
    pub fn glance(&self, on: bool) {
        let closed = {
            let mut s = self.s.lock().unwrap();
            s.glancing = None;
            if s.busy {
                return;
            }
            if on {
                let me = self.me.clone();
                s.glancing = Some(after(GLANCE_MS, move || {
                    if let Some(e) = me.upgrade() {
                        e.glance(false);
                    }
                }));
            }
            s.closed
        };
        if !on {
            return self.close();
        }
        let Some(me) = self.me.upgrade() else { return };
        std::thread::spawn(move || {
            let display = me.pick(me.front().as_ref());
            let wanted = {
                let s = me.s.lock().unwrap();
                !s.busy && s.closed == closed
            };
            if let (true, Some(d)) = (wanted, display) {
                let _ = me.watch(&d);
            }
        });
    }

    /// A task begins. The picture itself opens with the first look, when the right screen is known.
    pub fn start(&self) {
        let mut s = self.s.lock().unwrap();
        (s.busy, s.glancing, s.pinned, s.named) = (true, None, None, 0);
        drop(s);
        let tree = self.tree.clone();
        std::thread::spawn(move || drop(tree.open()));
    }
    pub fn stop(&self) {
        self.s.lock().unwrap().busy = false;
        self.close();
        self.tree.kill();
    }
    pub fn end(&self) {
        self.sight.end();
        self.tree.end();
    }

    fn close(&self) {
        let had = {
            let mut s = self.s.lock().unwrap();
            s.closed += 1;
            s.display.take()
        };
        if had.is_some() {
            // Nobody waits for the answer.
            self.sight.tell(&json!({"id": 0, "t": "stop"}));
            self.linger();
            self.a.closed();
        }
        self.a.watching(None);
    }

    fn pick(&self, front: Option<&Window>) -> Option<Display> {
        let (all, chosen) = (self.a.desktop(), self.s.lock().unwrap().pinned.clone().unwrap_or_else(|| self.a.prefs().capture.display));
        let fixed = all.0.iter().find(|d| d.id == chosen);
        fixed.or_else(|| all.at(front.map_or_else(|| self.a.cursor(), |w| middle(all.rect_to_points(w.bounds))))).cloned()
    }

    /// Comes back when this screen is open.
    fn watch(&self, d: &Display) -> Result<(), String> {
        let _one = self.opening.lock().unwrap();
        let closed = {
            let mut s = self.s.lock().unwrap();
            if s.display.as_ref() == Some(d) {
                return Ok(());
            }
            s.lingering = None;
            s.closed
        };
        let busy = self.s.lock().unwrap().busy;
        let source = self.a.source(busy)?;
        self.sight.ask("start", json!({"area": d.pixels, "source": source}))?;
        {
            let mut s = self.s.lock().unwrap();
            if s.closed == closed {
                s.display = Some(d.clone());
            }
        }
        if self.s.lock().unwrap().display.is_none() {
            // Nobody wants it anymore.
            self.sight.tell(&json!({"id": 0, "t": "stop"}));
            self.linger();
            self.a.closed();
            return Err("The picture was closed again.".into());
        }
        let n = self.a.desktop().0.iter().position(|o| o.id == d.id).unwrap_or(0) + 1;
        self.a.watching(Some(d.label(n)));
        Ok(())
    }

    // ---- Looking -----------------------------------------------------------------------------------------------

    pub fn observe(&self, o: Looking, cut: &Cut) -> Result<Seen, Off> {
        let prefs = self.a.prefs();
        if let Some(n) = o.screen
            && prefs.capture.display == "auto"
            && let Some(d) = self.a.desktop().0.get((n as usize).wrapping_sub(1))
        {
            self.s.lock().unwrap().pinned = Some(d.id.clone());
        }
        let windows = self.a.windows();
        let keyboard = windows.iter().any(|w| w.focused);
        let all: Vec<Window> = windows.into_iter().filter(|w| !is_ours(w.pid)).collect();
        let (front, desktop) = (front_of(&all), self.a.desktop());
        let display = self.pick(front.as_ref()).ok_or_else(|| "There is no screen.".to_owned())?;
        self.watch(&display)?;
        cut.check()?;

        let b = display.bounds();
        let (mut hide, mut hidden) = (Vec::new(), Vec::<String>::new());
        for w in all.iter().filter(|w| !w.minimized) {
            if let Some(name) = is_hidden(w, &prefs.privacy.hidden_apps) {
                if !hidden.iter().any(|h| h == name) {
                    hidden.push(name.into());
                }
                hide.push(part_of(desktop.rect_to_points(w.bounds), b));
            }
        }
        // An app that fills the screen is above the panel.
        let under = front.as_ref().is_some_and(|w| w.full && w.focused);
        let mut back = None;
        if !under && self.a.veils(b) {
            if o.behind { back = Some(self.a.lift()) } else { hidden.push(view::OWN.into()) }
        }
        // When something has the keyboard that is not in the list, such as an open menu of the system, it could be anywhere.
        let around = front.as_ref().filter(|w| keyboard && !w.loose).map(|w| desktop.rect_to_points(w.bounds));
        let view = view_of(b, around, view::FRAME);
        let (tx, rx) = mpsc::channel();
        if !o.passing && let Some(me) = self.me.upgrade() {
            let (front, display) = (front.clone(), display.clone());
            std::thread::spawn(move || tx.send(me.elements(front.as_ref(), &display, MAX_ELEMENTS)));
        }
        let picture = self.sight.ask("grab", json!({
            "quality": QUALITY, "hide": hide, "frame": {"width": view::FRAME.0, "height": view::FRAME.1}, "region": part_of(view, b), "passing": o.passing, "under": under,
        }));
        if let Some(back) = back {
            back();
        }
        let picture = picture?;
        cut.check()?;
        let size = |k: &str| picture[k].as_f64().unwrap_or(0.0);
        let mut sight = Sight { view, image: (size("width"), size("height")), hidden, ..self.scene(all, front, &display) };
        sight.images = vec![format!("data:image/jpeg;base64,{}", picture["jpeg"].as_str().unwrap_or_default())];
        if o.passing {
            return Ok(Seen { sight, later: None });
        }
        // A large page takes a fifth of a second to read. The controls are needed for the first click, and that takes Claude longer.
        if is_coarse(view, sight.image) && let Ok(e) = rx.recv_timeout(Duration::from_millis(NAMES_MS)) {
            sight.elements = e;
            return Ok(Seen { sight, later: None });
        }
        cut.check()?;
        Ok(Seen { sight, later: Some(rx) })
    }

    pub fn controls(&self, cut: &Cut) -> Result<Sight, Off> {
        let all: Vec<Window> = self.a.windows().into_iter().filter(|w| !is_ours(w.pid)).collect();
        let front = front_of(&all);
        let display = self.pick(front.as_ref()).ok_or_else(|| "There is no screen.".to_owned())?;
        let elements = self.elements(front.as_ref(), &display, usize::MAX);
        cut.check()?;
        Ok(Sight { elements, view: display.bounds(), ..self.scene(all, front, &display) })
    }

    /// The controls of the window in front that are on this screen, each with a name of its own.
    fn elements(&self, front: Option<&Window>, display: &Display, most: usize) -> Elements {
        let prefs = self.a.prefs();
        let Some(w) = front.filter(|w| prefs.capture.read_controls && !w.protected && is_hidden(w, &prefs.privacy.hidden_apps).is_none()) else { return Vec::new() };
        // A Mac is asked by the program, and the others by the window.
        let mut read = self.tree(json!({"t": "read", "window": if self.a.tells() || cfg!(target_os = "macos") { json!(w) } else { json!({"id": w.id}) }, "limit": 400}), 2500);
        let all: Vec<Element> = serde_json::from_value(read["elements"].take()).unwrap_or_default();
        let (b, desktop) = (display.bounds(), self.a.desktop());
        let mut s = self.s.lock().unwrap();
        all.into_iter()
            .map(|e| to_points(e, &desktop))
            .filter(|e| {
                let m = middle(e.bounds);
                m.x >= b.x && m.y >= b.y && m.x <= b.x + b.width && m.y <= b.y + b.height
            })
            .take(most)
            .map(|e| {
                s.named += 1;
                (format!("e{}", s.named), e)
            })
            .collect()
    }

    fn scene(&self, all: Vec<Window>, front: Option<Window>, display: &Display) -> Sight {
        let (hidden, screens) = (self.a.prefs().privacy.hidden_apps, self.a.desktop());
        let index = screens.0.iter().position(|d| d.id == display.id).unwrap_or(0) + 1;
        let windows = all.into_iter().enumerate().map(|(i, mut w)| {
            if is_hidden(&w, &hidden).is_some() {
                w.title = "Private".into();
            }
            (format!("w{}", i + 1), w)
        });
        Sight {
            screen: Screen { id: display.id.clone(), index, count: screens.0.len(), label: display.label(index), bounds: display.bounds() },
            windows: windows.collect(),
            front,
            ..Sight::default()
        }
    }

    /// The app may be so slow that the question hangs. Then there is no answer, and the next one goes to a new reader.
    fn tree(&self, ask: Value, most_ms: u64) -> Value {
        self.tree.put(ask, most_ms).map(|mut m| m["value"].take()).unwrap_or_default()
    }

    pub fn settle(&self, s: Settling, cut: &Cut) -> Result<bool, Off> {
        // Something was opened before the first look.
        if self.s.lock().unwrap().display.is_none()
            && let Some(d) = self.pick(self.front().as_ref())
        {
            self.watch(&d)?;
        }
        cut.check()?;
        let ask = json!({"t": "settle", "since": s.since, "quietMs": s.quiet, "maxMs": s.most, "big": s.big});
        Ok(self.sight.put(ask, PATIENCE_MS + s.most.max(0) as u64).map_or(true, |m| m["value"] != false))
    }

    pub fn drift(&self, at: Point) -> f64 {
        let Some(b) = self.s.lock().unwrap().display.as_ref().map(Display::bounds) else { return 0.0 };
        self.sight.ask("drift", json!({"fx": (at.x - b.x) / b.width, "fy": (at.y - b.y) / b.height})).ok().and_then(|v| v.as_f64()).unwrap_or(0.0)
    }

    fn one(&self, ask: Value) -> Option<Element> {
        let e: Option<Element> = serde_json::from_value(self.tree(ask, 900)).ok()?;
        e.map(|e| to_points(e, &self.a.desktop()))
    }
    pub fn control_at(&self, at: Point) -> Option<Element> {
        let p = self.a.desktop().pixels(at);
        if self.a.covered(p) {
            return None;
        }
        let holds = |w: &Window| !w.minimized && !is_ours(w.pid) && p.x >= w.bounds.x && p.y >= w.bounds.y && p.x < w.bounds.x + w.bounds.width && p.y < w.bounds.y + w.bounds.height;
        let window = if self.a.tells() { self.a.windows().into_iter().find(holds) } else { None };
        self.one(json!({"t": "at", "x": p.x, "y": p.y, "window": window}))
    }
    pub fn focused(&self) -> Option<Element> {
        let window = if self.a.tells() { self.front() } else { None };
        self.one(json!({"t": "focused", "window": window}))
    }
    /// The window in use, without ours.
    pub fn front(&self) -> Option<Window> {
        front_of(&self.a.windows().into_iter().filter(|w| !is_ours(w.pid)).collect::<Vec<_>>())
    }
}

fn to_points(mut e: Element, d: &Desktop) -> Element {
    e.bounds = d.rect_to_points(e.bounds);
    e.within = e.within.map(|w| Box::new(to_points(*w, d)));
    e
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::part::tests::fake;

    #[derive(Default)]
    struct Room {
        watched: Mutex<Vec<Option<String>>>,
    }
    impl Around for Room {
        fn prefs(&self) -> Prefs {
            Prefs::default()
        }
        fn desktop(&self) -> Desktop {
            Desktop(vec![Display { id: "1".into(), primary: true, pixels: Rect { x: 0.0, y: 0.0, width: 3840.0, height: 2160.0 }, scale: 2.0 }])
        }
        fn cursor(&self) -> Point {
            Point { x: 1.0, y: 1.0 }
        }
        fn windows(&self) -> Vec<Window> {
            let w = |id: &str, app: &str, title: &str, focused| Window { id: id.into(), app: app.into(), name: title.into(), title: title.into(), pid: 4, focused, bounds: Rect { x: 0.0, y: 0.0, width: 1600.0, height: 1200.0 }, ..Default::default() };
            vec![w("1", "demo.exe", "Demo", true), w("2", "KeePass.exe", "My passwords", false), Window { pid: std::process::id(), ..w("3", "glyphs.exe", "Glyphs", false) }]
        }
        fn watching(&self, screen: Option<String>) {
            self.watched.lock().unwrap().push(screen);
        }
        fn covered(&self, p: Point) -> bool {
            p.x == 13.0
        }
    }

    #[test]
    fn a_look_brings_the_picture_at_once_and_the_controls_after_it() {
        let room = Arc::new(Room::default());
        let eyes = Eyes::with(fake("The screen", &["see"]), fake("The reader of controls", &["read"]), room.clone());
        let cut = Cut::default();
        eyes.start();
        let seen = eyes.observe(Looking::default(), &cut).unwrap();
        let s = &seen.sight;
        assert_eq!((s.image, s.view.width, s.images[0].as_str()), ((1920.0, 1080.0), 1920.0, "data:image/jpeg;base64,anBlZw=="));
        assert_eq!((s.hidden.as_slice(), s.windows.len(), s.windows[1].1.title.as_str()), (&["KeePass".to_owned()][..], 2, "Private"));
        let e = seen.later.unwrap().recv().unwrap();
        // Of the two, one is on another screen.
        assert_eq!((e.len(), e[0].0.as_str(), e[0].1.name.as_str(), e[0].1.bounds.x), (1, "e1", "Send", 50.0));
        assert_eq!(eyes.controls(&cut).unwrap().elements[0].0, "e2");
        assert_eq!(eyes.focused().unwrap().bounds.width, 30.0);
        assert!(eyes.control_at(Point { x: 6.5, y: 0.0 }).is_none(), "the panel lies there");
        assert_eq!(eyes.settle(Settling { since: 0, quiet: 1, most: 1, big: false }, &cut), Ok(true));
        eyes.stop();
        assert_eq!(*room.watched.lock().unwrap(), [Some("Screen 1, 3840 × 2160".into()), None]);
        cut.cut();
        assert_eq!(eyes.controls(&cut).err(), Some(Off::Cut));
    }
}
