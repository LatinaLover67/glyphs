//! Tells what the user does from what Glyphs does, in a session that keeps the user's keys and clicks to itself, as Wayland
//! does.
//!
//! Two things are known there: that somebody has just used the mouse or the keyboard, and mostly where the pointer is. If
//! something was used and it was not Glyphs, it was the user. If the pointer has moved as well, it was the mouse. If not, it
//! was a key or a button, and that means taking over.
//!
//! All times are in milliseconds of one clock.
use super::bus::{Bus, Later};
use crate::{
    act::{Did, Kind},
    mind::calls::Point,
};
use std::{collections::VecDeque, sync::Arc};

/// Something happened this long after our own last action, or later: then it was not that action.
const OURS: f64 = 60.0;
/// What we did longer ago than this is forgotten.
const KEPT: f64 = 2500.0;
/// A movement and the news that somebody is there come on different ways, one after the other.
const TOGETHER: f64 = 60.0;
/// The pointer trembles by less.
const STEADY_PX: f64 = 3.0;
const NEVER: f64 = f64::NEG_INFINITY;

pub struct Ears {
    on: bool,
    pub out: Vec<Did>,
    /// When our last action had arrived.
    acted: f64,
    /// When each of our last actions began and had arrived. What the user did may be told later than what we did after it.
    deeds: VecDeque<(f64, f64)>,
    began: f64,
    /// Actions that are on their way.
    under: u32,
    /// Where the pointer is.
    pub pointer: Option<Point>,
    moved: f64,
    waiting: Option<f64>,
}

impl Default for Ears {
    fn default() -> Self {
        Ears { on: false, out: Vec::new(), acted: NEVER, deeds: VecDeque::new(), began: 0.0, under: 0, pointer: None, moved: NEVER, waiting: None }
    }
}

impl Ears {
    pub fn listen(&mut self, on: bool) {
        (self.on, self.waiting) = (on, None);
        self.out.clear();
    }
    fn say(&mut self, d: Did) {
        if self.on {
            self.out.push(d);
        }
    }

    /// Glyphs is about to do something.
    pub fn acting(&mut self, to: Option<Point>, t: f64) {
        if self.under == 0 {
            self.began = t;
        }
        self.under += 1;
        self.pointer = to.or(self.pointer);
    }
    /// It has arrived.
    pub fn done(&mut self, t: f64) {
        self.under = self.under.saturating_sub(1);
        self.acted = t;
        if self.under > 0 {
            return;
        }
        self.deeds.retain(|d| d.1 >= t - KEPT);
        self.deeds.push_back((self.began, t));
    }

    /// Whether something that happened between these times could have been Glyphs. `behind`: the desktop is that late with
    /// everything.
    fn ours(&self, from: f64, to: f64, behind: f64) -> bool {
        self.under > 0 && to >= self.began || self.deeds.iter().any(|d| to >= d.0 - 10.0 && from < d.1 + OURS + behind)
    }
    pub fn busy(&self) -> bool {
        self.under > 0
    }
    pub fn last_acted(&self, t: f64) -> f64 {
        if self.under > 0 { t } else { self.acted }
    }
    /// Something was used just now, and it is not known yet whether that was the mouse.
    pub fn wondering(&self) -> bool {
        self.waiting.is_some()
    }

    /// The pointer is here now. `sure`: this news comes in the same line as what we do, so nothing of ours can be late.
    pub fn at(&mut self, p: Point, sure: bool, t: f64) {
        if self.under > 0 || (!sure && t - self.acted < OURS) {
            return;
        }
        let Some(from) = self.pointer.replace(p) else { return };
        if (p.x - from.x).hypot(p.y - from.y) < STEADY_PX {
            return;
        }
        (self.moved, self.waiting) = (t, None);
        self.say(Did { kind: Kind::Move, at: p, from: Some(from), ..Did::default() });
    }

    /// It was this key of the user's, and so what the desktop says about somebody is no news.
    pub fn key(&mut self, code: u32, t: f64) {
        (self.moved, self.waiting) = (t, None);
        let at = self.pointer.unwrap_or(Point { x: f64::NAN, y: f64::NAN });
        self.say(Did { kind: Kind::Key, at, escape: code == 1, from: None, code: Some(code as i32 + 8) });
    }
    /// The same key goes up.
    pub fn key_up(&mut self, t: f64) {
        (self.moved, self.waiting) = (t, None);
    }

    /// Somebody used the mouse or the keyboard, at this time.
    fn used(&mut self, sure: bool, t: f64) {
        if self.under > 0 || (!sure && t - self.acted < OURS) || t - self.moved < TOGETHER {
            return;
        }
        self.waiting.get_or_insert(t);
    }
    /// The same, when it is known already that it was not Glyphs. The news may come while Glyphs does something else.
    fn other(&mut self, at: f64, t: f64) {
        if (at - self.moved).abs() >= TOGETHER {
            self.waiting.get_or_insert(t);
        }
    }

    /// Has to be called often.
    pub fn tick(&mut self, t: f64) {
        if self.waiting.is_none_or(|w| t - w < TOGETHER) {
            return;
        }
        self.waiting = None;
        if t - self.moved >= 2.0 * TOGETHER {
            let at = self.pointer.unwrap_or(Point { x: f64::NAN, y: f64::NAN });
            self.say(Did { kind: Kind::Some, at, ..Did::default() });
        }
    }
}

// ---- When somebody last used the mouse or the keyboard -------------------------------------------------------------------

/// After this much quiet the desktop says that nobody is there. The shorter one is for hands whose doings come back in the
/// same line, one after the other.
const QUIET: f64 = 50.0;
const QUIET_SURE: f64 = 20.0;
/// It has said so by then, unless somebody is.
const LATE: f64 = 90.0;
const LATE_SURE: f64 = 70.0;
/// So long it has to be quiet to say that the user would have been heard.
const ENOUGH: f64 = 40.0;
/// Once it answers again, it says within this time that nobody is there.
const AWAKE: f64 = 30.0;

/// Most Wayland desktops say when it has become quiet, and when somebody is back.
pub struct Notice {
    pub on: bool,
    quiet: bool,
    calm: f64,
    late: f64,
    /// When a desktop that is late has shown that it is not just standing still.
    alive: f64,
    since: f64,
    /// Until when the user would have been heard.
    pub heard: f64,
    sure: bool,
}

impl Notice {
    pub fn new(sure: bool) -> Notice {
        Notice { on: false, quiet: false, calm: 0.0, late: NEVER, alive: NEVER, since: 0.0, heard: 0.0, sure }
    }
    /// What the desktop is asked for, in milliseconds.
    pub fn patience(&self) -> u32 {
        (if self.sure { QUIET_SURE } else { QUIET }) as u32
    }
    fn all(&self) -> f64 {
        if self.sure { QUIET_SURE + LATE_SURE } else { QUIET + LATE }
    }
    pub fn start(&mut self, t: f64) {
        (self.on, self.quiet, self.calm, self.heard) = (true, false, t, t);
    }
    /// It should become quiet any moment, unless somebody is there.
    pub fn unsure(&self, ears: &Ears, t: f64) -> bool {
        self.on && !self.quiet && t - ears.last_acted(t) <= self.all() + 10.0
    }
    pub fn idled(&mut self, t: f64) {
        (self.quiet, self.since, self.alive) = (true, t, NEVER);
    }
    pub fn resumed(&mut self, ears: &mut Ears, t: f64) {
        if self.quiet {
            ears.used(self.sure, t);
        }
        (self.quiet, self.calm) = (false, t);
    }
    /// We do something ourselves, which counts as well.
    pub fn noise(&mut self) {
        self.quiet = false;
    }
    /// True when the desktop has to be asked whether it still answers. If it does, `awake` has to be called.
    pub fn pump(&mut self, ears: &mut Ears, t: f64) -> bool {
        if !self.on {
            return false;
        }
        if self.quiet {
            if t - self.since >= ENOUGH {
                self.heard = t;
            }
        } else if t - ears.last_acted(t).max(self.calm) > self.all() && t - self.late > 100.0 {
            // It should have been quiet by now. Somebody is moving or typing, again and again. Or the desktop stood still for
            // a moment, and says so as soon as it goes on.
            if t - self.alive > 300.0 {
                return true;
            }
            if t - self.alive >= AWAKE {
                self.late = t;
                ears.used(self.sure, t);
            }
        }
        false
    }
    pub fn awake(&mut self, t: f64) {
        self.alive = t;
    }
}

const IDLE: (&str, &str, &str) = ("org.gnome.Mutter.IdleMonitor", "/org/gnome/Mutter/IdleMonitor/Core", "GetIdletime");
/// So late it can always be without anybody knowing. An answer that took longer says that GNOME is busy, and it counts as that for a while after. More than so much is not
/// allowed for: then rather once too often the user.
pub const SLOW: f64 = 40.0;
const LAG: f64 = 600.0;
const MOST: f64 = 1500.0;
const LOST: f64 = 800.0;

/// GNOME says for how long nobody has touched anything.
pub struct Idle {
    bus: Arc<Bus>,
    on: bool,
    asked: f64,
    told: f64,
    slow: Vec<(f64, f64)>,
    waiting: Option<Later>,
    /// When the oldest question was asked that GNOME has not answered.
    since: Option<f64>,
    pub heard: f64,
}

impl Idle {
    pub fn new(bus: Arc<Bus>) -> Option<Idle> {
        bus.ask(IDLE.0, IDLE.1, IDLE.0, IDLE.2, &[], 3000)?;
        Some(Idle { bus, on: false, asked: 0.0, told: 0.0, slow: Vec::new(), waiting: None, since: None, heard: 0.0 })
    }
    /// While GNOME lags, what Glyphs did comes to it that much later, too.
    pub fn behind(&self, t: f64) -> f64 {
        self.slow.iter().filter(|s| t - s.0 < LAG).map(|s| s.1).fold(0.0, f64::max).min(MOST)
    }
    /// GNOME has not said anything yet about the time after our last action, in which the user can be told from it.
    pub fn unsure(&self, ears: &Ears, t: f64) -> bool {
        self.on && self.heard < ears.last_acted(t)
    }
    pub fn listen(&mut self, on: bool, t: f64) {
        self.on = on;
        if on {
            (self.asked, self.since, self.told, self.heard) = (0.0, None, t, t);
        }
    }
    pub fn pump(&mut self, ears: &mut Ears, t: f64) {
        if let Some(l) = &mut self.waiting
            && let Some(answer) = l.ready()
        {
            self.waiting = None;
            let ms = t - self.since.unwrap_or(self.asked);
            if ms > SLOW {
                self.slow.retain(|s| t - s.0 < LAG);
                self.slow.push((t, ms));
            }
            if let (Some(v), true) = (answer, self.on) {
                self.since = None;
                self.says(ears, v.first().map_or(0.0, |v| v.number()), t);
            }
        }
        // One at a time: a busy GNOME should not get more to do. An answer that got lost is not waited for.
        if self.on && t - self.asked >= if self.waiting.is_some() { LOST } else { 25.0 } {
            self.asked = t;
            self.since.get_or_insert(t);
            self.waiting = Some(self.bus.call(IDLE.0, IDLE.1, IDLE.0, IDLE.2, &[]));
        }
    }
    /// GNOME looked at some time between the question and the answer.
    fn says(&mut self, ears: &mut Ears, idle: f64, t: f64) {
        let (last, latest, behind) = (self.asked - idle, t - idle, self.behind(t).max(SLOW));
        if !ears.ours(self.asked, self.asked, behind) {
            self.heard = self.heard.max(self.asked);
        }
        if last - self.told < 15.0 {
            return;
        }
        self.told = last;
        if !ears.ours(last, latest, behind) {
            ears.other(last, t);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: Point = Point { x: 100.0, y: 100.0 };
    fn ears() -> Ears {
        let mut e = Ears::default();
        e.listen(true);
        e.pointer = Some(AT);
        e
    }
    fn kinds(e: &mut Ears) -> Vec<Kind> {
        std::mem::take(&mut e.out).iter().map(|d| d.kind).collect()
    }

    #[test]
    fn a_key_that_is_known_counts_once() {
        let mut e = ears();
        e.acting(None, 990.0);
        e.key(1, 1000.0);
        e.done(1001.0);
        e.used(true, 1002.0);
        e.tick(1100.0);
        assert!(e.out.len() == 1 && e.out[0].escape && e.out[0].code == Some(9), "{:?}", e.out);
        e.out.clear();
        e.used(true, 1300.0);
        e.key(30, 1301.0);
        e.key_up(1380.0);
        e.used(true, 1381.0);
        e.tick(1500.0);
        assert!(e.out.len() == 1 && !e.out[0].escape, "{:?}", e.out);
    }

    #[test]
    fn a_mouse_that_moves_is_not_a_key() {
        let mut e = ears();
        e.used(false, 1000.0);
        e.at(Point { x: 120.0, y: 100.0 }, false, 1010.0);
        e.tick(1100.0);
        assert_eq!(kinds(&mut e), [Kind::Move]);
        // Without a movement it was a key or a button.
        e.used(false, 2000.0);
        e.tick(2030.0);
        assert!(kinds(&mut e).is_empty() && e.wondering());
        e.tick(2061.0);
        assert_eq!(kinds(&mut e), [Kind::Some]);
        e.at(Point { x: 121.0, y: 101.0 }, false, 3000.0);
        assert!(kinds(&mut e).is_empty(), "it only trembled");
    }

    #[test]
    fn its_own_doings_are_not_the_user() {
        let mut e = ears();
        e.acting(Some(Point { x: 500.0, y: 500.0 }), 1000.0);
        e.used(true, 1001.0);
        e.done(1005.0);
        e.used(false, 1050.0);
        e.at(Point { x: 480.0, y: 500.0 }, false, 1060.0);
        e.tick(1200.0);
        assert!(kinds(&mut e).is_empty());
        assert!(e.ours(990.0, 1000.0, 0.0) && !e.ours(900.0, 980.0, 0.0) && !e.ours(1070.0, 1080.0, 0.0) && e.ours(1070.0, 1080.0, 30.0));
        // Whoever is sure does not have to wait.
        e.used(true, 1210.0);
        e.tick(1271.0);
        assert_eq!(kinds(&mut e), [Kind::Some]);
    }

    #[test]
    fn a_desktop_that_does_not_become_quiet_has_somebody_at_it() {
        let (mut e, mut n) = (ears(), Notice::new(true));
        n.start(0.0);
        assert!(!n.pump(&mut e, 80.0) && !n.unsure(&e, 80.0));
        assert!(n.pump(&mut e, 95.0), "it could stand still");
        n.awake(96.0);
        assert!(!n.pump(&mut e, 100.0) && !e.wondering());
        assert!(!n.pump(&mut e, 130.0) && e.wondering());
        e.tick(200.0);
        assert_eq!(kinds(&mut e), [Kind::Some]);
        n.idled(210.0);
        n.pump(&mut e, 260.0);
        assert_eq!(n.heard, 260.0);
        n.resumed(&mut e, 400.0);
        e.tick(470.0);
        assert_eq!(kinds(&mut e), [Kind::Some]);
    }
}
