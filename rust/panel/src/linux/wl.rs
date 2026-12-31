//! A small Wayland client. It speaks the protocol itself, and only uses what the desktop offers to everybody.
//!
//! What is sent and heard is described by one letter each, as in libwayland: u and i are numbers, f a number with a
//! fraction, s text, o something known already, n something new, a a list of bytes, h an open file.
use super::socket;
use crate::{mind::calls::Point, mind::ui::Rect};
use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    os::{
        fd::{AsRawFd, OwnedFd, RawFd},
        unix::net::UnixStream,
    },
    path::PathBuf,
    sync::OnceLock,
    time::Instant,
};

type Words = &'static [(&'static str, &'static str)];

/// The messages of each interface, in the order that gives them their numbers: what we ask, and what we are told.
const SPEECH: &[(&str, Words, Words)] = &[
    ("wl_display", &[("sync", "n"), ("get_registry", "n")], &[("error", "ous"), ("delete_id", "u")]),
    ("wl_registry", &[("bind", "usun")], &[("global", "usu"), ("global_remove", "u")]),
    ("wl_callback", &[], &[("done", "u")]),
    ("wl_shm", &[("create_pool", "nhi")], &[("format", "u")]),
    ("wl_shm_pool", &[("create_buffer", "niiiiu"), ("destroy", ""), ("resize", "i")], &[]),
    ("wl_buffer", &[("destroy", "")], &[("release", "")]),
    ("wl_seat", &[("get_pointer", "n"), ("get_keyboard", "n"), ("get_touch", "n"), ("release", "")], &[("capabilities", "u"), ("name", "s")]),
    ("wl_keyboard", &[("release", "")], &[("keymap", "uhu"), ("enter", "uoa"), ("leave", "uo"), ("key", "uuuu"), ("modifiers", "uuuuu"), ("repeat_info", "ii")]),
    // Never asked for its events. It only stands for the mouse of the user.
    (
        "wl_pointer",
        &[("set_cursor", "uoii"), ("release", "")],
        &[("enter", "uoff"), ("leave", "uo"), ("motion", "uff"), ("button", "uuuu"), ("axis", "uuf"), ("frame", ""), ("axis_source", "u"), ("axis_stop", "uu"), ("axis_discrete", "ui"), ("axis_value120", "ui"), ("axis_relative_direction", "uu")],
    ),
    ("wl_output", &[("release", "")], &[("geometry", "iiiiissi"), ("mode", "uiii"), ("done", ""), ("scale", "i"), ("name", "s"), ("description", "s")]),
    ("zxdg_output_manager_v1", &[("destroy", ""), ("get_xdg_output", "no")], &[]),
    ("zxdg_output_v1", &[("destroy", "")], &[("logical_position", "ii"), ("logical_size", "ii"), ("done", ""), ("name", "s"), ("description", "s")]),
    ("zwlr_virtual_pointer_manager_v1", &[("create_virtual_pointer", "on"), ("destroy", ""), ("create_virtual_pointer_with_output", "oon")], &[]),
    (
        "zwlr_virtual_pointer_v1",
        &[("motion", "uff"), ("motion_absolute", "uuuuu"), ("button", "uuu"), ("axis", "uuf"), ("frame", ""), ("axis_source", "u"), ("axis_stop", "uu"), ("axis_discrete", "uufi"), ("destroy", "")],
        &[],
    ),
    ("zwp_virtual_keyboard_manager_v1", &[("create_virtual_keyboard", "on")], &[]),
    ("zwp_virtual_keyboard_v1", &[("keymap", "uhu"), ("key", "uuu"), ("modifiers", "uuuu"), ("destroy", "")], &[]),
    ("zwlr_screencopy_manager_v1", &[("capture_output", "nio"), ("capture_output_region", "nioiiii"), ("destroy", "")], &[]),
    (
        "zwlr_screencopy_frame_v1",
        &[("copy", "o"), ("destroy", ""), ("copy_with_damage", "o")],
        &[("buffer", "uuuu"), ("flags", "u"), ("ready", "uuu"), ("failed", ""), ("damage", "uuuu"), ("linux_dmabuf", "uuu"), ("buffer_done", "")],
    ),
    ("ext_output_image_capture_source_manager_v1", &[("create_source", "no"), ("destroy", "")], &[]),
    ("ext_image_capture_source_v1", &[("destroy", "")], &[]),
    ("ext_image_copy_capture_manager_v1", &[("create_session", "nou"), ("create_pointer_cursor_session", "noo"), ("destroy", "")], &[]),
    ("ext_image_copy_capture_cursor_session_v1", &[("destroy", ""), ("get_capture_session", "n")], &[("enter", ""), ("leave", ""), ("position", "ii"), ("hotspot", "ii")]),
    ("zwlr_foreign_toplevel_manager_v1", &[("stop", "")], &[("toplevel", "n"), ("finished", "")]),
    (
        TOP,
        &[("set_maximized", ""), ("unset_maximized", ""), ("set_minimized", ""), ("unset_minimized", ""), ("activate", "o"), ("close", ""), ("set_rectangle", "oiiii"), ("destroy", "")],
        &[("title", "s"), ("app_id", "s"), ("output_enter", "o"), ("output_leave", "o"), ("state", "a"), ("done", ""), ("closed", ""), ("parent", "o")],
    ),
    ("ext_idle_notifier_v1", &[("destroy", ""), ("get_idle_notification", "nuo"), ("get_input_idle_notification", "nuo")], &[]),
    ("ext_idle_notification_v1", &[("destroy", "")], &[("idled", ""), ("resumed", "")]),
    ("zwp_input_method_manager_v2", &[("get_input_method", "on"), ("destroy", "")], &[]),
    (
        "zwp_input_method_v2",
        &[("commit_string", "s"), ("set_preedit_string", "sii"), ("delete_surrounding_text", "uu"), ("commit", "u"), ("get_input_popup_surface", "no"), ("grab_keyboard", "n"), ("destroy", "")],
        &[("activate", ""), ("deactivate", ""), ("surrounding_text", "suu"), ("text_change_cause", "u"), ("content_type", "uu"), ("done", ""), ("unavailable", "")],
    ),
    ("zwp_input_method_keyboard_grab_v2", &[("release", "")], &[("keymap", "uhu"), ("key", "uuuu"), ("modifiers", "uuuuu"), ("repeat_info", "ii")]),
    // Only used by the tests, to be somebody else at the desk.
    (
        "org_kde_kwin_fake_input",
        &[("authenticate", "ss"), ("pointer_motion", "ff"), ("button", "uu"), ("axis", "uf"), ("touch_down", "uff"), ("touch_motion", "uff"), ("touch_up", "u"), ("touch_cancel", ""), ("touch_frame", ""), ("pointer_motion_absolute", "ff"), ("keyboard_key", "uu")],
        &[],
    ),
];
const TOP: &str = "zwlr_foreign_toplevel_handle_v1";

fn speech(kind: &str) -> &'static (&'static str, Words, Words) {
    SPEECH.iter().find(|s| s.0 == kind).unwrap_or(&("", &[], &[]))
}

/// Milliseconds since this program first asked. Everything that is compared here uses this clock.
pub fn clock() -> f64 {
    static BEGAN: OnceLock<Instant> = OnceLock::new();
    BEGAN.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0
}

/// Something to send.
pub enum A<'a> {
    U(u32),
    I(i32),
    F(f64),
    S(&'a str),
    /// Something new of this kind. It gets its number with the message that tells the desktop about it, because the desktop
    /// hangs up when it hears of a number before it has heard of the one below.
    New(&'static str),
    H(RawFd),
}
/// Something that came.
#[derive(Debug)]
pub enum Got {
    N(f64),
    S(String),
    A(Vec<u8>),
    H(OwnedFd),
}

/// What the desktop has told.
#[derive(Debug)]
pub struct Heard {
    pub id: u32,
    pub kind: &'static str,
    pub what: &'static str,
    pub with: Vec<Got>,
    /// When it came.
    pub at: f64,
}
impl Heard {
    pub fn n(&self, i: usize) -> f64 {
        if let Some(Got::N(n)) = self.with.get(i) { *n } else { 0.0 }
    }
    fn i(&self, i: usize) -> i32 {
        self.n(i) as i32
    }
    fn s(&self, i: usize) -> String {
        if let Some(Got::S(s)) = self.with.get(i) { s.clone() } else { String::new() }
    }
}

fn unpack(letters: &str, body: &[u8], files: &mut VecDeque<OwnedFd>) -> Option<Vec<Got>> {
    let mut at = 0;
    let word = |at: &mut usize| -> Option<[u8; 4]> {
        let w = body.get(*at..*at + 4)?.try_into().ok()?;
        *at += 4;
        Some(w)
    };
    let mut out = Vec::new();
    for l in letters.chars() {
        out.push(match l {
            'h' => Got::H(files.pop_front()?),
            's' | 'a' => {
                let n = u32::from_ne_bytes(word(&mut at)?) as usize;
                let b = body.get(at..at.checked_add(n)?)?;
                at += n.next_multiple_of(4);
                if l == 's' { Got::S(String::from_utf8_lossy(b.strip_suffix(&[0]).unwrap_or(b)).into_owned()) } else { Got::A(b.to_vec()) }
            }
            'i' => Got::N(i32::from_ne_bytes(word(&mut at)?).into()),
            'f' => Got::N(i32::from_ne_bytes(word(&mut at)?) as f64 / 256.0),
            _ => Got::N(u32::from_ne_bytes(word(&mut at)?).into()),
        });
    }
    Some(out)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Screen {
    pub output: u32,
    /// The part of it that says where it lies.
    place: u32,
    pub name: String,
    /// Where it lies, counted as windows count, which differs from the pixels on a sharp screen.
    pub at: Rect,
    pub pixels: (i32, i32),
    pub scale: i32,
    turned: i32,
}

/// A window, as the desktops tell that have an open list of them.
#[derive(Clone, Debug, Default)]
pub struct Top {
    pub title: String,
    pub class: String,
    pub states: Vec<u32>,
    pub outputs: HashSet<u32>,
    /// Counts up whenever one gets the keyboard.
    pub seen: u32,
}

pub struct Wl {
    line: UnixStream,
    kinds: HashMap<u32, &'static str>,
    free: Vec<u32>,
    next: u32,
    rest: Vec<u8>,
    files: VecDeque<OwnedFd>,
    /// What the desktop offers.
    offers: HashMap<String, (u32, u32)>,
    bound: HashMap<&'static str, u32>,
    outputs: BTreeMap<u32, Screen>,
    pub tops: BTreeMap<u32, Top>,
    turn: u32,
    /// Whether there is a mouse and a keyboard, once the seat was asked for.
    pub has: u32,
    heard: Vec<Heard>,
    /// Why it hung up.
    pub gone: String,
}

const DISPLAY: u32 = 1;
const REGISTRY: u32 = 2;
/// Numbers from here on are given by the desktop.
const THEIRS: u32 = 0xff00_0000;

impl Wl {
    pub fn open() -> Option<Wl> {
        let name = PathBuf::from(std::env::var_os("WAYLAND_DISPLAY").filter(|n| !n.is_empty()).unwrap_or_else(|| "wayland-0".into()));
        let path = if name.is_absolute() { name } else { PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join(name) };
        let line = UnixStream::connect(path).ok()?;
        line.set_nonblocking(true).ok()?;
        let mut w = Wl {
            line,
            kinds: HashMap::from([(DISPLAY, "wl_display")]),
            free: Vec::new(),
            next: 2,
            rest: Vec::new(),
            files: VecDeque::new(),
            offers: HashMap::new(),
            bound: HashMap::new(),
            outputs: BTreeMap::new(),
            tops: BTreeMap::new(),
            turn: 0,
            has: 0,
            heard: Vec::new(),
            gone: String::new(),
        };
        w.ask(DISPLAY, "get_registry", &[A::New("wl_registry")]);
        w.roundtrip(3000);
        w.place_outputs();
        w.roundtrip(3000).then_some(w)
    }

    // ---- Talking ----------------------------------------------------------------------------------------------------

    /// Says something to one of the things that the desktop knows. Gives the number of what is new, if something is.
    pub fn ask(&mut self, thing: u32, what: &str, with: &[A]) -> u32 {
        let Some((code, letters)) = self.kinds.get(&thing).and_then(|k| speech(k).1.iter().position(|a| a.0 == what).map(|i| (i, speech(k).1[i].1))) else { return 0 };
        debug_assert_eq!(letters.len(), with.len(), "{what}");
        let (mut body, mut files, mut new) = (Vec::new(), Vec::new(), 0);
        for a in with {
            match a {
                A::U(n) => body.extend(n.to_ne_bytes()),
                A::I(n) => body.extend(n.to_ne_bytes()),
                A::F(n) => body.extend(((n * 256.0).round() as i32).to_ne_bytes()),
                A::S(s) => {
                    body.extend((s.len() as u32 + 1).to_ne_bytes());
                    body.extend(s.as_bytes());
                    body.push(0);
                    body.resize(body.len().next_multiple_of(4), 0);
                }
                A::New(kind) => {
                    new = self.free.pop().unwrap_or_else(|| {
                        self.next += 1;
                        self.next - 1
                    });
                    self.kinds.insert(new, kind);
                    body.extend(new.to_ne_bytes());
                }
                A::H(f) => files.push(*f),
            }
        }
        let mut all = thing.to_ne_bytes().to_vec();
        all.extend((((body.len() as u32 + 8) << 16) | code as u32).to_ne_bytes());
        all.extend(body);
        if self.gone.is_empty() && socket::send(&self.line, &all, &files).is_err() {
            // What it had to say about it may still be there.
            self.pump(0);
            if self.gone.is_empty() {
                self.gone = "it does not listen anymore".into();
            }
        }
        if thing >= THEIRS && what == "destroy" {
            self.kinds.remove(&thing);
        }
        new
    }

    pub fn fd(&self) -> RawFd {
        self.line.as_raw_fd()
    }

    /// Takes in what has come, after waiting for it at most that long.
    pub fn pump(&mut self, ms: u64) {
        if ms > 0 && self.gone.is_empty() {
            socket::wait(self.fd(), ms, false);
        }
        let mut b = [0; 1 << 16];
        while self.gone.is_empty() {
            let mut files = Vec::new();
            match socket::receive(&self.line, &mut b, &mut files) {
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return,
                Ok(n) if n > 0 => {
                    self.files.extend(files);
                    self.rest.extend_from_slice(&b[..n]);
                    self.sort();
                }
                _ => self.gone = "it ended".into(),
            }
        }
    }

    fn sort(&mut self) {
        let (all, mut at) = (std::mem::take(&mut self.rest), 0);
        while let Some(head) = all.get(at..at + 8) {
            let word = |i: usize| u32::from_ne_bytes([head[i], head[i + 1], head[i + 2], head[i + 3]]);
            let (id, size, code) = (word(0), (word(4) >> 16) as usize, (word(4) & 0xffff) as usize);
            let Some(body) = (size >= 8).then(|| all.get(at + 8..at + size)).flatten() else { break };
            at += size;
            let Some((kind, _, tells)) = self.kinds.get(&id).map(|k| speech(k)) else { continue };
            let Some(with) = tells.get(code).and_then(|t| unpack(t.1, body, &mut self.files)) else { continue };
            self.hear(Heard { id, kind, what: tells[code].0, with, at: clock() });
        }
        self.rest = all[at..].to_vec();
    }

    /// What this looks after itself. Everything else waits for whoever takes it.
    fn hear(&mut self, e: Heard) {
        match (e.kind, e.what) {
            ("wl_display", "error") => self.gone = format!("{} ({})", e.s(2), e.n(1)),
            ("wl_display", _) => {
                let id = e.n(0) as u32;
                self.kinds.remove(&id);
                self.free.push(id);
            }
            ("wl_registry", "global") => {
                let (name, kind, version) = (e.n(0) as u32, e.s(1), e.n(2) as u32);
                if kind == "wl_output" {
                    let output = self.bind_as(name, "wl_output", version.min(4));
                    self.outputs.insert(name, Screen { output, scale: 1, ..Screen::default() });
                    self.place_outputs();
                } else {
                    self.offers.entry(kind).or_insert((name, version));
                }
            }
            ("wl_registry", _) => {
                let name = e.n(0) as u32;
                self.outputs.remove(&name);
                self.offers.retain(|_, o| o.0 != name);
            }
            ("wl_output" | "zxdg_output_v1", what) => {
                let Some(s) = self.outputs.values_mut().find(|s| s.output == e.id || s.place == e.id) else { return };
                match what {
                    // Only where nothing better tells the place.
                    "geometry" => {
                        if s.place == 0 {
                            (s.at.x, s.at.y) = (e.n(0), e.n(1));
                        }
                        s.turned = e.i(7);
                    }
                    "mode" if e.i(0) & 1 != 0 => s.pixels = (e.i(1), e.i(2)),
                    "scale" => s.scale = e.i(0).max(1),
                    "name" => s.name = e.s(0),
                    "logical_position" => (s.at.x, s.at.y) = (e.n(0), e.n(1)),
                    "logical_size" => (s.at.width, s.at.height) = (e.n(0), e.n(1)),
                    _ => {}
                }
            }
            ("wl_seat", "capabilities") => {
                self.has = e.n(0) as u32;
                self.heard.push(e);
            }
            ("zwlr_foreign_toplevel_manager_v1", "toplevel") => {
                let id = e.n(0) as u32;
                self.kinds.insert(id, TOP);
                self.tops.insert(id, Top::default());
            }
            (TOP, what) => {
                let Some(t) = self.tops.get_mut(&e.id) else { return };
                match what {
                    "title" => t.title = e.s(0),
                    "app_id" => t.class = e.s(0),
                    "output_enter" => _ = t.outputs.insert(e.n(0) as u32),
                    "output_leave" => _ = t.outputs.remove(&(e.n(0) as u32)),
                    "state" => {
                        if let Some(Got::A(b)) = e.with.first() {
                            t.states = b.as_chunks::<4>().0.iter().map(|w| u32::from_ne_bytes(*w)).collect();
                        }
                        if t.states.contains(&2) {
                            self.turn += 1;
                            t.seen = self.turn;
                        }
                    }
                    "closed" => {
                        self.tops.remove(&e.id);
                        self.ask(e.id, "destroy", &[]);
                    }
                    _ => {}
                }
            }
            _ => self.heard.push(e),
        }
    }

    /// What has been told since the last time.
    pub fn take(&mut self) -> Vec<Heard> {
        std::mem::take(&mut self.heard)
    }

    /// Its answer, "done", comes when everything that was asked before has been answered.
    pub fn sync(&mut self) -> u32 {
        self.ask(DISPLAY, "sync", &[A::New("wl_callback")])
    }
    /// Waits until everything that was asked has been answered.
    pub fn roundtrip(&mut self, ms: u64) -> bool {
        let (back, end) = (self.sync(), clock() + ms as f64);
        loop {
            if let Some(i) = self.heard.iter().position(|e| e.id == back && e.kind == "wl_callback") {
                self.heard.remove(i);
                return true;
            }
            let left = end - clock();
            if left <= 0.0 || !self.gone.is_empty() {
                return false;
            }
            self.pump(left.ceil() as u64);
        }
    }

    // ---- What it has ------------------------------------------------------------------------------------------------

    fn bind_as(&mut self, name: u32, kind: &'static str, version: u32) -> u32 {
        self.ask(REGISTRY, "bind", &[A::U(name), A::S(kind), A::U(version), A::New(kind)])
    }
    /// One of the things that the desktop offers, in the newest version that is spoken here.
    pub fn bind(&mut self, kind: &'static str, version: u32) -> Option<u32> {
        if let Some(id) = self.bound.get(kind) {
            return Some(*id);
        }
        let (name, has) = *self.offers.get(kind)?;
        let id = self.bind_as(name, kind, version.min(has));
        self.bound.insert(kind, id);
        Some(id)
    }
    pub fn offers(&self, kind: &str) -> bool {
        self.version(kind) > 0
    }
    pub fn version(&self, kind: &str) -> u32 {
        self.offers.get(kind).map_or(0, |o| o.1)
    }
    /// The mouse and the keyboard of whoever sits there.
    pub fn seat(&mut self) -> u32 {
        self.bind("wl_seat", 1).unwrap_or(0)
    }

    fn place_outputs(&mut self) {
        let Some(manager) = self.bind("zxdg_output_manager_v1", 3) else { return };
        let new: Vec<(u32, u32)> = self.outputs.iter().filter(|s| s.1.place == 0).map(|s| (*s.0, s.1.output)).collect();
        for (name, output) in new {
            let place = self.ask(manager, "get_xdg_output", &[A::New("zxdg_output_v1"), A::U(output)]);
            if let Some(s) = self.outputs.get_mut(&name) {
                s.place = place;
            }
        }
    }

    pub fn screens(&self) -> Vec<Screen> {
        let all = self.outputs.values().filter(|s| s.pixels.0 > 0).cloned();
        all.map(|mut s| {
            if s.at.width == 0.0 {
                let (w, h) = if s.turned % 2 == 1 { (s.pixels.1, s.pixels.0) } else { s.pixels };
                (s.at.width, s.at.height) = ((w as f64 / s.scale as f64).round(), (h as f64 / s.scale as f64).round());
            }
            s
        })
        .collect()
    }
}

/// The box around all of these.
pub fn around<'a>(all: impl IntoIterator<Item = &'a Rect>) -> Rect {
    let mut out: Option<(f64, f64, f64, f64)> = None;
    for r in all {
        let (l, t, rr, b) = out.unwrap_or((r.x, r.y, r.x + r.width, r.y + r.height));
        out = Some((l.min(r.x), t.min(r.y), rr.max(r.x + r.width), b.max(r.y + r.height)));
    }
    let (l, t, r, b) = out.unwrap_or_default();
    Rect { x: l, y: t, width: r - l, height: b - t }
}
pub fn holds(r: Rect, p: Point) -> bool {
    p.x >= r.x && p.y >= r.y && p.x < r.x + r.width && p.y < r.y + r.height
}

/// Between the numbers of Wayland and those of the X server beside it. Our own windows are X windows there, too, so all
/// places that are handed out are those of X. On a sharp screen they are larger than those that Wayland counts in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    left: f64,
    top: f64,
    k: f64,
}
impl Scale {
    /// `wide`: how wide everything is on the X server.
    pub fn of(screens: &[Screen], wide: Option<f64>) -> Scale {
        let all = around(screens.iter().map(|s| &s.at));
        let k = if all.width > 0.0 { wide.unwrap_or(all.width) / all.width } else { 1.0 };
        // Differences of a pixel come from rounding.
        Scale { left: all.x, top: all.y, k: if (k - 1.0).abs() < 0.01 { 1.0 } else { k } }
    }
    pub fn inside(&self, p: Point) -> Point {
        Point { x: p.x / self.k + self.left, y: p.y / self.k + self.top }
    }
    pub fn outside(&self, p: Point) -> Point {
        Point { x: (p.x - self.left) * self.k, y: (p.y - self.top) * self.k }
    }
    pub fn rect(&self, r: Rect) -> Rect {
        let p = self.outside(Point { x: r.x, y: r.y });
        Rect { x: p.x.round(), y: p.y.round(), width: (r.width * self.k).round(), height: (r.height * self.k).round() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A desktop that offers a seat and one screen.
    fn desktop(line: UnixStream) {
        let tell = |id: u32, code: u32, body: &[u8]| {
            let mut b = id.to_ne_bytes().to_vec();
            b.extend((((body.len() as u32 + 8) << 16) | code).to_ne_bytes());
            b.extend(body);
            socket::send(&line, &b, &[]).unwrap();
        };
        let words = |w: &[u32]| w.iter().flat_map(|w| w.to_ne_bytes()).collect::<Vec<u8>>();
        let text = |s: &str| {
            let mut b = (s.len() as u32 + 1).to_ne_bytes().to_vec();
            b.extend(s.as_bytes());
            b.resize((b.len() + 1).next_multiple_of(4), 0);
            b
        };
        let (mut all, mut b) = (Vec::new(), [0; 4096]);
        while let Ok(n) = socket::receive(&line, &mut b, &mut Vec::new()) {
            if n == 0 {
                return;
            }
            all.extend_from_slice(&b[..n]);
            while all.len() >= 8 {
                let w = |i: usize| u32::from_ne_bytes(all[i..i + 4].try_into().unwrap());
                let (id, code, size) = (w(0), w(4) & 0xffff, (w(4) >> 16) as usize);
                match (id, code) {
                    (1, 1) => {
                        for (name, kind, version) in [(7, "wl_seat", 9), (8, "wl_output", 3)] {
                            tell(2, 0, &[words(&[name]), text(kind), words(&[version])].concat());
                        }
                    }
                    (2, 0) if w(8) == 8 => {
                        let new = w(size - 4);
                        tell(new, 1, &words(&[1, 3840, 2160, 60000]));
                        tell(new, 3, &words(&[2]));
                    }
                    (1, 0) => {
                        tell(w(8), 0, &words(&[0]));
                        tell(1, 1, &words(&[w(8)]));
                    }
                    _ => {}
                }
                all.drain(..size);
            }
        }
    }

    #[test]
    fn it_talks_to_a_desktop() {
        let dir = std::env::temp_dir().join(format!("glyphs-wl-{}", std::process::id()));
        let _ = std::fs::remove_file(&dir);
        let there = std::os::unix::net::UnixListener::bind(&dir).unwrap();
        std::thread::spawn(move || desktop(there.accept().unwrap().0));
        // Nobody else in this program reads it: the tests for a real desktop run in a program of their own.
        let mut w = {
            let line = UnixStream::connect(&dir).unwrap();
            line.set_nonblocking(true).unwrap();
            let mut w = Wl { line, kinds: HashMap::from([(DISPLAY, "wl_display")]), free: vec![], next: 2, rest: vec![], files: VecDeque::new(), offers: HashMap::new(), bound: HashMap::new(), outputs: BTreeMap::new(), tops: BTreeMap::new(), turn: 0, has: 0, heard: vec![], gone: String::new() };
            w.ask(DISPLAY, "get_registry", &[A::New("wl_registry")]);
            assert!(w.roundtrip(3000) && w.roundtrip(3000));
            w
        };
        std::fs::remove_file(dir).unwrap();
        let s = w.screens();
        assert_eq!((s.len(), s[0].at.width, s[0].pixels, w.version("wl_seat")), (1, 1920.0, (3840, 2160), 9));
        assert!(w.seat() > 2 && w.bind("wl_shm", 1).is_none());
        let k = Scale::of(&s, Some(3840.0));
        assert_eq!((k.inside(Point { x: 200.0, y: 100.0 }), k.outside(Point { x: 1.0, y: 2.0 })), (Point { x: 100.0, y: 50.0 }, Point { x: 2.0, y: 4.0 }));
    }

    #[test]
    fn what_comes_is_taken_apart() {
        let body = [&5u32.to_ne_bytes()[..], b"\x03\0\0\0ab\0\0", &(-256i32).to_ne_bytes()].concat();
        let g = unpack("usf", &body, &mut VecDeque::new()).unwrap();
        assert!(matches!(&g[..], [Got::N(5.0), Got::S(s), Got::N(-1.0)] if s == "ab"), "{g:?}");
        assert!(unpack("us", &body[..9], &mut VecDeque::new()).is_none() && unpack("h", &[], &mut VecDeque::new()).is_none());
        let r = |x, y| Rect { x, y, width: 10.0, height: 10.0 };
        assert_eq!(around(&[r(-5.0, 0.0), r(5.0, 5.0)]), Rect { x: -5.0, y: 0.0, width: 20.0, height: 15.0 });
        assert!(holds(r(0.0, 0.0), Point { x: 9.9, y: 0.0 }) && !holds(r(0.0, 0.0), Point { x: 10.0, y: 0.0 }));
    }
}
