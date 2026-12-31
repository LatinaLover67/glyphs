//! Input on Wayland. Glyphs' own windows are X11 windows there, too, which every desktop shows, so the numbers of places
//! handed out here are those of X11.
//!
//! Sway, Hyprland, labwc, river, Wayfire, niri and others offer a mouse and a keyboard to every program in the session.
//! GNOME, KDE and others give them through one question to the user, together with the picture of the screen.
use super::{
    access,
    bus::{Bus, V, options, tracing},
    ears::{Ears, Idle, Notice, SLOW},
    keymap::{Keymap, Layout, SHIFT, code, mask},
    portal::{Portal, of},
    shells::{Shell, find},
    socket,
    wl::{A, Heard, Scale, Wl, around, clock, holds},
    x::{X, kde},
};
use crate::{
    act::{Did, Done, Driver, Granted, Kind},
    app::only::runtime,
    mind::{
        calls::{Button, Point},
        js::re,
        ui::{Rect, Window},
    },
};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    fs::DirBuilder,
    hash::{BuildHasher, RandomState},
    os::{
        fd::AsRawFd,
        unix::{
            fs::{DirBuilderExt, FileExt},
            net::{UnixListener, UnixStream},
        },
    },
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, TryRecvError, channel},
    time::Duration,
};

/// After working for this long, it stops for a moment to hear whether the user wants something. Typing goes in short bursts,
/// with more time to listen than to type. Where its own doings come back one after the other, the bursts are shorter than
/// anybody presses a key.
const BREATH: f64 = 500.0;
const BURST: f64 = 40.0;
const BURST_SURE: f64 = 12.0;
/// So long it listens then: to become quiet takes a part of that.
const LISTEN: u64 = 130;
const LISTEN_SURE: u64 = 80;
/// So long the consent of the system is kept when nobody uses it. A task that follows then begins at once.
const KEEP: f64 = 8000.0;
/// The desktop talks to us even when nobody listens, and hangs up when too much of it has piled up.
const DRAIN: Duration = Duration::from_secs(1);
/// While the part that looks at the screen is about to come for the picture.
const LOOK: Duration = Duration::from_millis(12);

const NOTHING: &str = "This desktop does not let any app see the screen or use the mouse and the keyboard, so Glyphs can only open things here. It works on GNOME, KDE Plasma, Sway, Hyprland and most others.";
const DEAF: &str = "This desktop does not tell when you use the mouse or the keyboard, so you could not interrupt Glyphs. That is why it only opens things here.";
const REFUSED: &str = "You did not allow Glyphs to use the screen, the mouse and the keyboard, so it cannot do this.";
const ALONE: &str = "The system only shared the screen. Try again, and also switch on “Allow Remote Interaction” in the question of the system.";
const SILENT: &str = "The system did not answer when Glyphs asked for the screen. Log out and in again, and try once more.";
const LATE: &str = "The desktop did not take that.";

const POINTER: &str = "zwlr_virtual_pointer_v1";
const KEYBOARD: &str = "zwp_virtual_keyboard_v1";
const POINTERS: &str = "zwlr_virtual_pointer_manager_v1";
const KEYBOARDS: &str = "zwp_virtual_keyboard_manager_v1";
const NOTIFIER: &str = "ext_idle_notifier_v1";
const METHODS: &str = "zwp_input_method_manager_v2";
const METHOD: &str = "zwp_input_method_v2";
const GRAB: &str = "zwp_input_method_keyboard_grab_v2";
const REMOTE: &str = "RemoteDesktop";

/// As Linux itself counts them.
fn number(b: Button) -> u32 {
    match b {
        Button::Left => 0x110,
        Button::Right => 0x111,
        Button::Middle => 0x112,
    }
}
fn random(below: u64) -> u64 {
    RandomState::new().hash_one(0) % below.max(1)
}
/// KDE up to 6.8 takes a notch of the wheel for one pixel. This many are one. Its smooth way is no help, there up is down.
fn notch_in_kde(about: &str) -> i32 {
    let Some(h) = re!(r"KWin version: (\d+)\.(\d+)\.(\d+)").get(about) else { return 15 };
    let n = |i: usize| h.n(i).and_then(|t| t.parse::<u32>().ok()).unwrap_or(0);
    if (n(1), n(2), n(3)) >= (6, 8, 80) { 1 } else { 15 }
}

/// One shared screen.
#[derive(Clone, Debug)]
struct Stream {
    node: u32,
    at: Rect,
}
/// What came of asking the desktop.
struct Opened {
    session: String,
    streams: Vec<Stream>,
    token: Option<String>,
    why: &'static str,
}

/// Asks for the mouse, the keyboard and the picture. Takes as long as the user thinks about it.
fn ask_portal(p: &Portal, token: &str, over: &str, blind: bool) -> Opened {
    let no = |why| Opened { session: String::new(), streams: Vec::new(), token: None, why };
    let Some(session) = p.session(REMOTE) else { return no(SILENT) };
    let mut devices = vec![("types", V::U(3))];
    if p.get(REMOTE, "version") >= 2 {
        devices.push(("persist_mode", V::U(2)));
        if !token.is_empty() {
            devices.push(("restore_token", token.into()));
        }
    }
    let mut sources = vec![("types", V::U(1)), ("multiple", V::B(true))];
    if p.get("ScreenCast", "AvailableCursorModes") & 4 != 0 {
        sources.push(("cursor_mode", V::U(4)));
    }
    let id = [of(&session)];
    let chosen = p.request(REMOTE, "SelectDevices", &id, &devices, 10_000).is_some() && p.request("ScreenCast", "SelectSources", &id, &sources, 10_000).is_some();
    let started = if chosen { p.request(REMOTE, "Start", &[of(&session), over.into()], &[], access::THINKING_MS) } else { None };
    let Some(s) = started else {
        p.close(&session);
        return no(REFUSED);
    };
    if s.get("devices").map_or(0, |d| d.number() as u32) & 3 != 3 {
        p.close(&session);
        return no(ALONE);
    }
    let pair = |v: Option<&V>| v.map_or((0.0, 0.0), |v| (v.bare().at(0).number(), v.bare().at(1).number()));
    let streams = s.get("streams").map(|l| l.bare().list().to_vec()).unwrap_or_default();
    let streams = streams.iter().map(|s| {
        let ((x, y), (width, height)) = (pair(s.at(1).get("position")), pair(s.at(1).get("size")));
        Stream { node: s.at(0).number() as u32, at: Rect { x, y, width, height } }
    });
    let streams = streams.collect();
    // GNOME plugs in a mouse and a keyboard for us with the first use of each. Apps that knew none before miss that one, so
    // it is spent on nothing.
    p.tell(REMOTE, "NotifyPointerMotion", &[of(&session), options(&[]), V::D(0.0), V::D(0.0)]);
    if blind {
        p.tell(REMOTE, "NotifyKeyboardKeycode", &[of(&session), options(&[]), V::I(SHIFT as i32), V::U(0)]);
    }
    Opened { session, streams, token: s.get("restore_token").map(|t| t.text().to_owned()).filter(|t| !t.is_empty()), why: "" }
}

/// Where the part that looks at the screen comes for its line to the picture.
struct Door {
    folder: PathBuf,
    path: PathBuf,
    listens: UnixListener,
}
impl Door {
    fn open() -> Option<Door> {
        let folder = runtime()?.join(format!("glyphs-{}-{:016x}", std::process::id(), random(u64::MAX)));
        DirBuilder::new().mode(0o700).create(&folder).ok()?;
        let path = folder.join("picture");
        let listens = UnixListener::bind(&path).ok()?;
        listens.set_nonblocking(true).ok()?;
        Some(Door { folder, path, listens })
    }
}
impl Drop for Door {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// The mouse and the keyboard that the user has lent.
struct Lent {
    portal: &'static Portal,
    session: String,
    streams: Vec<Stream>,
    notch: Option<i32>,
    door: Option<Door>,
    eyes: Option<UnixStream>,
    news: String,
    /// The user thinks about it.
    opening: Option<Receiver<Opened>>,
}

/// The mouse and the keyboard that everybody has.
struct Free {
    pointer: u32,
    keyboard: u32,
    held: u32,
    /// Answers that say that what was done has arrived.
    backs: HashSet<u32>,
    /// Things that tell where the pointer is, and on which screen.
    cursors: Option<HashMap<u32, u32>>,
}

/// Every key of the user's comes here first while Glyphs works, and is handed on at once with a keyboard like theirs. So
/// none is missed, however fast Glyphs types itself. Whoever writes Japanese has a program in this place already. Then it
/// stays there, and the desktop only tells that somebody is typing.
struct Grab {
    method: u32,
    keys: u32,
    /// What hands them on, and whether it knows yet which keyboard it is.
    keyboard: u32,
    knows: bool,
    down: HashSet<u32>,
}

enum Way {
    None,
    Free(Free),
    Lent(Box<Lent>),
}
enum Watch {
    None,
    /// With the number of what is told about.
    Notice(Notice, u32),
    Idle(Idle),
}

pub struct OnWayland {
    wl: Wl,
    x: Option<X>,
    dir: PathBuf,
    ears: Ears,
    watch: Watch,
    way: Way,
    grab: Option<Grab>,
    keys: Keymap,
    layout: Layout,
    keyboard: u32,
    /// Looked up when it is first needed, because some take a moment.
    shell: Option<Option<Box<dyn Shell>>>,
    pointer: Option<Point>,
    looked: f64,
    /// When it last had a rest.
    began: f64,
    listening: bool,
    looking: bool,
    /// Until when somebody may come for the picture.
    expects: f64,
    /// Since when nobody has needed what was lent.
    unused: Option<f64>,
    answer: Option<Granted>,
}

impl OnWayland {
    pub fn open(dir: &Path) -> Option<OnWayland> {
        let mut wl = Wl::open()?;
        let free = wl.offers(POINTERS) && wl.offers(KEYBOARDS);
        let portal = if free { None } else { Portal::shared() };
        let watch = if wl.offers(NOTIFIER) {
            Watch::Notice(Notice::new(free), 0)
        } else {
            portal.and_then(|p| Idle::new(p.bus.clone())).map_or(Watch::None, Watch::Idle)
        };
        let seat = wl.seat();
        let way = if free {
            let pointers = wl.bind(POINTERS, 1)?;
            let pointer = wl.ask(pointers, "create_virtual_pointer", &[A::U(seat), A::New(POINTER)]);
            let keyboards = wl.bind(KEYBOARDS, 1)?;
            let keyboard = wl.ask(keyboards, "create_virtual_keyboard", &[A::U(seat), A::New(KEYBOARD)]);
            Way::Free(Free { pointer, keyboard, held: 0, backs: HashSet::new(), cursors: None })
        } else if let Some(p) = portal.filter(|p| p.get(REMOTE, "version") > 0 && p.get(REMOTE, "AvailableDeviceTypes") & 3 == 3 && p.get("ScreenCast", "version") > 0) {
            Way::Lent(Box::new(Lent { portal: p, session: String::new(), streams: Vec::new(), notch: None, door: None, eyes: None, news: String::new(), opening: None }))
        } else {
            Way::None
        };
        let mut o = OnWayland {
            wl,
            x: X::open(),
            dir: dir.into(),
            ears: Ears::default(),
            watch,
            way,
            grab: None,
            keys: Keymap::default(),
            layout: Layout::default(),
            keyboard: 0,
            shell: None,
            pointer: None,
            looked: 0.0,
            began: 0.0,
            listening: false,
            looking: false,
            expects: 0.0,
            unused: None,
            answer: None,
        };
        if free {
            o.hand_out();
        } else {
            // First which devices there are, and then what is on the keyboard.
            for _ in 0..2 {
                o.wl.roundtrip(1000);
                o.sort();
            }
        }
        if tracing() {
            let way = match &o.way {
                Way::None => "none",
                Way::Free(_) => "free",
                Way::Lent(_) => "lent",
            };
            let ears = match &o.watch {
                Watch::None => "none",
                Watch::Notice(..) => "notices",
                Watch::Idle(_) => "GNOME",
            };
            eprintln!("wayland: hands {way}, ears {ears}, screens {:?}", o.wl.screens());
        }
        Some(o)
    }

    // ---- What comes in ----------------------------------------------------------------------------------------------------

    /// Works off what the desktop has told, in its order.
    fn sort(&mut self) {
        for e in self.wl.take() {
            self.heard(e);
        }
    }
    fn heard(&mut self, mut e: Heard) {
        match (e.kind, e.what) {
            ("wl_callback", _) => {
                if let Way::Free(f) = &mut self.way
                    && f.backs.remove(&e.id)
                {
                    self.ears.done(e.at);
                }
            }
            ("ext_idle_notification_v1", what) => {
                if let Watch::Notice(n, id) = &mut self.watch
                    && *id == e.id
                {
                    if what == "idled" { n.idled(e.at) } else { n.resumed(&mut self.ears, e.at) }
                }
            }
            // A seat without a keyboard must not be asked for it: GNOME hangs up then.
            ("wl_seat", "capabilities") => {
                if self.keyboard == 0 && self.wl.has & 2 != 0 && !matches!(self.way, Way::Free(_)) {
                    self.keyboard = self.wl.ask(e.id, "get_keyboard", &[A::New("wl_keyboard")]);
                }
            }
            ("wl_keyboard", "keymap") => {
                let (kind, size) = (e.n(0) as u32, e.n(2) as usize);
                if let super::wl::Got::H(file) = e.with.swap_remove(1) {
                    self.layout.take(kind, file, size);
                }
            }
            (METHOD, "unavailable") => self.let_keys_go(),
            (GRAB, what) => self.key_of_user(what, e),
            ("ext_image_copy_capture_cursor_session_v1", "position") => {
                let Way::Free(Free { cursors: Some(c), .. }) = &self.way else { return };
                if let Some(s) = self.wl.screens().iter().find(|s| c.get(&e.id) == Some(&s.output)) {
                    let p = Point { x: s.at.x + e.n(0) / s.pixels.0 as f64 * s.at.width, y: s.at.y + e.n(1) / s.pixels.1 as f64 * s.at.height };
                    self.ears.at(p, true, e.at);
                }
            }
            _ => {}
        }
    }

    fn take_keys(&mut self) {
        let Way::Free(_) = &self.way else { return };
        let (Some(methods), Some(keyboards)) = (self.wl.bind(METHODS, 1), self.wl.bind(KEYBOARDS, 1)) else { return };
        let seat = self.wl.seat();
        let method = self.wl.ask(methods, "get_input_method", &[A::U(seat), A::New(METHOD)]);
        self.grab = Some(Grab { method, keys: 0, keyboard: 0, knows: false, down: HashSet::new() });
        // Asked for more after it has said no, the desktop hangs up.
        self.wl.roundtrip(500);
        self.sort();
        if let Some(g) = &mut self.grab {
            g.keys = self.wl.ask(method, "grab_keyboard", &[A::New(GRAB)]);
            g.keyboard = self.wl.ask(keyboards, "create_virtual_keyboard", &[A::U(seat), A::New(KEYBOARD)]);
            // A new keyboard counts as somebody who types in Hyprland, so that has to be over before it is listened to.
            for _ in 0..2 {
                self.wl.roundtrip(500);
                self.sort();
            }
        }
        if tracing() {
            eprintln!("wayland: keys {}", if self.grab.is_some() { "come here first" } else { "are only noticed" });
        }
    }
    fn let_keys_go(&mut self) {
        let Some(g) = self.grab.take() else { return };
        // No key of the user's stays down in the app that had it.
        for k in g.down {
            self.wl.ask(g.keyboard, "key", &[A::U(clock() as u32), A::U(k), A::U(0)]);
        }
        self.wl.ask(g.keys, "release", &[]);
        self.wl.ask(g.method, "destroy", &[]);
        self.wl.ask(g.keyboard, "destroy", &[]);
    }
    fn key_of_user(&mut self, what: &str, mut e: Heard) {
        let Some(g) = self.grab.as_mut().filter(|g| g.keys == e.id) else { return };
        let n = |i: usize| e.n(i) as u32;
        match what {
            "keymap" => {
                let (kind, size) = (n(0), n(2));
                if let super::wl::Got::H(file) = e.with.swap_remove(1) {
                    self.wl.ask(g.keyboard, "keymap", &[A::U(kind), A::H(file.as_raw_fd()), A::U(size)]);
                    g.knows = true;
                }
            }
            "key" => {
                let (time, code, down) = (n(1), n(2), n(3) != 0);
                if g.knows {
                    self.wl.ask(g.keyboard, "key", &[A::U(time), A::U(code), A::U(down.into())]);
                }
                if down {
                    g.down.insert(code);
                    self.ears.key(code, e.at);
                } else {
                    g.down.remove(&code);
                    self.ears.key_up(e.at);
                }
            }
            "modifiers" if g.knows => _ = self.wl.ask(g.keyboard, "modifiers", &[A::U(n(1)), A::U(n(2)), A::U(n(3)), A::U(n(4))]),
            _ => {}
        }
    }

    /// Whoever comes gets a line to the picture, if it is a part of Glyphs. After that it tells where the pointer is.
    fn greet(&mut self) {
        let Way::Lent(l) = &mut self.way else { return };
        if let Some((line, _)) = l.door.as_ref().and_then(|d| d.listens.accept().ok())
            && socket::is_ours(&line)
            && !l.session.is_empty()
        {
            let file = l.portal.file("ScreenCast", "OpenPipeWireRemote", &[of(&l.session), options(&[])]);
            if let Some(f) = file
                && socket::send(&line, b"picture\n", &[f.as_raw_fd()]).is_ok()
            {
                let _ = line.set_nonblocking(true);
                (l.eyes, self.expects) = (Some(line), 0.0);
                l.news.clear();
            }
        }
        let mut b = [0; 4096];
        while let Some(line) = &l.eyes {
            match socket::receive(line, &mut b, &mut Vec::new()) {
                Ok(n) if n > 0 => l.news += &String::from_utf8_lossy(&b[..n]),
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                _ => l.eyes = None,
            }
        }
        while let Some(i) = l.news.find('\n') {
            let line: String = l.news.drain(..=i).collect();
            let n: Vec<f64> = line.split_whitespace().filter_map(|w| w.parse().ok()).collect();
            if let [node, x, y] = n[..]
                && let Some(s) = l.streams.iter().find(|s| s.node as f64 == node)
            {
                self.ears.at(Point { x: s.at.x + x * s.at.width, y: s.at.y + y * s.at.height }, false, clock());
            }
        }
    }

    fn check(&self) {
        if !self.wl.gone.is_empty() {
            // The desktop has ended or hung up. The next question starts a new process.
            eprintln!("The desktop hung up: {}", self.wl.gone);
            std::process::exit(1);
        }
    }

    /// Where the pointer is, from whoever knows.
    fn watch_pointer(&mut self) {
        let t = clock();
        self.with_shell(|s, _| s.pump());
        if t - self.looked >= 30.0 {
            self.looked = t;
            // Over a window of X11, such as our own panel, X11 knows it as well.
            let now = self.with_shell(|s, _| s.pointer()).flatten().or_else(|| self.on_x().map(|p| self.scale().inside(p)));
            if let Some(now) = now.filter(|n| Some(*n) != self.pointer) {
                // The first answer is only where it was all the time.
                if self.pointer.replace(now).is_some() {
                    self.ears.at(now, false, t);
                }
            }
        }
        self.ears.tick(clock());
    }
    fn on_x(&self) -> Option<Point> {
        self.x.as_ref()?.pointer().map(|p| Point { x: p.0.into(), y: p.1.into() })
    }

    // ---- Small things -----------------------------------------------------------------------------------------------------

    fn with_shell<R>(&mut self, f: impl FnOnce(&mut dyn Shell, &mut Wl) -> R) -> Option<R> {
        if self.shell.is_none() {
            let s = find(&mut self.wl, Bus::shared().as_ref());
            self.shell = Some(s);
        }
        let mut s = self.shell.take()??;
        let r = f(s.as_mut(), &mut self.wl);
        self.shell = Some(Some(s));
        Some(r)
    }
    fn scale(&self) -> Scale {
        let wide = self.x.as_ref().and_then(|x| x.place(x.root)).map(|p| p.w.into());
        Scale::of(&self.wl.screens(), wide)
    }
    /// A desktop that lags needs longer until the user can be told from Glyphs, and most of the time has to be left after
    /// that. So a pause becomes longer by so many `times` that.
    fn lag(&self, times: f64) -> u64 {
        if let Watch::Idle(i) = &self.watch { (SLOW + (times * i.behind(clock())).min(2500.0)) as u64 } else { 0 }
    }
    fn sure(&self) -> bool {
        matches!(self.way, Way::Free(_))
    }
    fn ready(&mut self) -> bool {
        match &mut self.way {
            Way::None => false,
            Way::Free(_) => true,
            Way::Lent(l) => {
                if !l.session.is_empty() && l.portal.has_closed(&l.session) {
                    l.session.clear();
                    (l.streams, l.eyes) = (Vec::new(), None);
                }
                !l.session.is_empty()
            }
        }
    }
    fn give_back(&mut self) {
        if let Way::Lent(l) = &mut self.way {
            if !l.session.is_empty() {
                l.portal.close(&l.session);
            }
            l.session.clear();
            (l.streams, l.eyes, l.door) = (Vec::new(), None, None);
        }
        self.unused = None;
    }
    fn heard_until(&self) -> f64 {
        match &self.watch {
            Watch::None => 0.0,
            Watch::Notice(n, _) => n.heard,
            Watch::Idle(i) => i.heard,
        }
    }

    // ---- Doing ------------------------------------------------------------------------------------------------------------

    fn need(&mut self) -> Done {
        if matches!(self.way, Way::None) {
            return Err("This desktop does not let any app use the mouse and the keyboard. Glyphs can only open things here.".into());
        }
        if !self.ready() {
            return Err("The system has not allowed Glyphs to use the mouse and the keyboard yet.".into());
        }
        let t = clock();
        if t - self.ears.last_acted(t) > 200.0 {
            self.began = t;
        }
        Ok(())
    }

    /// Does something, and notes when the desktop has seen it.
    fn free(&mut self, to: Option<Point>, run: impl FnOnce(&mut Wl, &mut Free, u32)) -> Done {
        // What the user did until now has to be read first, or it would be taken for our own.
        if !self.ears.busy() {
            self.wl.pump(0);
            self.sort();
        }
        self.ears.acting(to, clock());
        if let Way::Free(f) = &mut self.way {
            run(&mut self.wl, f, clock() as u32);
            f.backs.insert(self.wl.sync());
        }
        if let Watch::Notice(n, _) = &mut self.watch {
            n.noise();
        }
        if self.wl.gone.is_empty() { Ok(()) } else { Err(LATE.into()) }
    }
    fn lent(&mut self, method: &str, args: &[V], to: Option<Point>) -> Done {
        if !self.ready() {
            return Err("The system has taken the mouse and the keyboard back.".into());
        }
        let Way::Lent(l) = &self.way else { return Err(LATE.into()) };
        self.ears.acting(to, clock());
        let arrived = l.portal.tell(REMOTE, method, &[&[of(&l.session), options(&[])], args].concat());
        self.ears.done(clock());
        if arrived { Ok(()) } else { Err(LATE.into()) }
    }

    /// Tells the desktop what our own keyboard has on it.
    fn hand_out(&mut self) {
        let text = self.keys.text() + "\0";
        let Way::Free(f) = &self.way else { return };
        if let Ok(m) = socket::memory(text.len())
            && m.write_all_at(text.as_bytes(), 0).is_ok()
        {
            self.wl.ask(f.keyboard, "keymap", &[A::U(1), A::H(m.as_raw_fd()), A::U(text.len() as u32)]);
        }
    }

    fn press(&mut self, code: u32, down: bool) -> Done {
        if !self.sure() {
            return self.lent("NotifyKeyboardKeycode", &[V::I(code as i32), V::U(down.into())], None);
        }
        self.free(None, |wl, f, t| {
            wl.ask(f.keyboard, "key", &[A::U(t), A::U(code), A::U(down.into())]);
            let m = mask(code);
            if m != 0 {
                f.held = if down { f.held | m } else { f.held & !m };
                wl.ask(f.keyboard, "modifiers", &[A::U(f.held), A::U(0), A::U(0), A::U(0)]);
            }
        })
    }
    /// Those that make up a character on our own keyboard.
    fn own(&mut self, c: char) -> Vec<u32> {
        let (code, shifted, fresh) = self.keys.find(c);
        if fresh {
            self.hand_out();
        }
        if shifted { vec![SHIFT, code] } else { vec![code] }
    }
    /// The key with this letter on it, for the shortcuts of apps.
    fn sign(&mut self, c: char, down: bool) -> Done {
        if self.sure() {
            let mut keys = self.own(c);
            if !down {
                keys.reverse();
            }
            return keys.into_iter().try_for_each(|k| self.press(k, down));
        }
        // By its letter and not by its place, which is another one on many keyboards. On a keyboard with other letters,
        // shortcuts belong to the places of these.
        if !self.layout.unknown() && (c.is_ascii_lowercase() || c.is_ascii_digit()) {
            let code = self.layout.find(c).map_or_else(|| self.keys.find(c).0, |p| p.code);
            return self.press(code, down);
        }
        self.lent("NotifyKeyboardKeysym", &[V::I(super::act_x::sign(c) as i32), V::U(down.into())], None)
    }
}

impl Driver for OnWayland {
    fn move_to(&mut self, to: Point) -> Done {
        self.need()?;
        let p = self.scale().inside(to);
        if self.sure() {
            let all = around(self.wl.screens().iter().map(|s| &s.at));
            return self.free(Some(p), |wl, f, t| {
                let n = |v: f64| A::U(v.round().max(0.0) as u32);
                wl.ask(f.pointer, "motion_absolute", &[A::U(t), n(p.x - all.x), n(p.y - all.y), n(all.width), n(all.height)]);
                wl.ask(f.pointer, "frame", &[]);
            });
        }
        let Way::Lent(l) = &self.way else { return Err(LATE.into()) };
        let s = l.streams.iter().find(|s| holds(s.at, p)).ok_or("That place is on a screen that was not shared with Glyphs.")?;
        let args = [V::U(s.node), V::D(p.x - s.at.x), V::D(p.y - s.at.y)];
        self.lent("NotifyPointerMotionAbsolute", &args, Some(p))
    }

    fn button(&mut self, b: Button, down: bool, _: Point, _: u32) -> Done {
        self.need()?;
        if !self.sure() {
            return self.lent("NotifyPointerButton", &[V::I(number(b) as i32), V::U(down.into())], None);
        }
        self.free(None, |wl, f, t| {
            wl.ask(f.pointer, "button", &[A::U(t), A::U(number(b)), A::U(down.into())]);
            wl.ask(f.pointer, "frame", &[]);
        })
    }

    fn wheel(&mut self, dx: f64, dy: f64, at: Point) -> Done {
        self.move_to(at)?;
        // There are only whole notches here.
        let whole = |d: f64| if d.abs() >= 0.3 { d.signum() as i32 * d.abs().round().max(1.0) as i32 } else { 0 };
        let both = [(0, whole(dy)), (1, whole(dx))].into_iter().filter(|b| b.1 != 0);
        if self.sure() {
            return self.free(None, |wl, f, t| {
                for (axis, n) in both {
                    wl.ask(f.pointer, "axis_source", &[A::U(0)]); // a wheel
                    wl.ask(f.pointer, "axis_discrete", &[A::U(t), A::U(axis), A::F(n as f64 * 15.0), A::I(n)]);
                    wl.ask(f.pointer, "frame", &[]);
                }
            });
        }
        let Way::Lent(l) = &mut self.way else { return Err(LATE.into()) };
        let portal = l.portal;
        let notch = *l.notch.get_or_insert_with(|| {
            let about = if kde() { portal.bus.ask("org.kde.KWin", "/KWin", "org.kde.KWin", "supportInformation", &[], 1500) } else { None };
            if kde() { notch_in_kde(about.as_ref().and_then(|v| v.first()).map_or("", V::text)) } else { 1 }
        });
        for (axis, n) in both {
            self.lent("NotifyPointerAxisDiscrete", &[V::U(axis), V::I(n * notch)], None)?;
        }
        Ok(())
    }

    fn key(&mut self, key: &str, down: bool) -> Done {
        self.need()?;
        if let Some(c) = code(key) {
            return self.press(c, down);
        }
        let mut c = key.chars();
        match (c.next(), c.next()) {
            (Some(c), None) => self.sign(c, down),
            _ => Err(format!("There is no key called {key} here.")),
        }
    }

    fn character(&mut self, c: char) -> Done {
        self.need()?;
        let keys = if self.sure() { Some(self.own(c)) } else { self.layout.find(c).map(|p| p.keys()) };
        let Some(keys) = keys else {
            // Without knowing the keyboard, the desktop has to find it.
            self.sign(c, true)?;
            return self.sign(c, false);
        };
        // By its keys. Told only the letter, GNOME sometimes leaves Shift down.
        keys.iter().try_for_each(|k| self.press(*k, true))?;
        keys.iter().rev().try_for_each(|k| self.press(*k, false))
    }
    fn can(&mut self, c: char) -> bool {
        self.sure() || if self.layout.unknown() { (' '..='~').contains(&c) } else { self.layout.find(c).is_some() }
    }

    fn cursor(&mut self) -> Point {
        let known = self.ears.pointer.or(self.pointer).or_else(|| self.with_shell(|s, _| s.pointer()).flatten());
        known.map(|p| self.scale().outside(p)).or_else(|| self.on_x()).unwrap_or_default()
    }

    fn windows(&mut self) -> Vec<Window> {
        let all = self.with_shell(|s, wl| s.windows(wl)).unwrap_or_default();
        self.sort();
        let k = self.scale();
        all.into_iter().map(|w| Window { bounds: k.rect(w.bounds), ..w }).collect()
    }
    fn focus(&mut self, id: &str) -> bool {
        self.with_shell(|s, wl| s.focus(id, wl)).unwrap_or(false)
    }

    fn watch(&mut self, on: bool) -> Done {
        if on == self.listening {
            return Ok(());
        }
        if on {
            self.need()?;
            if matches!(self.watch, Watch::None) {
                return Err(DEAF.into());
            }
            self.pointer = None;
            self.follow_cursors();
            self.take_keys();
        } else {
            self.let_keys_go();
        }
        let t = clock();
        self.listening = on;
        self.ears.listen(on);
        match &mut self.watch {
            Watch::Notice(n, id) if on => {
                let (seat, notifier, all) = (self.wl.seat(), self.wl.bind(NOTIFIER, 2).unwrap_or(0), self.wl.version(NOTIFIER) > 1);
                // The second kind also works while a film keeps the screen on.
                let what = if all { "get_input_idle_notification" } else { "get_idle_notification" };
                *id = self.wl.ask(notifier, what, &[A::New("ext_idle_notification_v1"), A::U(n.patience()), A::U(seat)]);
                n.start(t);
            }
            Watch::Notice(n, id) => {
                n.on = false;
                self.wl.ask(std::mem::take(id), "destroy", &[]);
            }
            Watch::Idle(i) => i.listen(on, t),
            Watch::None => {}
        }
        self.with_shell(|s, _| s.follow(on));
        self.unused = (!on && !self.looking).then_some(t);
        Ok(())
    }

    fn pump(&mut self, wait: Duration, to: &mut Vec<Did>) {
        let ms = wait.as_millis() as u64;
        self.check();
        if self.listening && !self.ready() {
            // Whoever takes the consent back wants it to stop.
            to.push(Did { kind: Kind::Some, at: Point { x: f64::NAN, y: f64::NAN }, ..Did::default() });
        }
        self.wl.pump(if self.sure() { ms } else { 0 });
        self.sort();
        self.greet();
        let mut asks = false;
        match &mut self.watch {
            Watch::Notice(n, _) => asks = n.pump(&mut self.ears, clock()),
            Watch::Idle(i) => i.pump(&mut self.ears, clock()),
            Watch::None => {}
        }
        if asks {
            let awake = self.wl.roundtrip(150);
            self.sort();
            if let (true, Watch::Notice(n, _)) = (awake, &mut self.watch) {
                n.awake(clock());
            }
        }
        if ms > 0 && !self.sure() {
            let eyes = if let Way::Lent(l) = &self.way { l.eyes.as_ref().map(AsRawFd::as_raw_fd) } else { None };
            socket::wait(eyes.unwrap_or(self.wl.fd()), ms, false);
        }
        if self.listening {
            self.watch_pointer();
            let k = self.scale();
            for d in std::mem::take(&mut self.ears.out) {
                if tracing() {
                    eprintln!("wayland: the user {:?} {:?}, {:.0} ms after us", d.kind, d.code, clock() - self.ears.last_acted(clock()));
                }
                to.push(Did { at: k.outside(d.at), from: d.from.map(|p| k.outside(p)), ..d });
            }
        }
    }

    /// While Glyphs types or moves without a break, the user could not be told from it.
    fn rest(&mut self, typing: bool) -> Option<u64> {
        let (t, sure) = (clock(), self.sure());
        let burst = match (typing, sure) {
            (false, _) => BREATH,
            (_, true) => BURST_SURE,
            _ => BURST,
        };
        if self.began.max(self.heard_until()) > t - burst {
            return Some(0);
        }
        let ms = if typing { self.gap() } else { self.lag(2.0) + if sure { LISTEN_SURE } else { LISTEN } };
        self.began = t + ms as f64;
        Some(ms)
    }
    /// Between typing it is a different time each time. Somebody who presses a key again and again could be in step with a
    /// steady one, and never be heard.
    fn gap(&mut self) -> u64 {
        self.lag(4.0) + if self.sure() { 60 + random(81) } else { 150 + random(201) }
    }
    fn unsure(&self) -> bool {
        let t = clock();
        self.ears.wondering()
            || match &self.watch {
                Watch::None => false,
                Watch::Notice(n, _) => n.unsure(&self.ears, t),
                Watch::Idle(i) => i.unsure(&self.ears, t),
            }
    }

    fn lend(&mut self, text: &str) -> Option<Box<dyn FnOnce()>> {
        Some(super::clip::lend(text))
    }

    fn access(&mut self) -> Value {
        let why = match (&self.way, &self.watch) {
            (Way::None, _) => NOTHING,
            (_, Watch::None) => DEAF,
            _ => "",
        };
        let way = if !why.is_empty() {
            "none"
        } else if self.sure() {
            "open"
        } else {
            "asks"
        };
        let places = why.is_empty() && self.with_shell(|s, _| !s.loose()).unwrap_or(false);
        json!({ "way": way, "ready": why.is_empty() && self.ready(), "places": places, "why": why })
    }

    fn connect(&mut self, ask: bool, over: &str) {
        let a = self.access();
        let ready = self.ready();
        self.answer = Some(Granted { ok: ready && a["way"] != "none", why: a["why"].as_str().unwrap_or_default().into() });
        let Way::Lent(l) = &mut self.way else { return };
        if ready || a["way"] == "none" {
            return;
        }
        // Without a token there would be a question, and nobody has done anything to expect one.
        let token = access::token(&self.dir);
        if token.is_empty() && !ask {
            return;
        }
        self.answer = None;
        if l.opening.is_none() {
            let (to, from) = channel();
            let (portal, over, blind) = (l.portal, over.to_owned(), self.layout.unknown());
            std::thread::spawn(move || to.send(ask_portal(portal, &token, &over, blind)));
            l.opening = Some(from);
        }
    }
    fn granted(&mut self) -> Option<Granted> {
        if let Way::Lent(l) = &mut self.way
            && let Some(o) = &l.opening
        {
            let got = match o.try_recv() {
                Ok(o) => o,
                Err(TryRecvError::Empty) => return None,
                Err(_) => Opened { session: String::new(), streams: Vec::new(), token: None, why: SILENT },
            };
            l.opening = None;
            let ok = !got.session.is_empty();
            (l.session, l.streams) = (got.session, got.streams);
            if let Some(t) = got.token {
                access::keep(&self.dir, "screen", json!(t));
            }
            self.unused = Some(clock());
            return Some(Granted { ok, why: got.why.into() });
        }
        self.answer.take()
    }

    fn screen(&mut self) -> Result<Value, String> {
        self.need()?;
        (self.looking, self.unused) = (true, None);
        let Way::Lent(l) = &mut self.way else { return Ok(json!({ "streams": [] })) };
        if l.door.is_none() {
            l.door = Door::open();
        }
        let door = l.door.as_ref().ok_or("There is no place to hand over the picture.")?;
        self.expects = clock() + 5000.0;
        let streams: Vec<Value> = l.streams.iter().map(|s| json!({ "node": s.node, "box": s.at })).collect();
        Ok(json!({ "pipe": door.path, "streams": streams }))
    }
    fn blind(&mut self) {
        self.looking = false;
        self.unused = (!self.listening).then(clock);
    }
    fn forget(&mut self) {
        self.give_back();
    }

    fn tick(&mut self) -> Duration {
        self.wl.pump(0);
        self.sort();
        self.check();
        self.greet();
        let t = clock();
        if self.unused.is_some_and(|u| t - u > KEEP) {
            self.give_back();
        }
        if self.expects > t { LOOK } else { DRAIN }
    }
}

impl OnWayland {
    /// Newer desktops tell where the pointer is, as a part of taking pictures of it.
    fn follow_cursors(&mut self) {
        let Way::Free(f) = &mut self.way else { return };
        if f.cursors.is_some() {
            return;
        }
        let c = f.cursors.insert(HashMap::new());
        let (Some(manager), Some(sources)) = (self.wl.bind("ext_image_copy_capture_manager_v1", 1), self.wl.bind("ext_output_image_capture_source_manager_v1", 1)) else { return };
        let seat = self.wl.seat();
        let mouse = self.wl.ask(seat, "get_pointer", &[A::New("wl_pointer")]);
        for s in self.wl.screens() {
            let source = self.wl.ask(sources, "create_source", &[A::New("ext_image_capture_source_v1"), A::U(s.output)]);
            let id = self.wl.ask(manager, "create_pointer_cursor_session", &[A::New("ext_image_copy_capture_cursor_session_v1"), A::U(source), A::U(mouse)]);
            c.insert(id, s.output);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notch_is_a_notch_in_every_kde() {
        assert_eq!((notch_in_kde("KWin version: 6.3.4"), notch_in_kde("KWin version: 6.8.80"), notch_in_kde("KWin version: 7.0.0"), notch_in_kde("")), (15, 1, 1, 15));
        assert!((0..50).all(|_| random(81) < 81));
    }

    #[test]
    fn only_a_part_of_glyphs_gets_in() {
        // Where there is no such folder there is no door either.
        if let Some(d) = Door::open() {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&d.folder).unwrap().permissions().mode() & 0o777, 0o700);
            let there = UnixStream::connect(&d.path).unwrap();
            assert!(socket::is_ours(&d.listens.accept().unwrap().0));
            let folder = d.folder.clone();
            drop((there, d));
            assert!(!folder.exists());
        }
    }
}
