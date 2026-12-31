//! Which windows there are. Wayland itself does not say, so every desktop is asked in its own way. Places count as windows
//! do there.
use super::{
    atspi,
    bus::{Bus, DBUS, Later, V, within},
    extension,
    names::Names,
    tiles::{hypr, hypr_json, is_sway, sway},
    wl::{A, Wl, around, clock},
    x::{gnome, kde},
};
use crate::{
    app::only::runtime,
    mind::{
        calls::Point,
        js::re,
        ui::{Rect, Window},
    },
};
use serde::Deserialize;
use serde_json::Value;
use std::{
    path::PathBuf,
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};

pub trait Shell {
    /// Front to back.
    fn windows(&mut self, wl: &mut Wl) -> Vec<Window>;
    fn focus(&mut self, id: &str, wl: &mut Wl) -> bool;
    /// Where the pointer is, for those that say so.
    fn pointer(&mut self) -> Option<Point> {
        None
    }
    /// Has to be called often while the pointer matters.
    fn pump(&mut self) {}
    /// Whether the pointer matters now.
    fn follow(&mut self, _on: bool) {}
    /// It only knows which windows there are, and not where.
    fn loose(&self) -> bool {
        false
    }
}

/// The first one that answers here.
pub fn find(wl: &mut Wl, bus: Option<&Arc<Bus>>) -> Option<Box<dyn Shell>> {
    if is_sway() && sway(4, "").is_some() {
        return Some(Box::new(Sway::default()));
    }
    if hypr_json("version").is_some() {
        return Some(Box::new(Hypr::default()));
    }
    if let Some(b) = bus {
        if kde() && let Some(k) = Kwin::open(b.clone()) {
            return Some(Box::new(k));
        }
        if gnome() && let Some(g) = Gnome::open(b.clone()) {
            return Some(Box::new(g));
        }
    }
    if wl.bind("zwlr_foreign_toplevel_manager_v1", 3).is_some() {
        wl.roundtrip(1000);
        return Some(Box::new(List::default()));
    }
    Some(Box::new(Reader { names: Names::default(), bus: atspi::bus()? }))
}

/// What a desktop tells about a window.
#[derive(Deserialize)]
struct Told {
    id: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    pid: u32,
    #[serde(rename = "box")]
    at: Rect,
    #[serde(default)]
    focused: bool,
    #[serde(default)]
    minimized: bool,
    #[serde(default)]
    full: bool,
}

fn info(names: &mut Names, w: Told) -> Window {
    let clean = |s: Option<String>| s.unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
    let (kind, title) = (clean(w.kind), clean(w.title));
    let name = names.name(&kind);
    Window {
        app: names.program(w.pid, if kind.is_empty() { &title } else { &kind }),
        name: if name.is_empty() { title.clone() } else { name },
        id: w.id,
        title,
        pid: w.pid,
        focused: w.focused,
        minimized: w.minimized,
        full: w.full,
        bounds: w.at,
        ..Window::default()
    }
}

// ---- Sway ---------------------------------------------------------------------------------------------------------------

#[derive(Default)]
struct Sway(Names);

impl Sway {
    /// The last one that had the keyboard comes first, inside of every group.
    fn walk(n: &Value, out: &mut Vec<Told>) {
        let list = |k: &str| n[k].as_array().cloned().unwrap_or_default();
        let mut kids = [list("nodes"), list("floating_nodes")].concat();
        let rect = |v: &Value| serde_json::from_value::<Rect>(v.clone()).unwrap_or_default();
        if kids.is_empty() && let Some(pid) = n["pid"].as_u64().filter(|p| *p > 0) {
            let (all, inner) = (rect(&n["rect"]), rect(&n["window_rect"]));
            let text = |v: &Value| v.as_str().map(str::to_owned);
            out.push(Told {
                id: n["id"].to_string(),
                title: text(&n["name"]),
                kind: text(&n["app_id"]).or_else(|| text(&n["window_properties"]["class"])),
                pid: pid as u32,
                at: if inner.width > 0.0 { Rect { x: all.x + inner.x, y: all.y + inner.y, ..inner } } else { all },
                focused: n["focused"] == true,
                minimized: n["visible"] == false,
                full: n["fullscreen_mode"].as_u64().unwrap_or(0) > 0,
            });
        }
        let order = list("focus");
        kids.sort_by_key(|k| order.iter().position(|o| *o == k["id"]));
        kids.iter().for_each(|k| Sway::walk(k, out));
    }
}
impl Shell for Sway {
    fn windows(&mut self, _: &mut Wl) -> Vec<Window> {
        let mut all = Vec::new();
        if let Some(top) = sway(4, "") {
            Sway::walk(&top, &mut all);
        }
        all.sort_by_key(|w| (!w.focused, w.minimized));
        all.into_iter().map(|w| info(&mut self.0, w)).collect()
    }
    fn focus(&mut self, id: &str, _: &mut Wl) -> bool {
        id.parse::<u64>().is_ok_and(|id| sway(0, &format!("[con_id={id}] focus")).is_some_and(|v| v[0]["success"] == true))
    }
}

// ---- Hyprland -----------------------------------------------------------------------------------------------------------

#[derive(Default)]
struct Hypr(Names);

impl Shell for Hypr {
    fn windows(&mut self, _: &mut Wl) -> Vec<Window> {
        let list = |what: &str| hypr_json(what).and_then(|v| v.as_array().cloned()).unwrap_or_default();
        let here: Vec<Value> = list("monitors").iter().flat_map(|m| [m["activeWorkspace"]["id"].clone(), m["specialWorkspace"]["id"].clone()]).filter(|v| !v.is_null()).collect();
        let active = hypr_json("activewindow").map(|w| w["address"].clone()).unwrap_or_default();
        let mut all = list("clients");
        all.retain(|c| c["mapped"] == true);
        all.sort_by_key(|c| c["focusHistoryID"].as_i64().unwrap_or(i64::MAX));
        let text = |v: &Value| v.as_str().map(str::to_owned);
        let n = |v: &Value| v.as_f64().unwrap_or(0.0);
        all.iter()
            .map(|c| {
                let told = Told {
                    id: text(&c["address"]).unwrap_or_default(),
                    title: text(&c["title"]),
                    kind: text(&c["class"]),
                    pid: n(&c["pid"]) as u32,
                    at: Rect { x: n(&c["at"][0]), y: n(&c["at"][1]), width: n(&c["size"][0]), height: n(&c["size"][1]) },
                    focused: c["address"] == active && !active.is_null(),
                    minimized: c["hidden"] == true || !here.contains(&c["workspace"]["id"]),
                    // Here the panel stays above an app that fills the screen.
                    full: false,
                };
                info(&mut self.0, told)
            })
            .collect()
    }
    fn focus(&mut self, id: &str, _: &mut Wl) -> bool {
        // Newer ones speak Lua.
        re!("^0x[0-9a-f]+$").is(id) && [format!("dispatch focuswindow address:{id}"), format!("dispatch hl.dsp.focus({{ window = \"address:{id}\" }})")].iter().any(|w| hypr(w).is_some_and(|s| s.starts_with("ok")))
    }
    fn pointer(&mut self) -> Option<Point> {
        let p = hypr_json("cursorpos")?;
        Some(Point { x: p["x"].as_f64()?, y: p["y"].as_f64()? })
    }
}

// ---- The others with an open list -----------------------------------------------------------------------------------------

/// labwc, river, Wayfire, niri and more tell the titles, but not where the windows are.
#[derive(Default)]
struct List(Names);

impl Shell for List {
    fn windows(&mut self, wl: &mut Wl) -> Vec<Window> {
        wl.roundtrip(500);
        let screens = wl.screens();
        let mut all: Vec<_> = wl.tops.iter().collect();
        all.sort_by_key(|t| std::cmp::Reverse(t.1.seen));
        all.into_iter()
            .map(|(id, t)| {
                let mut on: Vec<_> = screens.iter().filter(|s| t.outputs.contains(&s.output)).collect();
                let (is, one) = (|s: u32| t.states.contains(&s), on.len() == 1);
                if on.is_empty() {
                    on = screens.iter().collect();
                }
                let mine = t.class.eq_ignore_ascii_case("glyphs");
                let told = Told {
                    id: id.to_string(),
                    title: Some(t.title.clone()),
                    kind: Some(t.class.clone()),
                    pid: if mine { std::os::unix::process::parent_id() } else { 0 },
                    at: around(on.iter().map(|s| &s.at)),
                    focused: is(2),
                    minimized: is(1),
                    full: is(3),
                };
                Window { loose: !((is(0) || is(3)) && one), ..info(&mut self.0, told) }
            })
            .collect()
    }
    fn focus(&mut self, id: &str, wl: &mut Wl) -> bool {
        let Some((id, t)) = id.parse::<u32>().ok().and_then(|id| Some((id, wl.tops.get(&id)?.clone()))) else { return false };
        if t.states.contains(&1) {
            wl.ask(id, "unset_minimized", &[]);
        }
        let seat = wl.seat();
        wl.ask(id, "activate", &[A::U(seat)]);
        let end = clock() + 400.0;
        while clock() < end {
            wl.pump(20);
            if wl.tops.get(&id).is_some_and(|t| t.states.contains(&2)) {
                return true;
            }
        }
        false
    }
    fn loose(&self) -> bool {
        true
    }
}

// ---- KDE ----------------------------------------------------------------------------------------------------------------

const KWIN: &str = "org.kde.KWin";
const SCRIPTS: &str = "org.kde.kwin.Scripting";

/// Runs inside of KWin, which offers that to programs, and tells what it sees there.
const WATCH: &str = r"
const all = () => (workspace.stackingOrder || workspace.clientList());
const active = () => (workspace.activeWindow !== undefined ? workspace.activeWindow : workspace.activeClient);
function here(w) {
  if (w.onAllDesktops) return true;
  const now = workspace.currentDesktop;
  return w.desktops && w.desktops.length !== undefined ? w.desktops.some((d) => (d.id || d) === (now.id || now)) || !w.desktops.length : w.desktop === now;
}
function tell() {
  const list = [], front = active();
  for (const w of all()) {
    if (w.desktopWindow || w.dock || w.specialWindow && !w.dialog || w.deleted) continue;
    const g = w.frameGeometry;
    list.push({ id: String(w.internalId), title: w.caption, kind: String(w.desktopFileName || w.resourceClass), pid: w.pid, box: { x: g.x, y: g.y, width: g.width, height: g.height }, focused: front === w, minimized: w.minimized || !here(w), full: Boolean(w.fullScreen) });
  }
  callDBus('TO', '/app/glyphs/Windows', 'app.glyphs.Windows', 'Windows', JSON.stringify(list));
}
// Moving a window changes it many times a second.
let calm = null;
try { calm = new QTimer(); calm.interval = 40; calm.singleShot = true; calm.timeout.connect(tell); } catch (e) { calm = null; }
const soon = () => { if (calm) { if (!calm.active) calm.start(); } else tell(); };
function follow(w) {
  for (const s of ['frameGeometryChanged', 'captionChanged', 'minimizedChanged', 'desktopsChanged', 'fullScreenChanged']) if (w[s] && w[s].connect) w[s].connect(soon);
}
for (const s of ['windowAdded', 'clientAdded']) if (workspace[s]) workspace[s].connect((w) => { follow(w); tell(); });
for (const s of ['windowRemoved', 'clientRemoved', 'windowActivated', 'clientActivated', 'currentDesktopChanged']) if (workspace[s]) workspace[s].connect(tell);
for (const w of all()) follow(w);
tell();
";
const WHERE: &str = r"
const where = () => callDBus('TO', '/app/glyphs/Windows', 'app.glyphs.Windows', 'Pointer', String(workspace.cursorPos.x), String(workspace.cursorPos.y));
workspace.cursorPosChanged.connect(where);
where();
";

#[derive(Default)]
struct Seen {
    /// Back to front, as KWin has them.
    list: Option<Value>,
    pointer: Option<Point>,
}
struct Kwin {
    names: Names,
    bus: Arc<Bus>,
    seen: Arc<(Mutex<Seen>, Condvar)>,
    folder: PathBuf,
    n: u32,
    main: String,
    following: String,
}

impl Kwin {
    fn open(bus: Arc<Bus>) -> Option<Kwin> {
        let kwin = bus.owner(KWIN);
        if kwin.is_empty() {
            return None;
        }
        let folder = runtime()?.join(format!("glyphs-kwin-{}", std::process::id()));
        std::fs::create_dir_all(&folder).ok()?;
        let seen: Arc<(Mutex<Seen>, Condvar)> = Arc::default();
        let to = seen.clone();
        bus.offer("/app/glyphs/Windows", move |m| {
            // Others may call here, too, but only KWin is listened to.
            if m.sender == kwin {
                let text = |i: usize| m.with.get(i).map(|v| v.text().to_owned()).unwrap_or_default();
                let mut s = to.0.lock().unwrap();
                if m.member == "Pointer" {
                    s.pointer = Some(Point { x: text(0).parse().unwrap_or(0.0), y: text(1).parse().unwrap_or(0.0) });
                } else {
                    s.list = serde_json::from_str(&text(0)).ok();
                }
                to.1.notify_all();
            }
            Some(Vec::new())
        });
        let mut k = Kwin { names: Names::default(), bus, seen, folder, n: 0, main: String::new(), following: String::new() };
        k.main = k.run(WATCH);
        (!k.main.is_empty() && k.until(1500, |s| s.list.is_some())).then_some(k)
    }

    fn run(&mut self, code: &str) -> String {
        self.n += 1;
        let name = format!("glyphs-{}-{}", std::process::id(), self.n);
        let file = self.folder.join(format!("{name}.js"));
        if std::fs::write(&file, code.replace("TO", self.bus.name())).is_err() {
            return String::new();
        }
        let id = self.bus.ask(KWIN, "/Scripting", SCRIPTS, "loadScript", &[file.to_string_lossy().as_ref().into(), name.as_str().into()], 3000).and_then(|v| v.first().map(|v| v.number())).unwrap_or(-1.0);
        if id < 0.0 {
            return String::new();
        }
        // Plasma 6 and Plasma 5.
        if self.bus.ask(KWIN, &format!("/Scripting/Script{id}"), "org.kde.kwin.Script", "run", &[], 2000).is_none() {
            self.bus.ask(KWIN, &format!("/{id}"), "org.kde.kwin.Script", "run", &[], 2000);
        }
        name
    }
    fn stop(&self, name: &str) {
        if !name.is_empty() {
            self.bus.ask(KWIN, "/Scripting", SCRIPTS, "unloadScript", &[name.into()], 300);
        }
    }
    fn until(&self, ms: u64, is: impl Fn(&Seen) -> bool) -> bool {
        let s = self.seen.0.lock().unwrap();
        !self.seen.1.wait_timeout_while(s, Duration::from_millis(ms), |s| !is(s)).unwrap().1.timed_out()
    }
}
impl Shell for Kwin {
    fn windows(&mut self, _: &mut Wl) -> Vec<Window> {
        let list = self.seen.0.lock().unwrap().list.clone().unwrap_or_default();
        serde_json::from_value::<Vec<Told>>(list).unwrap_or_default().into_iter().rev().map(|w| info(&mut self.names, w)).collect()
    }
    fn focus(&mut self, id: &str, _: &mut Wl) -> bool {
        if !re!(r"^\{?[0-9a-f-]{8,40}\}?$", "i").is(id) {
            return false;
        }
        let name = self.run(&format!("for (const w of (workspace.stackingOrder || workspace.clientList())) if (String(w.internalId) === '{id}') {{ w.minimized = false; if (workspace.activeWindow !== undefined) workspace.activeWindow = w; else workspace.activeClient = w; }}"));
        let ok = self.until(600, |s| s.list.as_ref().and_then(Value::as_array).is_some_and(|l| l.iter().any(|w| w["id"] == id && w["focused"] == true)));
        self.stop(&name);
        ok
    }
    fn pointer(&mut self) -> Option<Point> {
        self.seen.0.lock().unwrap().pointer
    }
    fn follow(&mut self, on: bool) {
        let old = std::mem::take(&mut self.following);
        self.stop(&old);
        if on {
            self.following = self.run(WHERE);
        }
    }
}
impl Drop for Kwin {
    fn drop(&mut self) {
        self.stop(&self.following);
        self.stop(&self.main);
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

// ---- GNOME --------------------------------------------------------------------------------------------------------------

/// The small extension that the user can allow. It is the only way in GNOME to know where windows are.
struct Gnome {
    names: Names,
    bus: Arc<Bus>,
    key: String,
    /// When GNOME is busy for a moment, there are still windows.
    known: Value,
    at: Option<Point>,
    asked: Instant,
    waiting: Option<Later>,
}

impl Gnome {
    fn open(bus: Arc<Bus>) -> Option<Gnome> {
        let key = Some(extension::key()).filter(|k| !k.is_empty())?;
        let mut g = Gnome { names: Names::default(), bus, key, known: Value::Null, at: None, asked: Instant::now(), waiting: None };
        g.known = g.list()?;
        Some(g)
    }
    fn call(&self, method: &str, more: &[V]) -> Later {
        self.bus.call("org.gnome.Shell", "/app/glyphs/Windows", "app.glyphs.Windows", method, &[&[self.key.as_str().into()], more].concat())
    }
    fn list(&self) -> Option<Value> {
        serde_json::from_str(self.call("Windows", &[]).wait(within(700))?.first()?.text()).ok()
    }
}
impl Shell for Gnome {
    fn windows(&mut self, _: &mut Wl) -> Vec<Window> {
        if let Some(l) = self.list() {
            self.known = l;
        }
        serde_json::from_value::<Vec<Told>>(self.known.clone()).unwrap_or_default().into_iter().map(|w| info(&mut self.names, w)).collect()
    }
    fn focus(&mut self, id: &str, _: &mut Wl) -> bool {
        if id.parse::<u64>().is_err() || self.call("Focus", &[id.into()]).wait(within(700)).is_none() {
            return false;
        }
        let end = within(600);
        while Instant::now() < end {
            if self.list().is_some_and(|l| l.as_array().is_some_and(|l| l.iter().any(|w| w["id"] == id && w["focused"] == true))) {
                return true;
            }
        }
        false
    }
    fn pointer(&mut self) -> Option<Point> {
        self.at
    }
    fn pump(&mut self) {
        let since = self.asked.elapsed().as_millis();
        if let Some(l) = &mut self.waiting {
            if let Some(answer) = l.ready() {
                self.waiting = None;
                // An answer that took long tells where it was, perhaps before Glyphs moved it.
                if let Some([x, y]) = answer.as_deref().filter(|_| since < 50) {
                    self.at = Some(Point { x: x.number(), y: y.number() });
                }
            } else if since < 800 {
                return;
            }
        }
        if since >= 30 {
            self.asked = Instant::now();
            self.waiting = Some(self.call("Pointer", &[]));
        }
    }
}

// ---- What screen readers know ---------------------------------------------------------------------------------------------

/// Works everywhere, but only tells which windows there are, and not where.
struct Reader {
    names: Names,
    bus: Arc<Bus>,
}

impl Shell for Reader {
    fn windows(&mut self, wl: &mut Wl) -> Vec<Window> {
        let at = around(wl.screens().iter().map(|s| &s.at));
        let until = within(800);
        let apps: Vec<_> = atspi::children(&self.bus, atspi::ROOT).into_iter().map(|a| {
            let pid = self.bus.call(DBUS, "/org/freedesktop/DBus", DBUS, "GetConnectionUnixProcessID", &[a.0.as_str().into()]);
            (atspi::name_later(&self.bus, &a), pid, atspi::children_later(&self.bus, &a), a)
        }).collect();
        let mut out = Vec::new();
        for (name, pid, kids, _) in apps {
            let name = atspi::name_of(name, until);
            if atspi::is_desktop(&name) {
                continue;
            }
            let pid = pid.wait(until).and_then(|v| v.first().map(|v| v.number() as u32)).unwrap_or(0);
            let kids: Vec<_> = atspi::children_of(kids, until).into_iter().take(40).map(|k| (atspi::name_later(&self.bus, &k), atspi::states_later(&self.bus, &k), k)).collect();
            for (title, states, k) in kids {
                let states = atspi::states_of(states, until);
                let active = states & atspi::ACTIVE != 0;
                if !active && states & atspi::SHOWING == 0 {
                    continue;
                }
                let told = Told { id: format!("{} {}", k.0, k.1), title: Some(atspi::name_of(title, until)), kind: Some(name.clone()), pid, at, focused: active, minimized: false, full: false };
                out.push(Window { loose: true, ..info(&mut self.names, told) });
            }
        }
        out.sort_by_key(|w| !w.focused);
        out
    }
    /// There is nobody who could bring one forward for us.
    fn focus(&mut self, id: &str, wl: &mut Wl) -> bool {
        self.windows(wl).iter().any(|w| w.id == id && w.focused)
    }
    fn loose(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sway_tells_its_windows_as_a_tree() {
        let w = |id: u32, focused: bool, visible: bool| json!({ "id": id, "name": format!("Window {id}"), "app_id": "org.gnome.TextEditor", "pid": 9, "focused": focused, "visible": visible, "rect": { "x": 100, "y": 50, "width": 800, "height": 600 }, "window_rect": { "x": 2, "y": 20, "width": 796, "height": 578 } });
        let tree = json!({ "id": 1, "nodes": [{ "id": 2, "focus": [5, 4], "nodes": [w(4, false, true), w(5, true, true)], "floating_nodes": [w(6, false, false)] }] });
        let mut all = Vec::new();
        Sway::walk(&tree, &mut all);
        let all: Vec<Window> = all.into_iter().map(|w| info(&mut Names::default(), w)).collect();
        // One that nobody knows about in the order still comes.
        assert_eq!(all.iter().map(|w| w.id.as_str()).filter(|i| *i != "6").collect::<Vec<_>>(), ["5", "4"]);
        let five = all.iter().find(|w| w.id == "5").unwrap();
        assert_eq!((five.bounds, five.focused, five.title.as_str()), (Rect { x: 102.0, y: 70.0, width: 796.0, height: 578.0 }, true, "Window 5"));
        assert!(all.iter().find(|w| w.id == "6").unwrap().minimized);
    }

    #[test]
    fn what_a_script_tells_can_be_read() {
        let t: Vec<Told> = serde_json::from_value(json!([{ "id": "{a}", "title": "A\n b", "kind": null, "pid": 0, "box": { "x": 1.5, "y": 2, "width": 3, "height": 4 }, "focused": true, "minimized": false, "full": true }])).unwrap();
        let w = info(&mut Names::default(), t.into_iter().next().unwrap());
        assert_eq!((w.title.as_str(), w.name.as_str(), w.app.as_str(), w.full, w.loose), ("A b", "A b", "A b", true, false));
    }
}
