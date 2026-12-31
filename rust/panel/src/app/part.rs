//! A part of Glyphs that is a program of its own: it is told things in lines of JSON, and answers in the same way. It
//! runs from the first question until it is ended, and closes by itself when nobody talks to it anymore.
use super::{later::after, session::quiet};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    io::{BufRead, BufReader, Write},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{Arc, Condvar, LazyLock, Mutex, Weak, mpsc},
    time::{Duration, Instant},
};

/// Scanners sometimes hold back a program they do not know.
const START_MS: u64 = 8000;
/// Longer than this no answer takes.
pub const PATIENCE_MS: u64 = 15_000;
/// So long it gets to end by itself.
const LEAVE_MS: u64 = 700;

/// Everything of ours that is running, whose windows are ours, too.
static OURS: LazyLock<Mutex<HashSet<u32>>> = LazyLock::new(|| Mutex::new(HashSet::from([std::process::id()])));

pub fn is_ours(pid: u32) -> bool {
    OURS.lock().unwrap().contains(&pid)
}

/// One that was started without a `Part`.
#[cfg(unix)]
pub fn ours(pid: u32, on: bool) {
    let mut all = OURS.lock().unwrap();
    if on { all.insert(pid) } else { all.remove(&pid) };
}

/// How it is made.
pub struct Kind {
    pub name: &'static str,
    pub start: Box<dyn Fn() -> Command + Send + Sync>,
    /// The message that says it can be used now.
    pub ready: fn(&Value) -> bool,
    /// What it says by itself.
    pub on: Box<dyn Fn(Value) + Send + Sync>,
    /// It ended without being asked to, with this code.
    pub gone: Box<dyn Fn(Option<i32>) + Send + Sync>,
}

impl Kind {
    pub fn new(name: &'static str, start: impl Fn() -> Command + Send + Sync + 'static) -> Kind {
        Kind { name, start: Box::new(start), ready: |m| m["t"] == "ready", on: Box::new(|_| {}), gone: Box::new(|_| {}) }
    }
}

struct Running {
    /// Which one of all that were started.
    n: u64,
    pid: u32,
    child: Arc<Mutex<Child>>,
    /// Its line. A program that hangs does not hold up whoever tells it something.
    to: mpsc::Sender<String>,
    ready: bool,
    waiting: HashMap<u64, mpsc::Sender<Value>>,
}

#[derive(Default)]
struct Inner {
    now: Option<Running>,
    last: u64,
    asked: u64,
    /// Why the last one did not start.
    fault: String,
}

pub struct Part {
    kind: Kind,
    s: Mutex<Inner>,
    woken: Condvar,
    me: Weak<Part>,
}

impl Part {
    pub fn new(kind: Kind) -> Arc<Part> {
        Arc::new_cyclic(|me| Part { kind, s: Mutex::default(), woken: Condvar::new(), me: me.clone() })
    }

    pub fn runs(&self) -> bool {
        self.s.lock().unwrap().now.is_some()
    }
    pub fn pid(&self) -> Option<u32> {
        self.s.lock().unwrap().now.as_ref().map(|r| r.pid)
    }

    fn start(&self, s: &mut Inner) -> Result<(), String> {
        let mut c = (self.kind.start)();
        quiet(&mut c);
        let mut child = c.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(|e| format!("{} could not start: {e}", self.kind.name))?;
        let (mut stdin, stdout, pid) = (child.stdin.take(), child.stdout.take(), child.id());
        OURS.lock().unwrap().insert(pid);
        s.last += 1;
        let (n, (to, lines), child) = (s.last, mpsc::channel::<String>(), Arc::new(Mutex::new(child)));
        std::thread::spawn(move || {
            // When nobody can tell it anything anymore, its line is closed, and so it ends.
            for l in lines {
                if stdin.as_mut().is_none_or(|i| i.write_all(l.as_bytes()).and_then(|()| i.flush()).is_err()) {
                    return;
                }
            }
        });
        s.now = Some(Running { n, pid, child: child.clone(), to, ready: false, waiting: HashMap::new() });
        let me = self.me.clone();
        std::thread::spawn(move || {
            for l in stdout.into_iter().flat_map(|o| BufReader::new(o).lines()).map_while(Result::ok) {
                let (Some(p), Ok(m)) = (me.upgrade(), serde_json::from_str(&l)) else { continue };
                p.hear(n, m);
            }
            let code = wait(&child);
            OURS.lock().unwrap().remove(&pid);
            if let Some(p) = me.upgrade() {
                p.over(n, code);
            }
        });
        Ok(())
    }

    fn hear(&self, n: u64, m: Value) {
        let mut s = self.s.lock().unwrap();
        // One that was let go of has nothing more to say.
        let Some(r) = s.now.as_mut().filter(|r| r.n == n) else { return };
        if let Some(id) = m["id"].as_u64().filter(|id| *id > 0) {
            if let Some(w) = r.waiting.remove(&id) {
                let _ = w.send(m);
            }
            return;
        }
        if !r.ready && (self.kind.ready)(&m) {
            r.ready = true;
            self.woken.notify_all();
        }
        drop(s);
        (self.kind.on)(m);
    }

    fn over(&self, n: u64, how: Option<ExitStatus>) {
        let mut s = self.s.lock().unwrap();
        if s.now.as_ref().is_none_or(|r| r.n != n) {
            return;
        }
        s.now = None;
        let code = how.and_then(|h| h.code());
        s.fault = format!("{} stopped ({}).", self.kind.name, code.map(|c| c.to_string()).or(how.map(|h| h.to_string())).unwrap_or("ended".into()));
        eprintln!("{}", s.fault);
        drop(s);
        self.woken.notify_all();
        (self.kind.gone)(code);
    }

    /// Starts it, if it is not running, and waits until it can be used.
    pub fn open(&self) -> Result<(), String> {
        let end = Instant::now() + Duration::from_millis(START_MS);
        let mut s = self.s.lock().unwrap();
        if s.now.is_none() {
            self.start(&mut s)?;
        }
        let n = s.last;
        loop {
            match &s.now {
                Some(r) if r.n == n && r.ready => return Ok(()),
                Some(r) if r.n == n => {}
                _ => return Err(s.fault.clone()),
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                drop(s);
                self.kill();
                return Err(format!("{} did not start in time.", self.kind.name));
            }
            s = self.woken.wait_timeout(s, left).unwrap().0;
        }
    }

    /// Without an answer, and only if it is running.
    pub fn tell(&self, what: &Value) {
        if let Some(r) = &self.s.lock().unwrap().now {
            let _ = r.to.send(format!("{what}\n"));
        }
    }

    /// The whole answer. Whoever does not answer in that time never will, so it is ended.
    pub fn put(&self, mut what: Value, most_ms: u64) -> Result<Value, String> {
        self.open()?;
        let (tx, rx) = mpsc::channel();
        let n = {
            let mut s = self.s.lock().unwrap();
            s.asked += 1;
            let id = s.asked;
            what["id"] = json!(id);
            let r = s.now.as_mut().ok_or_else(|| format!("{} stopped.", self.kind.name))?;
            r.waiting.insert(id, tx);
            let _ = r.to.send(format!("{what}\n"));
            r.n
        };
        rx.recv_timeout(Duration::from_millis(most_ms)).map_err(|e| {
            if e == mpsc::RecvTimeoutError::Timeout && self.s.lock().unwrap().now.as_ref().is_some_and(|r| r.n == n) {
                self.kill();
                return format!("{} did not respond and was restarted.", self.kind.name);
            }
            format!("{} stopped.", self.kind.name)
        })
    }

    /// `with` is an object with whatever belongs to the question.
    pub fn ask(&self, t: &str, mut with: Value) -> Result<Value, String> {
        with["t"] = json!(t);
        let mut m = self.put(with, PATIENCE_MS)?;
        match m["error"].as_str() {
            Some(e) => Err(e.into()),
            None => Ok(m["value"].take()),
        }
    }

    /// At once, whatever it is doing. The next question starts it anew.
    pub fn kill(&self) {
        let r = self.s.lock().unwrap().now.take();
        self.woken.notify_all();
        if let Some(r) = r {
            let _ = r.child.lock().unwrap().kill();
        }
    }

    /// Lets it end by itself.
    pub fn end(&self) {
        let r = self.s.lock().unwrap().now.take();
        self.woken.notify_all();
        if let Some(r) = r {
            let child = r.child.clone();
            after(LEAVE_MS, move || drop(child.lock().unwrap().kill())).surely();
        }
    }
}

/// Without holding on to it, so that somebody else can end it meanwhile.
fn wait(child: &Mutex<Child>) -> Option<ExitStatus> {
    loop {
        match child.lock().unwrap().try_wait() {
            Ok(None) => {}
            Ok(Some(s)) => return Some(s),
            Err(_) => return None,
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Stands in for any of them.
    pub fn fake(name: &'static str, args: &'static [&'static str]) -> Kind {
        Kind::new(name, move || {
            let mut c = Command::new("node");
            c.arg("../../test/unit/fake-rust.mjs").args(args);
            c
        })
    }

    #[test]
    fn it_answers_and_starts_again_after_it_ended() {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let mut k = fake("Sight", &["see"]);
        k.gone = Box::new(move |code| tx.lock().unwrap().send(code).unwrap());
        let p = Part::new(k);
        assert!(!p.runs());
        assert_eq!(p.ask("play", json!({"a": 1})), Ok(json!({"a": 1})));
        assert!(is_ours(p.pid().unwrap()));
        assert_eq!(p.ask("cancel", json!({})), Err("Sight stopped.".into()));
        assert_eq!(rx.recv(), Ok(Some(3)));
        assert_eq!(p.ask("play", json!({})), Ok(json!({})));
        p.end();
        assert!(!p.runs() && rx.recv_timeout(Duration::from_millis(300)).is_err(), "it was asked to");
    }

    #[test]
    fn one_that_does_not_start_says_so() {
        let p = Part::new(Kind::new("Sight", || Command::new("there-is-no-such-thing")));
        assert!(p.open().unwrap_err().starts_with("Sight could not start"));
        let p = Part::new(Kind::new("Sight", || {
            let mut c = Command::new("node");
            c.args(["-e", "process.exit(4)"]);
            c
        }));
        assert_eq!(p.open(), Err("Sight stopped (4).".into()));
    }
}
