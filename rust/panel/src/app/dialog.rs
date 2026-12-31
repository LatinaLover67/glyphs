//! The window with the settings, which is a program of its own (settings_window.rs). Closed, nothing of it is in memory.
use super::{
    part::{Kind, Part},
    voice::{Lane, lane},
};
use crate::mind::js::re;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex, Weak, atomic::{AtomicU32, Ordering}};

pub trait Around: Send + Sync {
    /// Something was used in it.
    fn call(&self, what: &str, with: &[Value]) -> Result<Value, String>;
    /// What it has to know when it opens: how it looks, what is chosen, and how things are.
    fn facts(&self) -> [Value; 3];
    /// Lets that program come to the front.
    fn let_forward(&self, pid: u32);
    /// It does not work here, or somebody has the screen read to them.
    fn unseen(&self, why: &str);
}

/// These change while the window is open. The microphones are only looked up when it opens.
const LISTS: [(&str, &str); 5] = [("memory", "memory:list"), ("timers", "timers:list"), ("permissions", "permissions:list"), ("displays", "displays:list"), ("mics", "voice:inputs")];

#[derive(Default)]
struct Now {
    open: bool,
    told: Value,
}

pub struct Dialog {
    part: Arc<Part>,
    a: Arc<dyn Around>,
    s: Mutex<Now>,
    /// What it is told, in this order.
    out: Mutex<Lane>,
    /// What it wants. Some of that takes a while.
    calls: Mutex<Lane>,
    me: Weak<Dialog>,
}

impl Dialog {
    pub fn new(mut kind: Kind, a: Arc<dyn Around>) -> Arc<Dialog> {
        Arc::new_cyclic(|me: &Weak<Dialog>| {
            let (on, gone) = (me.clone(), me.clone());
            kind.on = Box::new(move |m| {
                if let Some(d) = on.upgrade() {
                    d.hear(m);
                }
            });
            kind.gone = Box::new(move |code| {
                let Some(d) = gone.upgrade() else { return };
                if std::mem::take(&mut *d.s.lock().unwrap()).open {
                    d.a.unseen(&format!("the settings ended ({code:?})"));
                }
            });
            Dialog { part: Part::new(kind), a, s: Mutex::default(), out: Mutex::new(lane()), calls: Mutex::new(lane()), me: me.clone() }
        })
    }

    pub fn is_open(&self) -> bool {
        self.s.lock().unwrap().open
    }

    fn then(&self, to: &Mutex<Lane>, f: impl FnOnce(&Dialog) + Send + 'static) {
        let me = self.me.clone();
        let _ = to.lock().unwrap().send(Box::new(move || {
            if let Some(d) = me.upgrade() {
                f(&d);
            }
        }));
    }

    fn tell(&self, t: &'static str, with: Value) {
        if self.is_open() {
            self.then(&self.out, move |d| {
                // Its end is told elsewhere.
                if d.is_open() {
                    let _ = d.part.ask(t, with);
                }
            });
        }
    }

    /// Opens it, or brings it to the front.
    pub fn show(&self, section: Option<&str>) {
        let was = std::mem::replace(&mut self.s.lock().unwrap().open, true);
        if !was {
            self.s.lock().unwrap().told = Value::Null;
            let [look, settings, state] = self.a.facts();
            self.look(look);
            self.settings(settings);
            self.state(state);
        }
        if let Some(s) = section {
            self.tell("go", json!({ "section": s }));
        }
        if !was {
            self.load(true);
            // macOS tells nobody when something was allowed there.
            if cfg!(target_os = "macos") {
                static OPENED: AtomicU32 = AtomicU32::new(0);
                let (me, n) = (self.me.clone(), OPENED.fetch_add(1, Ordering::SeqCst) + 1);
                std::thread::spawn(move || {
                    loop {
                        std::thread::sleep(std::time::Duration::from_secs(2));
                        let Some(d) = me.upgrade().filter(|d| d.is_open() && OPENED.load(Ordering::SeqCst) == n) else { return };
                        if let Ok(list) = d.a.call("permissions:list", &[]) {
                            d.tell("set", json!({ "lists": { "permissions": list } }));
                        }
                    }
                });
            }
        }
        self.then(&self.out, |d| {
            if !d.is_open() {
                return;
            }
            match d.part.open() {
                Ok(()) => {
                    d.a.let_forward(d.part.pid().unwrap_or(0));
                    let _ = d.part.ask("front", json!({}));
                }
                Err(e) if std::mem::take(&mut *d.s.lock().unwrap()).open => d.a.unseen(&e),
                Err(_) => {}
            }
        });
    }

    /// Only what has changed is told.
    pub fn state(&self, state: Value) {
        let mut s = self.s.lock().unwrap();
        if s.open && s.told != state {
            s.told = state.clone();
            drop(s);
            self.tell("set", json!({ "state": state }));
        }
    }
    pub fn settings(&self, settings: Value) {
        self.tell("set", json!({ "settings": settings }));
    }
    pub fn look(&self, look: Value) {
        self.tell("look", look);
    }

    fn load(&self, all: bool) {
        self.then(&self.calls, move |d| {
            for (name, what) in LISTS.iter().take(if all { LISTS.len() } else { LISTS.len() - 1 }) {
                match d.a.call(what, &[]) {
                    Ok(Value::Null) => d.tell("set", json!({ "lists": { *name: [] } })),
                    Ok(list) => d.tell("set", json!({ "lists": { *name: list } })),
                    Err(e) => eprintln!("settings: {e}"),
                }
            }
        });
    }

    fn hear(&self, mut m: Value) {
        match m["t"].as_str() {
            Some("focus") => self.load(false),
            Some("closed") => self.close(),
            Some("do") => {
                let what = m["what"].as_str().unwrap_or_default().to_owned();
                let with = m["with"].as_array_mut().map(std::mem::take).unwrap_or_default();
                self.then(&self.calls, move |d| match d.a.call(&what, &with) {
                    Ok(_) if re!("^(memory|timers|permissions):").is(&what) => d.load(false),
                    Ok(_) => {}
                    Err(e) => eprintln!("settings: {e}"),
                });
            }
            _ => {}
        }
    }

    pub fn close(&self) {
        *self.s.lock().unwrap() = Now::default();
        self.part.end();
    }

    /// For the app's own tests.
    pub fn ask(&self, act: &str, what: &str) -> Value {
        if !self.is_open() {
            return Value::Null;
        }
        self.part.ask("test", json!({ "do": act, "what": what })).unwrap_or_else(|e| json!(e))
    }
}
