//! Glyphs where the Mac knows it: the icon in the menu bar with its menu, the shortcut, waking up, and being told to end.
//! The first thread belongs to the windows. What happens is dealt with on another one, one after the other.
use super::{
    cf::{CGEventSourceSecondsSinceLastEventType, Ref},
    keys, sheet,
};
#[allow(unused_imports)] // the app asks for it here on every system
pub use crate::app::only::alone;
use crate::app::{
    news::{MENU, chosen},
    only,
};
pub use crate::app::news::News;
use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::{
    MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{NSObject, NSObjectProtocol},
    sel,
};
use objc2_app_kit::{NSMenu, NSMenuItem, NSStatusBar, NSStatusItem, NSWorkspace, NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification, NSWorkspaceDidWakeNotification};
use objc2_foundation::{NSDistributedNotificationCenter, NSNotification, NSNotificationCenter, NSString};
use std::{
    cell::RefCell,
    ffi::c_void,
    path::Path,
    ptr::{NonNull, null, null_mut},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, AtomicI32, Ordering},
        mpsc::{Sender, channel},
    },
    time::Duration,
};
use tiny_skia::{Pixmap, PremultipliedColorU8};

static TO: OnceLock<Mutex<Sender<News>>> = OnceLock::new();
static LOCKED: AtomicBool = AtomicBool::new(false);
type Last = Box<dyn Fn() + Send + Sync>;
static LAST: OnceLock<Last> = OnceLock::new();

/// From any thread.
pub fn tell(n: News) {
    if let Some(t) = TO.get() {
        let _ = t.lock().unwrap().send(n);
    }
}
pub fn quit() {
    sheet::quit();
}
/// Nobody can see what happens on the screen.
pub fn locked() -> bool {
    LOCKED.load(Ordering::SeqCst)
}
/// Only Windows wants to be asked for that.
pub fn let_forward(_: u32) {}

/// How long nobody has touched the mouse or the keyboard.
pub fn idle() -> Duration {
    // SAFETY: a plain question. 1: what the keyboard and mouse themselves have done, and all of it.
    Duration::from_secs_f64(unsafe { CGEventSourceSecondsSinceLastEventType(1, u32::MAX) }.clamp(0.0, 1e6))
}

/// Does it on the first thread, and waits for that.
pub fn first<T: Send + 'static>(f: impl FnOnce(MainThreadMarker) -> T + Send + 'static) -> Option<T> {
    if let Some(m) = MainThreadMarker::new() {
        return Some(f(m));
    }
    let (to, from) = channel();
    DispatchQueue::main().exec_async(move || {
        if let Some(m) = MainThreadMarker::new() {
            let _ = to.send(f(m));
        }
    });
    from.recv_timeout(Duration::from_secs(3)).ok()
}

// ---- The shortcut -------------------------------------------------------------------------------------------------------

/// What tells one kind of event from another.
#[repr(C)]
struct Kind(u32, u32);
#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetEventDispatcherTarget() -> Ref;
    fn InstallEventHandler(at: Ref, does: extern "C" fn(Ref, Ref, *mut c_void) -> i32, n: usize, which: *const Kind, with: *mut c_void, to: *mut Ref) -> i32;
    fn RegisterEventHotKey(code: u32, held: u32, id: Kind, at: Ref, how: u32, to: *mut Ref) -> i32;
    fn UnregisterEventHotKey(key: Ref) -> i32;
}
extern "C" fn pressed(_: Ref, _: Ref, _: *mut c_void) -> i32 {
    tell(News::Shortcut);
    0
}

/// "CommandOrControl+Shift+Space", the way it stands in the settings: what is held, and the number of the key.
fn keys_of(name: &str) -> Option<(u32, u16)> {
    let (mut held, mut key) = (0, None);
    for part in name.split('+') {
        match part {
            "CommandOrControl" | "Command" | "Super" | "Meta" => held |= 1 << 8,
            "Shift" => held |= 1 << 9,
            "Alt" | "Option" => held |= 1 << 11,
            "Control" | "Ctrl" => held |= 1 << 12,
            k => {
                let k = k.to_lowercase();
                key = Some(keys::code(match k.as_str() {
                    "return" => "enter",
                    "esc" => "escape",
                    k => k,
                })?);
            }
        }
    }
    Some((held, key?))
}

/// False when it cannot be had. An empty one only takes the old one away.
pub fn shortcut(name: &str) -> bool {
    thread_local! { static NOW: RefCell<(bool, Ref)> = const { RefCell::new((false, null())) }; }
    let name = name.to_owned();
    let done = first(move |_| {
        NOW.with_borrow_mut(|(ready, now)| {
            // SAFETY: all of it on the first thread, and what is taken away was given by the same functions.
            unsafe {
                if !std::mem::replace(ready, true) {
                    let mut to = null();
                    // 5: pressed.
                    InstallEventHandler(GetEventDispatcherTarget(), pressed, 1, &Kind(u32::from_be_bytes(*b"keyb"), 5), null_mut(), &mut to);
                }
                if !now.is_null() {
                    UnregisterEventHotKey(std::mem::replace(now, null()));
                }
                if name.is_empty() {
                    return true;
                }
                let Some((held, code)) = keys_of(&name) else { return false };
                RegisterEventHotKey(code.into(), held, Kind(u32::from_be_bytes(*b"Glyp"), 1), GetEventDispatcherTarget(), 0, now) == 0
            }
        })
    });
    done.unwrap_or(false)
}

// ---- The icon in the menu bar --------------------------------------------------------------------------------------------

define_class!(
    // SAFETY: nothing special is asked of those who inherit from it.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    struct Choice;

    unsafe impl NSObjectProtocol for Choice {}

    impl Choice {
        #[unsafe(method(chosen:))]
        fn chosen(&self, item: &NSMenuItem) {
            if let Some(n) = chosen(item.tag() as usize) {
                tell(n);
            }
        }
    }
);

/// The cursor of Glyphs, folded from paper. The system gives it its colour, so the fold shows as a fainter wing. It is the
/// one that `scripts/icons.mjs` draws.
fn drawn(side: u32) -> Option<Pixmap> {
    const CORNERS: [(f32, f32); 4] = [(78.0, 78.0), (440.0, 212.0), (286.0, 286.0), (212.0, 440.0)];
    const ROUND: f32 = 36.0;
    let on = |x: f32, y: f32| {
        let (mut inside, mut near) = (false, f32::MAX);
        for (i, (ax, ay)) in CORNERS.into_iter().enumerate() {
            let (bx, by) = CORNERS[(i + 1) % 4];
            if (ay > y) != (by > y) && x < ax + (y - ay) * (bx - ax) / (by - ay) {
                inside = !inside;
            }
            let (dx, dy) = (bx - ax, by - ay);
            let t = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
            near = near.min((x - ax - t * dx).hypot(y - ay - t * dy));
        }
        inside || near < ROUND
    };
    let mut p = Pixmap::new(side, side)?;
    for (i, px) in p.pixels_mut().iter_mut().enumerate() {
        let (px_x, px_y) = ((i as u32 % side) as f32, (i as u32 / side) as f32);
        let mut a = 0.0;
        for n in 0..16 {
            let at = |v: f32, n: u32| 259.0 + ((v + (n as f32 + 0.5) / 4.0) / side as f32 * 512.0 - 256.0) / 1.12;
            let (x, y) = (at(px_x, n % 4), at(px_y, n / 4));
            if on(x, y) {
                a += if y > x { 1.0 } else { 0.55 };
            }
        }
        *px = PremultipliedColorU8::from_rgba(0, 0, 0, (a / 16.0 * 255.0) as u8)?;
    }
    Some(p)
}

thread_local! {
    static ICON: RefCell<Option<(Retained<NSStatusItem>, Retained<Choice>)>> = const { RefCell::new(None) };
}

fn icon(mtm: MainThreadMarker) {
    let item = NSStatusBar::systemStatusBar().statusItemWithLength(-2.0);
    // SAFETY: it only makes one.
    let choice: Retained<Choice> = unsafe { msg_send![super(Choice::alloc(mtm).set_ivars(())), init] };
    if let (Some(b), Some(i)) = (item.button(mtm), drawn(36).and_then(|p| sheet::image(&p, 18.0))) {
        i.setTemplate(true);
        b.setImage(Some(&i));
        b.setToolTip(Some(&NSString::from_str("Glyphs")));
    }
    let menu = NSMenu::new(mtm);
    for (name, n) in MENU {
        if name.is_empty() {
            menu.addItem(&NSMenuItem::separatorItem(mtm));
            continue;
        }
        // SAFETY: the one who is told stays for as long as the icon does.
        unsafe {
            let i = NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &NSString::from_str(name), Some(sel!(chosen:)), &NSString::new());
            i.setTag(n as isize);
            i.setTarget(Some(&choice));
            menu.addItem(&i);
        }
    }
    item.setMenu(Some(&menu));
    ICON.set(Some((item, choice)));
}

/// What stands beside the icon when the mouse rests on it.
pub fn tip(text: &str) {
    let text = text.to_owned();
    DispatchQueue::main().exec_async(move || {
        let Some(mtm) = MainThreadMarker::new() else { return };
        ICON.with_borrow(|i| {
            if let Some(b) = i.as_ref().and_then(|i| i.0.button(mtm)) {
                b.setToolTip(Some(&NSString::from_str(&text)));
            }
        });
    });
}

// ---- What the system says ---------------------------------------------------------------------------------------------

fn hear(from: &NSNotificationCenter, name: &NSString, does: impl Fn() + 'static) {
    let does = RcBlock::new(move |_: NonNull<NSNotification>| does());
    // SAFETY: it is called where it was told, on the first thread.
    let kept = unsafe { from.addObserverForName_object_queue_usingBlock(Some(name), None, None, &does) };
    // For as long as the program runs.
    std::mem::forget(kept);
}
fn lock(on: bool) {
    if LOCKED.swap(on, Ordering::SeqCst) && !on {
        tell(News::Unlocked);
    }
}
fn hear_all() {
    let own = NSWorkspace::sharedWorkspace().notificationCenter();
    // SAFETY: these are names that the system has.
    let (wake, access) = unsafe { (NSWorkspaceDidWakeNotification, NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification) };
    hear(&own, wake, || tell(News::Awake));
    hear(&own, access, || tell(News::Looks));
    let all = NSDistributedNotificationCenter::defaultCenter();
    hear(&all, &NSString::from_str("AppleInterfaceThemeChangedNotification"), || {
        // The setting is written a moment later.
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(200));
            tell(News::Looks);
        });
    });
    hear(&all, &NSString::from_str("com.apple.screenIsLocked"), || lock(true));
    hear(&all, &NSString::from_str("com.apple.screenIsUnlocked"), || lock(false));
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
        if libc::pipe(p.as_mut_ptr()) != 0 {
            return;
        }
        for f in p {
            libc::fcntl(f, libc::F_SETFD, libc::FD_CLOEXEC);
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

fn sign(s: sheet::Sign) {
    match s {
        sheet::Sign::Again => tell(News::Show),
        sheet::Sign::Ending => {
            if let Some(l) = LAST.get() {
                l();
            }
        }
    }
}

/// Tells the system about this program. It says whether the system has started it by itself.
pub fn begin() -> Result<bool, String> {
    sheet::begin(Some(sign))?;
    Ok(sheet::at_login())
}
/// When the user logs out, nothing goes on after this.
pub fn at_the_end(does: impl Fn() + Send + Sync + 'static) {
    let _ = LAST.set(Box::new(does));
}

/// Begins to listen. `run` has to follow on the same thread.
pub fn open(_: &Path, in_tray: bool, on: impl Fn(News) + Send + 'static) -> Result<(), String> {
    let mtm = MainThreadMarker::new().ok_or("Glyphs has to begin on the first thread.")?;
    let (to, from) = channel();
    let _ = TO.set(Mutex::new(to));
    std::thread::spawn(move || from.into_iter().for_each(on));
    only::listen(tell);
    hear_the_end();
    if in_tray {
        icon(mtm);
    }
    hear_all();
    Ok(())
}

/// Until it is told to quit.
pub fn run() {
    sheet::run();
    if let Some((item, _)) = ICON.take() {
        NSStatusBar::systemStatusBar().removeStatusItem(&item);
    }
    let _ = shortcut("");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_are_understood() {
        assert_eq!(keys_of("CommandOrControl+Shift+Space"), Some((0x300, 49)));
        assert_eq!((keys_of("Alt+F9"), keys_of("Control+G")), (Some((0x800, 101)), Some((0x1000, 5))));
        assert_eq!((keys_of("Alt+Nonsense"), keys_of("Alt")), (None, None));
    }

    #[test]
    fn the_icon_has_two_wings() {
        let p = drawn(36).unwrap();
        let a = |x: u32, y: u32| p.pixels()[(y * 36 + x) as usize].alpha();
        assert_eq!((a(0, 35), a(12, 18), a(18, 12)), (0, 255, 140));
    }
}
