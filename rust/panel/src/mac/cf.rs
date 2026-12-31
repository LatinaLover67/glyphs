//! The parts of macOS that speak C: values with a type, the run loop, events, windows, and the controls of other apps.
use crate::mind::{calls::Point, ui::Rect};
use std::ffi::{c_char, c_long, c_ulong, c_void};

/// Some value of the system.
pub type Ref = *const c_void;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CGPoint {
    pub x: f64,
    pub y: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CGRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}
#[repr(C)]
pub struct Range {
    pub at: c_long,
    pub length: c_long,
}
impl From<Point> for CGPoint {
    fn from(p: Point) -> Self {
        Self { x: p.x, y: p.y }
    }
}
impl From<CGPoint> for Point {
    fn from(p: CGPoint) -> Self {
        Self { x: p.x, y: p.y }
    }
}
impl From<CGRect> for Rect {
    fn from(r: CGRect) -> Self {
        Self { x: r.x, y: r.y, width: r.width, height: r.height }
    }
}

pub type Tap = unsafe extern "C" fn(Ref, u32, Ref, *mut c_void) -> Ref;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFBooleanTrue: Ref;
    static kCFTypeArrayCallBacks: c_void;
    pub static kCFRunLoopDefaultMode: Ref;
    pub static kCFRunLoopCommonModes: Ref;
    fn CFRelease(v: Ref);
    fn CFRetain(v: Ref) -> Ref;
    fn CFGetTypeID(v: Ref) -> c_ulong;
    fn CFStringGetTypeID() -> c_ulong;
    fn CFNumberGetTypeID() -> c_ulong;
    fn CFBooleanGetTypeID() -> c_ulong;
    fn CFArrayGetTypeID() -> c_ulong;
    fn CFDictionaryGetTypeID() -> c_ulong;
    fn CFStringCreateWithBytes(from: Ref, bytes: *const u8, n: c_long, encoding: u32, external: u8) -> Ref;
    fn CFStringGetLength(s: Ref) -> c_long;
    fn CFStringGetCharacters(s: Ref, range: Range, to: *mut u16);
    fn CFNumberGetValue(n: Ref, kind: c_long, to: *mut c_void) -> u8;
    fn CFBooleanGetValue(b: Ref) -> u8;
    fn CFArrayCreate(from: Ref, values: *const Ref, n: c_long, how: Ref) -> Ref;
    fn CFArrayGetCount(a: Ref) -> c_long;
    fn CFArrayGetValueAtIndex(a: Ref, i: c_long) -> Ref;
    fn CFDictionaryGetValue(d: Ref, key: Ref) -> Ref;
    pub fn CFMachPortCreateRunLoopSource(from: Ref, port: Ref, order: c_long) -> Ref;
    pub fn CFMachPortInvalidate(port: Ref);
    pub fn CFRunLoopGetCurrent() -> Ref;
    pub fn CFRunLoopAddSource(l: Ref, source: Ref, mode: Ref);
    pub fn CFRunLoopRunInMode(mode: Ref, seconds: f64, once: u8) -> i32;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    pub fn CGEventSourceCreate(state: i32) -> Ref;
    pub fn CGEventSourceKeyState(state: i32, key: u16) -> bool;
    pub fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
    pub fn CGEventSourceSecondsSinceLastEventType(state: i32, kind: u32) -> f64;
    pub fn CGEventCreate(source: Ref) -> Ref;
    pub fn CGEventGetLocation(e: Ref) -> CGPoint;
    pub fn CGEventCreateMouseEvent(source: Ref, kind: u32, at: CGPoint, button: u32) -> Ref;
    pub fn CGEventCreateScrollWheelEvent2(source: Ref, units: u32, count: u32, a: i32, b: i32, c: i32) -> Ref;
    pub fn CGEventCreateKeyboardEvent(source: Ref, key: u16, down: bool) -> Ref;
    pub fn CGEventKeyboardSetUnicodeString(e: Ref, n: c_ulong, text: *const u16);
    pub fn CGEventSetFlags(e: Ref, flags: u64);
    pub fn CGEventSetIntegerValueField(e: Ref, field: u32, v: i64);
    pub fn CGEventGetIntegerValueField(e: Ref, field: u32) -> i64;
    pub fn CGEventPost(tap: u32, e: Ref);
    pub fn CGEventTapCreate(at: u32, place: u32, how: u32, which: u64, tap: Tap, with: *mut c_void) -> Ref;
    pub fn CGEventTapEnable(port: Ref, on: bool);
    pub fn CGPreflightListenEventAccess() -> bool;
    pub fn CGRequestListenEventAccess() -> bool;
    pub fn CGPreflightScreenCaptureAccess() -> bool;
    pub fn CGRequestScreenCaptureAccess() -> bool;
    pub fn CGWindowListCopyWindowInfo(which: u32, besides: u32) -> Ref;
    fn CGRectMakeWithDictionaryRepresentation(d: Ref, to: *mut CGRect) -> bool;
    pub fn CGGetActiveDisplayList(most: u32, to: *mut u32, n: *mut u32) -> i32;
    pub fn CGDisplayBounds(id: u32) -> CGRect;
    pub fn CGMainDisplayID() -> u32;
    pub fn CGDisplayCopyDisplayMode(id: u32) -> Ref;
    pub fn CGDisplayModeGetPixelWidth(mode: Ref) -> usize;
    pub fn CGDisplayModeGetWidth(mode: Ref) -> usize;
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    pub fn AXIsProcessTrusted() -> u8;
    pub fn AXUIElementCreateApplication(pid: i32) -> Ref;
    pub fn AXUIElementCreateSystemWide() -> Ref;
    pub fn AXUIElementSetMessagingTimeout(of: Ref, seconds: f32) -> i32;
    pub fn AXUIElementCopyAttributeValue(of: Ref, name: Ref, to: *mut Ref) -> i32;
    pub fn AXUIElementCopyMultipleAttributeValues(of: Ref, names: Ref, how: u32, to: *mut Ref) -> i32;
    pub fn AXUIElementSetAttributeValue(of: Ref, name: Ref, v: Ref) -> i32;
    pub fn AXUIElementCopyElementAtPosition(of: Ref, x: f32, y: f32, to: *mut Ref) -> i32;
    pub fn AXUIElementPerformAction(of: Ref, name: Ref) -> i32;
    pub fn AXValueGetValue(v: Ref, kind: u32, to: *mut c_void) -> u8;
    fn AXValueGetTypeID() -> c_ulong;
}

unsafe extern "C" {
    fn proc_pidpath(pid: i32, to: *mut c_char, size: u32) -> i32;
}

/// One that is ours, and that is given back at the end.
pub struct Own(Ref);
impl Own {
    /// None for nothing.
    pub fn new(r: Ref) -> Option<Own> {
        (!r.is_null()).then_some(Own(r))
    }
    pub fn of(&self) -> Ref {
        self.0
    }
    pub fn shared(r: Ref) -> Option<Own> {
        // SAFETY: whoever hands it over still holds it.
        Own::new(if r.is_null() { r } else { unsafe { CFRetain(r) } })
    }
}
impl Drop for Own {
    fn drop(&mut self) {
        // SAFETY: it is ours, once.
        unsafe { CFRelease(self.0) }
    }
}

pub fn words(s: &str) -> Own {
    // SAFETY: it copies them. 0x08000100 is UTF-8.
    Own(unsafe { CFStringCreateWithBytes(std::ptr::null(), s.as_ptr(), s.len() as c_long, 0x0800_0100, 0) })
}
pub fn list(all: &[Ref]) -> Own {
    // SAFETY: it holds on to each of them.
    Own(unsafe { CFArrayCreate(std::ptr::null(), all.as_ptr(), all.len() as c_long, &raw const kCFTypeArrayCallBacks) })
}
pub fn on() -> Ref {
    // SAFETY: it is always there.
    unsafe { kCFBooleanTrue }
}

fn is(r: Ref, kind: unsafe extern "C" fn() -> c_ulong) -> bool {
    // SAFETY: something that somebody holds, or nothing.
    !r.is_null() && unsafe { CFGetTypeID(r) == kind() }
}

/// Empty when it is something else.
pub fn text(r: Ref) -> String {
    if !is(r, CFStringGetTypeID) {
        return String::new();
    }
    // SAFETY: there is room for all of them.
    unsafe {
        let n = CFStringGetLength(r);
        let mut to = vec![0u16; n as usize];
        CFStringGetCharacters(r, Range { at: 0, length: n }, to.as_mut_ptr());
        String::from_utf16_lossy(&to)
    }
}
pub fn number(r: Ref) -> Option<f64> {
    let mut to = 0f64;
    // SAFETY: 13 is a double.
    (is(r, CFNumberGetTypeID) && unsafe { CFNumberGetValue(r, 13, (&raw mut to).cast()) } != 0).then_some(to)
}
pub fn yes(r: Ref) -> Option<bool> {
    // SAFETY: it is one of the two.
    is(r, CFBooleanGetTypeID).then(|| unsafe { CFBooleanGetValue(r) } != 0)
}
/// What is in it belongs to it.
pub fn all(r: Ref) -> Vec<Ref> {
    if !is(r, CFArrayGetTypeID) {
        return Vec::new();
    }
    // SAFETY: so many there are.
    unsafe { (0..CFArrayGetCount(r)).map(|i| CFArrayGetValueAtIndex(r, i)).collect() }
}
pub fn get(r: Ref, key: &str) -> Ref {
    // SAFETY: the answer belongs to it.
    if is(r, CFDictionaryGetTypeID) { unsafe { CFDictionaryGetValue(r, words(key).of()) } } else { std::ptr::null() }
}
pub fn rect(r: Ref) -> Option<CGRect> {
    let mut to = CGRect::default();
    // SAFETY: it only writes that.
    (is(r, CFDictionaryGetTypeID) && unsafe { CGRectMakeWithDictionaryRepresentation(r, &mut to) }).then_some(to)
}
/// A place or a size of a control.
pub fn pair(r: Ref, kind: u32) -> [f64; 2] {
    let mut to = [0f64; 2];
    if is(r, AXValueGetTypeID) {
        // SAFETY: both kinds are two numbers.
        unsafe { AXValueGetValue(r, kind, to.as_mut_ptr().cast()) };
    }
    to
}

/// Where the program of a process is.
pub fn path_of(pid: i32) -> String {
    let mut to = vec![0u8; 4096];
    // SAFETY: the size is the right one.
    let n = unsafe { proc_pidpath(pid, to.as_mut_ptr().cast(), to.len() as u32) };
    String::from_utf8_lossy(&to[..n.max(0) as usize]).into_owned()
}
/// Whether another process is this program, too.
pub fn is_ours(pid: i32) -> bool {
    let path = path_of(pid);
    !path.is_empty() && path == path_of(std::process::id() as i32)
}

/// Where the mouse is, counted from the upper left corner of the main screen.
pub fn mouse() -> CGPoint {
    // SAFETY: an event of ours that is given back.
    unsafe { Own::new(CGEventCreate(std::ptr::null())).map(|e| CGEventGetLocation(e.of())).unwrap_or_default() }
}

/// An open window.
pub struct Seen {
    pub id: u32,
    pub pid: i32,
    pub layer: i32,
    pub app: String,
    pub title: String,
    pub at: CGRect,
    pub alpha: f64,
}
/// From front to back.
pub fn windows() -> Vec<Seen> {
    // SAFETY: 1 is only those on the screen, 16 without the desktop itself.
    let Some(l) = Own::new(unsafe { CGWindowListCopyWindowInfo(1 | 16, 0) }) else { return Vec::new() };
    let n = |w, key| number(get(w, key)).unwrap_or(0.0);
    all(l.of())
        .into_iter()
        .filter_map(|w| {
            let at = rect(get(w, "kCGWindowBounds"))?;
            Some(Seen {
                id: n(w, "kCGWindowNumber") as u32,
                pid: n(w, "kCGWindowOwnerPID") as i32,
                layer: n(w, "kCGWindowLayer") as i32,
                app: text(get(w, "kCGWindowOwnerName")),
                title: text(get(w, "kCGWindowName")),
                at,
                alpha: number(get(w, "kCGWindowAlpha")).unwrap_or(1.0),
            })
        })
        .collect()
}
