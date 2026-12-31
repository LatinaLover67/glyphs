//! Input on an X server: the XTEST extension to send it, and raw events of XInput 2 to tell the user's own from ours.
//!
//! XTEST has devices of its own. What they do is ours when it is something that was just sent from here. Everything else is
//! the user, also what remote-desktop software sends that way, because a person is behind that.
use super::{names::Names, x::X};
use crate::{
    act::{Did, Done, Driver, Kind},
    mind::{
        calls::{Button, Point},
        ui::{Rect, Window as Info},
    },
};
use std::{
    collections::{HashMap, HashSet},
    os::fd::AsRawFd,
    time::{Duration, Instant},
};
use x11rb::{
    connection::Connection,
    protocol::{
        Event,
        xinput::{ConnectionExt as _, Device, EventMask, XIEventMask},
        xproto::{ConnectionExt as _, Mapping, Window},
        xtest::ConnectionExt as _,
    },
    wrapper::ConnectionExt as _,
};

/// What was sent and has not come back after this long never will.
const ECHO: Duration = Duration::from_millis(500);
/// Signs that the keyboard does not have borrow one of this many unused keys, in turn.
const SPARE: usize = 12;
const SHIFT: u32 = 0xffe1;
const PRESS: u8 = 2;
const LIFT: u8 = 3;
const DOWN: u8 = 4;
const UP: u8 = 5;
const MOVE: u8 = 6;

/// The number that X has for a key, by the name that the agent uses.
pub fn sign_of(key: &str) -> Option<u32> {
    if let Some(n) = key.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()) {
        return (1..=24).contains(&n).then_some(0xffbd + n);
    }
    let mut c = key.chars();
    if let (Some(c), None) = (c.next(), c.next()) {
        return Some(sign(c));
    }
    Some(match key {
        "ctrl" => 0xffe3,
        "alt" => 0xffe9,
        "shift" => SHIFT,
        "meta" => 0xffeb,
        "enter" => 0xff0d,
        "tab" => 0xff09,
        "space" => 0x20,
        "backspace" => 0xff08,
        "escape" => 0xff1b,
        "delete" => 0xffff,
        "insert" => 0xff63,
        "home" => 0xff50,
        "end" => 0xff57,
        "pageup" => 0xff55,
        "pagedown" => 0xff56,
        "up" => 0xff52,
        "down" => 0xff54,
        "left" => 0xff51,
        "right" => 0xff53,
        "capslock" => 0xffe5,
        "printscreen" => 0xff61,
        "contextmenu" => 0xff67,
        "volumedown" => 0x1008_ff11,
        "volumeup" => 0x1008_ff13,
        "playpause" => 0x1008_ff14,
        "previoustrack" => 0x1008_ff16,
        "nexttrack" => 0x1008_ff17,
        _ => return None,
    })
}
/// The same for something that is written.
pub fn sign(c: char) -> u32 {
    match c as u32 {
        n @ (0x20..=0x7e | 0xa0..=0xff) => n,
        n => 0x0100_0000 + n,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Sent {
    Move,
    Key(u32),
    Button(u32),
}
/// What was sent from here and has to come back as an event.
#[derive(Default)]
struct Echoes(Vec<(Sent, Instant)>);
impl Echoes {
    fn sent(&mut self, what: Sent, now: Instant) {
        self.0.retain(|e| now - e.1 < ECHO);
        self.0.push((what, now));
    }
    /// True when this one is ours.
    fn back(&mut self, what: Sent, now: Instant) -> bool {
        let Some(i) = self.0.iter().position(|e| e.0 == what && now - e.1 < ECHO) else { return false };
        if what == Sent::Move {
            // Moving to where the pointer is already causes no event, so earlier moves are done with as well.
            let mut n = 0;
            self.0.retain(|e| {
                n += 1;
                e.0 != Sent::Move || n > i + 1
            });
        } else {
            self.0.remove(i);
        }
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct At {
    code: u8,
    shifted: bool,
}
/// The keys, by what they write in the layout that is in use.
#[derive(Default)]
struct Keyboard {
    group: Option<u16>,
    by: HashMap<u32, At>,
    spare: Vec<u8>,
    turn: usize,
    /// Which unused key writes what for now.
    lent: HashMap<u32, u8>,
}

fn layout(first: u8, per: usize, signs: &[u32], group: u16) -> (HashMap<u32, At>, Vec<u8>) {
    let (mut by, mut free) = (HashMap::new(), Vec::new());
    for (i, all) in signs.chunks(per.max(1)).enumerate() {
        let code = first + i as u8;
        if all.iter().all(|s| *s == 0) {
            free.push(code);
        }
        let of = |n: usize| all.get(n).copied().unwrap_or(0);
        // The first two belong to the first layout, the next two to the second one.
        let from = if group == 1 && per >= 4 && (of(2) != 0 || of(3) != 0) { 2 } else { 0 };
        for level in [0, 1] {
            let mut s = of(from + level);
            if s == 0 && level == 1 && (0x61..=0x7a).contains(&of(from)) {
                s = of(from) - 32;
            }
            if s != 0 {
                by.entry(s).or_insert(At { code, shifted: level == 1 });
            }
        }
    }
    free.reverse();
    free.truncate(SPARE);
    (by, free)
}

pub struct OnX {
    /// For questions. What goes wrong there or is told by itself is of no interest.
    x: X,
    /// What is sent, and what the user does.
    line: X,
    echoes: Echoes,
    k: Keyboard,
    held: HashSet<String>,
    /// Keys that needed Shift, which was not held.
    helped: HashSet<String>,
    names: Names,
    watching: bool,
    escape: u8,
    /// The devices of XTEST, which anybody may use.
    tests: HashSet<u16>,
}

fn said(e: impl std::fmt::Display) -> String {
    format!("The X server did not do it: {e}")
}

impl OnX {
    pub fn open() -> Option<OnX> {
        let (x, line) = (X::open()?, X::open()?);
        // A menu that holds the pointer and the keyboard for itself would otherwise keep our clicks out.
        let _ = line.c.xtest_grab_control(true);
        Some(OnX { x, line, echoes: Echoes::default(), k: Keyboard::default(), held: HashSet::new(), helped: HashSet::new(), names: Names::default(), watching: false, escape: 9, tests: HashSet::new() })
    }

    fn fake(&mut self, kind: u8, detail: u8, at: (i16, i16)) -> Done {
        self.line.c.xtest_fake_input(kind, detail, 0, x11rb::NONE, at.0, at.1, 0).map(drop).map_err(said)
    }
    fn flush(&self) -> Done {
        self.line.c.flush().map_err(said)
    }
    /// Where the mouse is, and what is held.
    fn pointer(&self) -> (i32, i32, u16) {
        self.line.pointer().map(|p| (p.0, p.1, p.2)).unwrap_or_default()
    }

    fn read_keyboard(&mut self, group: u16) {
        let s = self.line.c.setup();
        let (first, last) = (s.min_keycode, s.max_keycode);
        let Some(m) = self.line.c.get_keyboard_mapping(first, last - first + 1).ok().and_then(|r| r.reply().ok()) else { return };
        let (by, free) = layout(first, m.keysyms_per_keycode as usize, &m.keysyms, group);
        (self.k.by, self.k.group) = (by, Some(group));
        if self.k.spare.is_empty() {
            self.k.spare = free;
        }
    }
    fn write_key(&self, code: u8, sign: u32) {
        let _ = self.line.c.change_keyboard_mapping(1, code, 2, &[sign, sign]);
    }
    fn find(&mut self, sign: u32) -> Result<At, String> {
        // X packs the layout that is in use into the state of the pointer.
        let group = (self.pointer().2 >> 13) & 3;
        if self.k.group != Some(group) {
            self.read_keyboard(group);
        }
        if let Some(at) = self.k.by.get(&sign) {
            return Ok(*at);
        }
        let n = self.k.spare.len();
        if n == 0 {
            return Err("This keyboard has no free key for that character.".into());
        }
        let code = self.k.spare[self.k.turn % n];
        self.k.turn += 1;
        self.write_key(code, sign);
        let _ = self.line.c.sync();
        let old: Vec<u32> = self.k.lent.iter().filter(|l| *l.1 == code).map(|l| *l.0).collect();
        for s in old {
            self.k.lent.remove(&s);
            self.k.by.remove(&s);
        }
        self.k.lent.insert(sign, code);
        let at = At { code, shifted: false };
        self.k.by.insert(sign, at);
        Ok(at)
    }
    fn press(&mut self, code: u8, down: bool) -> Done {
        if down {
            self.echoes.sent(Sent::Key(code.into()), Instant::now());
        }
        self.fake(if down { PRESS } else { LIFT }, code, (0, 0))
    }

    // ---- Windows ------------------------------------------------------------------------------------------------------

    /// What the user sees of a window: with its frame, and without the shadow that some apps draw themselves.
    fn bounds(&self, w: Window, p: super::x::Place) -> Rect {
        let four = |name| {
            let mut v = self.x.numbers(w, name);
            v.resize(4, 0);
            [v[0] as i32, v[1] as i32, v[2] as i32, v[3] as i32]
        };
        let ([l, r, t, b], [sl, sr, st, sb]) = (four("_NET_FRAME_EXTENTS"), four("_GTK_FRAME_EXTENTS"));
        Rect { x: (p.x - l + sl).into(), y: (p.y - t + st).into(), width: (p.w + l + r - sl - sr).into(), height: (p.h + t + b - st - sb).into() }
    }

    fn user_did(&mut self, e: Event) -> Option<Did> {
        let now = Instant::now();
        let (kind, sent, source, code) = match e {
            Event::XinputRawKeyPress(e) => (Kind::Key, Sent::Key(e.detail), e.sourceid, Some(e.detail as i32)),
            Event::XinputRawButtonPress(e) => (if (4..=7).contains(&e.detail) { Kind::Wheel } else { Kind::Button }, Sent::Button(e.detail), e.sourceid, None),
            Event::XinputRawMotion(e) => (Kind::Move, Sent::Move, e.sourceid, None),
            // The keyboard was changed, by the user or by ourselves.
            Event::MappingNotify(m) if m.request != Mapping::POINTER && self.k.lent.is_empty() => {
                self.k.group = None;
                return None;
            }
            _ => return None,
        };
        if self.tests.contains(&source) && self.echoes.back(sent, now) {
            return None;
        }
        let p = self.pointer();
        Some(Did { kind, at: Point { x: p.0.into(), y: p.1.into() }, escape: code == Some(self.escape.into()), from: None, code })
    }
}

impl Driver for OnX {
    fn move_to(&mut self, to: Point) -> Done {
        self.echoes.sent(Sent::Move, Instant::now());
        let whole = |v: f64| v.round().clamp(-32768.0, 32767.0) as i16;
        self.line.c.xtest_fake_input(MOVE, 0, 0, self.line.root, whole(to.x), whole(to.y), 0).map_err(said)?;
        self.flush()
    }

    fn button(&mut self, b: Button, down: bool, _: Point, _: u32) -> Done {
        let n = match b {
            Button::Left => 1,
            Button::Middle => 2,
            Button::Right => 3,
        };
        if down {
            self.echoes.sent(Sent::Button(n.into()), Instant::now());
        }
        self.fake(if down { DOWN } else { UP }, n, (0, 0))?;
        self.flush()
    }

    fn wheel(&mut self, dx: f64, dy: f64, at: Point) -> Done {
        self.move_to(at)?;
        for (d, back, on) in [(dy, 4u8, 5u8), (dx, 6, 7)] {
            // There are only whole notches here.
            let n = if d.abs() >= 0.3 { d.abs().round().max(1.0) as u32 } else { 0 };
            for _ in 0..n {
                let b = if d < 0.0 { back } else { on };
                self.echoes.sent(Sent::Button(b.into()), Instant::now());
                self.fake(DOWN, b, (0, 0))?;
                self.fake(UP, b, (0, 0))?;
            }
        }
        self.flush()
    }

    fn key(&mut self, key: &str, down: bool) -> Done {
        let at = self.find(sign_of(key).ok_or_else(|| format!("There is no key called {key} here."))?)?;
        let shift = self.find(SHIFT)?.code;
        if down && at.shifted && !self.held.contains("shift") {
            self.helped.insert(key.into());
            self.press(shift, true)?;
        }
        self.press(at.code, down)?;
        if down {
            self.held.insert(key.into());
        } else {
            self.held.remove(key);
            if self.helped.remove(key) {
                self.press(shift, false)?;
            }
        }
        self.flush()
    }

    fn character(&mut self, c: char) -> Done {
        let at = self.find(sign(c))?;
        // With Caps Lock on, letters come out the other way round.
        let lent = self.k.lent.values().any(|k| *k == at.code);
        let flip = self.pointer().2 & 2 != 0 && c.to_lowercase().ne(c.to_uppercase()) && !lent;
        let shift = if at.shifted != flip { Some(self.find(SHIFT)?.code) } else { None };
        if let Some(s) = shift {
            self.press(s, true)?;
        }
        self.press(at.code, true)?;
        self.press(at.code, false)?;
        if let Some(s) = shift {
            self.press(s, false)?;
        }
        self.flush()
    }

    fn cursor(&mut self) -> Point {
        let p = self.pointer();
        Point { x: p.0.into(), y: p.1.into() }
    }

    fn windows(&mut self) -> Vec<Info> {
        let (root, first) = (self.x.root, |x: &X, w: Window, name: &str| x.numbers(w, name).first().copied());
        let (active, here) = (first(&self.x, root, "_NET_ACTIVE_WINDOW").unwrap_or(0), first(&self.x, root, "_NET_CURRENT_DESKTOP"));
        let parts = ["_NET_WM_WINDOW_TYPE_DESKTOP", "_NET_WM_WINDOW_TYPE_DOCK"].map(|n| self.x.atom(n));
        let hidden = self.x.atom("_NET_WM_STATE_HIDDEN");
        let mut out = Vec::new();
        for w in self.x.clients().into_iter().rev() {
            let Some(p) = self.x.place(w).filter(|p| p.w > 0 && p.depth > 0) else { continue };
            if first(&self.x, w, "_NET_WM_WINDOW_TYPE").is_some_and(|t| parts.contains(&t)) {
                continue;
            }
            let class = self.x.text(w, "WM_CLASS").split('\0').next_back().unwrap_or_default().to_owned();
            let title = Some(self.x.text(w, "_NET_WM_NAME")).filter(|t| !t.is_empty()).unwrap_or_else(|| self.x.text(w, "WM_NAME"));
            let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
            if class.is_empty() && title.is_empty() {
                continue;
            }
            // The last one is on every desktop.
            let away = first(&self.x, w, "_NET_WM_DESKTOP").is_some_and(|d| d != u32::MAX && here.is_some_and(|h| h != d));
            let pid = first(&self.x, w, "_NET_WM_PID").unwrap_or(0);
            let name = self.names.name(&class);
            out.push(Info {
                id: w.to_string(),
                app: self.names.program(pid, if class.is_empty() { &title } else { &class }),
                name: if name.is_empty() { title.clone() } else { name },
                title,
                pid,
                bounds: self.bounds(w, p),
                focused: w == active,
                minimized: away || self.x.numbers(w, "_NET_WM_STATE").contains(&hidden) || !self.x.viewable(w),
                ..Info::default()
            });
        }
        out
    }

    fn focus(&mut self, id: &str) -> bool {
        let Ok(w) = id.parse::<u32>() else { return false };
        if self.x.place(w).is_none() {
            return false;
        }
        self.x.front(w);
        let is = |x: &X| x.numbers(x.root, "_NET_ACTIVE_WINDOW").first() == Some(&w);
        (0..40).any(|_| {
            is(&self.x) || {
                std::thread::sleep(Duration::from_millis(10));
                false
            }
        })
    }

    fn watch(&mut self, on: bool) -> Done {
        if on == self.watching {
            return Ok(());
        }
        let mask = |m: XIEventMask| [EventMask { deviceid: Device::ALL_MASTER.into(), mask: vec![m] }];
        let c = &self.line.c;
        if on {
            const NO: &str = "This X server does not tell your own input apart, so you could not interrupt the agent.";
            c.xinput_xi_query_version(2, 2).ok().and_then(|r| r.reply().ok()).filter(|v| v.major_version >= 2).ok_or(NO)?;
            let all = c.xinput_xi_query_device(Device::ALL).ok().and_then(|r| r.reply().ok()).map(|r| r.infos).unwrap_or_default();
            self.tests = all.iter().filter(|d| String::from_utf8_lossy(&d.name).contains("XTEST")).map(|d| d.deviceid).collect();
            // Every pointer and keyboard as the user has them.
            c.xinput_xi_select_events(self.line.root, &mask(XIEventMask::RAW_KEY_PRESS | XIEventMask::RAW_BUTTON_PRESS | XIEventMask::RAW_MOTION)).map_err(said)?.check().map_err(|_| NO)?;
            self.escape = self.find(0xff1b).map_or(9, |a| a.code);
        } else {
            let _ = c.xinput_xi_select_events(self.line.root, &mask(XIEventMask::from(0u32)));
            // The borrowed keys go back to meaning nothing.
            for code in self.k.lent.values() {
                self.write_key(*code, 0);
            }
            self.k.lent.clear();
            self.k.group = None;
            let _ = self.line.c.sync();
        }
        self.watching = on;
        Ok(())
    }

    fn pump(&mut self, wait: Duration, to: &mut Vec<Did>) {
        // Nothing may be lying around already, or the wait would be for nothing.
        let mut next = self.line.c.poll_for_event().ok().flatten();
        if next.is_none() && !wait.is_zero() {
            let _ = self.line.c.flush();
            let mut p = libc::pollfd { fd: self.line.c.stream().as_raw_fd(), events: libc::POLLIN, revents: 0 };
            // SAFETY: one file, which stays open.
            unsafe { libc::poll(&mut p, 1, wait.as_millis().max(1) as i32) };
            next = self.line.c.poll_for_event().ok().flatten();
        }
        while let Some(e) = next {
            to.extend(self.user_did(e));
            next = self.line.c.poll_for_event().ok().flatten();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_knows_its_own_input_again() {
        let (mut e, t) = (Echoes::default(), Instant::now());
        e.sent(Sent::Move, t);
        e.sent(Sent::Key(38), t);
        e.sent(Sent::Move, t);
        e.sent(Sent::Move, t);
        assert!(e.back(Sent::Key(38), t) && !e.back(Sent::Key(38), t));
        assert!(e.back(Sent::Move, t) && e.back(Sent::Move, t) && e.back(Sent::Move, t) && !e.back(Sent::Move, t));
        e.sent(Sent::Button(1), t);
        assert!(!e.back(Sent::Button(1), t + Duration::from_secs(1)));
    }

    #[test]
    fn keys_are_found_by_what_they_write() {
        // Two layouts, one key each for a letter and a digit, and two without anything.
        let signs = [0x61, 0, 0x6c6, 0x6e6, 0x32, 0x40, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let (by, free) = layout(38, 4, &signs, 0);
        assert_eq!((by[&0x61], by[&0x41], by[&0x40]), (At { code: 38, shifted: false }, At { code: 38, shifted: true }, At { code: 39, shifted: true }));
        assert_eq!(free, [41, 40]);
        let (by, _) = layout(38, 4, &signs, 1);
        assert!(by.contains_key(&0x6c6) && !by.contains_key(&0x61) && by.contains_key(&0x32));
        assert_eq!((sign_of("f12"), sign_of("a"), sign_of("é"), sign_of("€"), sign_of("nothing")), (Some(0xffc9), Some(0x61), Some(0xe9), Some(0x010020ac), None));
    }
}
