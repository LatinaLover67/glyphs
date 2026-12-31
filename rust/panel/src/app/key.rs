//! The key that is held down to talk, in any app. The system only tells programs about keys that belong to them, so this
//! one is looked at again and again, which costs nothing worth mentioning.
const EVERY_MS: u64 = 15;
/// Another key so soon after it means a shortcut, not talking.
const SHORTCUT_MS: u64 = 400;

/// The numbers that Windows has for the keys.
#[cfg(windows)]
mod keys {
    /// Ctrl, Alt and the Windows key, left and right.
    pub const MODIFIERS: [i32; 6] = [0xa2, 0xa3, 0xa4, 0xa5, 0x5b, 0x5c];
    /// Alt, Insert, Pause, Scroll Lock, and the usual one.
    pub const NAMED: [i32; 5] = [0xa5, 0x2d, 0x13, 0x91, 0xa3];
    pub fn f(n: i32) -> i32 {
        0x6f + n
    }
    pub fn others() -> impl Iterator<Item = i32> {
        (0x08..0xff).filter(|k| !(0x10..=0x12).contains(k) && !(0xa0..=0xa5).contains(k))
    }
    #[cfg(test)]
    pub const W_C: [i32; 2] = [0x57, 0x43];
}
/// The numbers that X servers have for them on every keyboard since 2010: those of the Linux kernel, and 8.
#[cfg(all(unix, not(target_os = "macos")))]
mod keys {
    pub const MODIFIERS: [i32; 6] = [37, 105, 64, 108, 133, 134];
    pub const NAMED: [i32; 5] = [108, 118, 127, 78, 105];
    pub fn f(n: i32) -> i32 {
        match n {
            1..=10 => 66 + n,
            11 | 12 => 84 + n,
            _ => 178 + n,
        }
    }
    /// Without the shift keys and those that lock something.
    pub fn others() -> impl Iterator<Item = i32> {
        (9..248).filter(|k| ![37, 50, 62, 64, 66, 77, 105, 108, 133, 134].contains(k))
    }
    #[cfg(test)]
    pub const W_C: [i32; 2] = [25, 54];
}
/// The numbers that macOS has for them.
#[cfg(target_os = "macos")]
mod keys {
    pub const MODIFIERS: [i32; 6] = [0x3b, 0x3e, 0x3a, 0x3d, 0x37, 0x36];
    /// There are no Insert, Pause and Scroll Lock keys. F13 to F15 stand in their place.
    pub const NAMED: [i32; 5] = [0x3d, 0x72, 0x71, 0x6b, 0x3d];
    pub fn f(n: i32) -> i32 {
        [0x7a, 0x78, 0x63, 0x76, 0x60, 0x61, 0x62, 0x64, 0x65, 0x6d, 0x67, 0x6f, 0x69, 0x6b, 0x71, 0x6a, 0x40, 0x4f, 0x50, 0x5a].get(n as usize - 1).copied().unwrap_or(0xff)
    }
    /// Without the shift keys, the one for capitals and Fn.
    pub fn others() -> impl Iterator<Item = i32> {
        (0..0x7f).filter(|k| !(0x36..=0x3f).contains(k))
    }
    #[cfg(test)]
    pub const W_C: [i32; 2] = [0x0d, 0x08];
}
use keys::MODIFIERS;

/// The number that the system has for it. Empty is the usual one.
pub fn number(name: &str) -> i32 {
    let [alt, insert, pause, lock, usual] = keys::NAMED;
    match name {
        "AltRight" => alt,
        "Insert" => insert,
        "Pause" => pause,
        "ScrollLock" => lock,
        "ControlRight" if cfg!(target_os = "macos") => MODIFIERS[1],
        f => f.strip_prefix('F').and_then(|n| n.parse::<i32>().ok()).filter(|n| (1..=24).contains(n)).map_or(usual, keys::f),
    }
}

/// What stands on it.
pub fn name(code: &str) -> &str {
    match code {
        "" if cfg!(target_os = "macos") => "Right Option",
        "" | "ControlRight" => "Right Ctrl",
        "AltRight" if cfg!(target_os = "macos") => "Right Option",
        "AltRight" => "Right Alt",
        "ScrollLock" => "Scroll Lock",
        k => k,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Said {
    Press,
    Release,
    Cancel,
}

#[derive(Default)]
pub struct Key {
    code: i32,
    /// Down since then, and whether that is still talking.
    since: Option<(u64, bool)>,
    /// What was down before it does not count until it has been let go.
    held: bool,
    others: Vec<i32>,
}

fn others(but: i32) -> impl Iterator<Item = i32> {
    keys::others().filter(move |k| *k != but)
}

impl Key {
    /// To be called every few milliseconds.
    pub fn look(&mut self, code: i32, now: u64, down: &dyn Fn(i32) -> bool) -> Option<Said> {
        if code != self.code {
            // It may be down because it was just chosen.
            let talking = self.since.take().is_some_and(|s| s.1);
            (self.code, self.held) = (code, down(code));
            return talking.then_some(Said::Cancel);
        }
        let is = down(code);
        match self.since {
            None if !is => self.held = false,
            None if self.held => {}
            None => {
                // The right Alt key comes with Ctrl on many keyboards.
                let shortcut = !MODIFIERS.contains(&code) && MODIFIERS.iter().any(|m| down(*m));
                self.since = Some((now, !shortcut));
                self.others = others(code).filter(|k| down(*k)).collect();
                return (!shortcut).then_some(Said::Press);
            }
            Some((_, talking)) if !is => {
                self.since = None;
                return talking.then_some(Said::Release);
            }
            Some((at, true)) if now - at < SHORTCUT_MS && others(code).any(|k| down(k) && !self.others.contains(&k)) => {
                self.since = Some((at, false));
                return Some(Said::Cancel);
            }
            Some(_) => {}
        }
        None
    }
}

/// Watches it from now on. `code` says which one, and nothing while none is to be watched.
#[cfg(windows)]
pub fn watch(code: impl Fn() -> i32 + Send + 'static, on: impl Fn(Said) + Send + 'static) {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    // SAFETY: it only asks.
    turn(code, |_| |k| unsafe { GetAsyncKeyState(k) } < 0, on);
}
#[cfg(target_os = "linux")]
pub fn watch(code: impl Fn() -> i32 + Send + 'static, on: impl Fn(Said) + Send + 'static) {
    let x = crate::linux::x::X::open();
    let wayland = crate::linux::x::wayland();
    turn(code, move |code| {
        // An X server only knows of the keys in Wayland while one of its own windows has the keyboard. The desktop tells about
        // that one key, and takes care that it is no other shortcut.
        let down = x.as_ref().map(crate::linux::x::X::keys).unwrap_or_default();
        move |k: i32| {
            let is = down.get(k as usize / 8).is_some_and(|b| b & 1 << (k % 8) != 0);
            if wayland { k == code && (is || crate::linux::access::held()) } else { is }
        }
    }, on);
}
#[cfg(target_os = "macos")]
pub fn watch(code: impl Fn() -> i32 + Send + 'static, on: impl Fn(Said) + Send + 'static) {
    // SAFETY: it only asks. 1: the keys themselves, not what programs send.
    turn(code, |_| |k| unsafe { crate::mac::cf::CGEventSourceKeyState(1, k as u16) }, on);
}

/// `look` says what is down at that moment.
fn turn<D: Fn(i32) -> bool>(code: impl Fn() -> i32 + Send + 'static, look: impl Fn(i32) -> D + Send + 'static, on: impl Fn(Said) + Send + 'static) {
    std::thread::spawn(move || {
        let (mut key, begun) = (Key::default(), std::time::Instant::now());
        loop {
            let code = code();
            if let Some(s) = key.look(code, begun.elapsed().as_millis() as u64, &look(code)) {
                on(s);
            }
            std::thread::sleep(std::time::Duration::from_millis(EVERY_MS));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rig(Key, u64, i32);
    impl Rig {
        fn new(name: &str) -> Rig {
            let mut r = Rig(Key::default(), 0, number(name));
            r.at(0, &[]);
            r
        }
        fn at(&mut self, ms: u64, keys: &[i32]) -> Option<Said> {
            self.1 += ms;
            self.0.look(self.2, self.1, &|k| keys.contains(&k))
        }
    }
    const W: i32 = keys::W_C[0];
    const C: i32 = keys::W_C[1];

    #[test]
    fn held_and_let_go_whatever_else_is_typed() {
        let mut r = Rig::new("ControlRight");
        let k = r.2;
        assert_eq!((r.at(15, &[W]), r.at(15, &[W, k]), r.at(15, &[W, k]), r.at(500, &[k]), r.at(15, &[k, C])), (None, Some(Said::Press), None, None, None));
        assert_eq!((r.at(15, &[]), r.at(15, &[])), (Some(Said::Release), None));
    }

    #[test]
    fn a_shortcut_is_not_talking() {
        let mut r = Rig::new("ControlRight");
        let k = r.2;
        assert_eq!((r.at(15, &[k]), r.at(100, &[k, C]), r.at(900, &[k]), r.at(15, &[])), (Some(Said::Press), Some(Said::Cancel), None, None));
        let mut f = Rig::new("F4");
        let k = f.2;
        assert_eq!((f.at(15, &[MODIFIERS[2]]), f.at(15, &[MODIFIERS[2], k]), f.at(15, &[k]), f.at(15, &[]), f.at(15, &[k])), (None, None, None, None, Some(Said::Press)));
    }

    #[test]
    fn a_newly_chosen_one_counts_after_it_was_let_go() {
        let mut r = Rig::new("");
        let f8 = number("F8");
        r.at(15, &[f8]);
        r.2 = f8;
        assert_eq!((r.at(15, &[f8]), r.at(500, &[f8]), r.at(15, &[]), r.at(15, &[f8])), (None, None, None, Some(Said::Press)));
        let all = ["ControlRight", "F1", "F10", "F11", "F24", "Insert", "Pause", "ScrollLock"].map(number);
        #[cfg(windows)]
        assert_eq!(all, [0xa3, 0x70, 0x79, 0x7a, 0x87, 0x2d, 0x13, 0x91]);
        #[cfg(target_os = "linux")]
        assert_eq!(all, [105, 67, 76, 95, 202, 118, 127, 78]);
        #[cfg(target_os = "macos")]
        assert_eq!(all[..4], [0x3e, 0x7a, 0x6d, 0x67]);
    }
}
