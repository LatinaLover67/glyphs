//! All of Glyphs: every part, and what they tell each other.
use super::{
    brain::{self, Brain},
    cut::Cut,
    desk::{self, Desk},
    desktop::{self, Desktop},
    dialog::{self, Dialog},
    drawings::{self, Drawings, Looks},
    engine::Engine,
    eyes::{self, Eyes},
    given,
    home::{Data, Home},
    hands::{self, Hands},
    keep::{self, Journal, Memory, Settings},
    key::{self, Said},
    later::after,
    live::{self, Fix, Live, Phase, Role, State},
    local::{self, Hearing, Speaking},
    opener::{self, Opener},
    pane::{self, Pane},
    part::{Kind, Part, is_ours},
    pc,
    ports::*,
    proof::Proof,
    session::quiet,
    setup::{self, Setup, Wish},
    shell::{self, News},
    trouble::Trouble,
    updater::{self, Updater},
    voice::{self, Lane, Voice, lane},
    web::{Net, Web},
};
use crate::mind::{
    aloud::is_english,
    calls::{Button, Point},
    clock::now,
    heard::Intent,
    js::{first, re},
    lessons::{Lesson, learn},
    prefs::{Effort, Motion, Prefs, Speak, Theme},
    quick::System,
    routines::Routines,
    story::{Given, Move, Turn},
    talk::Reply,
    timers::Answer,
    ui::{Element, Rect, Window},
    view::{Settling, Sight},
};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, Condvar, Mutex, OnceLock, Weak,
        atomic::{AtomicBool, AtomicI32, Ordering},
    },
    time::{Duration, Instant},
};

const VERSION: &str = match option_env!("GLYPHS_VERSION") {
    Some(v) => v,
    None => "0.0.0",
};
const REPO: &str = match option_env!("GLYPHS_REPO") {
    Some(r) => r,
    None => "",
};
/// The name that the words for Claude know the system by.
const SYSTEM: &str = if cfg!(windows) { "win32" } else if cfg!(target_os = "macos") { "darwin" } else { "linux" };
/// How long files may take to read.
const READ_MS: u64 = 60_000;
const MOST_LETTERS: usize = 8000;

pub struct Options {
    /// Settings and the like.
    pub dir: PathBuf,
    /// Downloads. They do not belong in the part of the profile that Windows copies between computers.
    pub heavy: PathBuf,
    /// The usual profile, so not a test.
    pub real: bool,
    /// Stay in the tray until the user calls.
    pub hidden: bool,
    /// Where the installer listens, when it is still setting things up.
    pub installer: Option<String>,
    /// What moves the mouse and reads controls. On Windows that is a program of its own.
    pub helper: PathBuf,
    /// A sound file that stands in for the microphone. Only tests have one.
    pub sound: Option<String>,
    pub proof: Option<Arc<Proof>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side {
    Panel,
    Settings,
}

/// Which window may ask for what. Anything else is refused.
fn may(side: Side, what: &str) -> bool {
    match side {
        Side::Panel => re!(r"^(agent:|voice:(toggle|hush)$|panel:|files:|settings:(open|set)$|claude:(connect|cancel|quicker)$|update:install$)").is(what),
        Side::Settings => re!(r"^(app:(quit|uninstall)$|settings:set$|local:|voice:(sample|inputs)$|claude:|update:|permissions:|displays:|history:|memory:|timers:)").is(what),
    }
}

/// Files that were given come one by one and unread.
#[derive(Default)]
struct Intake {
    given: Vec<Given>,
    problems: Vec<String>,
}

pub struct App {
    pub o: Options,
    pub settings: Settings,
    pub live: Arc<Live>,
    journal: Journal,
    memory: Memory,
    files: Mutex<keep::Tray>,
    intake: Mutex<Intake>,
    reading: Mutex<Lane>,
    pub pane: Arc<Pane>,
    web: Arc<dyn Web>,
    // What needs the app itself to be made.
    brain: OnceLock<Arc<Brain>>,
    hearing: OnceLock<Hearing>,
    speaking: OnceLock<Speaking>,
    eyes: OnceLock<Arc<Eyes>>,
    hands: OnceLock<Arc<Hands>>,
    opener: OnceLock<Arc<Opener>>,
    engine: OnceLock<Arc<Engine>>,
    voice: OnceLock<Voice>,
    desk: OnceLock<Arc<Desk>>,
    updater: OnceLock<Arc<Updater>>,
    drawings: OnceLock<Arc<Drawings>>,
    dialog: OnceLock<Arc<Dialog>>,
    sound: OnceLock<Arc<Part>>,
    /// While the installer's window is open. Until it closes, no key and no word brings Glyphs up.
    setup: Mutex<Option<Setup>>,
    /// When the user last had it on the screen.
    used: Mutex<Instant>,
    /// Something may stand in the text field.
    drafted: AtomicBool,
    /// At a start with its panel it is out of sight for a moment, and does not wait to be called.
    arrived: AtomicBool,
    /// There is room to keep everything ready all the time.
    roomy: bool,
    /// None for one that is only being tried out.
    home: Option<Home>,
    changed: Arc<(Mutex<bool>, Condvar)>,
    /// The one that is held to talk. It is looked at all the time.
    key: AtomicI32,
    me: Weak<App>,
}

fn aside(f: impl FnOnce() + Send + 'static) {
    std::thread::spawn(f);
}

/// Only what the panel shows.
fn for_panel(s: &State) -> Value {
    let (c, u, now) = (&s.claude, &s.update, now());
    json!({
        "phase": s.phase, "status": s.status, "files": s.files, "plan": s.plan, "approval": s.approval, "question": s.question,
        "task": s.task.as_ref().map(|t| json!({ "steps": t.steps })), "messages": s.messages,
        "voice": { "status": s.voice.status, "speaking": s.voice.speaking, "caption": s.voice.caption },
        "claude": {
            "status": c.status, "done": c.done, "total": c.total, "error": c.error, "limit": limit(c, now), "model": c.model,
            "models": c.models.iter().map(|m| json!({ "id": m.id, "name": m.name, "older": m.older })).collect::<Vec<_>>(),
        },
        "update": { "status": u.status, "next": u.next, "done": u.done, "total": u.total, "error": u.error },
    })
}

fn limit(c: &brain::State, now: i64) -> String {
    if c.until > now { live::say_when(c.until, now) } else { String::new() }
}

/// Only what the settings show. The times are written the way the system writes them.
fn for_settings(s: &State) -> Value {
    let (mut claude, mut update) = (json!(s.claude), json!(s.update));
    claude["limited"] = json!(limit(&s.claude, now()));
    update["when"] = json!(if s.update.checked > 0 { live::say_when(s.update.checked, now()) } else { String::new() });
    for (v, k) in [(&mut claude, "until"), (&mut update, "checked")] {
        v.as_object_mut().map(|o| o.remove(k));
    }
    json!({ "claude": claude, "local": s.local, "speaker": s.speaker, "update": update, "installed": s.installed })
}

/// One of the things that are always there once the app has started.
fn of<T>(what: &OnceLock<T>) -> &T {
    what.get().expect("everything is made before anything is used")
}

impl App {
    /// Makes everything, and starts nothing yet.
    pub fn new(o: Options) -> Arc<App> {
        let changed = Arc::new((Mutex::new(true), Condvar::new()));
        let news = changed.clone();
        let live = Arc::new(Live::new(State::default(), move |_| {
            *news.0.lock().unwrap() = true;
            news.1.notify_one();
        }));
        let roomy = pc::memory() > 7_500_000_000;
        let a = Arc::new_cyclic(|me| App {
            settings: Settings::open(&o.dir),
            journal: Journal::new(&o.dir),
            memory: Memory::open(&o.dir),
            live: live.clone(),
            files: Mutex::default(),
            intake: Mutex::default(),
            reading: Mutex::new(lane()),
            pane: Arc::default(),
            web: Arc::new(Net),
            brain: OnceLock::new(),
            hearing: OnceLock::new(),
            speaking: OnceLock::new(),
            eyes: OnceLock::new(),
            hands: OnceLock::new(),
            opener: OnceLock::new(),
            engine: OnceLock::new(),
            voice: OnceLock::new(),
            desk: OnceLock::new(),
            updater: OnceLock::new(),
            drawings: OnceLock::new(),
            dialog: OnceLock::new(),
            sound: OnceLock::new(),
            setup: Mutex::default(),
            used: Mutex::new(Instant::now()),
            drafted: AtomicBool::new(false),
            arrived: AtomicBool::new(o.hidden),
            roomy,
            home: if o.real { Home::find() } else { None },
            changed,
            key: AtomicI32::new(0),
            me: me.clone(),
            o,
        });
        a.journal.prune(&a.settings.get());

        let me = std::env::current_exe().unwrap_or_default();
        let part = |name: &'static str, args: Vec<String>| {
            let exe = me.clone();
            Kind::new(name, move || {
                let mut c = Command::new(&exe);
                c.args(&args);
                c
            })
        };
        let (l, b) = (live.clone(), a.clone());
        let brain = Brain::new(brain::Options {
            dir: a.o.heavy.join("claude"),
            web: a.web.clone(),
            on_state: Box::new(move |s| {
                let (was, is) = (l.see(|l| l.claude.status), s.status);
                l.change(|l| l.claude = s);
                // The user was in the browser until now.
                if was == "signing-in" && is == "ready" && b.setup.lock().unwrap().is_none() {
                    b.pane.show(false);
                }
            }),
            choice: {
                let a = a.clone();
                Box::new(move || {
                    let c = a.settings.get().claude;
                    (c.model, c.effort)
                })
            },
            stay: roomy,
            idle_ms: 240_000,
            program: None,
        });
        let _ = a.brain.set(brain);

        let (files, models) = (Arc::new(local::files(std::env::consts::OS, std::env::consts::ARCH)), a.o.heavy.join("models"));
        let (l, b) = (live.clone(), a.clone());
        let _ = a.hearing.set(Hearing::new(&models, files.clone(), a.web.clone(), move |s| {
            let (was, is) = (l.see(|l| l.local.hears), s.hears);
            l.change(|l| l.local = s);
            if let (true, Some(v)) = (was != is, b.voice.get()) {
                v.refresh();
            }
            if is && !was {
                b.get_speaker();
            }
        }));
        let (l, b) = (live.clone(), a.clone());
        let _ = a.speaking.set(Speaking::new(&models, files, a.web.clone(), move || b.hearing.get()?.program(), move |s| l.change(|l| l.speaker = s)));

        let mut ears = part("The part with the microphone", ["hear".into()].into_iter().chain(a.o.sound.clone()).collect());
        let (on, gone) = (a.clone(), a.clone());
        ears.on = Box::new(move |e| match e["t"].as_str() {
            Some("level") => on.pane.level(e["value"].as_f64().unwrap_or(0.0)),
            Some("ready") => {}
            _ => _ = on.voice.get().map(|v| v.event(e)),
        });
        ears.gone = Box::new(move |_| _ = gone.voice.get().map(Voice::gone));
        let _ = a.sound.set(Part::new(ears));
        let _ = a.drawings.set(Drawings::new(part("The part that draws", vec!["draw".into()]), a.clone()));
        let _ = a.dialog.set(Dialog::new(part("The settings", vec!["settings".into(), me.to_string_lossy().into_owned()]), a.clone()));
        let _ = a.hands.set(Hands::new(a.o.helper.clone(), a.o.dir.clone(), a.clone()));
        let _ = a.eyes.set(Eyes::new(me, a.o.helper.clone(), a.clone()));
        let _ = a.opener.set(Opener::new(a.clone()));
        let _ = a.engine.set(Arc::new(Engine::new(a.clone(), live.clone(), SYSTEM)));
        let _ = a.voice.set(Voice::new(a.clone()));
        let _ = a.desk.set(Desk::open(&a.o.dir, a.clone()));
        let installed = a.home.is_some();
        let _ = a.updater.set(Updater::new(updater::Options {
            repo: if installed { REPO.into() } else { String::new() },
            version: VERSION.into(),
            file: a.home.as_ref().map(Home::file).unwrap_or_default(),
            by_hand: a.home.as_ref().is_some_and(Home::by_hand),
            dir: a.o.heavy.join("updates"),
            web: a.web.clone(),
            times: updater::TIMES,
        }, a.clone()));
        live.change(|s| {
            s.phase = Phase::Idle;
            s.local = of(&a.hearing).state();
            s.speaker = of(&a.speaking).state();
            s.claude = of(&a.brain).state();
            s.update = of(&a.updater).state();
            s.voice.status = "off";
            s.installed = installed;
        });
        a
    }

    pub fn engine(&self) -> &Arc<Engine> {
        of(&self.engine)
    }
    pub fn voice(&self) -> &Voice {
        of(&self.voice)
    }
    pub fn hands(&self) -> &Arc<Hands> {
        of(&self.hands)
    }
    pub fn dialog(&self) -> &Arc<Dialog> {
        of(&self.dialog)
    }
    pub fn eyes(&self) -> &Arc<Eyes> {
        of(&self.eyes)
    }
    pub fn sound(&self) -> &Arc<Part> {
        of(&self.sound)
    }
    fn brain(&self) -> &Arc<Brain> {
        of(&self.brain)
    }

    /// After the window for the tray is there.
    pub fn start(self: &Arc<Self>) -> Result<(), String> {
        let p = self.settings.get();
        self.pane.open(self.clone())?;
        if crate::tools::read_aloud() {
            super::plain::open(self);
        }
        self.pane.look(&self.look());
        self.pane.protect(!p.privacy.visible_in_recordings);
        let a = self.clone();
        std::thread::spawn(move || a.tell_all());
        let a = self.clone();
        aside(move || a.brain().refresh());
        let a = self.clone();
        after(3000, move || {
            if a.roomy {
                let b = a.clone();
                aside(move || {
                    b.brain().settled();
                    b.brain().wake();
                });
            }
            // What came due while the computer was off is told once the panel is there.
            of(&a.desk).start();
        })
        .surely();
        self.bind();
        self.talk_key(&p.voice.key);
        if self.o.proof.is_none() {
            let (a, b) = (self.clone(), self.clone());
            key::watch(move || if a.setup.lock().unwrap().is_some() { 0 } else { a.key.load(Ordering::SeqCst) }, move |s| match s {
                Said::Press => b.voice().press(),
                Said::Release => b.voice().release(),
                Said::Cancel => b.voice().cancel(),
            });
        }
        if let Some(line) = &self.o.installer {
            self.follow_installer(line.clone());
        }
        #[cfg(target_os = "linux")]
        if self.o.real || self.o.proof.is_some() {
            self.ask_desktop();
        }
        // The system needs a moment to list what is installed. Asked now, nobody has to wait for it later.
        let a = self.clone();
        aside(move || drop(of(&a.opener).apps()));
        self.voice().refresh();
        if self.o.real {
            pc::start_with_system(pc::ENTRY, p.startup, false);
            let a = self.clone();
            aside(move || {
                std::thread::sleep(Duration::from_secs(20));
                keep::tidy(&a.o.dir);
                // What broke off, for example without a network, carries on by itself.
                a.get_speaker();
                std::thread::sleep(Duration::from_secs(10));
                of(&a.hearing).renew();
                loop {
                    std::thread::sleep(Duration::from_secs(15 * 60));
                    a.get_speaker();
                }
            });
        }
        of(&self.updater).start();
        // Where another program has installed it, its first start goes through the first steps.
        #[cfg(unix)]
        if self.o.real && !self.o.hidden && !p.welcomed {
            self.follow_installer(super::WELCOME.into());
            let a = self.clone();
            aside(move || {
                loop {
                    let list = pc::permissions();
                    let Some(s) = a.setup.lock().unwrap().clone() else { return };
                    s.allows(&list);
                    // macOS tells nobody when something was allowed there.
                    if cfg!(target_os = "linux") {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(1500));
                }
            });
            return Ok(());
        }
        if !self.o.hidden {
            self.pane.show(true);
        }
        Ok(())
    }

    /// Everybody who shows something hears of it together, a moment after it has changed.
    fn tell_all(&self) {
        loop {
            {
                let (is, woken) = &*self.changed;
                let mut is = woken.wait_while(is.lock().unwrap(), |is| !*is).unwrap();
                *is = false;
            }
            let s = self.live.see(State::clone);
            self.pane.state(for_panel(&s));
            if self.dialog().is_open() {
                self.dialog().state(for_settings(&s));
            }
            if let Some(i) = &*self.setup.lock().unwrap() {
                i.tell(&s);
            }
            shell::tip(if s.voice.waiting { "Glyphs. Say “Hey Glyphs”" } else { "Glyphs" });
            std::thread::sleep(Duration::from_millis(4));
        }
    }

    // ---- Small questions ---------------------------------------------------------------------------------------------

    /// Nothing is going on that closing Glyphs would break off.
    fn is_free(&self) -> bool {
        !self.engine().running()
            && self.setup.lock().unwrap().is_none()
            && self.live.see(|s| s.voice.status == "off" && s.local.status != "downloading" && !["installing", "signing-in"].contains(&s.claude.status))
    }

    fn can_think(&self) -> bool {
        self.live.see(State::can_think)
    }

    /// Whether answers are read by the natural voice, once it is here.
    fn natural(&self) -> bool {
        let v = self.settings.get().voice;
        v.speak != Speak::Off && v.who != "system" && (v.language.is_empty() || v.language == "en") && self.live.see(|s| s.local.hears)
    }

    /// It comes by itself for whoever has set up voice. Checks with a profile of their own fetch nothing.
    fn get_speaker(self: &Arc<Self>) {
        if self.o.real && self.natural() {
            let a = self.clone();
            aside(move || of(&a.speaking).install());
        }
    }

    fn is_still(&self, p: &Prefs) -> bool {
        p.motion == Motion::Off || (p.motion == Motion::System && pc::still())
    }

    fn look(&self) -> Value {
        let p = self.settings.get();
        let dark = p.theme == Theme::Dark || (p.theme == Theme::System && pc::is_dark());
        json!({ "dark": dark, "ink": p.ink, "key": key::name(&p.voice.key), "still": self.is_still(&p), "solid": pc::solid() })
    }

    /// Light or dark, colours and movement.
    fn looks_changed(&self) {
        let look = self.look();
        self.pane.look(&look);
        self.dialog().look(look);
    }

    /// Gets Claude ready while the user is still typing or speaking.
    fn get_ready(self: &Arc<Self>) {
        let a = self.clone();
        aside(move || {
            std::thread::scope(|t| {
                t.spawn(|| a.hands().prepare());
                t.spawn(|| a.eyes().prepare());
                // Right after the start it is not known yet whether it is there.
                a.brain().settled();
                if a.can_think() {
                    a.brain().wake();
                }
            });
        });
    }

    fn note(&self, text: &str, fix: Option<Fix>) {
        self.live.say(if fix.is_some() { Role::Error } else { Role::Notice }, text, fix, Vec::new());
    }

    /// Says it once when the chosen model keeps the user waiting and another one would not.
    fn suggest(self: &Arc<Self>) {
        let Some(q) = self.brain().quicker().filter(|q| self.settings.get().claude.slow != q.as_) else { return };
        let _ = self.set(&json!({ "claude": { "slow": q.as_ } }));
        let text = format!("By the way: {} takes about {} seconds for each move with the effort you chose. {} with low effort is a lot quicker.", q.now, q.seconds, q.name);
        self.live.say(Role::Agent, &text, Some(Fix::Quicker), Vec::new());
    }

    // ---- What the user can do ------------------------------------------------------------------------------------------

    pub fn news(self: &Arc<Self>, n: News) {
        match n {
            News::Show => self.pane.show(true),
            News::Settings => self.dialog().show(None),
            News::Stop => self.engine().stop("Stopped"),
            News::Quit => shell::quit(),
            News::Shortcut => {
                if self.engine().running() {
                    self.engine().stop("Stopped");
                } else if self.pane.focused() {
                    self.pane.hide();
                } else {
                    self.pane.show(true);
                }
            }
            // An open microphone often gives nothing anymore, and connections are gone.
            News::Awake => {
                self.voice().renew(1500);
                let a = self.clone();
                aside(move || {
                    a.brain().renew();
                    of(&a.desk).start();
                    std::thread::sleep(Duration::from_secs(15)); // the network takes a moment
                    of(&a.updater).look();
                    std::thread::sleep(Duration::from_secs(5));
                    a.get_speaker();
                });
            }
            News::Unlocked => self.voice().renew(500),
            News::Looks => {
                let a = self.clone();
                aside(move || a.looks_changed());
            }
            News::Again(args) => {
                if args.iter().any(|a| a == super::QUIT) {
                    shell::quit();
                } else if let Some(line) = setup::line_in(&args) {
                    self.follow_installer(line);
                } else if args.iter().any(|a| a == super::TALK) {
                    self.pane.show(false);
                    self.voice().toggle();
                } else if !args.iter().any(|a| a == super::HIDDEN) {
                    self.pane.show(true);
                }
            }
        }
    }

    /// A Wayland desktop decides what an app may do, and is asked for it.
    #[cfg(target_os = "linux")]
    fn ask_desktop(self: &Arc<Self>) {
        use crate::linux::access;
        let (a, b) = (self.clone(), self.clone());
        access::open(access::Asks {
            dir: self.o.dir.clone(),
            input: Box::new(move |what, most| a.hands().put(what, most).map_err(|e| e.message)),
            keys: Box::new(move || {
                let p = b.settings.get();
                (p.voice.key, p.shortcut)
            }),
        });
    }

    fn talk_key(&self, name: &str) {
        let n = key::number(name);
        self.key.store(n, Ordering::SeqCst);
        self.hands().talk_key(n as u32);
    }

    fn bind(&self) {
        if self.o.proof.is_some() {
            return;
        }
        let name = self.settings.get().shortcut;
        if !shell::shortcut(&name) {
            self.note(&format!("The shortcut {} is used by another app. Choose a different one in Settings.", crate::page::keys_shown(&name)), None);
        }
    }

    fn follow_installer(self: &Arc<Self>, line: String) {
        let p = self.settings.get();
        let (a, b) = (self.clone(), self.clone());
        let mut s = self.setup.lock().unwrap();
        if let Some(s) = s.take() {
            s.end();
        }
        let it = Setup::follow(line, setup::line(&[&"look", &p.ink, &p.voice.key]), move |w| a.grant(w), move |me| {
            {
                let mut s = b.setup.lock().unwrap();
                if s.as_ref().is_none_or(|s| !s.is(me)) {
                    return;
                }
                *s = None;
            }
            b.voice().attend();
        });
        self.live.see(|s| it.tell(s));
        *s = Some(it);
        drop(s);
        self.voice().attend();
    }

    fn grant(self: &Arc<Self>, w: Wish) {
        let a = self.clone();
        match w {
            Wish::Ink(c) => _ = self.set(&json!({ "ink": c, "cursorInk": "" })),
            Wish::Key(k) => _ = self.set(&json!({ "voice": { "key": k } })),
            Wish::Connect => aside(move || a.brain().connect()),
            Wish::Cancel => self.brain().cancel(),
            Wish::Voice => aside(move || of(&a.hearing).install()),
            Wish::Open => self.pane.show(true),
            #[cfg(unix)]
            Wish::Allow(id) => aside(move || {
                let list = pc::allow(&id).ok().flatten().and_then(|l| l.as_array().cloned());
                let list = list.unwrap_or_else(pc::permissions);
                if let Some(s) = &*a.setup.lock().unwrap() {
                    s.allows(&list);
                }
            }),
            #[cfg(unix)]
            Wish::Done => _ = self.set(&json!({ "welcomed": true })),
        }
    }

    pub fn set(self: &Arc<Self>, patch: &Value) -> Result<(), String> {
        let (before, now) = self.settings.set(patch)?;
        self.dialog().settings(json!(now));
        if (now.theme, now.motion) != (before.theme, before.motion) || (&now.ink, &now.voice.key) != (&before.ink, &before.voice.key) {
            self.looks_changed();
        }
        if (&now.claude.model, now.claude.effort) != (&before.claude.model, before.claude.effort) {
            let a = self.clone();
            aside(move || a.brain().changed());
        }
        if now.shortcut != before.shortcut {
            self.bind();
        }
        #[cfg(target_os = "linux")]
        if (&now.shortcut, &now.voice.key) != (&before.shortcut, &before.voice.key) {
            crate::linux::access::changed();
        }
        if now.auto_update != before.auto_update {
            let a = self.clone();
            aside(move || of(&a.updater).changed());
        }
        if now.startup != before.startup && self.o.real {
            pc::start_with_system(pc::ENTRY, now.startup, true);
        }
        let (v, w) = (&now.voice, &before.voice);
        if (v.wake, &v.microphone, v.noise) != (w.wake, &w.microphone, w.noise) {
            self.voice().attend();
        }
        if (&v.who, v.speak, &v.language) != (&w.who, w.speak, &w.language) {
            self.get_speaker();
        }
        if v.key != w.key {
            self.talk_key(&v.key);
        }
        let seen = now.privacy.visible_in_recordings;
        if seen != before.privacy.visible_in_recordings {
            self.pane.protect(!seen);
        }
        if (&now.ink, &now.cursor_ink, now.motion, seen) != (&before.ink, &before.cursor_ink, before.motion, before.privacy.visible_in_recordings) {
            of(&self.drawings).looks();
        }
        Ok(())
    }

    /// Whatever a window asks for comes through here.
    pub fn ask(self: &Arc<Self>, side: Side, what: &str, with: &[Value]) -> Result<Value, String> {
        if !may(side, what) {
            return Err(format!("Not allowed: {what}"));
        }
        let text = |i: usize| with.get(i).and_then(Value::as_str).unwrap_or_default();
        let (a, engine, voice) = (self.clone(), self.engine(), self.voice());
        let mut said = Value::Null;
        match what {
            "app:quit" => shell::quit(),
            "app:uninstall" => self.uninstall(with.first() != Some(&json!(false))),
            "agent:send" => {
                self.drafted.store(false, Ordering::SeqCst);
                voice.typed();
                let files = self.take_files();
                engine.send(first(text(0), MOST_LETTERS), files, false);
            }
            "agent:stop" => engine.stop("Stopped"),
            "agent:pause" => engine.pause(),
            "agent:resume" => engine.resume(),
            "agent:approve" => engine.approve(text(0), with.get(1) == Some(&json!(true))),
            "agent:answer" => engine.answer(text(0), first(text(1), 2000), true),
            "agent:new" => {
                // It waits until the running task has let go.
                let engine = engine.clone();
                aside(move || engine.new_conversation());
            }
            "voice:toggle" => voice.toggle(),
            "voice:hush" => voice.hush(),
            "panel:typing" if with.first() == Some(&json!(true)) => self.get_ready(),
            "panel:writing" => {
                self.drafted.store(true, Ordering::SeqCst);
                aside(move || a.eyes().glance(a.can_think()));
            }
            "panel:hide" => {
                self.pane.hide();
                voice.hush();
                voice.stop();
            }
            "files:raw" => {
                let (name, kind, data) = (text(0).to_owned(), text(1).to_owned(), text(2).to_owned());
                let _ = self.reading.lock().unwrap().send(Box::new(move || a.take_in(&name, &kind, &data)));
            }
            "files:end" => {
                let many = with.first().and_then(Value::as_u64).unwrap_or(0) as usize > keep::FILES;
                let _ = self.reading.lock().unwrap().send(Box::new(move || a.taken_in(many)));
            }
            "files:remove" => {
                let mut f = self.files.lock().unwrap();
                f.remove(text(0));
                self.live.change(|s| s.files = f.chips());
            }
            "settings:open" => self.dialog().show(with.first().and_then(Value::as_str)),
            "settings:set" => self.set(with.first().unwrap_or(&Value::Null))?,
            "local:install" => aside(move || of(&a.hearing).install()),
            "local:pause" => of(&self.hearing).pause(),
            "local:remove" => {
                voice.stop();
                aside(move || {
                    of(&a.speaking).remove();
                    of(&a.hearing).remove();
                });
            }
            "voice:sample" => voice.sample(),
            "voice:inputs" => said = self.sound().ask("inputs", json!({})).unwrap_or_default(),
            "claude:connect" => aside(move || a.brain().connect()),
            "claude:cancel" => self.brain().cancel(),
            "claude:quicker" => {
                if let Some(q) = self.brain().quickest() {
                    self.set(&json!({ "claude": { "model": q.id, "effort": Effort::Low } }))?;
                    self.live.say(Role::Agent, &format!("Done, from now on it is {} with low effort.", q.name), None, Vec::new());
                }
            }
            "claude:disconnect" => {
                engine.stop("Stopped");
                aside(move || a.brain().disconnect());
            }
            "update:check" => aside(move || of(&a.updater).check(true)),
            "update:install" => aside(move || of(&a.updater).install()),
            "permissions:list" => said = json!(pc::permissions()),
            "permissions:request" => {
                said = pc::allow(text(0))?.unwrap_or_else(|| json!(pc::permissions()));
            }
            "displays:list" => said = desktop::now().0.iter().enumerate().map(|(i, d)| json!({ "id": d.id, "label": d.label(i + 1), "primary": d.primary })).collect(),
            "memory:list" => said = self.memory.said(),
            "memory:forget" => {
                let ask = with.first().and_then(Value::as_str);
                self.memory.with(&mut |r| match ask {
                    Some(ask) => Routines::drop(r, ask),
                    None => r.clear(),
                });
                said = self.memory.said();
            }
            "timers:list" => said = json!(of(&self.desk).said()),
            "timers:remove" => {
                of(&self.desk).forget(text(0));
                said = json!(of(&self.desk).said());
            }
            "history:clear" => self.journal.clear(),
            "history:open" => {
                std::fs::create_dir_all(&self.journal.dir).map_err(|e| e.to_string())?;
                pc::open(&self.journal.dir.to_string_lossy())?;
            }
            w if side == Side::Panel && w.starts_with("panel:") => {}
            _ => return Err(format!("Not allowed: {what}")),
        }
        Ok(said)
    }

    /// They are a file of plain words, and every computer has something to change it with.
    pub fn settings_by_file(&self) {
        let file = self.o.dir.join("settings.json");
        let opened = keep::save(&file, &self.settings.get()).map_err(|e| e.to_string()).and_then(|()| pc::write_in(&file));
        if opened.is_err() {
            return self.note(&format!("The settings are in this file: {}", file.display()), None);
        }
        self.note("The settings are open as a file. What you change there counts as soon as you save it.", None);
        let me = self.me.clone();
        aside(move || {
            let time = || std::fs::metadata(&file).and_then(|m| m.modified()).ok();
            let mut last = time();
            for _ in 0..1800 {
                std::thread::sleep(Duration::from_secs(1));
                let (now, Some(a)) = (time(), me.upgrade()) else { return };
                if now == last {
                    continue;
                }
                let new = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
                if new.as_ref() != Some(&json!(a.settings.get())) {
                    match new.ok_or_else(|| "It is not complete.".to_owned()).and_then(|v| a.set(&v)) {
                        Ok(()) => a.note("The settings were changed.", None),
                        Err(e) => a.note(&format!("The settings file cannot be used like that. {e}"), None),
                    }
                }
                last = time();
            }
        });
    }

    /// For the check of itself: whether files that are given can be read here.
    pub fn reads(&self, name: &str, data: &[u8]) -> Result<(), String> {
        read_apart(name, &crate::wire::base64(data)).map(drop)
    }

    /// On Windows it asks once more itself, and also about the settings. Elsewhere that was done before.
    fn uninstall(&self, all: bool) {
        let Some(home) = &self.home else { return };
        if let Err(e) = home.remove(all, &Data { settings: self.o.dir.clone(), heavy: self.o.heavy.clone() }) {
            self.note(&format!("Glyphs could not be uninstalled. {e}"), None);
        }
    }

    // ---- Files ---------------------------------------------------------------------------------------------------------

    fn take_files(&self) -> Vec<Given> {
        let files = self.files.lock().unwrap().take();
        self.live.change(|s| s.files.clear());
        files
    }

    fn take_in(&self, name: &str, kind: &str, data: &str) {
        {
            let i = self.intake.lock().unwrap();
            if i.given.len() + i.problems.len() >= keep::FILES {
                return;
            }
        }
        let read = match kind {
            "here" => read_apart(name, data),
            "big" => Err(given::too_big(name)),
            _ => Err(given::not_opened(name)),
        };
        let mut i = self.intake.lock().unwrap();
        match read {
            Ok(g) => i.given.push(g),
            Err(why) => i.problems.push(why),
        }
    }

    fn taken_in(&self, many: bool) {
        let i = std::mem::take(&mut *self.intake.lock().unwrap());
        let more = {
            let mut f = self.files.lock().unwrap();
            let more = f.add(i.given);
            self.live.change(|s| s.files = f.chips());
            more
        };
        let told: Vec<&str> = [if many { keep::TOO_MANY } else { "" }].into_iter().chain(i.problems.iter().map(|p| first(p, 300))).chain([more]).filter(|t| !t.is_empty()).take(4).collect();
        if !told.is_empty() {
            self.note(&told.join("\n"), None);
        }
    }

    // ---- The end -------------------------------------------------------------------------------------------------------

    pub fn end(&self) {
        if let Some(s) = self.setup.lock().unwrap().take() {
            s.end();
        }
        of(&self.updater).stop();
        of(&self.desk).stop();
        self.engine().stop("Stopped");
        self.pane.hide();
        self.hands().end();
        self.eyes().end();
        of(&self.drawings).end();
        self.dialog().close();
        self.sound().end();
        of(&self.speaking).stop();
        of(&self.hearing).stop();
        self.brain().cancel();
        self.brain().stop();
    }
}

/// A file can come from anywhere. So a program that may change nothing on this computer looks into it, and is gone then.
fn read_apart(name: &str, data: &str) -> Result<Given, String> {
    use std::io::{Read, Write};
    let sorry = |_| given::not_opened(name);
    let mut c = Command::new(std::env::current_exe().map_err(sorry)?);
    c.arg("read").stdin(Stdio::piped()).stdout(Stdio::piped());
    quiet(&mut c);
    let mut child = c.spawn().map_err(sorry)?;
    let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
    let child = Arc::new(Mutex::new(child));
    let late = child.clone();
    let _late = after(READ_MS, move || drop(late.lock().unwrap().kill()));
    if let Some(mut i) = stdin {
        let _ = i.write_all(format!("{}\n{data}\n", re!(r"[\r\n]").put_all(name, " ")).as_bytes());
    }
    let mut said = String::new();
    if let Some(mut o) = stdout {
        o.read_to_string(&mut said).map_err(sorry)?;
    }
    let _ = child.lock().unwrap().wait();
    let mut v: Value = serde_json::from_str(&said).map_err(|_| given::not_opened(name))?;
    match v["error"].as_str() {
        Some(why) => Err(why.into()),
        None => serde_json::from_value(v["given"].take()).map_err(|_| given::not_opened(name)),
    }
}

// ---- What each part needs from the others ----------------------------------------------------------------------------------

/// The app as others hold it.
macro_rules! arc {
    ($me:ident) => {
        $me.me.upgrade().expect("it is there until the end")
    };
}

impl pane::Around for App {
    fn call(&self, what: &str, with: &[Value]) {
        if let Err(e) = arc!(self).ask(Side::Panel, what, with) {
            eprintln!("panel: {e}");
        }
    }
    fn moved(&self, boxes: &[Rect], front: bool) {
        self.hands().zones(boxes.to_vec(), front);
    }
    fn shown(&self, on: bool) {
        if !on {
            let a = arc!(self);
            aside(move || a.eyes().glance(false));
        } else {
            of(&self.updater).look();
            // Windows says nothing when it stops blurring to save the battery.
            let a = arc!(self);
            aside(move || a.looks_changed());
        }
        self.arrived.store(true, Ordering::SeqCst);
        *self.used.lock().unwrap() = Instant::now();
        self.voice().attend();
    }
    fn glass(&self, on: bool) {
        self.live.change(|s| s.glass = on);
    }
    fn reader(&self) {
        super::plain::open(&arc!(self));
    }
}

impl dialog::Around for App {
    fn call(&self, what: &str, with: &[Value]) -> Result<Value, String> {
        arc!(self).ask(Side::Settings, what, with)
    }
    fn facts(&self) -> [Value; 3] {
        [self.look(), json!(self.settings.get()), self.live.see(for_settings)]
    }
    fn let_forward(&self, pid: u32) {
        shell::let_forward(pid);
    }
    fn unseen(&self, why: &str) {
        eprintln!("settings: {why}");
        self.settings_by_file();
    }
}

impl drawings::Around for App {
    fn looks(&self) -> Looks {
        let p = self.settings.get();
        Looks { still: self.is_still(&p), seen: p.privacy.visible_in_recordings, ink: if p.cursor_ink.is_empty() { p.ink } else { p.cursor_ink } }
    }
    fn desktop(&self) -> Desktop {
        desktop::now()
    }
}

impl eyes::Around for App {
    fn prefs(&self) -> Prefs {
        self.settings.get()
    }
    fn desktop(&self) -> Desktop {
        desktop::now()
    }
    fn cursor(&self) -> Point {
        desktop::cursor()
    }
    fn windows(&self) -> Vec<Window> {
        App::windows(self)
    }
    fn watching(&self, screen: Option<String>) {
        self.live.change(|s| s.watching = live::Watching { active: screen.is_some(), screen: screen.unwrap_or_default() });
    }
    fn covered(&self, p: Point) -> bool {
        is_ours(desktop::at(p))
    }
    #[cfg(target_os = "linux")]
    fn tells(&self) -> bool {
        crate::linux::x::wayland()
    }
    /// A Mac is asked about a program, and not about a window.
    #[cfg(target_os = "macos")]
    fn tells(&self) -> bool {
        true
    }
    #[cfg(target_os = "linux")]
    fn source(&self, ask: bool) -> Result<Value, String> {
        if crate::linux::x::wayland() { self.hands().look(ask) } else { Ok(Value::Null) }
    }
    #[cfg(target_os = "linux")]
    fn closed(&self) {
        self.hands().blind();
    }
    #[cfg(target_os = "linux")]
    fn veils(&self, b: Rect) -> bool {
        let on = |r: &Rect| r.x < b.x + b.width && r.y < b.y + b.height && r.x + r.width > b.x && r.y + r.height > b.y;
        crate::linux::x::wayland() && !self.settings.get().privacy.visible_in_recordings && self.pane.rects().iter().any(on)
    }
    #[cfg(target_os = "linux")]
    fn lift(&self) -> Box<dyn FnOnce() + Send> {
        self.pane.lift()
    }
}

impl hands::Around for App {
    fn prefs(&self) -> Prefs {
        self.settings.get()
    }
    fn glide(&self, to: Point, ms: f64, label: &str) {
        of(&self.drawings).send(Over::Cursor { x: to.x, y: to.y, ms, label: label.into() });
    }
    fn press(&self, at: Point, count: u32, button: Button) {
        of(&self.drawings).send(Over::Press { x: at.x, y: at.y, count, button });
    }
    fn step_aside(&self, points: &[Point]) -> Box<dyn FnOnce() + Send> {
        self.pane.step_aside(points, &desktop::now())
    }
    #[cfg(target_os = "linux")]
    fn past(&self, at: Point) -> Option<Point> {
        use crate::linux::x::{gnome, wayland};
        if wayland() && gnome() { self.pane.beside(at, &desktop::now()) } else { None }
    }
    fn let_go(&self) {
        self.pane.let_go();
    }
    fn yields(&self, on: bool) {
        if self.engine().running() {
            of(&self.drawings).send(Over::Mode { mode: if on { "yielding" } else { "working" } });
            if on {
                self.live.phase(Phase::Yielding, "Giving you the mouse");
            }
        }
    }
    fn takeover(&self) {
        self.engine().user_took_over();
    }
    fn panic(&self) {
        self.engine().stop("Stopped with Esc Esc.");
    }
    fn crashed(&self) {
        if self.engine().running() {
            self.engine().stop("Input control stopped.");
        }
    }
    #[cfg(target_os = "linux")]
    fn over(&self) -> String {
        use crate::linux::access;
        let now = access::over();
        // Where nothing is asked, nobody should lose the window they are in.
        if !now.is_empty() || !access::will_ask() {
            return now;
        }
        self.pane.show(true);
        (0..16).find_map(|_| {
            std::thread::sleep(Duration::from_millis(50));
            Some(access::over()).filter(|o| !o.is_empty())
        }).unwrap_or_default()
    }
}

impl opener::Around for App {
    fn windows(&self) -> Vec<Window> {
        App::windows(self).into_iter().filter(|w| !is_ours(w.pid)).collect()
    }
    fn focus(&self, id: &str) -> bool {
        self.hands().focus(id)
    }
    fn installed(&self) -> Vec<opener::App> {
        pc::installed()
    }
    fn start(&self, a: &opener::App) -> Result<(), String> {
        self.open(&a.id, || pc::start(a))
    }
    fn open_url(&self, url: &str) -> Result<(), String> {
        self.open(url, || pc::open(url))
    }
    fn open_folder(&self, which: &str) -> Result<(), String> {
        self.open(which, || pc::open_folder(which))
    }
    fn browser(&self, name: &str) -> Option<PathBuf> {
        pc::browser(name)
    }
    fn start_browser(&self, exe: PathBuf, url: &str) -> Result<(), String> {
        self.open(url, || pc::start_browser(&exe, url))
    }
}

impl App {
    /// GitHub's Windows machines run everything as administrator, and there a window of an administrator is no reason to keep out.
    fn windows(&self) -> Vec<Window> {
        let mut all = self.hands().windows();
        if self.o.proof.is_some() {
            all.iter_mut().for_each(|w| w.protected = false);
        }
        all
    }
    /// In a test it is only written down.
    fn open(&self, what: &str, really: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        match &self.o.proof {
            Some(p) => {
                p.opened(what);
                Ok(())
            }
            None => really(),
        }
    }
}

impl updater::Around for App {
    fn on_state(&self, s: live::Update) {
        self.live.change(|l| l.update = s);
    }
    fn auto(&self) -> bool {
        self.settings.get().auto_update
    }
    fn free(&self) -> bool {
        self.is_free()
    }
    /// A conversation is lost when it closes, so that one gets some time. A panel that is always there is no obstacle, as
    /// long as nothing is on it and nobody is at the computer.
    fn calm(&self) -> bool {
        if !self.is_free() || !self.arrived.load(Ordering::SeqCst) || self.dialog().is_open() || of(&self.desk).soon() {
            return false;
        }
        let empty = self.live.see(|s| s.messages.is_empty() && s.files.is_empty());
        if self.pane.visible() {
            return empty && !self.drafted.load(Ordering::SeqCst) && shell::idle() > Duration::from_secs(180);
        }
        self.used.lock().unwrap().elapsed() > Duration::from_secs(if empty { 30 } else { 600 })
    }
    fn visible(&self) -> bool {
        self.pane.visible()
    }
    fn run(&self, file: &Path, shown: bool, log: &Path) -> Result<(), String> {
        self.home.as_ref().ok_or("It is not installed.")?.replace(file, shown, log)
    }
}

impl desk::Around for App {
    fn busy(&self) -> bool {
        !self.is_free() || shell::locked()
    }
    /// It comes up without taking the keyboard away from what the user is doing.
    fn tell(&self, text: &str, rings: usize) {
        self.pane.show(false);
        self.live.say(Role::Agent, text, Some(Fix::Hush), Vec::new());
        self.journal.write(&Entry { kind: "answer", text, ..Entry::default() }, &self.settings.get());
        self.voice().announce(text.into(), rings);
    }
    fn run(&self, task: &str) {
        self.pane.show(false);
        self.note(&format!("It is time for this: {task}"), None);
        self.voice().announce(String::new(), 1);
        self.engine().begin(task);
    }
}

impl voice::Around for App {
    fn prefs(&self) -> Prefs {
        self.settings.get()
    }
    fn live(&self) -> &Live {
        &self.live
    }
    fn write(&self, wav: &[u8], language: &str, cut: &Cut) -> Result<String, super::server::Fault> {
        match &self.o.proof {
            Some(p) => Ok(p.write(wav)),
            None => of(&self.hearing).write(wav, language, cut),
        }
    }
    fn load(&self) {
        let a = arc!(self);
        aside(move || of(&a.hearing).wake());
    }
    fn wake(&self) {
        let a = arc!(self);
        a.get_ready();
        aside(move || {
            of(&a.hearing).wake();
            if a.natural() {
                let v = a.settings.get().voice;
                of(&a.speaking).wake(&v.who, v.rate);
            }
        });
    }
    fn fits(&self, text: &str) -> bool {
        self.natural() && of(&self.speaking).ready() && is_english(text)
    }
    fn say(&self, text: &str, cut: &Cut, on: &mut dyn FnMut(&[u8]) -> bool) -> Result<(), super::server::Fault> {
        let v = self.settings.get().voice;
        of(&self.speaking).say(text, &v.who, v.rate, cut, on)
    }
    fn sound(&self, t: &str, mut with: Value) -> Result<Value, String> {
        // Before there was a part in Rust, the microphone was chosen by a number that means nothing to anybody else.
        if cfg!(windows) && with["deviceId"].as_str().is_some_and(|id| !id.starts_with('{')) {
            with["deviceId"] = json!("");
        }
        App::sound(self).ask(t, with)
    }
    fn allowed(&self) -> bool {
        self.o.sound.is_some() || pc::may_listen()
    }
    fn hold(&self, on: bool) {
        self.engine().hold(on);
    }
    fn expect(&self, on: bool) {
        let a = arc!(self);
        aside(move || a.eyes().glance(on && a.can_think()));
    }
    fn hidden(&self) -> bool {
        self.arrived.load(Ordering::SeqCst) && !self.pane.visible() && self.setup.lock().unwrap().is_none()
    }
    fn called(&self) {
        self.pane.show(false);
    }
    fn intent(&self, i: Intent) -> bool {
        let (approval, phase, question) = self.live.see(|s| (s.approval.as_ref().map(|a| a.id.clone()), s.phase, s.question.is_some()));
        let e = self.engine();
        if let Some(id) = approval {
            match i {
                Intent::No | Intent::Stop => e.approve(&id, false),
                // A misheard "yes" must not send an email. Consequential actions need a click.
                Intent::Yes => self.note("Press Allow to confirm. Spoken approval is not accepted.", None),
                _ => {}
            }
            return i != Intent::Pause;
        }
        match i {
            // A normal answer.
            Intent::Yes | Intent::No if question => return false,
            Intent::Stop if e.running() => e.stop("Stopped"),
            Intent::Pause if e.running() => e.pause(),
            Intent::Resume | Intent::Yes if matches!(phase, Phase::Paused | Phase::User) => e.resume(),
            _ => return false,
        }
        true
    }
    fn message(&self, text: String) {
        self.engine().send(&text, self.take_files(), false);
    }
    fn notice(&self, text: &str, fix: Fix) {
        self.note(text, Some(fix));
    }
}

impl World for App {
    fn prefs(&self) -> Prefs {
        self.settings.get()
    }
    #[cfg(target_os = "linux")]
    fn reveal(&self) -> Box<dyn FnOnce() + Send> {
        let me = arc!(self);
        crate::linux::reveal::reveal(|| App::windows(self), move |id| me.hands().focus(id))
    }
    fn settled(&self) {
        if self.o.proof.is_none() {
            self.brain().settled();
        }
    }
    fn think(&self, turns: &[(u64, Turn)], taught: &[String], cut: &Cut, withdraw: &Cut, on_next: &mut dyn FnMut(&str), on_move: &mut dyn FnMut(&Move)) -> Result<Reply, Trouble> {
        match &self.o.proof {
            Some(p) => p.think(turns, taught, cut, withdraw, on_next, on_move),
            None => self.brain().next(turns, taught, cut, withdraw, on_next, on_move),
        }
    }
    fn rest(&self) {
        if self.o.proof.is_none() {
            let a = arc!(self);
            aside(move || {
                a.brain().rest();
                a.suggest();
            });
        }
    }
    fn trouble(&self, t: &Trouble) {
        self.journal.trouble(t);
    }

    fn watch(&self) -> Result<(), String> {
        self.eyes().start();
        Ok(())
    }
    fn unwatch(&self) {
        self.eyes().stop();
    }
    fn observe(&self, o: Looking, cut: &Cut) -> Result<Seen, Off> {
        let mut s = self.eyes().observe(o, cut)?;
        // A stand-in for Claude answers sooner than Claude could. So it gets the controls with the picture.
        if let Some(p) = &self.o.proof {
            if let Some(later) = s.later.take() {
                s.sight.elements = later.recv().unwrap_or_default();
            }
            p.saw(&s.sight);
        }
        Ok(s)
    }
    fn controls(&self, cut: &Cut) -> Result<Sight, Off> {
        self.eyes().controls(cut)
    }
    fn settle(&self, s: Settling, cut: &Cut) -> Result<bool, Off> {
        self.eyes().settle(s, cut)
    }
    fn drift(&self, at: Point) -> f64 {
        self.eyes().drift(at)
    }
    fn control_at(&self, at: Point) -> Option<Element> {
        self.eyes().control_at(at)
    }
    fn focused(&self) -> Option<Element> {
        self.eyes().focused()
    }
    fn front(&self) -> Option<Window> {
        self.eyes().front()
    }

    fn arm(&self) -> Result<(), String> {
        self.hands().arm()
    }
    fn disarm(&self) {
        self.hands().disarm();
    }
    fn sleep(&self) {
        self.hands().sleep();
    }
    fn perform(&self, op: &Op, label: &str, cut: &Cut) -> Result<(), NotDone> {
        self.hands().perform(op, label, cut)
    }
    fn focus_window(&self, id: &str) -> bool {
        self.hands().focus(id)
    }
    fn plan(&self, request: &str, here: Option<&str>) -> Option<Openings> {
        of(&self.opener).plan(request, here)
    }
    fn open(&self, name: &str) -> Opened {
        of(&self.opener).open(name)
    }
    fn system(&self, what: &System) -> Result<(String, Option<System>), String> {
        pc::system(what)
    }

    fn teach(&self, l: &Lesson) {
        let all = learn(&self.settings.get().lessons, l);
        if let Err(e) = arc!(self).set(&json!({ "lessons": all })) {
            self.note(&e, None);
        }
    }
    fn routines(&self, f: &mut dyn FnMut(&mut Routines)) {
        self.memory.with(f);
    }
    fn timer(&self, text: &str) -> Option<Answer> {
        of(&self.desk).hear(text)
    }
    fn no_timer(&self, id: &str) {
        of(&self.desk).forget(id);
    }

    fn over(&self, e: Over) {
        of(&self.drawings).send(e);
    }
    fn say(&self, text: &str, how: Aloud) {
        self.voice().say(text.into(), match how {
            Aloud::Answer => voice::Kind::Answer,
            Aloud::Narration => voice::Kind::Narration,
            Aloud::Prompt => voice::Kind::Prompt,
        });
    }
    fn hush(&self) {
        self.voice().hush();
    }
    fn write(&self, e: Entry) {
        self.journal.write(&e, &self.settings.get());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_can_only_make_the_calls_meant_for_them() {
        for (side, what, is) in [
            (Side::Panel, "agent:send", true),
            (Side::Panel, "settings:set", true),
            (Side::Panel, "local:remove", false),
            (Side::Panel, "claude:disconnect", false),
            (Side::Panel, "app:quit", false),
            (Side::Settings, "agent:approve", false),
            (Side::Settings, "claude:disconnect", true),
            (Side::Settings, "settings:open", false),
            (Side::Settings, "app:quit", true),
        ] {
            assert_eq!(may(side, what), is, "{side:?} {what}");
        }
    }

    #[test]
    fn the_settings_hear_times_in_words() {
        let mut s = State::default();
        s.claude.until = now() + 60_000;
        let v = for_settings(&s);
        assert!(v["claude"]["limited"].as_str().is_some_and(|t| t.contains(':')) && v["claude"].get("until").is_none());
        assert_eq!((&v["update"]["when"], v["update"].get("checked")), (&json!(""), None));
        assert_eq!(for_panel(&s)["claude"]["limit"], v["claude"]["limited"]);
    }
}
