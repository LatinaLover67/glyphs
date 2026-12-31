//! The installer's pages: what each one says, and what comes after it. What has to be done for that is noted in `todo`,
//! and the window does it.
//!
//! After installing it sets Glyphs up: the colour, the key to talk, and Claude. The app does what is asked here and tells
//! how it is going, see app/setup.rs.
use super::{
    job::{Job, tidy},
    parcel::Trouble,
    view::{DESK, EXTRA, FRESH, Hit, KEYS, Middle, On, Page, START, Stage, View, named},
};
use crate::{page::{INKS, can_talk, keys_shown}, paint::Rgba};
use std::sync::atomic::Ordering::SeqCst;

const FITTING: &str = if cfg!(target_os = "macos") { "That one is needed for other things. Right Option, right Ctrl, F1 to F24, Insert, Pause and Scroll Lock can be used." } else { "That one is needed for other things. Right Ctrl, F1 to F24, Insert, Pause and Scroll Lock can be used." };
pub const WAITS: &str = if cfg!(target_os = "macos") { "It waits in the menu bar." } else { "It waits beside the clock." };

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Work {
    Install,
    Repair,
    Remove,
}
#[derive(Clone, PartialEq, Debug)]
pub enum Todo {
    Work(Work),
    /// Starts the Glyphs that was just installed, which then calls back.
    Call,
    Say(String),
    /// Starts Glyphs, when it is not on the line.
    Start,
    Browse,
    Web,
    /// Comes back to the front.
    Raise,
    Shrink,
    End,
}

#[derive(Default)]
struct Part {
    status: String,
    done: f64,
    total: f64,
    error: String,
}
impl Part {
    fn much(&self) -> f64 {
        if self.total > 0.0 { self.done / self.total } else { 0.0 }
    }
}

/// Something that the system has to allow.
#[derive(Default)]
struct Ask {
    id: String,
    title: String,
    why: String,
    /// What the button says. Empty: there is nothing to press.
    button: String,
    /// Allowed, or put off by the user.
    settled: bool,
}

pub struct Flow {
    pub view: View,
    pub job: Job,
    pub todo: Vec<Todo>,
    /// The version in this file, and how large it is unpacked.
    version: String,
    size: u64,
    /// The version that is installed.
    present: Option<String>,
    windows: &'static str,
    /// It only removes.
    removing: bool,
    /// What is being done, or was done last.
    work: Work,
    working: bool,
    came: Option<(Result<Option<usize>, Trouble>, f64)>,
    /// There is a Glyphs that can be asked.
    pub line: bool,
    known: bool,
    repaired: bool,
    /// It was started, and has not said yet how things stand.
    catching: bool,
    ink: String,
    ink_chosen: bool,
    key_chosen: bool,
    wants_voice: bool,
    claude: Part,
    plan: String,
    voice: Part,
    asks: Vec<Ask>,
    /// Nothing is installed here, only set up.
    first: bool,
    /// When to go on by itself.
    after: f64,
    now: f64,
}

pub struct About {
    pub version: String,
    pub size: u64,
    pub present: Option<String>,
    pub removing: bool,
    /// It is installed already, and this is its first start.
    pub first: bool,
    pub windows: &'static str,
}

fn mb(bytes: f64) -> String {
    format!("{:.0}", bytes / 1e6)
}
fn numbers(v: &str) -> Option<Vec<u64>> {
    v.split('.').map(|p| p.parse().ok()).collect()
}
fn newer(a: &str, b: &str) -> bool {
    numbers(a).is_some_and(|a| numbers(b).is_none_or(|b| a > b))
}

impl Flow {
    pub fn new(mut view: View, job: Job, a: About) -> Self {
        let ink = job.setting("ink").filter(|i| Rgba::parse(i).is_some()).unwrap_or("#8b3dff".into());
        view.ink(Rgba::parse(&ink).expect("looked at above"));
        let mut me = Self {
            view,
            job,
            todo: Vec::new(),
            version: a.version,
            size: a.size,
            present: a.present,
            windows: a.windows,
            removing: a.removing,
            work: Work::Install,
            working: false,
            came: None,
            line: false,
            known: false,
            repaired: false,
            catching: false,
            ink,
            ink_chosen: false,
            key_chosen: false,
            wants_voice: false,
            claude: Part::default(),
            plan: String::new(),
            voice: Part::default(),
            asks: Vec::new(),
            first: a.first,
            after: f64::MAX,
            now: 0.0,
        };
        me.line = a.first;
        if me.removing { me.removal() } else { me.welcome() }
        me
    }

    /// This file has the version that is installed.
    pub fn is_same(&self) -> bool {
        self.present.as_ref() == Some(&self.version)
    }
    fn welcome(&mut self) {
        let now = &self.version;
        let page = Page { name: "welcome", policy: true, ..Page::default() };
        let settings = "Your settings stay as they are.";
        if self.first {
            return self.view.show(Page {
                title: "Glyphs".into(),
                words: "It sees your screen and does things for you, with your own mouse and keyboard.".into(),
                yes: "Set up",
                foot: format!("Version {now}"),
                ..page
            });
        }
        self.view.show(match &self.present {
            None => Page {
                title: "Glyphs".into(),
                words: format!(
                    "It sees your screen and does things for you, with your own mouse and keyboard.\nYou're on {}.{}",
                    self.windows,
                    if self.job.startup && !self.job.known() { " Glyphs starts with it, see Options." } else { "" }
                ),
                yes: "Install",
                no: "Options",
                foot: format!("Version {now}, {} MB", self.size >> 20),
                ..page
            },
            Some(old) if newer(now, old) => Page {
                title: "Update Glyphs".into(),
                words: format!("This brings you from version {old} to {now}. {settings}"),
                yes: "Update",
                no: "Uninstall",
                foot: "Updating also repairs broken files.".into(),
                ..page
            },
            Some(old) => Page {
                title: "Glyphs is installed".into(),
                words: if old == now {
                    format!("Repair checks every file and replaces the broken ones. {settings}")
                } else {
                    format!("You have version {old}, this installer has {now}. Repair goes back to {now}. {settings}")
                },
                yes: "Repair",
                no: "Uninstall",
                foot: format!("Version {old}"),
                ..page
            },
        });
    }

    fn policy(&mut self) {
        self.view.show(Page { name: "privacy", on: On::Read, stage: None, back: true, ..Page::default() });
    }

    // ---- Options -------------------------------------------------------------------------------------------------------

    fn options(&mut self) {
        let (v, j) = (&mut self.view, &self.job);
        v.place.text = j.folder.to_string_lossy().into_owned();
        v.place.place(usize::MAX, false);
        v.place_words = String::new();
        (v.turns[DESK], v.turns[START], v.turns[FRESH]) = (j.desktop, j.startup, j.updates);
        v.starts = !j.known();
        v.show(Page { name: "options", on: On::Choose, stage: None, back: true, ..Page::default() });
    }
    /// Says where it would go, whenever something else was typed.
    pub fn typed(&mut self) {
        let typed = self.view.place.text.trim();
        self.view.place_words = match tidy(typed) {
            Ok(f) if f.to_string_lossy() == typed => String::new(),
            Ok(f) => format!("It goes into {}", f.display()),
            Err(Trouble::Said(e)) => e,
            Err(_) => String::new(),
        };
        self.view.stir();
    }
    pub fn chose(&mut self, folder: &str) {
        let folder = tidy(folder).map_or(folder.into(), |f| f.to_string_lossy().into_owned());
        self.view.place.all();
        self.view.place.insert(&folder);
        self.typed();
    }
    fn chosen(&mut self) {
        match tidy(&self.view.place.text) {
            Ok(f) => self.job.folder = f,
            Err(_) => {
                self.typed();
                self.view.shake(Hit::Where);
                self.view.focus = Some(Hit::Where);
                return;
            }
        }
        let t = self.view.turns;
        (self.job.desktop, self.job.startup, self.job.updates) = (t[DESK], t[START], t[FRESH]);
        self.welcome();
    }

    // ---- Doing it ---------------------------------------------------------------------------------------------------------

    fn removal(&mut self) {
        self.view.show(Page {
            name: "removal",
            title: "Uninstall Glyphs?".into(),
            words: "It is closed and taken off this computer.".into(),
            middle: Middle::Extra,
            yes: "Uninstall",
            no: "Keep it",
            // Opened from the installer, there is a page to go back to.
            back: !self.removing,
            ..Page::default()
        });
    }

    fn work(&mut self, w: Work) {
        let title = match w {
            Work::Repair => "Repairing",
            Work::Remove => "Uninstalling",
            Work::Install if self.present.is_none() => "Installing",
            Work::Install => "Updating",
        };
        match w {
            Work::Install => self.known = self.job.known(),
            Work::Repair => (self.known, self.repaired) = (true, true),
            Work::Remove => self.job.everything = self.view.turns[EXTRA],
        }
        (self.work, self.working, self.came) = (w, true, None);
        self.job.going = Default::default();
        (self.view.bar, self.view.wanted, self.view.total) = (0.0, 0.0, 0.0);
        self.view.load_words.clear();
        self.view.show(Page { name: "work", title: title.into(), words: "One moment".into(), middle: Middle::Load, busy: true, ..Page::default() });
        self.todo.push(Todo::Work(w));
    }
    /// What came of it. With how many files were broken, if it looked.
    pub fn worked(&mut self, came: Result<Option<usize>, Trouble>) {
        self.came = Some((came, self.now));
        self.view.stir();
    }
    fn after_work(&mut self, came: Result<Option<usize>, Trouble>) {
        self.working = false;
        match came {
            Err(Trouble::Stopped) => self.todo.push(Todo::End),
            Err(Trouble::Said(why)) => self.view.show(Page {
                name: "failed",
                title: "That did not work".into(),
                words: why,
                yes: "Try again",
                no: if self.removing || self.present.is_some() { "" } else { "Options" },
                ..Page::default()
            }),
            Ok(broken) => {
                self.job.broken = broken;
                self.view.pop();
                if self.work == Work::Remove { self.gone() } else { self.call() }
            }
        }
    }
    fn gone(&mut self) {
        self.view.show(Page {
            name: "gone",
            title: "Glyphs is gone".into(),
            words: if self.job.everything { "Nothing of it is left on this computer." } else { "Your settings are still here, in case you come back." }.into(),
            yes: "Close",
            ..Page::default()
        });
    }

    // ---- Setting it up --------------------------------------------------------------------------------------------------------

    fn call(&mut self) {
        self.todo.push(Todo::Call);
        self.line = true;
        // Somebody who repairs it wants to see how it went, and not to set it up once more.
        if self.repaired {
            self.done();
        } else if self.known {
            self.catching = true;
            self.view.say("Starting Glyphs");
        } else {
            self.tint();
        }
    }
    /// There is nothing to set up: a copy for tests leaves the real one alone.
    pub fn no_line(&mut self) {
        (self.line, self.catching) = (false, false);
        self.done();
    }
    fn tell(&mut self, what: impl Into<String>) {
        if self.line {
            self.todo.push(Todo::Say(what.into()));
        }
    }
    /// Glyphs has gone, or never came.
    pub fn lost(&mut self) {
        self.line = false;
        if self.view.page().step.is_some() || self.catching {
            self.catching = false;
            self.view.show(Page {
                name: "lost",
                title: "Glyphs is installed".into(),
                words: "It closed before everything was set up. You find the rest in its settings.".into(),
                yes: "Open Glyphs",
                no: "Close",
                ..Page::default()
            });
        }
    }

    pub fn heard(&mut self, line: &str) {
        let p: Vec<&str> = line.split('\t').collect();
        let word = |i: usize| p.get(i).copied().unwrap_or_default().to_owned();
        let number = |i: usize| p.get(i).and_then(|n| n.parse().ok()).unwrap_or(0.0);
        let name = self.view.page().name;
        match p[0] {
            "look" => {
                if !self.ink_chosen && Rgba::parse(&word(1)).is_some() {
                    self.colour(&word(1));
                }
                if !self.key_chosen && !word(2).is_empty() {
                    self.view.put_key(&word(2), false);
                }
            }
            "voice" => {
                self.voice = Part { status: word(1), done: number(2), total: number(3), error: word(4) };
                match name {
                    "key" => self.hold_to_talk(),
                    "allow" => {}
                    "done" => self.done(),
                    _ => {}
                }
            }
            "allow" => {
                let settled = word(5) == "granted";
                let new = Ask { id: word(1), title: word(2), why: word(3), button: word(4), settled };
                match self.asks.iter_mut().find(|a| a.id == new.id) {
                    // What was put off stays so.
                    Some(a) => *a = Ask { settled: settled || a.settled, ..new },
                    None if !settled && !new.button.is_empty() => self.asks.push(new),
                    None => {}
                }
                self.view.steps = if self.asks.is_empty() { 3 } else { 4 };
                if name == "allow" {
                    self.permit();
                }
            }
            "claude" => {
                let new = Part { status: word(1), done: number(2), total: number(3), error: word(5) };
                let before = std::mem::replace(&mut self.claude, new);
                self.plan = word(4);
                // The user was in the browser until now.
                if before.status == "signing-in" && self.claude.status != before.status {
                    self.todo.push(Todo::Raise);
                }
                if name.starts_with("claude") && name != "claude-ok" {
                    self.brain();
                } else if self.catching && !["", "checking"].contains(&self.claude.status.as_str()) {
                    self.catching = false;
                    if ["ready", "unsupported"].contains(&self.claude.status.as_str()) { self.done() } else { self.brain() }
                }
            }
            _ => {}
        }
    }

    fn colour(&mut self, hex: &str) {
        self.ink = hex.to_lowercase();
        self.view.ink(Rgba::parse(hex).expect("one of ours, or looked at"));
    }
    /// 1: the colour.
    fn tint(&mut self) {
        self.view.show(Page {
            name: "colour",
            step: Some(0),
            busy: true,
            stage: Some(Stage::Show),
            title: "Choose your colour".into(),
            words: "For its cursor and its light.".into(),
            middle: Middle::Inks,
            yes: "Next",
            ..Page::default()
        });
    }

    /// 2: the key that is held to talk, and what writes down the words.
    fn hold_to_talk(&mut self) {
        if self.voice.status == "unsupported" {
            return self.brain();
        }
        let here = ["ready", "downloading"].contains(&self.voice.status.as_str());
        let size = if self.voice.total > 0.0 { format!(", {} MB", mb(self.voice.total)) } else { String::new() };
        self.view.show(Page {
            name: "key",
            step: Some(1),
            back: true,
            stage: Some(Stage::Cap),
            title: "Hold a key to talk".into(),
            words: "Press the one you want. You hold it down in any app while you speak.".into(),
            middle: Middle::Keys,
            yes: "Next",
            no: if here { "" } else { "Without voice" },
            foot: if here { String::new() } else { format!("Next also downloads the voice{size}, to this computer.") },
            ..Page::default()
        });
    }
    fn hold(&mut self, code: &str) {
        self.key_chosen = true;
        self.view.put_key(code, true);
    }
    /// A key was pressed on that page, by its name in the settings.
    pub fn pressed(&mut self, code: &str) {
        if can_talk(code) {
            self.hold(code);
        } else {
            self.view.shake(Hit::Key(0));
            self.view.say(FITTING);
        }
    }

    /// What the system wants to be asked for, one after the other. Most systems want nothing.
    fn permit(&mut self) {
        let Some(a) = self.asks.iter().find(|a| !a.settled) else { return self.brain() };
        // Only the system itself knows such buttons.
        let yes = match a.button.as_str() {
            "Add extension" => "Add extension",
            "Open settings" => "Open settings",
            _ => "Allow",
        };
        self.view.show(Page {
            name: "allow",
            step: Some(2),
            back: true,
            title: a.title.clone(),
            words: a.why.clone(),
            yes: if a.button.is_empty() { "Next" } else { yes },
            no: if a.button.is_empty() { "" } else { "Later" },
            foot: "You can change this in its settings.".into(),
            ..Page::default()
        });
    }

    /// The last one: Claude, which does the thinking. The user signs in in the browser, on the page from Anthropic.
    fn brain(&mut self) {
        let p = Page { step: Some(self.view.steps - 1), busy: true, ..Page::default() };
        let c = &self.claude;
        let page = match c.status.as_str() {
            "unsupported" => return self.done(),
            "ready" => {
                let mut plan = self.plan.chars();
                let plan = plan.next().map(|f| f.to_uppercase().chain(plan).collect::<String>());
                self.after = self.now + 1.9;
                Page {
                    name: "claude-ok",
                    stage: Some(Stage::Seal),
                    title: "Claude is connected".into(),
                    words: plan.map_or(String::new(), |p| format!("With your {p} plan.")),
                    busy: false,
                    ..p
                }
            }
            "installing" => {
                if self.view.page().name != "claude-get" {
                    self.view.bar = 0.0;
                }
                (self.view.wanted, self.view.total) = (c.much(), c.total);
                self.view.load_words.clear();
                Page {
                    name: "claude-get",
                    title: "Getting Claude".into(),
                    words: if c.done >= c.total { "Unpacking it." } else { "Straight from Anthropic, and only once." }.into(),
                    middle: Middle::Load,
                    no: "Cancel",
                    ..p
                }
            }
            "signing-in" => Page {
                name: "claude-sign",
                title: "Sign in with your browser".into(),
                words: "Finish on the page from Anthropic that just opened. It goes on here by itself.".into(),
                no: "Cancel",
                ..p
            },
            "" | "checking" => Page { name: "claude-wait", back: true, title: "One moment".into(), words: "Looking whether Claude is here already.".into(), ..p },
            how => {
                let (absent, failed) = (how == "absent", !c.error.is_empty());
                Page {
                    name: "claude",
                    back: true,
                    busy: false,
                    title: if failed { "That did not work" } else { "Connect Claude" }.into(),
                    words: if failed {
                        c.error.clone()
                    } else {
                        "It does the thinking, with your own Claude plan. What you ask, files you give it and pictures of your screen during a task go to Anthropic.".into()
                    },
                    yes: if failed { "Try again" } else if absent { "Connect" } else { "Sign in" },
                    no: "Later",
                    foot: if absent { format!("Downloads Claude Code once, {} MB.", mb(c.total)) } else { String::new() },
                    ..p
                }
            }
        };
        self.view.show(page);
    }

    fn done(&mut self) {
        let first = self.view.page().name != "done";
        let thinks = self.claude.status == "ready" || !self.line;
        let misses = self.wants_voice && self.voice.status != "ready";
        let (coming, failed) = (misses && self.voice.error.is_empty(), misses && !self.voice.error.is_empty());
        if coming {
            if first {
                self.view.bar = 0.0;
            }
            (self.view.wanted, self.view.total) = (self.voice.much(), 0.0);
            self.view.load_words = "Voice is on its way, ".into();
        }
        let keys = keys_shown(&self.job.setting("shortcut").unwrap_or("CommandOrControl+Shift+Space".into())).replace(" + ", "+");
        let talk = if self.voice.status == "ready" || coming { format!("Hold {} and talk, or press\n{keys} to type.", named(self.view.key())) } else { format!("Press {keys} whenever you need it.") };
        let mut p = Page {
            name: "done",
            title: if !thinks {
                "Glyphs is ready"
            } else if self.known || self.present.is_some() {
                "Glyphs is up to date"
            } else if !self.line {
                "Glyphs is ready"
            } else {
                "Everything is set up"
            }
            .into(),
            words: if thinks { format!("{talk}\n{WAITS}") } else { format!("Connect Claude in its settings, and it can do things for you. {WAITS}") },
            middle: if coming { Middle::Load } else { Middle::None },
            yes: "Open Glyphs",
            no: "Close",
            foot: if coming { "It goes on when you close this." } else { "" }.into(),
            ..Page::default()
        };
        if self.repaired {
            let whole = self.job.broken == Some(0);
            p.title = if whole { "Nothing is broken" } else { "Glyphs is repaired" }.into();
            let what = match self.job.broken {
                Some(0) => "Every file is as it should be, and the shortcuts are new.".into(),
                Some(1) => "One file was broken. It is whole again.".into(),
                Some(n) => format!("{n} files were broken. They are whole again."),
                None => "Every file is new.".into(),
            };
            p.words = format!("{what} Your settings stayed as they are.");
        }
        if failed {
            (p.foot, p.no) = (self.voice.error.clone(), "Try again");
        } else if self.known && self.line {
            p.no = "Change setup";
        }
        self.view.show(p);
        if first {
            self.view.pop();
        }
    }

    // ---- What the user does -----------------------------------------------------------------------------------------------------

    pub fn hit(&mut self, h: Hit) {
        match h {
            Hit::Shut => return self.close(),
            Hit::Less => return self.todo.push(Todo::Shrink),
            _ if self.view.turning() => return,
            _ => {}
        }
        let name = self.view.page().name;
        match (h, name) {
            (Hit::Policy, _) => self.policy(),
            (Hit::Web, _) => self.todo.push(Todo::Web),
            (Hit::Browse, _) => self.todo.push(Todo::Browse),
            (Hit::Turn(n), _) => {
                self.view.turns[n] ^= true;
                self.view.stir();
            }
            (Hit::Ink(i), _) => {
                self.ink_chosen = true;
                self.colour(INKS[i].0);
                self.tell(format!("ink {}", self.ink));
                self.view.demo(0.6);
            }
            (Hit::Key(i), _) => self.hold(KEYS[i].0),
            (Hit::Yes | Hit::Back, "options") => self.chosen(),
            (Hit::Yes | Hit::Back, "privacy") | (Hit::Back, "removal") => self.welcome(),
            (Hit::Yes, "welcome") if self.first => self.tint(),
            (Hit::Yes, "welcome") => {
                let fresh = self.present.as_ref().is_none_or(|p| newer(&self.version, p));
                self.work(if fresh { Work::Install } else { Work::Repair });
            }
            (Hit::No, "welcome") => if self.present.is_none() { self.options() } else { self.removal() },
            (Hit::Yes, "removal") => self.work(Work::Remove),
            (Hit::No, "removal") => if self.removing { self.close() } else { self.welcome() },
            (Hit::Yes, "failed") if self.work == Work::Remove => self.removal(),
            (Hit::Yes, "failed") => self.work(self.work),
            (Hit::No, "failed") => self.options(),
            (Hit::Yes, "colour") => self.hold_to_talk(),
            (Hit::Back, "key") => self.tint(),
            (Hit::Yes, "key") => {
                self.tell(format!("key {}", self.view.key()));
                self.wants_voice = true;
                if !["ready", "downloading"].contains(&self.voice.status.as_str()) {
                    self.tell("voice");
                }
                self.permit();
            }
            (Hit::No, "key") => {
                self.wants_voice = false;
                self.permit();
            }
            (Hit::Yes | Hit::No, "allow") => {
                if let Some(a) = self.asks.iter_mut().find(|a| !a.settled) {
                    if h == Hit::No || a.button.is_empty() {
                        a.settled = true;
                        self.permit();
                    } else {
                        let what = format!("allow {}", a.id);
                        self.tell(what);
                    }
                }
            }
            (Hit::Back, _) => self.hold_to_talk(),
            (Hit::Yes, "claude") => {
                self.claude.error.clear();
                self.tell("connect");
            }
            (Hit::No, "claude") => self.done(),
            (Hit::No, "claude-get" | "claude-sign") => self.tell("cancel"),
            (Hit::Yes, "done" | "lost") => {
                if self.line { self.tell("open") } else { self.todo.push(Todo::Start) }
                self.todo.push(Todo::End);
            }
            (Hit::No, "done") if self.wants_voice && self.voice.status != "ready" && !self.voice.error.is_empty() => {
                self.voice.error.clear();
                self.tell("voice");
                self.done();
            }
            (Hit::No, "done") if self.known && self.line => {
                self.repaired = false;
                self.tint();
            }
            _ => self.close(),
        }
    }
    /// A key by its number, and by its name in the settings. For systems on which nothing is installed here.
    #[cfg(unix)]
    pub fn key(&mut self, vk: u16, name: &str, shift: bool) {
        let read = self.view.page().on == On::Read;
        match vk {
            0x1b => self.escape(),
            0x09 => self.view.tab(shift),
            0x0d | 0x20 => {
                if let Some(h) = self.view.focused().or(self.view.main()) {
                    self.hit(h);
                }
            }
            0x28 if read => self.view.wheel(60.0),
            0x26 if read => self.view.wheel(-60.0),
            0x22 if read => self.view.wheel(260.0),
            0x21 if read => self.view.wheel(-260.0),
            0x25 | 0x26 => self.view.tab(true),
            0x27 | 0x28 => self.view.tab(false),
            0x10 | 0x5b | 0x5c => {}
            _ if self.view.page().name == "key" => self.pressed(name),
            _ => {}
        }
    }
    pub fn escape(&mut self) {
        // Not out of the middle of setting it up.
        if self.view.page().back {
            self.hit(Hit::Back);
        } else if self.view.page().step.is_none() {
            self.close();
        }
    }
    pub fn close(&mut self) {
        if !self.working {
            return self.todo.push(Todo::End);
        }
        // Unpacking can be broken off. Afterwards it only takes another second.
        if !self.job.going.settled.load(SeqCst) {
            self.job.going.cancelled.store(true, SeqCst);
            self.view.say("Stopping");
        }
    }

    /// The next picture. False when nothing moves anymore.
    pub fn frame(&mut self, now: f64) -> bool {
        self.now = now;
        let name = self.view.page().name;
        if self.working && name == "work" {
            let ((much, what), stopping) = (self.job.going.now(), self.job.going.cancelled.load(SeqCst));
            self.view.wanted = self.view.wanted.max(much);
            if !what.is_empty() && !stopping && !self.view.turning() {
                self.view.say(what);
            }
            // Long enough to see the end of it.
            if let Some((r, at)) = self.came.take() {
                if r.is_err() || self.view.bar >= 0.995 || now - at > 1.2 { self.after_work(r) } else { self.came = Some((r, at)) }
            }
        }
        if name == "claude-ok" && now >= self.after {
            self.after = f64::MAX;
            self.done();
        }
        self.view.frame(now) || self.working || self.after < f64::MAX
    }
}

/// Every page as a picture, over something that a window may lie on.
pub fn pictures(mut f: Flow, to: &std::path::Path) -> Result<(), String> {
    use crate::paint::{Layer, Rect};
    std::fs::create_dir_all(to).map_err(|e| e.to_string())?;
    super::view::quiet(true);
    let mut now = 1.0;
    let mut take = |f: &mut Flow, name: &str| {
        now += 1.0;
        f.view.frame(now);
        let (px, k) = (f.view.picture(), f.view.letters.k);
        let (w, h) = (px.width() as f32 / k, px.height() as f32 / k);
        let mut on = Layer::new(w, h, k);
        on.round_gradient(Rect::new(0.0, 0.0, w, h), 0.0, (0.0, 0.0), (w * 0.6, h), &[(0.0, Rgba::hex(0x7fa8d8)), (1.0, Rgba::hex(0xd9a7b0))]);
        on.put(px, 0.0, 0.0, 1.0);
        on.px.save_png(to.join(format!("{name}.png"))).map_err(|e| e.to_string())
    };
    let part = |status: &str, done: f64, total: f64, error: &str| Part { status: status.into(), done, total, error: error.into() };
    if f.removing {
        return take(&mut f, "remove");
    }
    for (name, v) in [("here", f.version.clone()), ("older", "0.1.0".into()), ("newer", "99.0.0".into())] {
        f.present = Some(v);
        f.welcome();
        take(&mut f, name)?;
    }
    f.removal();
    take(&mut f, "remove")?;
    f.repaired = true;
    for (name, n) in [("repaired", 3), ("nothing", 0)] {
        f.job.broken = Some(n);
        f.done();
        take(&mut f, name)?;
    }
    (f.repaired, f.present) = (false, None);
    f.welcome();
    take(&mut f, "welcome")?;
    f.options();
    f.view.starts = true;
    take(&mut f, "options")?;
    f.chose("D:\\Apps");
    f.view.focus = Some(Hit::Where);
    take(&mut f, "options-typed")?;
    f.policy();
    take(&mut f, "privacy")?;
    for (name, by) in [("privacy-further", 210.0), ("privacy-end", 1e5)] {
        f.view.wheel(by);
        take(&mut f, name)?;
    }
    f.view.show(Page { name: "work", title: "Installing".into(), words: "Unpacking".into(), middle: Middle::Load, busy: true, ..Page::default() });
    (f.view.wanted, f.view.total) = (0.62, 0.0);
    take(&mut f, "work")?;
    f.line = true;
    f.tint();
    f.view.demo(0.95);
    take(&mut f, "colour")?;
    f.voice = part("absent", 0.0, 504e6, "");
    f.hold_to_talk();
    take(&mut f, "key")?;
    f.pressed("KeyA");
    take(&mut f, "key-other")?;
    for (name, c) in [
        ("claude", part("absent", 0.0, 168.6e6, "")),
        ("claude-error", part("absent", 0.0, 168.6e6, "The sign-in was not finished. Try again.")),
        ("claude-get", part("installing", 85e6, 168.6e6, "")),
        ("claude-sign", part("signing-in", 0.0, 0.0, "")),
        ("claude-ok", part("ready", 0.0, 0.0, "")),
    ] {
        (f.claude, f.plan) = (c, "pro".into());
        f.brain();
        take(&mut f, name)?;
    }
    (f.wants_voice, f.voice) = (true, part("downloading", 230e6, 504e6, ""));
    f.done();
    take(&mut f, "done-voice")?;
    f.voice.status = "ready".into();
    f.done();
    take(&mut f, "done")?;
    f.after_work(Err("There is not enough room on C: Glyphs needs 561 MB.".into()));
    take(&mut f, "failed")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::install::job::tests::place;

    fn flow(name: &str, present: Option<&str>, removing: bool) -> (std::path::PathBuf, Flow) {
        let (d, _, job) = place(name);
        let a = About { version: "0.25.0".into(), size: 30 << 20, present: present.map(Into::into), removing, first: name == "first start", windows: "Windows 11" };
        (d, Flow::new(View::new(1.0, false, true, "Hello\n# Head\n- point"), job, a))
    }
    fn run(f: &mut Flow, seconds: f64) {
        let end = f.now + seconds;
        while f.now < end {
            f.frame(f.now + 1.0 / 60.0);
        }
    }
    fn page(f: &Flow) -> (&'static str, String) {
        (f.view.page().name, f.view.page().title.clone())
    }
    fn did(f: &mut Flow) -> Vec<Todo> {
        std::mem::take(&mut f.todo)
    }
    fn say(t: &str) -> Todo {
        Todo::Say(t.into())
    }

    #[test]
    fn from_nothing_to_all_set_up() {
        let (d, mut f) = flow("first", None, false);
        run(&mut f, 0.5);
        assert!(f.view.page().words.contains("You're on Windows 11. Glyphs starts with it"));
        f.hit(Hit::No);
        run(&mut f, 0.5);
        f.chose("D:\\Apps");
        assert_eq!((f.view.place.text.as_str(), f.view.place_words.as_str()), ("D:\\Apps\\Glyphs", ""));
        f.chose("Apps");
        f.hit(Hit::Yes);
        assert_eq!((page(&f).0, f.view.place_words.starts_with("Give the whole path")), ("options", true));
        f.chose("D:\\Apps");
        f.hit(Hit::Turn(DESK));
        f.hit(Hit::Turn(START));
        f.hit(Hit::Yes);
        assert!(f.job.desktop && !f.job.startup && f.job.updates && f.job.folder.to_string_lossy() == "D:\\Apps\\Glyphs");
        // A click while a page is on its way is meant for neither.
        f.hit(Hit::Yes);
        assert_eq!(did(&mut f), []);
        run(&mut f, 0.5);
        f.hit(Hit::Yes);
        assert_eq!((did(&mut f), page(&f).1.as_str()), (vec![Todo::Work(Work::Install)], "Installing"));
        f.worked(Ok(None));
        run(&mut f, 2.0);
        assert_eq!((did(&mut f), page(&f).0), (vec![Todo::Call], "colour"));

        f.heard("look\t#8b3dff\tF8");
        f.heard("claude\tabsent\t0\t168600000\t\t");
        f.heard("voice\tabsent\t0\t504000000\t");
        f.hit(Hit::Ink(2));
        f.heard("look\t#ff0000\t");
        assert_eq!((did(&mut f), f.ink.as_str()), (vec![say("ink #0a7cff")], "#0a7cff"));
        f.hit(Hit::Yes);
        run(&mut f, 0.5);
        assert_eq!((page(&f).0, f.view.key(), f.view.page().foot.as_str()), ("key", "F8", "Next also downloads the voice, 504 MB, to this computer."));
        f.pressed("KeyA");
        assert!(f.view.page().words.starts_with("That one"));
        f.pressed("Insert");
        f.hit(Hit::Yes);
        assert_eq!(did(&mut f), [say("key Insert"), say("voice")]);
        run(&mut f, 0.5);
        assert_eq!((page(&f), f.view.page().yes), (("claude", "Connect Claude".into()), "Connect"));
        f.hit(Hit::Yes);
        f.heard("claude\tinstalling\t1000000\t168600000\t\t");
        run(&mut f, 0.5);
        f.heard("claude\tsigning-in\t0\t0\t\t");
        run(&mut f, 0.5);
        assert_eq!((page(&f).0, did(&mut f)), ("claude-sign", vec![say("connect")]));
        f.heard("voice\tdownloading\t5\t10\t");
        f.heard("claude\tready\t0\t0\tpro\t");
        assert_eq!((did(&mut f), f.view.page().words.as_str()), (vec![Todo::Raise], "With your Pro plan."));
        run(&mut f, 3.0);
        assert_eq!((page(&f), f.view.page().middle, f.view.wanted), (("done", "Everything is set up".into()), Middle::Load, 0.5));
        f.heard("voice\tready\t0\t0\t");
        let keys = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl" };
        assert!(f.view.page().words.starts_with(&format!("Hold Insert and talk, or press\n{keys}+Shift+Space")), "{}", f.view.page().words);
        f.hit(Hit::Yes);
        assert_eq!(did(&mut f), [say("open"), Todo::End]);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_first_start_asks_for_what_the_system_wants() {
        let (_, mut f) = flow("first start", None, false);
        run(&mut f, 0.5);
        assert_eq!((page(&f).1.as_str(), f.view.page().yes), ("Glyphs", "Set up"));
        f.heard("claude\tabsent\t0\t168600000\t\t");
        f.heard("allow\tcontrol\tSeeing\tIt asks you.\tAllow\tunknown");
        f.heard("allow\tkeyboard\tThe key\tTo hear it.\tAllow\tunknown");
        f.heard("allow\tmicrophone\tMicrophone\tTo hear you.\t\tgranted");
        f.hit(Hit::Yes);
        run(&mut f, 0.5);
        assert_eq!((page(&f).0, f.view.steps), ("colour", 4));
        f.hit(Hit::Yes);
        run(&mut f, 0.5);
        f.hit(Hit::No);
        run(&mut f, 0.5);
        assert_eq!(page(&f), ("allow", "Seeing".into()));
        f.hit(Hit::Yes);
        assert_eq!(did(&mut f), [say("allow control")]);
        f.heard("allow\tcontrol\tSeeing\tIt asks you.\tTake back\tgranted");
        assert_eq!(page(&f), ("allow", "The key".into()));
        f.hit(Hit::No);
        run(&mut f, 0.5);
        assert_eq!((page(&f).0, f.view.page().step), ("claude", Some(3)));
        f.lost();
        run(&mut f, 0.5);
        assert_eq!(page(&f).0, "lost");
    }

    #[test]
    fn what_is_there_already_is_renewed_repaired_or_removed() {
        let (d, mut f) = flow("again", Some("0.24.0"), false);
        std::fs::create_dir_all(d.join("data")).unwrap();
        std::fs::write(d.join("data/settings.json"), "{\"ink\":\"#00b86b\"}").unwrap();
        run(&mut f, 0.5);
        assert_eq!(page(&f).1, "Update Glyphs");
        f.hit(Hit::Yes);
        f.worked(Ok(None));
        run(&mut f, 2.0);
        assert_eq!((page(&f).0, f.view.page().words.as_str()), ("work", "Starting Glyphs"));
        f.heard("claude\tchecking\t0\t0\t\t");
        assert_eq!(page(&f).0, "work");
        f.heard("claude\tready\t0\t0\tmax\t");
        run(&mut f, 0.5);
        assert_eq!((page(&f), f.view.page().no), (("done", "Glyphs is up to date".into()), "Change setup"));

        let (_, mut f) = flow("same", Some("0.25.0"), false);
        run(&mut f, 0.5);
        f.hit(Hit::Yes);
        assert_eq!(did(&mut f), [Todo::Work(Work::Repair)]);
        // It is too late to stop then.
        f.job.going.settled.store(true, SeqCst);
        f.close();
        f.worked(Ok(Some(1)));
        run(&mut f, 2.0);
        assert_eq!((did(&mut f), page(&f).1.as_str()), (vec![Todo::Call], "Glyphs is repaired"));
        assert!(f.view.page().words.starts_with("One file was broken."));

        let (_, mut f) = flow("away", Some("0.25.0"), true);
        run(&mut f, 0.5);
        f.hit(Hit::Turn(EXTRA));
        f.hit(Hit::Yes);
        f.worked(Err("No.".into()));
        run(&mut f, 0.5);
        assert_eq!((page(&f).0, f.view.page().no), ("failed", ""));
        f.hit(Hit::Yes);
        run(&mut f, 0.5);
        f.hit(Hit::Yes);
        f.worked(Ok(None));
        run(&mut f, 2.0);
        assert_eq!((page(&f).0, f.view.page().words.as_str()), ("gone", "Nothing of it is left on this computer."));
        f.hit(Hit::Yes);
        assert_eq!(did(&mut f).last(), Some(&Todo::End));
    }

    #[test]
    fn a_line_that_breaks_off_is_said() {
        let (_, mut f) = flow("lost", None, false);
        run(&mut f, 0.5);
        f.hit(Hit::Yes);
        f.close();
        assert!(f.job.going.cancelled.load(SeqCst) && f.view.page().words == "Stopping");
        f.worked(Ok(None));
        run(&mut f, 2.0);
        f.lost();
        run(&mut f, 0.5);
        did(&mut f);
        assert_eq!(page(&f).0, "lost");
        f.hit(Hit::Yes);
        assert_eq!(did(&mut f), [Todo::Start, Todo::End]);
        assert!(newer("0.25.0", "0.24.9") && newer("1.0.0", "0.99.0") && !newer("0.25.0", "0.25.0") && newer("0.1.0", "what"));
    }

    #[test]
    fn all_of_it_can_be_drawn() {
        let (d, f) = flow("pictures", None, false);
        pictures(f, &d.join("out")).unwrap();
        crate::ease::set_still(false);
        assert_eq!(std::fs::read_dir(d.join("out")).unwrap().count(), 24);
        std::fs::remove_dir_all(d).unwrap();
    }
}
