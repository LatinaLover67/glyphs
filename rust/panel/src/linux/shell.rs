//! Glyphs where the desktop knows it: the icon in the tray with its menu, the shortcut, waking up, and being told to end.
//! All of that comes from many sides, and is done one after the other where the program began.
use super::{
    bus::{Bus, SOON},
    tray, x,
    x::X,
};
#[allow(unused_imports)] // the app asks for it here on every system
pub use crate::app::only::alone;
use crate::app::only;
pub use crate::app::news::News;
use std::{
    path::Path,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicI32, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    time::Duration,
};
use x11rb::{
    connection::Connection,
    protocol::{
        Event,
        screensaver::ConnectionExt as _,
        xproto::{ConnectionExt as _, GrabMode, ModMask, Window},
    },
    rust_connection::RustConnection,
};

static TO: OnceLock<Mutex<Sender<Option<News>>>> = OnceLock::new();
static LOCKED: AtomicBool = AtomicBool::new(false);
type On = Box<dyn Fn(News)>;
thread_local! {
    static HERE: std::cell::RefCell<Option<(Receiver<Option<News>>, On)>> = const { std::cell::RefCell::new(None) };
}

/// From any thread.
pub fn tell(n: News) {
    if let Some(t) = TO.get() {
        let _ = t.lock().unwrap().send(Some(n));
    }
}
pub fn quit() {
    if let Some(t) = TO.get() {
        let _ = t.lock().unwrap().send(None);
    }
}

/// What stands beside the icon when the mouse rests on it.
pub fn tip(text: &str) {
    tray::tip(text);
}
/// Nobody can see what happens on the screen.
pub fn locked() -> bool {
    LOCKED.load(Ordering::SeqCst)
}
/// Only Windows wants to be asked for that.
pub fn let_forward(_: u32) {}

// ---- The shortcut -------------------------------------------------------------------------------------------------------

/// What X calls a key, by the name in the settings.
fn sign(name: &str) -> Option<u32> {
    if let Some(n) = name.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
        return (1..=24).contains(&n).then_some(0xffbd + n);
    }
    let mut c = name.chars();
    if let (Some(one), None) = (c.next(), c.next()) {
        let one = one.to_lowercase().next()? as u32;
        return Some(if one < 0x100 { one } else { 0x0100_0000 + one });
    }
    Some(match name {
        "Plus" | "" => 0x2b,
        "Backspace" => 0xff08,
        "Tab" => 0xff09,
        "Enter" | "Return" => 0xff0d,
        "Pause" => 0xff13,
        "ScrollLock" | "Scrolllock" => 0xff14,
        "Escape" | "Esc" => 0xff1b,
        "Home" => 0xff50,
        "Left" => 0xff51,
        "Up" => 0xff52,
        "Right" => 0xff53,
        "Down" => 0xff54,
        "PageUp" => 0xff55,
        "PageDown" => 0xff56,
        "End" => 0xff57,
        "Insert" => 0xff63,
        "Delete" => 0xffff,
        "Space" => 0x20,
        _ => return None,
    })
}
const LOCK: u16 = 1 << 1;
/// Num Lock, on every keyboard there is today.
const NUM: u16 = 1 << 4;

/// "CommandOrControl+Shift+Space", the way it stands in the settings.
fn keys_of(name: &str) -> Option<(u16, u32)> {
    let (mut held, mut key) = (0, None);
    for part in name.split('+') {
        match part {
            "Shift" => held |= 1,
            "CommandOrControl" | "Control" | "Ctrl" => held |= 1 << 2,
            "Alt" => held |= 1 << 3,
            "Super" | "Meta" => held |= 1 << 6,
            k => key = Some(sign(k)?),
        }
    }
    Some((held, key?))
}

struct Grab {
    c: Arc<RustConnection>,
    root: Window,
    now: Option<(u8, u16)>,
}
static GRAB: Mutex<Option<Grab>> = Mutex::new(None);
static CODE: AtomicI32 = AtomicI32::new(0);

/// A line to the X server for that alone, and somebody who listens to it.
fn grabbing() -> Option<Grab> {
    let X { c, root, .. } = X::open()?;
    let c = Arc::new(c);
    let mine = c.clone();
    std::thread::spawn(move || {
        let mut down = false;
        while let Ok(event) = mine.wait_for_event() {
            match event {
                Event::KeyPress(e) if e.detail as i32 == CODE.load(Ordering::SeqCst) => {
                    if !std::mem::replace(&mut down, true) {
                        tell(News::Shortcut);
                    }
                }
                Event::KeyRelease(e) => {
                    // A key that is held says again and again that it was let go and pressed.
                    let keys = mine.query_keymap().ok().and_then(|k| k.reply().ok());
                    down = keys.is_some_and(|k| k.keys[e.detail as usize >> 3] & (1 << (e.detail & 7)) != 0);
                }
                _ => {}
            }
        }
    });
    Some(Grab { c, root, now: None })
}

/// False when another program has it. On Wayland the desktop itself is asked, see `access`.
pub fn shortcut(name: &str) -> bool {
    if x::wayland() {
        return true;
    }
    let mut grab = GRAB.lock().unwrap();
    if grab.is_none() {
        *grab = grabbing();
    }
    let Some(g) = &mut *grab else { return name.is_empty() };
    const LOCKS: [u16; 4] = [0, LOCK, NUM, LOCK | NUM];
    if let Some((code, held)) = g.now.take() {
        CODE.store(0, Ordering::SeqCst);
        for l in LOCKS {
            let _ = g.c.ungrab_key(code, g.root, ModMask::from(held | l));
        }
        let _ = g.c.flush();
    }
    // An empty one only takes the old one away.
    if name.is_empty() {
        return true;
    }
    let Some((code, held)) = keys_of(name).and_then(|(held, sign)| Some((code_of(&g.c, sign)?, held))) else { return false };
    let ok = LOCKS.iter().all(|l| g.c.grab_key(false, g.root, ModMask::from(held | l), code, GrabMode::ASYNC, GrabMode::ASYNC).is_ok_and(|c| c.check().is_ok()));
    if ok {
        CODE.store(code as i32, Ordering::SeqCst);
        g.now = Some((code, held));
    } else {
        for l in LOCKS {
            let _ = g.c.ungrab_key(code, g.root, ModMask::from(held | l));
        }
    }
    let _ = g.c.flush();
    ok
}

/// The key that writes this sign on the keyboard as it is now.
pub fn code_of(c: &RustConnection, sign: u32) -> Option<u8> {
    let s = c.setup();
    let (min, max) = (s.min_keycode, s.max_keycode);
    let m = c.get_keyboard_mapping(min, max - min + 1).ok()?.reply().ok()?;
    let per = m.keysyms_per_keycode.max(1) as usize;
    // Rather one that writes it without another key held.
    (0..per).find_map(|col| m.keysyms.chunks(per).position(|k| k.get(col) == Some(&sign))).map(|i| min + i as u8)
}

// ---- Asked from anywhere ----------------------------------------------------------------------------------------------

/// How long nobody has touched the mouse or the keyboard.
pub fn idle() -> Duration {
    let ms = if x::wayland() { idle_of_desktop() } else { None };
    Duration::from_millis(ms.or_else(idle_of_x).unwrap_or(0))
}
fn idle_of_desktop() -> Option<u64> {
    let (bus, d) = (Bus::shared()?, x::desktop());
    let ask = |to: &str, path: &str, what: &str| Some(bus.ask(to, path, to, what, &[], SOON)?.first()?.number() as u64);
    if d.contains("gnome") {
        return ask("org.gnome.Mutter.IdleMonitor", "/org/gnome/Mutter/IdleMonitor/Core", "GetIdletime");
    }
    d.contains("kde").then(|| ask("org.freedesktop.ScreenSaver", "/ScreenSaver", "GetSessionIdleTime")).flatten()
}
fn idle_of_x() -> Option<u64> {
    let x = X::open()?;
    let i = x.c.screensaver_query_info(x.root).ok()?.reply().ok()?;
    Some(i.ms_since_user_input as u64)
}

// ---- What the desktop says --------------------------------------------------------------------------------------------

fn lock(on: bool) {
    if LOCKED.swap(on, Ordering::SeqCst) && !on {
        tell(News::Unlocked);
    }
}

fn hear_all() {
    const LOGIN: &str = "org.freedesktop.login1.Manager";
    const SESSION: &str = "org.freedesktop.login1.Session";
    if let Some(bus) = Bus::shared() {
        for of in ["org.freedesktop.ScreenSaver", "org.gnome.ScreenSaver", "org.cinnamon.ScreenSaver", "org.mate.ScreenSaver", "org.xfce.ScreenSaver"] {
            bus.hear(of, "ActiveChanged", |m| lock(m.with.first().is_some_and(|v| v.yes())));
        }
        bus.hear("org.freedesktop.portal.Settings", "SettingChanged", |m| {
            if m.with.first().is_some_and(|v| matches!(v.text(), "org.freedesktop.appearance" | "org.gnome.desktop.interface")) {
                tell(News::Looks);
            }
        });
    }
    if let Some(bus) = Bus::at("unix:path=/run/dbus/system_bus_socket") {
        bus.hear(LOGIN, "PrepareForSleep", |m| {
            if m.with.first().is_some_and(|v| !v.yes()) {
                tell(News::Awake);
            }
        });
        bus.hear(LOGIN, "PrepareForShutdown", |m| {
            if m.with.first().is_some_and(|v| v.yes()) {
                tell(News::Quit);
            }
        });
        // Those of others on this computer are none of our business.
        let mine = bus.property("org.freedesktop.login1", "/org/freedesktop/login1/session/auto", SESSION, "Id", SOON).map(|v| v.text().to_owned()).unwrap_or_default();
        let path = bus.ask("org.freedesktop.login1", "/org/freedesktop/login1", LOGIN, "GetSession", &[mine.as_str().into()], SOON).and_then(|v| Some(v.first()?.text().to_owned())).unwrap_or_default();
        for (what, on) in [("Lock", true), ("Unlock", false)] {
            let path = path.clone();
            bus.hear(SESSION, what, move |m| {
                if m.path == path {
                    lock(on);
                }
            });
        }
        // It goes on listening as long as the program runs.
        std::mem::forget(bus);
    }
}

static PIPE: AtomicI32 = AtomicI32::new(-1);
extern "C" fn ended(_: libc::c_int) {
    // SAFETY: writing is one of the few things that are allowed in here.
    unsafe { libc::write(PIPE.load(Ordering::SeqCst), [1u8].as_ptr().cast(), 1) };
}
/// Being told to end is no reason to leave a key pressed or a program behind.
fn hear_the_end() {
    let mut p = [0; 2];
    // SAFETY: two files, and a function that only writes to one of them.
    unsafe {
        if libc::pipe2(p.as_mut_ptr(), libc::O_CLOEXEC) != 0 {
            return;
        }
        PIPE.store(p[1], Ordering::SeqCst);
        for s in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
            libc::signal(s, ended as extern "C" fn(libc::c_int) as libc::sighandler_t);
        }
    }
    std::thread::spawn(move || {
        let mut b = [0u8];
        // SAFETY: one byte, and there is room for it.
        while unsafe { libc::read(p[0], b.as_mut_ptr().cast(), 1) } == 1 {
            tell(News::Quit);
        }
    });
}

/// Begins to listen. `run` has to follow on the same thread.
pub fn open(_: &Path, in_tray: bool, on: impl Fn(News) + 'static) -> Result<(), String> {
    let (to, from) = channel();
    let _ = TO.set(Mutex::new(to));
    HERE.set(Some((from, Box::new(on))));
    only::listen(tell);
    hear_the_end();
    std::thread::spawn(move || {
        if in_tray {
            tray::show();
        }
        hear_all();
    });
    Ok(())
}

/// Until it is told to quit.
pub fn run() {
    let Some((from, on)) = HERE.take() else { return };
    while let Ok(Some(n)) = from.recv() {
        on(n);
    }
    tray::hide();
    // Everything that was grabbed is free again.
    let _ = shortcut("");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_are_understood() {
        assert_eq!(keys_of("CommandOrControl+Shift+Space"), Some((5, 0x20)));
        assert_eq!((keys_of("Alt+F9"), keys_of("Super+G")), (Some((8, 0xffc6)), Some((64, 0x67))));
        assert_eq!((keys_of("Alt+Nonsense"), keys_of("Alt")), (None, None));
    }
}
