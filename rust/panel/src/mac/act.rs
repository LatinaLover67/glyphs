//! Input on a Mac: events of Quartz to send it, and a tap that only listens to tell the user's own from ours.
//!
//! It needs the permission for Accessibility to send them, and the one for Input Monitoring to hear the keyboard. The app
//! asks for both, in the usual way of the system.
use super::{
    cf::{self, *},
    keys,
};
use crate::{
    act::{Did, Done, Driver, Kind},
    mind::{
        calls::{Button, Point},
        ui::Window,
    },
};
use std::{
    cell::RefCell,
    ffi::c_void,
    ptr::null,
    time::Duration,
};

/// Every event of ours carries this number.
const MAGIC: i64 = 0x4652_4546;
/// The number that an event has with it.
const USER: u32 = 42;
const CLICKS: u32 = 1;
const CODE: u32 = 9;
const ESCAPE: i64 = 53;

const LEFT: [u32; 3] = [1, 2, 6];
const RIGHT: [u32; 3] = [3, 4, 7];
const OTHER: [u32; 3] = [25, 26, 27];
const MOVED: u32 = 5;
const KEY: u32 = 10;
const FLAGS: u32 = 12;
const WHEEL: u32 = 22;

pub struct OnMac {
    source: Option<Own>,
    held: Option<Button>,
    flags: u64,
    port: Option<Own>,
    /// What the tap has heard.
    did: Box<Heard>,
    last: Vec<Window>,
}
struct Heard {
    all: RefCell<Vec<Did>>,
    port: std::cell::Cell<Ref>,
}

fn kinds(b: Button) -> ([u32; 3], u32) {
    match b {
        Button::Left => (LEFT, 0),
        Button::Right => (RIGHT, 1),
        Button::Middle => (OTHER, 2),
    }
}

unsafe extern "C" fn tap(_: Ref, kind: u32, e: Ref, with: *mut c_void) -> Ref {
    // SAFETY: the driver outlives its tap, and both are on one thread.
    let h = unsafe { &*with.cast::<Heard>() };
    if kind >= 0xffff_fffe {
        // The system has turned off a slow one.
        if !h.port.get().is_null() {
            unsafe { CGEventTapEnable(h.port.get(), true) };
        }
        return e;
    }
    // SAFETY: the event is there for as long as this takes.
    let (user, code, at) = unsafe { (CGEventGetIntegerValueField(e, USER), CGEventGetIntegerValueField(e, CODE), CGEventGetLocation(e)) };
    if user != MAGIC {
        let kind = match kind {
            KEY | FLAGS => Kind::Key,
            WHEEL => Kind::Wheel,
            MOVED | 6 | 7 | 27 => Kind::Move,
            _ => Kind::Button,
        };
        let key = kind == Kind::Key;
        h.all.borrow_mut().push(Did { kind, at: at.into(), escape: key && code == ESCAPE, from: None, code: key.then_some(code as i32) });
    }
    e
}

impl OnMac {
    pub fn open() -> OnMac {
        // SAFETY: 1 is the state that the keyboard and mouse themselves have.
        let source = Own::new(unsafe { CGEventSourceCreate(1) });
        OnMac { source, held: None, flags: 0, port: None, did: Box::new(Heard { all: RefCell::default(), port: std::cell::Cell::new(null()) }), last: Vec::new() }
    }
    fn source(&self) -> Ref {
        self.source.as_ref().map_or(null(), Own::of)
    }
    fn post(&self, e: Ref) -> Done {
        let e = Own::new(e).ok_or("macOS did not take the input.")?;
        // SAFETY: an event of ours.
        unsafe {
            CGEventSetIntegerValueField(e.of(), USER, MAGIC);
            CGEventSetFlags(e.of(), self.flags);
            CGEventPost(0, e.of());
        }
        Ok(())
    }
}

// SAFETY, for all of these: events that are ours, and questions about what is there.
impl Driver for OnMac {
    fn move_to(&mut self, to: Point) -> Done {
        let (kind, button) = self.held.map_or((MOVED, 0), |b| {
            let (k, n) = kinds(b);
            (k[2], n)
        });
        self.post(unsafe { CGEventCreateMouseEvent(self.source(), kind, to.into(), button) })
    }
    fn button(&mut self, b: Button, down: bool, at: Point, count: u32) -> Done {
        let (kind, n) = kinds(b);
        let e = unsafe { CGEventCreateMouseEvent(self.source(), kind[usize::from(!down)], at.into(), n) };
        if !e.is_null() {
            unsafe { CGEventSetIntegerValueField(e, CLICKS, count.into()) };
        }
        self.held = down.then_some(b);
        self.post(e)
    }
    fn wheel(&mut self, dx: f64, dy: f64, at: Point) -> Done {
        self.move_to(at)?;
        self.post(unsafe { CGEventCreateScrollWheelEvent2(self.source(), 1, 2, (-dy * 3.0).round() as i32, (-dx * 3.0).round() as i32, 0) })
    }
    fn key(&mut self, key: &str, down: bool) -> Done {
        let code = keys::code(key).ok_or_else(|| format!("Unsupported key: {key}"))?;
        let flag = match key {
            "shift" => keys::SHIFT,
            "ctrl" => keys::CTRL,
            "alt" => keys::ALT,
            "meta" => keys::CMD,
            _ => 0,
        } as u64;
        self.flags = if down { self.flags | flag } else { self.flags & !flag };
        self.post(unsafe { CGEventCreateKeyboardEvent(self.source(), code, down) })
    }
    fn character(&mut self, c: char) -> Done {
        let mut to = [0; 2];
        let units = c.encode_utf16(&mut to);
        for down in [true, false] {
            let e = unsafe { CGEventCreateKeyboardEvent(self.source(), 0, down) };
            if !e.is_null() {
                unsafe { CGEventKeyboardSetUnicodeString(e, units.len() as _, units.as_ptr()) };
            }
            self.post(e)?;
        }
        Ok(())
    }
    fn cursor(&mut self) -> Point {
        cf::mouse().into()
    }
    fn windows(&mut self) -> Vec<Window> {
        let mut out: Vec<Window> = Vec::new();
        for w in cf::windows().into_iter().filter(|w| w.layer == 0 && w.at.width >= 2.0 && w.alpha > 0.0) {
            out.push(Window { id: w.id.to_string(), title: w.title, app: w.app.clone(), name: w.app, pid: w.pid as u32, bounds: w.at.into(), focused: out.is_empty(), ..Window::default() });
        }
        self.last.clone_from(&out);
        out
    }
    fn focus(&mut self, id: &str) -> bool {
        let known = self.last.iter().find(|w| w.id == id).cloned();
        let Some(w) = known.or_else(|| self.windows().into_iter().find(|w| w.id == id)) else { return false };
        let Some(app) = Own::new(unsafe { AXUIElementCreateApplication(w.pid as i32) }) else { return false };
        let get = |of: Ref, name: &str| {
            let mut to: Ref = null();
            unsafe { AXUIElementCopyAttributeValue(of, words(name).of(), &mut to) };
            Own::new(to)
        };
        unsafe { AXUIElementSetMessagingTimeout(app.of(), 1.0) };
        if let Some(all) = get(app.of(), "AXWindows") {
            let one = cf::all(all.of()).into_iter().find(|o| get(*o, "AXTitle").map(|t| text(t.of())).unwrap_or_default() == w.title);
            if let Some(one) = one {
                unsafe { AXUIElementPerformAction(one, words("AXRaise").of()) };
            }
        }
        unsafe { AXUIElementSetAttributeValue(app.of(), words("AXFrontmost").of(), cf::on()) == 0 }
    }
    fn watch(&mut self, on: bool) -> Done {
        if !on {
            if let Some(p) = self.port.take() {
                unsafe { CFMachPortInvalidate(p.of()) };
            }
            self.did.port.set(null());
            self.did.all.borrow_mut().clear();
            return Ok(());
        }
        if self.port.is_some() {
            return Ok(());
        }
        let which = [1, 2, 3, 4, 5, 6, 7, KEY, WHEEL, 25, 26, 27].iter().fold(0u64, |m, t| m | 1 << t);
        let with = &raw const *self.did as *mut c_void;
        // The session, before everybody else, and only listening.
        let port = Own::new(unsafe { CGEventTapCreate(1, 0, 1, which, tap, with) });
        let port = port.ok_or("Allow Input Monitoring in System Settings so your own input can always interrupt the agent.")?;
        unsafe {
            if let Some(source) = Own::new(CFMachPortCreateRunLoopSource(null(), port.of(), 0)) {
                CFRunLoopAddSource(CFRunLoopGetCurrent(), source.of(), kCFRunLoopDefaultMode);
            }
            CGEventTapEnable(port.of(), true);
        }
        self.did.port.set(port.of());
        self.port = Some(port);
        Ok(())
    }
    fn pump(&mut self, wait: Duration, to: &mut Vec<Did>) {
        if self.port.is_none() {
            std::thread::sleep(wait);
            return;
        }
        unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, wait.as_secs_f64(), 1) };
        to.append(&mut self.did.all.borrow_mut());
    }
}

impl Drop for OnMac {
    fn drop(&mut self) {
        let _ = self.watch(false);
    }
}
