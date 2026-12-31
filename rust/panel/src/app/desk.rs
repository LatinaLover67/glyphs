//! Reminders and timed tasks: when their time comes, and what happens then.
use super::{
    keep::{Planned, load, save},
    later::{Later, after},
};
use crate::mind::{
    clock,
    timers::{Answer, Kind, Timer, Timers, say_what},
    when,
};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
};

/// Later than this, a reminder says when it was meant for.
const MISSED_MS: i64 = 2 * 60_000;
/// Later than this, a task is not done anymore. By now it may be the wrong moment for it.
const TOO_LATE_MS: i64 = 10 * 60_000;
const AGAIN_MS: u64 = 1500;

const fn rings(k: Kind) -> usize {
    match k {
        Kind::Reminder => 2,
        Kind::Timer => 6,
        Kind::Alarm => 15,
        Kind::Task => 1,
    }
}

pub trait Around: Send + Sync {
    /// Something is going on, or nobody could step in. A task waits for its end, a reminder does not.
    fn busy(&self) -> bool;
    /// Shows it, rings and says it.
    fn tell(&self, text: &str, rings: usize);
    fn run(&self, task: &str);
}

#[derive(Default)]
struct Inner {
    timers: Timers,
    waiting: Vec<Timer>,
    next: Option<Later>,
    poll: Option<Later>,
    open: bool,
}

pub struct Desk {
    file: PathBuf,
    a: Arc<dyn Around>,
    s: Mutex<Inner>,
    me: Weak<Desk>,
}

impl Desk {
    pub fn open(dir: &Path, a: Arc<dyn Around>) -> Arc<Desk> {
        let file = dir.join("timers.json");
        let all: Vec<Value> = load(&file).unwrap_or_default();
        let timers = Timers::new(all.into_iter().filter_map(|t| serde_json::from_value(t).ok()).collect());
        Arc::new_cyclic(|me| Desk { file, a, s: Mutex::new(Inner { timers, ..Inner::default() }), me: me.clone() })
    }

    /// From now on they come. Also those whose time has passed meanwhile.
    pub fn start(&self) {
        self.s.lock().unwrap().open = true;
        self.look(clock::now());
    }

    pub fn stop(&self) {
        let mut s = self.s.lock().unwrap();
        (s.open, s.next, s.poll) = (false, None, None);
    }

    /// Writes them down when they have changed, and looks again when the next one is due.
    fn keep(&self, s: &mut Inner, now: i64) {
        if std::mem::take(&mut s.timers.changed)
            && let Err(e) = save(&self.file, &s.timers.list())
        {
            eprintln!("timers: could not be saved: {e}");
        }
        let me = self.me.clone();
        s.next = s.timers.next(now).filter(|_| s.open).map(|ms| {
            after(ms as u64, move || {
                if let Some(d) = me.upgrade() {
                    d.look(clock::now());
                }
            })
        });
    }

    fn look(&self, now: i64) {
        let due = {
            let mut s = self.s.lock().unwrap();
            let due = s.timers.due(now);
            self.keep(&mut s, now);
            due
        };
        for t in due {
            let late = now - t.at > MISSED_MS;
            let what = &t.what;
            match t.kind {
                Kind::Task => self.s.lock().unwrap().waiting.push(t),
                _ if late => self.a.tell(&format!("This was for {}, while the computer was off or asleep: {}.", when::say(t.at, None, now), say_what(&t)), rings(Kind::Reminder)),
                Kind::Reminder => self.a.tell(&format!("Reminder: {what}."), rings(t.kind)),
                Kind::Timer => self.a.tell(&format!("Time is up: {what}."), rings(t.kind)),
                Kind::Alarm => self.a.tell(&format!("Your alarm: it is {}.", clock::time(t.at)), rings(t.kind)),
            }
        }
        self.tasks(now);
    }

    /// One after the other, each as soon as nothing else is going on.
    fn tasks(&self, now: i64) {
        let (late, waits) = {
            let mut s = self.s.lock().unwrap();
            let (late, fine) = std::mem::take(&mut s.waiting).into_iter().partition::<Vec<_>, _>(|t| now - t.at > TOO_LATE_MS);
            s.waiting = fine;
            (late, !s.waiting.is_empty())
        };
        for t in late {
            self.a.tell(&format!("I did not do this {}, because the computer was off, locked or busy: {}. Say it again if you still want it.", when::say(t.at, None, now), t.what), rings(Kind::Task));
        }
        if !waits {
            return;
        }
        let run = if self.a.busy() { None } else { Some(self.s.lock().unwrap().waiting.remove(0)) };
        if let Some(t) = run {
            self.a.run(&t.what);
        }
        let mut s = self.s.lock().unwrap();
        let me = self.me.clone();
        s.poll = (s.open && !s.waiting.is_empty()).then(|| {
            after(AGAIN_MS, move || {
                if let Some(d) = me.upgrade() {
                    d.tasks(clock::now());
                }
            })
        });
    }

    pub fn hear(&self, text: &str) -> Option<Answer> {
        let (mut s, now) = (self.s.lock().unwrap(), clock::now());
        let a = s.timers.hear(text, now);
        self.keep(&mut s, now);
        a
    }

    pub fn forget(&self, id: &str) {
        let mut s = self.s.lock().unwrap();
        s.timers.drop(id);
        self.keep(&mut s, clock::now());
    }

    /// One is about to come, so this is no moment to restart.
    pub fn soon(&self) -> bool {
        let s = self.s.lock().unwrap();
        !s.waiting.is_empty() || s.timers.list().first().is_some_and(|t| t.at - clock::now() < 2 * 60_000)
    }

    /// For people to read.
    pub fn said(&self) -> Vec<Planned> {
        let now = clock::now();
        self.s.lock().unwrap().timers.list().iter().map(|t| Planned { id: t.id.clone(), when: when::say(t.at, t.every.as_ref(), now), what: say_what(t), task: t.kind == Kind::Task }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::download::tests::folder;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[derive(Default)]
    struct Fake(AtomicBool, Mutex<Vec<String>>);
    impl Around for Fake {
        fn busy(&self) -> bool {
            self.0.load(Ordering::SeqCst)
        }
        fn tell(&self, text: &str, rings: usize) {
            self.1.lock().unwrap().push(format!("{rings} {text}"));
        }
        fn run(&self, task: &str) {
            self.1.lock().unwrap().push(format!("run {task}"));
        }
    }

    #[test]
    fn each_comes_in_its_own_way_and_a_task_waits_for_its_moment() {
        let (d, a, now) = (folder("desk"), Arc::new(Fake::default()), clock::now());
        let t = |kind, what: &str, ago: i64| Timer { id: format!("{what}{ago}"), kind, what: what.into(), at: now - ago, every: None };
        let all = [t(Kind::Reminder, "tea", 5), t(Kind::Reminder, "old", 3_600_000), t(Kind::Timer, "5 minutes", 4), t(Kind::Task, "open Paint", 3), t(Kind::Task, "too old", 3_600_000), t(Kind::Alarm, "", -9_000_000)];
        save(&d.join("timers.json"), &all).unwrap();
        a.0.store(true, Ordering::SeqCst);
        let desk = Desk::open(&d, a.clone());
        assert!(desk.soon() && a.1.lock().unwrap().is_empty());
        desk.start();
        let said = std::mem::take(&mut *a.1.lock().unwrap());
        assert_eq!(said.len(), 4, "{said:?}");
        assert!(said.iter().any(|s| s == "2 Reminder: tea.") && said.iter().any(|s| s == "6 Time is up: 5 minutes."));
        assert!(said.iter().any(|s| s.contains("asleep: old")) && said.iter().any(|s| s.starts_with("1 I did not do this") && s.contains("too old")));
        a.0.store(false, Ordering::SeqCst);
        desk.tasks(now);
        assert_eq!(*a.1.lock().unwrap(), ["run open Paint"]);
        assert_eq!((desk.said().len(), desk.soon()), (1, false));
        let id = desk.hear("remind me in 5 minutes to stretch").unwrap().id.unwrap();
        assert_eq!(load::<Vec<Timer>>(&d.join("timers.json")).unwrap().len(), 2);
        desk.forget(&id);
        assert_eq!(Desk::open(&d, a).said().len(), 1);
        desk.stop();
        std::fs::remove_dir_all(d).unwrap();
    }
}
