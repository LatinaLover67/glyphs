//! Talking to it. While the key is held everything the microphone hears is recorded, with nothing in between that
//! decides what counts as speech; when it is let go, a small model on this computer turns all of it into words. While
//! Glyphs is only in the tray it waits for "Hey Glyphs", and forgets all else it hears. The microphone is closed the
//! rest of the time.
//!
//! All of it is decided on one thread, one thing after the other. What takes time happens elsewhere, and its end is one
//! more thing to decide about.
use super::{
    cut::Cut,
    later::{Later, after},
    live::{self, Fix, Live},
    server::Fault,
};
use crate::{
    mind::{
        heard::{Intent, drop_name, intent, is_phantom, wakes},
        js::re,
        prefs::{Prefs, Speak},
    },
    wire::{base64, unbase64},
};
use serde_json::{Value, json};
use std::{
    collections::{HashSet, VecDeque},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

/// Whoever lets go this soon has only touched the key.
const TOUCH: Duration = Duration::from_millis(300);
/// The panel comes a little later than the recording begins, so that a touch does not make it flash.
const SHOW_MS: u64 = 150;
/// Then it ends by itself: something may be lying on the keyboard.
const MOST_MS: u64 = 120_000;
/// How long it waits until it tries again to open a microphone that would not open.
const RETRY_MS: u64 = 10_000;
/// So long after it has come at a "Hey Glyphs" the request may begin.
const FOLLOW_MS: u64 = 5000;
/// Below this the microphone gave nothing at all.
const DEAD: f64 = 0.0015;

/// What it needs from the rest of the app.
pub trait Around: Send + Sync {
    fn prefs(&self) -> Prefs;
    fn live(&self) -> &Live;
    fn write(&self, wav: &[u8], language: &str, cut: &Cut) -> Result<String, Fault>;
    /// Gets ready what writes down speech.
    fn load(&self);
    /// And Claude as well, and the natural voice.
    fn wake(&self);
    /// The natural voice is here, chosen, and can speak this.
    fn fits(&self, text: &str) -> bool;
    fn say(&self, text: &str, cut: &Cut, on: &mut dyn FnMut(&[u8]) -> bool) -> Result<(), Fault>;
    /// Asks the part with the microphone and the loudspeaker.
    fn sound(&self, t: &str, with: Value) -> Result<Value, String>;
    /// The system lets us listen.
    fn allowed(&self) -> bool;
    /// Whether the agent has to wait, because the user speaks.
    fn hold(&self, on: bool);
    /// A request is on its way, so everything for it can be made ready. Or it was none after all.
    fn expect(&self, on: bool);
    /// Nothing of it is on the screen, it is only in the tray.
    fn hidden(&self) -> bool;
    /// The user has begun to talk to it, or called it.
    fn called(&self);
    /// False when there is nothing it could mean.
    fn intent(&self, i: Intent) -> bool;
    fn message(&self, text: String);
    fn notice(&self, text: &str, fix: Fix);
}

/// Where to look for the sentence that is being written down already.
type Early = Arc<(Mutex<Option<String>>, Condvar)>;

struct Before {
    n: i64,
    cut: Cut,
    text: Early,
}

struct Turn {
    n: u64,
    since: Instant,
    /// The microphone could be opened.
    open: Arc<AtomicBool>,
    /// It is still wanted.
    alive: Arc<AtomicBool>,
    timers: Vec<Timer>,
    /// What was said until the last pause.
    early: Option<Before>,
}

/// What was heard while waiting, and when that was over.
struct Piece {
    head: Vec<u8>,
    all: Option<Vec<u8>>,
    at: Instant,
}

/// Nothing happens anymore once this is dropped, not even when its time had just come.
struct Timer(Arc<AtomicBool>, #[allow(dead_code)] Later);
impl Drop for Timer {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

type Job = Box<dyn FnOnce(&mut Core) + Send>;
/// Does what it is given one after the other.
pub type Lane = mpsc::Sender<Box<dyn FnOnce() + Send>>;

pub fn lane() -> Lane {
    let (tx, rx) = mpsc::channel::<Box<dyn FnOnce() + Send>>();
    std::thread::spawn(move || rx.into_iter().for_each(|f| f()));
    tx
}

struct Core {
    a: Arc<dyn Around>,
    me: mpsc::Sender<Job>,
    follow_ms: u64,
    microphone: Lane,
    loudspeaker: Lane,
    /// One recording is written down after the other, in the order they were spoken.
    writer: Lane,
    turn: Option<Turn>,
    turns: u64,
    job: Cut,
    pending: usize,
    caption: Option<Cut>,
    holding: Option<Timer>,
    /// What the microphone it waits with was opened with. Empty when it does not wait.
    ear: String,
    /// What is open does not work anymore, so it has to be opened anew, or closed.
    stale: bool,
    /// Counts up whenever the key takes the microphone, so that a wait that is just being opened is not mistaken for an
    /// open one.
    taken: u64,
    changing: bool,
    /// Something has changed while it was changing.
    again: bool,
    retry: Option<Timer>,
    /// What was heard while waiting is looked at one after the other.
    looking: bool,
    pieces: VecDeque<Piece>,
    /// Somebody is speaking right now.
    stirs: bool,
    /// When it came because it was called, without a request so far. What is said right after that is the request, and
    /// until then it keeps listening.
    called: Option<Instant>,
    metered: bool,
    /// Microphones the user was told about.
    told: HashSet<String>,
    patience: Option<Timer>,
    /// The last request was spoken, so the answer may be, too.
    talked: bool,
    /// What is being read out.
    reading: Option<Cut>,
    readings: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Answer,
    Narration,
    Prompt,
}

/// Can be told anything from anywhere.
#[derive(Clone)]
pub struct Voice(mpsc::Sender<Job>);

impl Voice {
    pub fn new(a: Arc<dyn Around>) -> Voice {
        Voice::with(a, FOLLOW_MS)
    }

    /// Only tests change how long it listens on.
    pub fn with(a: Arc<dyn Around>, follow_ms: u64) -> Voice {
        let (me, jobs) = mpsc::channel::<Job>();
        let own = me.clone();
        std::thread::spawn(move || {
            let mut c = Core {
                a,
                me: own,
                follow_ms,
                microphone: lane(),
                loudspeaker: lane(),
                writer: lane(),
                turn: None,
                turns: 0,
                job: Cut::default(),
                pending: 0,
                caption: None,
                holding: None,
                ear: String::new(),
                stale: false,
                taken: 0,
                changing: false,
                again: false,
                retry: None,
                looking: false,
                pieces: VecDeque::new(),
                stirs: false,
                called: None,
                metered: false,
                told: HashSet::new(),
                patience: None,
                talked: false,
                reading: None,
                readings: 0,
            };
            for j in jobs {
                j(&mut c);
            }
        });
        Voice(me)
    }

    fn run(&self, f: impl FnOnce(&mut Core) + Send + 'static) {
        let _ = self.0.send(Box::new(f));
    }

    /// At the start and when the part for voice has come or gone.
    pub fn refresh(&self) {
        self.run(|c| {
            if c.a.live().see(|s| s.local.hears) {
                c.microphone("inputs", json!({}), |_, _| {});
            }
            c.attend();
        });
    }
    /// Whoever types is not talked at.
    pub fn typed(&self) {
        self.run(|c| c.talked = false);
    }
    /// The button in the panel: once to begin, once more when done.
    pub fn toggle(&self) {
        self.run(|c| if c.turn.is_some() { c.release() } else { c.press() });
    }
    pub fn press(&self) {
        self.run(Core::press);
    }
    /// The key is up again: what was said is complete.
    pub fn release(&self) {
        self.run(Core::release);
    }
    /// It was not meant for us. Nothing of it is written down.
    pub fn cancel(&self) {
        self.run(Core::cancel);
    }
    /// The user wants quiet, and nothing of what was just said.
    pub fn stop(&self) {
        self.run(|c| {
            c.talked = false;
            c.hush();
            std::mem::take(&mut c.job).cut();
            c.cancel();
        });
    }
    /// Opens or closes the microphone for "Hey Glyphs". To be called whenever that may have changed.
    pub fn attend(&self) {
        self.run(Core::attend);
    }
    /// After the computer has slept, or when another microphone was plugged in.
    pub fn renew(&self, in_ms: u64) {
        self.run(move |c| c.renew(in_ms));
    }
    /// The part with the microphone has crashed. The next one that is needed is a new one.
    pub fn gone(&self) {
        self.run(|c| {
            c.metered = false;
            if c.turn.is_some() {
                c.hear(&json!({ "t": "error", "message": "It had to be started anew." }));
            }
            c.renew(1000);
        });
    }
    /// What that part says by itself.
    pub fn event(&self, e: Value) {
        self.run(move |c| c.hear(&e));
    }
    pub fn say(&self, text: String, kind: Kind) {
        self.run(move |c| c.say(&text, kind));
    }
    /// Its time has come. It rings also when answers are not spoken, but never into what the user is saying.
    pub fn announce(&self, text: String, rings: usize) {
        self.run(move |c| {
            if c.turn.is_none() {
                let off = c.a.prefs().voice.speak == Speak::Off;
                c.read(if off { String::new() } else { text }, rings);
            }
        });
    }
    /// A few words of the chosen voice, so that the user can pick one.
    pub fn sample(&self) {
        self.run(|c| {
            if c.turn.is_none() {
                c.hush();
                c.read("Hi, I am Glyphs. This is how I sound.".into(), 0);
            }
        });
    }
    pub fn hush(&self) {
        self.run(Core::hush);
    }
    /// Waits until everything it was told so far is decided.
    pub fn settled(&self) {
        let (tx, rx) = mpsc::channel();
        self.run(move |_| {
            let _ = tx.send(());
        });
        let _ = rx.recv();
    }
}

impl Core {
    // ---- Doing things elsewhere -------------------------------------------------------------------------------------

    fn set(&self, f: impl FnOnce(&mut live::Voice)) {
        self.a.live().change(|s| f(&mut s.voice));
    }

    fn timer(&self, ms: u64, f: impl FnOnce(&mut Core) + Send + 'static) -> Timer {
        let (on, me) = (Arc::new(AtomicBool::new(true)), self.me.clone());
        let is = on.clone();
        let later = after(ms, move || {
            let _ = me.send(Box::new(move |c| {
                if is.load(Ordering::SeqCst) {
                    f(c);
                }
            }));
        });
        Timer(on, later)
    }

    /// Asks for something that takes time, and goes on with the answer.
    fn elsewhere<T: Send + 'static>(&self, job: impl FnOnce(&dyn Around) -> T + Send + 'static, then: impl FnOnce(&mut Core, T) + Send + 'static) {
        let (a, me) = (self.a.clone(), self.me.clone());
        std::thread::spawn(move || {
            let v = job(&*a);
            let _ = me.send(Box::new(move |c| then(c, v)));
        });
    }

    fn microphone(&self, t: &'static str, with: Value, then: impl FnOnce(&mut Core, Result<Value, String>) + Send + 'static) {
        let (a, me) = (self.a.clone(), self.me.clone());
        let _ = self.microphone.send(Box::new(move || {
            let v = a.sound(t, with);
            let _ = me.send(Box::new(move |c| then(c, v)));
        }));
    }

    fn language(&self) -> String {
        self.a.prefs().voice.language
    }

    /// Never leaves the agent waiting forever.
    fn hold(&mut self, on: bool, most: u64) {
        self.holding = on.then(|| self.timer(most, |c| c.a.hold(false)));
        self.a.hold(on);
    }

    // ---- Recording --------------------------------------------------------------------------------------------------

    fn press(&mut self) {
        if self.turn.is_some() {
            return;
        }
        let (hears, loading) = self.a.live().see(|s| (s.local.hears, s.local.status == "downloading"));
        if !hears {
            self.a.called();
            return self.a.notice(if loading { "Voice is still downloading. Typing works already." } else { "Voice needs one small download. Typing works without it." }, Fix::Voice);
        }
        self.hush();
        self.hold(true, MOST_MS);
        self.set(|v| {
            v.status = "starting";
            v.caption.clear();
        });
        self.turns += 1;
        let n = self.turns;
        let shows = self.timer(SHOW_MS, |c| {
            c.a.called();
            c.a.expect(true);
        });
        let turn = Turn { n, since: Instant::now(), open: Arc::default(), alive: Arc::new(AtomicBool::new(true)), timers: vec![shows, self.timer(MOST_MS, Core::release)], early: None };
        // The key takes the microphone over, so there is nothing left to close.
        self.taken += 1;
        self.ear.clear();
        self.stale = false;
        self.forget();
        let (a, me, open, alive) = (self.a.clone(), self.me.clone(), turn.open.clone(), turn.alive.clone());
        let v = self.a.prefs().voice;
        self.turn = Some(turn);
        let _ = self.microphone.send(Box::new(move || {
            let how = if !a.allowed() {
                Err("Microphone access is off for this app.".to_owned())
            } else if !alive.load(Ordering::SeqCst) {
                return;
            } else {
                a.sound("start", json!({ "deviceId": v.microphone, "captions": v.live_captions, "noise": v.noise })).map(drop)
            };
            open.store(how.is_ok(), Ordering::SeqCst);
            let _ = me.send(Box::new(move |c| c.opened(n, how)));
        }));
        // Both load while the user speaks.
        self.a.wake();
    }

    fn opened(&mut self, n: u64, how: Result<(), String>) {
        let same = self.turn.as_ref().is_some_and(|t| t.n == n);
        let Err(message) = how else {
            if same {
                self.set(|v| v.status = "listening");
            }
            return;
        };
        if same {
            self.end();
        }
        self.rest();
        self.a.called();
        if re!("denied|access is off|NotAllowed", "i").is(&message) {
            self.a.notice("Allow microphone access to use voice.", Fix::Permissions);
        } else {
            self.a.notice(&format!("Could not start the microphone. {message}"), Fix::Voice);
        }
    }

    fn release(&mut self) {
        let Some(since) = self.turn.as_ref().map(|t| t.since) else { return };
        if since.elapsed() < TOUCH {
            return self.cancel();
        }
        let Some(turn) = self.end() else { return };
        self.pending += 1;
        // The caption stays until the sentence is there.
        self.set(|v| v.status = "transcribing");
        self.hold(true, 30_000);
        let (tx, clip) = mpsc::channel();
        let (a, open) = (self.a.clone(), turn.open.clone());
        let _ = self.microphone.send(Box::new(move || drop(tx.send(open.load(Ordering::SeqCst).then(|| a.sound("finish", json!({})))))));
        let (a, me, cut, language) = (self.a.clone(), self.me.clone(), self.job.clone(), self.language());
        let _ = self.writer.send(Box::new(move || {
            let w = write(&*a, clip.recv().ok().flatten(), turn.early, &language, &cut);
            let _ = me.send(Box::new(move |c| c.written(w)));
        }));
    }

    fn cancel(&mut self) {
        let Some(turn) = self.end() else { return };
        if let Some(e) = &turn.early {
            e.cut.cut();
        }
        self.a.expect(false);
        let a = self.a.clone();
        let _ = self.microphone.send(Box::new(move || {
            if turn.open.load(Ordering::SeqCst) {
                let _ = a.sound("cancel", json!({}));
            }
        }));
        // Only after that, because it may open the microphone again to wait for a call.
        self.rest();
    }

    fn end(&mut self) -> Option<Turn> {
        if let Some(c) = &self.caption {
            c.cut();
        }
        let mut t = self.turn.take()?;
        t.timers.clear();
        t.alive.store(false, Ordering::SeqCst);
        Some(t)
    }

    /// Back to how things were, unless the user is talking or something is still to be written down.
    fn rest(&mut self) {
        if self.turn.is_some() || self.pending > 0 {
            return;
        }
        self.hold(false, 0);
        let called = self.called.is_some();
        self.set(|v| {
            v.status = if called { "listening" } else { "off" };
            v.caption.clear();
        });
        // While it listens on after a call, the user sees that it hears them.
        if self.metered != called {
            self.metered = called;
            self.microphone("meter", json!({ "on": called }), |_, _| {});
        }
        self.attend();
    }

    // ---- Waiting to be called ---------------------------------------------------------------------------------------

    /// What the microphone should be opened with to wait. Empty when it should not be open.
    fn wanted(&self) -> String {
        let v = self.a.prefs().voice;
        let is = v.wake && (self.called.is_some() || (self.a.hidden() && self.pending == 0)) && self.turn.is_none() && self.a.live().see(|s| s.local.hears);
        if is { json!({ "deviceId": v.microphone, "noise": v.noise }).to_string() } else { String::new() }
    }

    fn attend(&mut self) {
        if self.changing {
            self.again = true;
            return;
        }
        self.retry = None;
        let (wanted, taken) = (self.wanted(), self.taken);
        if wanted == self.ear && !self.stale {
            return self.waits();
        }
        self.changing = true;
        if wanted.is_empty() {
            self.ear.clear();
            return self.microphone("ignore", json!({}), move |c, how| {
                if how.is_ok() && c.taken == taken {
                    c.stale = false;
                }
                c.changed(how.map(drop));
            });
        }
        let (a, me) = (self.a.clone(), self.me.clone());
        let _ = self.microphone.send(Box::new(move || {
            let how = if a.allowed() { a.sound("attend", serde_json::from_str(&wanted).unwrap_or_default()) } else { Err("no access".into()) };
            let _ = me.send(Box::new(move |c| {
                if how == Ok(Value::Bool(true)) && c.taken == taken {
                    c.ear = wanted;
                    c.stale = false;
                    // Most calls come soon, and loading it takes a moment.
                    c.a.load();
                }
                c.changed(how.map(drop));
            }));
        }));
    }

    fn changed(&mut self, how: Result<(), String>) {
        self.changing = false;
        if how.is_err() {
            // Nobody asked for anything just now, so nobody is bothered with it.
            self.retry = Some(self.timer(RETRY_MS, Core::attend));
        } else {
            self.waits();
        }
        if std::mem::take(&mut self.again) {
            self.attend();
        }
    }

    fn waits(&self) {
        let is = !self.ear.is_empty();
        if self.a.live().see(|s| s.voice.waiting) != is {
            self.set(|v| v.waiting = is);
        }
    }

    fn renew(&mut self, in_ms: u64) {
        if self.turn.is_some() {
            return;
        }
        self.ear.clear();
        self.stale = true;
        // A call that was just made still counts.
        let called = self.called;
        self.forget();
        self.called = called;
        self.settle();
        self.set(|v| v.waiting = false);
        self.retry = Some(self.timer(in_ms, Core::attend));
    }

    /// Whatever was heard while waiting does not count anymore.
    fn forget(&mut self) {
        self.patience = None;
        self.pieces.clear();
        self.stirs = false;
        self.called = None;
    }

    fn look(&mut self, piece: Piece) {
        // The first one may have to wait until the model is loaded. Until then nobody speaks for long.
        self.pieces.push_back(piece);
        if self.pieces.len() > 6 {
            self.pieces.pop_front();
        }
        if !self.looking {
            self.looking = true;
            // It goes on once it is known what was said.
            self.patience = None;
            self.next();
        }
    }

    fn next(&mut self) {
        match self.pieces.pop_front() {
            Some(p) if !self.ear.is_empty() => {
                if let Some(at) = self.called {
                    self.follow(p, at);
                } else {
                    self.check(p);
                }
            }
            _ => self.looked(),
        }
    }

    fn looked(&mut self) {
        self.looking = false;
        self.settle();
    }

    /// Is it a call? Only the beginning is written down to find out. The rest is nobody's business, and it saves work.
    fn check(&mut self, p: Piece) {
        let (language, head) = (self.language(), p.head);
        self.elsewhere(
            move |a| a.write(&head, &language, &Cut::default()),
            move |c, said| {
                // It could not be written down, so nobody was called.
                let Ok(said) = said else { return c.looked() };
                // The user came first, with the key or by opening it.
                let Some(rest) = wakes(&said).filter(|_| !c.ear.is_empty()) else { return c.next() };
                // Without a request it listens on, from the moment the user can see that it has come.
                if p.all.is_some() || !asks(&rest) {
                    c.called = Some(Instant::now());
                }
                c.a.called();
                c.a.wake();
                c.a.expect(true);
                match p.all {
                    Some(all) => c.whole(all, |c, said| c.answered(wakes(&said).unwrap_or_default())),
                    None => c.answered(rest),
                }
            },
        );
    }

    fn answered(&mut self, rest: String) {
        let asks = asks(&rest);
        self.called = if asks { None } else { Some(Instant::now()) };
        self.rest();
        if asks {
            self.heard(rest);
        }
        self.next();
    }

    /// "Hey Glyphs", a breath, and then the request.
    fn follow(&mut self, p: Piece, called: Instant) {
        let wav = p.all.unwrap_or(p.head);
        let began = p.at.checked_sub(Duration::from_millis(wav.len() as u64 / 32));
        if began.is_some_and(|b| b.saturating_duration_since(called) > Duration::from_millis(self.follow_ms)) {
            self.called = None;
            self.rest();
            return self.next();
        }
        self.whole(wav, |c, said| {
            let again = wakes(&said);
            let anew = again.is_some();
            // Whoever was not sure to be heard says it a second time, and some take a breath before "wake up".
            let text = re!(r"^\W*wake[\s-]*up\W*$", "i").put(&again.unwrap_or_else(|| drop_name(&said)), "");
            if c.called.is_some() {
                let asks = asks(&text);
                if asks {
                    c.called = None;
                } else if anew {
                    c.called = Some(Instant::now());
                }
                c.rest();
                if asks {
                    c.heard(text);
                }
            }
            c.next();
        });
    }

    fn whole(&mut self, wav: Vec<u8>, then: impl FnOnce(&mut Core, String) + Send + 'static) {
        self.pending += 1;
        self.set(|v| v.status = "transcribing");
        let (cut, language) = (self.job.clone(), self.language());
        self.elsewhere(
            move |a| a.write(&wav, &language, &cut),
            move |c, said| {
                c.pending -= 1;
                if said.is_err() {
                    c.called = None;
                }
                // Whoever asked for it says how it goes on.
                if c.called.is_none() {
                    c.rest();
                }
                match said {
                    Ok(s) => then(c, s),
                    Err(_) => c.looked(),
                }
            },
        );
    }

    /// After a call it listens on for a moment, and longer only if somebody has begun to speak.
    fn settle(&mut self) {
        self.patience = None;
        if let Some(at) = self.called
            && !self.looking
            && !self.stirs
        {
            let left = Duration::from_millis(self.follow_ms).saturating_sub(at.elapsed());
            self.patience = Some(self.timer(left.as_millis() as u64, |c| {
                c.called = None;
                c.a.expect(false);
                c.rest();
            }));
        }
    }

    // ---- Writing down -----------------------------------------------------------------------------------------------

    fn written(&mut self, w: Written) {
        let mut said = String::new();
        match w {
            Written::Nothing => {}
            Written::Failed(why) => self.a.notice(&format!("Could not write down what you said. {why}"), Fix::Voice),
            Written::Text { text, loud, instead } => {
                if let Some((silent, used)) = instead
                    && !text.is_empty()
                    && self.told.insert(silent.clone())
                {
                    self.a.notice(&format!("“{silent}” gives no sound, so I listened with “{used}”."), Fix::Voice);
                }
                if text.is_empty() {
                    self.a.notice(if loud < DEAD { "Nothing came from the microphone. Is the right one chosen?" } else { "No words were heard. Hold the key for as long as you speak." }, Fix::Voice);
                } else if !is_phantom(&text) {
                    // Whoever holds the key and still calls it by its name only wants it to come, and it has.
                    said = wakes(&text).unwrap_or_else(|| drop_name(&text));
                }
            }
        }
        self.pending -= 1;
        self.rest();
        if !said.is_empty() {
            self.heard(said);
        } else if self.turn.is_none() {
            self.a.expect(false);
        }
    }

    fn heard(&mut self, text: String) {
        self.talked = true;
        match intent(&text) {
            Some(i) if self.a.intent(i) => self.a.expect(false),
            _ => self.a.message(text),
        }
    }

    fn hear(&mut self, e: &Value) {
        let wav = |k: &str| e[k].as_str().map(unbase64);
        match e["t"].as_str().unwrap_or("") {
            "so-far" => self.show(wav("wav").unwrap_or_default(), e["whole"] == true),
            "paused" => {
                let language = self.language();
                let Some(turn) = &mut self.turn else { return };
                if let Some(b) = &turn.early {
                    b.cut.cut();
                }
                if let Some(c) = &self.caption {
                    c.cut();
                }
                let (n, cut, text) = (turn.n, Cut::default(), Early::default());
                turn.early = Some(Before { n: e["n"].as_i64().unwrap_or(0), cut: cut.clone(), text: text.clone() });
                let wav = wav("wav").unwrap_or_default();
                self.elsewhere(
                    move |a| {
                        // If this does not work, it is done again when the key is let go.
                        let t = a.write(&wav, &language, &cut).unwrap_or_default();
                        *text.0.lock().unwrap() = Some(t.clone());
                        text.1.notify_all();
                        t
                    },
                    move |c, t| {
                        if c.turn.as_ref().is_some_and(|x| x.n == n) && !t.is_empty() && !is_phantom(&t) && c.a.prefs().voice.live_captions {
                            c.set(|v| v.caption = drop_name(&t));
                        }
                    },
                );
            }
            "heard" => {
                self.stirs = false;
                // What it says itself is no call.
                if !self.ear.is_empty() && !self.a.live().see(|s| s.voice.speaking) {
                    self.look(Piece { head: wav("head").unwrap_or_default(), all: wav("all"), at: Instant::now() });
                }
            }
            "stir" => {
                self.stirs = e["on"] == true;
                if self.stirs {
                    self.a.load();
                }
                self.settle();
            }
            "deaf" => self.renew(if e["soon"] == true { 300 } else { 3000 }),
            "speaking" => self.set(|v| v.speaking = e["on"] == true),
            "error" if self.turn.is_some() => {
                self.cancel();
                self.a.notice(&format!("The microphone stopped. {}", e["message"].as_str().unwrap_or("")), Fix::Voice);
            }
            _ => {}
        }
    }

    /// The words so far, while the user is still speaking. One at a time.
    fn show(&mut self, wav: Vec<u8>, whole: bool) {
        let Some(n) = self.turn.as_ref().map(|t| t.n).filter(|_| self.caption.is_none() && self.pending == 0) else { return };
        let (cut, language) = (Cut::default(), self.language());
        self.caption = Some(cut.clone());
        self.elsewhere(
            move |a| a.write(&wav, &language, &cut),
            move |c, text| {
                c.caption = None;
                // The finished sentence is what counts.
                if let Ok(t) = text
                    && c.turn.as_ref().is_some_and(|x| x.n == n)
                    && !is_phantom(&t)
                {
                    c.set(|v| v.caption = if whole { drop_name(&t) } else { format!("… {}", re!(r"^[^\p{L}\p{N}]+", "u").put(&t, "")) });
                }
            },
        );
    }

    // ---- Speaking ---------------------------------------------------------------------------------------------------

    fn say(&mut self, text: &str, kind: Kind) {
        let speak = self.a.prefs().voice.speak;
        // Typing users did not ask to be talked at, and nobody wants to be talked over.
        if !self.talked || self.turn.is_some() || speak == Speak::Off || (kind == Kind::Narration && speak != Speak::Everything) {
            return;
        }
        let clean = crate::mind::aloud::unmarked(text).trim().to_owned();
        if !clean.is_empty() {
            self.hush();
            self.read(clean, 0);
        }
    }

    fn read(&mut self, text: String, rings: usize) {
        if let Some(c) = &self.reading {
            c.cut();
        }
        self.readings += 1;
        let (cut, n, rate) = (Cut::default(), self.readings, self.a.prefs().voice.rate);
        self.reading = Some(cut.clone());
        let (a, out) = (self.a.clone(), self.loudspeaker.clone());
        self.elsewhere(
            move |_| {
                let ask = |t: &'static str, with: Value| {
                    let (a, cut, (tx, rx)) = (a.clone(), cut.clone(), mpsc::channel());
                    // Looked at right before it is said, so that nothing follows a hush.
                    let _ = out.send(Box::new(move || {
                        let _ = tx.send(!cut.is() && a.sound(t, with).is_ok());
                    }));
                    rx.recv().unwrap_or(false)
                };
                read(&*a, &ask, &text, rings, n, rate, &cut);
            },
            move |c, ()| {
                if c.readings == n {
                    c.reading = None;
                }
            },
        );
    }

    fn hush(&mut self) {
        let reading = self.reading.take();
        if let Some(c) = &reading {
            c.cut();
        }
        if reading.is_none() && !self.a.live().see(|s| s.voice.speaking) {
            return;
        }
        let a = self.a.clone();
        let _ = self.loudspeaker.send(Box::new(move || drop(a.sound("hush", json!({})))));
    }
}

fn asks(text: &str) -> bool {
    !text.is_empty() && !is_phantom(text)
}

enum Written {
    Nothing,
    Failed(String),
    Text { text: String, loud: f64, instead: Option<(String, String)> },
}

/// Everything between pressing the key and letting go.
fn write(a: &dyn Around, clip: Option<Result<Value, String>>, early: Option<Before>, language: &str, cut: &Cut) -> Written {
    let clip = match clip {
        Some(Ok(c)) => Some(c),
        Some(Err(e)) if !cut.is() => return Written::Failed(e),
        _ => None,
    };
    // Nothing was heard anymore after that pause, so what was handed over then is all of it.
    let same = early.as_ref().is_some_and(|b| clip.as_ref().is_some_and(|c| c["pause"].as_i64() == Some(b.n)));
    if let Some(b) = &early
        && !same
    {
        b.cut.cut();
    }
    let Some(clip) = clip.filter(|_| !cut.is()) else { return Written::Nothing };
    let known = early.filter(|_| same).map(|b| {
        let mut t = b.text.0.lock().unwrap();
        while t.is_none() {
            t = b.text.1.wait(t).unwrap();
        }
        t.take().unwrap_or_default()
    });
    let text = match known.filter(|t| !t.is_empty()) {
        Some(t) => Ok(t),
        None => a.write(&unbase64(clip["wav"].as_str().unwrap_or("")), language, cut),
    };
    match text {
        _ if cut.is() => Written::Nothing,
        Err(Fault::Aborted) => Written::Nothing,
        Err(Fault::Said(why)) => Written::Failed(why),
        Ok(text) => {
            let name = |k: &str| clip["instead"][k].as_str().map(str::to_owned);
            Written::Text { text, loud: clip["loud"].as_f64().unwrap_or(0.0), instead: name("silent").zip(name("used")) }
        }
    }
}

/// Reads it out: with the natural voice, or with the one of the system.
fn read(a: &dyn Around, ask: &dyn Fn(&'static str, Value) -> bool, text: &str, rings: usize, n: u64, rate: f64, cut: &Cut) {
    let system = |rings| {
        ask("speak", json!({ "text": text, "rate": rate, "rings": rings }));
    };
    if text.is_empty() || !a.fits(text) {
        return system(rings);
    }
    if rings > 0 {
        ask("play", json!({ "n": n, "rings": rings }));
    }
    let mut begun = false;
    let how = a.say(text, cut, &mut |pcm| {
        begun = true;
        ask("play", json!({ "n": n, "pcm": base64(pcm) }))
    });
    // Nobody should be left without an answer because of the voice.
    if how.is_err() && !begun {
        system(rings);
    } else {
        ask("play", json!({ "n": n, "last": true }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::live::State;
    use std::thread::sleep;

    /// What the model writes down, one after the other. "hang" waits until it is cut off, "!" is trouble.
    struct Fake {
        prefs: Prefs,
        live: Live,
        answers: Mutex<VecDeque<&'static str>>,
        clip: Value,
        hidden: AtomicBool,
        /// Why the microphone does not open.
        broken: &'static str,
        slow: u64,
        natural: Mutex<Option<usize>>,
        log: Mutex<Vec<String>>,
        me: Mutex<Option<Voice>>,
    }

    impl Fake {
        fn note(&self, s: impl Into<String>) {
            self.log.lock().unwrap().push(s.into());
        }
    }

    impl Around for Fake {
        fn prefs(&self) -> Prefs {
            self.prefs.clone()
        }
        fn live(&self) -> &Live {
            &self.live
        }
        fn write(&self, _: &[u8], _: &str, cut: &Cut) -> Result<String, Fault> {
            self.note("asked");
            let a = self.answers.lock().unwrap().pop_front().unwrap_or("");
            sleep(Duration::from_millis(self.slow));
            match a {
                "hang" => {
                    let _ = cut.sleep(20_000);
                    self.note("cut");
                    Err(Fault::Aborted)
                }
                "!" => Err(Fault::Said("There is not enough free memory for this.".into())),
                a => Ok(a.into()),
            }
        }
        fn load(&self) {}
        fn wake(&self) {}
        fn fits(&self, text: &str) -> bool {
            self.natural.lock().unwrap().is_some() && text.is_ascii()
        }
        /// Two parts, and trouble after this many.
        fn say(&self, _: &str, cut: &Cut, on: &mut dyn FnMut(&[u8]) -> bool) -> Result<(), Fault> {
            let most = self.natural.lock().unwrap().unwrap();
            for i in 0..2 {
                cut.sleep(20).map_err(|_| Fault::Aborted)?;
                if i >= most {
                    return Err(Fault::Said("no".into()));
                }
                on(&[0; 6]);
            }
            Ok(())
        }
        fn sound(&self, t: &str, with: Value) -> Result<Value, String> {
            let mut s = t.to_owned();
            for k in ["text", "n", "rings", "last"] {
                if !with[k].is_null() && with[k] != 0 {
                    s += &format!(" {}", with[k].as_str().map_or(with[k].to_string(), String::from));
                }
            }
            if (t == "start" || t == "attend") && !self.broken.is_empty() {
                return Err(self.broken.into());
            }
            self.note(s);
            Ok(if t == "finish" { self.clip.clone() } else { json!(true) })
        }
        fn allowed(&self) -> bool {
            self.broken != "denied"
        }
        fn hold(&self, on: bool) {
            self.note(if on { "hold" } else { "go" });
        }
        fn expect(&self, _: bool) {}
        fn hidden(&self) -> bool {
            self.hidden.load(Ordering::SeqCst)
        }
        fn called(&self) {
            self.note("called");
            if self.hidden.swap(false, Ordering::SeqCst)
                && let Some(v) = &*self.me.lock().unwrap()
            {
                v.attend();
            }
        }
        fn intent(&self, i: Intent) -> bool {
            self.note(format!("{i:?}"));
            true
        }
        fn message(&self, text: String) {
            self.note(format!("said {text}"));
        }
        fn notice(&self, text: &str, _: Fix) {
            self.note(format!("notice {text}"));
        }
    }

    struct Rig(Arc<Fake>, Voice);
    fn rig(answers: &[&'static str], hidden: bool, change: impl FnOnce(&mut Fake)) -> Rig {
        let live = Live::new(State { local: live::Local { status: "ready", hears: true, ..Default::default() }, ..State::default() }, |_| {});
        let mut f = Fake {
            prefs: Prefs::default(),
            live,
            answers: Mutex::new(answers.iter().copied().collect()),
            clip: json!({ "wav": "AAAA", "loud": 0.1 }),
            hidden: hidden.into(),
            broken: "",
            slow: 0,
            natural: Mutex::default(),
            log: Mutex::default(),
            me: Mutex::default(),
        };
        change(&mut f);
        let f = Arc::new(f);
        let v = Voice::with(f.clone(), 400);
        *f.me.lock().unwrap() = Some(v.clone());
        Rig(f, v)
    }
    fn ms(n: u64) {
        sleep(Duration::from_millis(n));
    }
    impl Rig {
        fn talk(&self, n: u64) {
            self.1.press();
            ms(n);
            self.1.release();
            ms(60);
        }
        fn heard(&self, more: bool) {
            self.1.event(if more { json!({ "t": "heard", "head": "AAAA", "all": "AAAA" }) } else { json!({ "t": "heard", "head": "AAAA" }) });
            ms(80);
        }
        /// Only the lines that begin like one of these, since the last time.
        fn log(&self, which: &[&str]) -> Vec<String> {
            std::mem::take(&mut *self.0.log.lock().unwrap()).into_iter().filter(|l| which.iter().any(|w| l.starts_with(w))).collect()
        }
        fn status(&self) -> (&'static str, bool) {
            self.0.live.see(|s| (s.voice.status, s.voice.waiting))
        }
    }
    const MIC: [&str; 5] = ["start", "finish", "cancel", "attend", "ignore"];

    #[test]
    fn what_is_said_while_the_key_is_held_becomes_a_message() {
        let r = rig(&["Open Paint.", "First.", "Second.", "Glyphs, stop."], false, |_| {});
        r.talk(340);
        assert_eq!(r.log(&["start", "finish", "said", "called", "notice"]), ["start", "called", "finish", "said Open Paint."]);
        assert_eq!(r.status(), ("off", false));
        // A touch does nothing.
        r.talk(40);
        assert_eq!(r.log(&["start", "finish", "cancel", "said", "called", "asked"]), ["start", "cancel"]);
        // Two in a row stay in order.
        r.1.press();
        ms(320);
        r.1.release();
        r.talk(340);
        assert_eq!(r.log(&["said"]), ["said First.", "said Second."]);
        r.talk(340);
        assert_eq!(r.log(&["said", "Stop"]), ["Stop"]);
        r.talk(340);
        assert!(r.log(&["notice"])[0].contains("No words were heard"));
    }

    #[test]
    fn captions_and_what_was_said_before_a_pause() {
        let r = rig(&["Open the", "hang", "Open Paint.", "never"], false, |f| f.clip = json!({ "wav": "AAAA", "loud": 0.1, "pause": 1, "instead": { "silent": "Headset", "used": "Desk" } }));
        let caption = || r.0.live.see(|s| s.voice.caption.clone());
        r.1.press();
        ms(200);
        r.1.event(json!({ "t": "so-far", "wav": "AAAA", "whole": false }));
        ms(40);
        assert_eq!(caption(), "… Open the");
        for _ in 0..2 {
            r.1.event(json!({ "t": "so-far", "wav": "AAAA", "whole": true }));
        }
        ms(40);
        r.1.event(json!({ "t": "paused", "n": 1, "wav": "AAAA" }));
        ms(60);
        assert_eq!(caption(), "Open Paint.");
        r.1.release();
        ms(60);
        let mut log = r.log(&["asked", "cut", "said", "notice"]);
        // The end of one and the beginning of the next are at the same moment.
        log[2..4].sort();
        assert_eq!(log, ["asked", "asked", "asked", "cut", "notice “Headset” gives no sound, so I listened with “Desk”.", "said Open Paint."]);
    }

    #[test]
    fn trouble_is_told_in_plain_words() {
        let r = rig(&["!", "hang", "Fine then."], false, |_| {});
        r.talk(320);
        assert!(r.log(&["notice"])[0].contains("not enough free memory"));
        r.talk(320);
        r.1.stop();
        ms(60);
        assert_eq!((r.log(&["cut", "said", "notice"]), r.status().0), (vec!["cut".to_owned()], "off"));
        r.talk(320);
        assert_eq!(r.log(&["said"]), ["said Fine then."]);
        for (why, says) in [("denied", "Allow microphone access"), ("NotReadableError: in use", "Could not start the microphone. NotReadable")] {
            let r = rig(&[], false, |f| f.broken = why);
            r.talk(320);
            let n = r.log(&["notice"]);
            assert!(n.len() == 1 && n[0].contains(says) && r.status().0 == "off", "{n:?}");
        }
    }

    #[test]
    fn in_the_tray_it_comes_when_it_is_called() {
        let r = rig(&["What is on tonight?", "Hey Glyphs, wake up."], true, |_| {});
        r.1.refresh();
        ms(40);
        assert_eq!((r.log(&MIC), r.status().1), (vec!["attend".to_owned()], true));
        r.heard(false);
        assert_eq!(r.log(&["called", "said", "hold"]).len(), 0, "what is not meant for it leaves no trace");
        r.heard(false);
        assert_eq!((r.log(&["called", "said", "ignore"]), r.status().0), (vec!["called".to_owned()], "listening"));
        ms(450);
        assert_eq!((r.log(&["ignore"]).len(), r.status()), (1, ("off", false)));
        r.0.hidden.store(true, Ordering::SeqCst);
        r.1.attend();
        ms(40);
        assert!(r.status().1);
        r.1.renew(20);
        // A busy computer may take longer than that.
        let mut n = 0;
        for _ in 0..100 {
            ms(30);
            n += r.log(&["attend"]).len();
            if (n, r.status().1) == (2, true) {
                break;
            }
        }
        assert_eq!((n, r.status().1), (2, true));
    }

    #[test]
    fn a_request_may_follow_at_once_or_after_a_breath() {
        let r = rig(&["Hey Glyphs, open", "Hey Glyphs, open my notes."], true, |_| {});
        r.1.refresh();
        ms(30);
        r.heard(true);
        assert_eq!((r.log(&["called", "said"]), r.status().0), (vec!["called".to_owned(), "said open my notes.".into()], "off"));
        let r = rig(&["Hey Glyphs.", "Wake up.", "Open Paint.", "Never asked for."], true, |_| {});
        r.1.refresh();
        ms(30);
        r.heard(false);
        r.heard(false);
        assert_eq!(r.status().0, "listening");
        r.heard(false);
        assert_eq!((r.log(&["called", "said"]), r.status()), (vec!["called".to_owned(), "said Open Paint.".into()], ("off", false)));
        r.heard(false);
        assert!(r.log(&["asked"]).is_empty());
    }

    #[test]
    fn the_key_takes_the_microphone_and_gives_it_back() {
        let r = rig(&[], true, |_| {});
        r.1.refresh();
        ms(30);
        r.talk(40);
        assert_eq!((r.log(&MIC), r.status().1), (["attend", "start", "cancel", "attend"].map(String::from).to_vec(), true));
        let r = rig(&["Hey Glyphs."], false, |_| {});
        r.1.refresh();
        r.heard(false);
        assert!(r.log(&["asked", "attend"]).is_empty(), "never while the panel is open");
    }

    #[test]
    fn a_spoken_request_gets_a_spoken_answer() {
        let r = rig(&["What are you?"], false, |_| {});
        r.1.say("Hello.".into(), Kind::Answer);
        r.talk(320);
        r.1.say("I am **Glyphs**.".into(), Kind::Answer);
        r.1.say("Click Save".into(), Kind::Narration);
        ms(40);
        assert_eq!(r.log(&["speak"]), ["speak I am Glyphs."]);
        *r.0.natural.lock().unwrap() = Some(9);
        r.1.say("Two parts.".into(), Kind::Answer);
        // A busy computer takes longer for it.
        let until = |what: &str, n: usize| (0..400).take_while(|_| r.0.log.lock().unwrap().iter().filter(|l| l.starts_with(what)).count() < n).for_each(|_| ms(5));
        until("play", 3);
        assert_eq!(r.log(&["play", "speak"]), ["play 2", "play 2", "play 2 true"]);
        r.1.say("Two parts.".into(), Kind::Answer);
        until("play", 1);
        r.1.press();
        ms(100);
        r.1.cancel();
        assert_eq!(r.log(&["play", "hush"]), ["play 3", "hush"], "nothing follows a hush");
        *r.0.natural.lock().unwrap() = Some(0);
        r.1.say("Now it breaks.".into(), Kind::Answer);
        until("speak", 1);
        assert_eq!(r.log(&["play", "speak"]), ["speak Now it breaks."]);
        *r.0.natural.lock().unwrap() = Some(1);
        r.1.announce("Tea.".into(), 3);
        until("play", 3);
        assert_eq!(r.log(&["play", "speak"]), ["play 5 3", "play 5", "play 5 true"], "nothing is said twice");
        r.1.typed();
        r.1.say("Midnight.".into(), Kind::Answer);
        ms(60);
        assert!(r.log(&["play", "speak"]).is_empty());
    }
}
