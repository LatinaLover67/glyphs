//! The key that is held down to talk, in any app. The system only tells programs about keys that belong to them, so this
//! one is looked at again and again, which costs nothing worth mentioning.
const EVERY_MS: u64 = 15;
/// Another key so soon after it means a shortcut, not talking.
const SHORTCUT_MS: u64 = 400;
const MODIFIERS: [i32; 6] = [0xa2, 0xa3, 0xa4, 0xa5, 0x5b, 0x5c];

/// The number that Windows has for it. Empty is the usual one.
pub fn number(name: &str) -> i32 {
    match name {
        "AltRight" => 0xa5,
        "Insert" => 0x2d,
        "Pause" => 0x13,
        "ScrollLock" => 0x91,
        f => f.strip_prefix('F').and_then(|n| n.parse::<i32>().ok()).map_or(0xa3, |n| 0x6f + n),
    }
}

/// What stands on it.
pub fn name(code: &str) -> &str {
    match code {
        "" | "ControlRight" => "Right Ctrl",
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
    (0x08..0xff).filter(move |k| *k != but && !(0x10..=0x12).contains(k) && !(0xa0..=0xa5).contains(k))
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
    std::thread::spawn(move || {
        let (mut key, begun) = (Key::default(), std::time::Instant::now());
        loop {
            // SAFETY: it only asks.
            if let Some(s) = key.look(code(), begun.elapsed().as_millis() as u64, &|k| unsafe { GetAsyncKeyState(k) } < 0) {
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
    const W: i32 = 0x57;
    const C: i32 = 0x43;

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
        assert_eq!((f.at(15, &[0xa4]), f.at(15, &[0xa4, k]), f.at(15, &[k]), f.at(15, &[]), f.at(15, &[k])), (None, None, None, None, Some(Said::Press)));
    }

    #[test]
    fn a_newly_chosen_one_counts_after_it_was_let_go() {
        let mut r = Rig::new("");
        let f8 = number("F8");
        r.at(15, &[f8]);
        r.2 = f8;
        assert_eq!((r.at(15, &[f8]), r.at(500, &[f8]), r.at(15, &[]), r.at(15, &[f8])), (None, None, None, Some(Said::Press)));
        assert_eq!(["ControlRight", "F1", "F24", "Insert", "Pause", "ScrollLock"].map(number), [0xa3, 0x70, 0x87, 0x2d, 0x13, 0x91]);
    }
}
