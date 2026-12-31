//! Looks, thinks, acts, and does that again until the task is done. It can be stopped at every moment.
//!
//! One `Cut` belongs to one turn: a question to Claude and what it wants done. A new message, a pause or a takeover cuts
//! it, and the next turn starts from a fresh picture, with the conversation as it was.
use super::{
    cut::Cut,
    live::{Approval, Chip, Fix, Live, Phase, Question, Role, say_when, uid},
    ports::{Aloud, Entry, Off, Over, Seen, World},
    steps::Batch,
    trouble::Kind,
};
use crate::mind::{
    calls::Point,
    clock::now,
    js::re,
    lessons,
    prefs::Takeover,
    risk::Category,
    routines::{Routine, Scene, Touched, Trace, hit, scene_at},
    story::{Given, Move, Story, Turn},
    talk::Reply,
    ui::{Element, Elements},
    undo::{self, Deed, Done, Past},
    view::{Settling, Sight},
};
use serde_json::Value;
use std::{
    sync::{Arc, Condvar, Mutex, OnceLock, mpsc},
    time::{Duration, Instant},
};

/// So many pictures one answer may ask for on the way.
const LOOKS: usize = 8;
const RESUME_MS: u64 = 5000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Blocked {
    Paused,
    User,
}

#[derive(Clone, Debug, Default)]
pub struct Request {
    pub text: String,
    pub files: Vec<Given>,
    /// Its time has come. Nobody asked for it just now.
    pub timed: bool,
}

/// A question that is up, and what the user said to it.
struct Asked<T> {
    id: String,
    said: Option<T>,
}

#[derive(Default)]
struct Shared {
    inbox: Vec<Request>,
    running: bool,
    stopping: bool,
    blocked: Option<Blocked>,
    /// The user is speaking.
    held: bool,
    cut: Cut,
    approval: Option<Asked<bool>>,
    question: Option<Asked<String>>,
}

/// What lasts from one task to the next.
#[derive(Default)]
pub struct Memory {
    pub story: Story,
    pub past: Past,
    /// The last request that was done from memory.
    recalled: Option<Routine>,
}

pub struct Engine {
    pub w: Arc<dyn World>,
    pub live: Arc<Live>,
    /// How the keys are called: win32, darwin or linux.
    pub platform: &'static str,
    /// Tests do not wait.
    pub hasty: bool,
    sh: Mutex<Shared>,
    woken: Condvar,
    memory: Mutex<Memory>,
}

impl Engine {
    pub fn new(w: Arc<dyn World>, live: Arc<Live>, platform: &'static str) -> Engine {
        Engine { w, live, platform, hasty: false, sh: Mutex::default(), woken: Condvar::new(), memory: Mutex::default() }
    }

    pub fn running(&self) -> bool {
        self.sh.lock().unwrap().running
    }

    // ---- What the user can do at any time --------------------------------------------------------------------

    /// Something the user set for this time. The same as a request, but it asks before everything that has consequences.
    pub fn begin(self: &Arc<Self>, task: &str) {
        self.send(task, Vec::new(), true);
    }

    pub fn send(self: &Arc<Self>, raw: &str, files: Vec<Given>, timed: bool) {
        let text = raw.trim();
        if text.is_empty() && files.is_empty() {
            return;
        }
        self.w.hush();
        if !timed {
            self.live.say(Role::User, text, None, files.iter().map(Chip::of).collect());
        }
        let question = self.sh.lock().unwrap().question.as_ref().map(|q| q.id.clone());
        if !timed && files.is_empty() && question.is_none() && self.note(text) {
            return;
        }
        if let Some(id) = question {
            // An answer is only words. What came with it is told right after it.
            if !files.is_empty() {
                self.sh.lock().unwrap().inbox.push(Request { text: "This belongs to my answer.".into(), files, timed: false });
            }
            return self.answer(&id, if text.is_empty() { "See what I just gave you." } else { text }, false);
        }
        {
            let mut s = self.sh.lock().unwrap();
            s.inbox.push(Request { text: text.into(), files, timed });
            // Talking to a waiting agent hands control back to it.
            s.blocked = None;
            if !s.running {
                (s.running, s.stopping) = (true, false);
                let me = self.clone();
                std::thread::spawn(move || me.work());
                return;
            }
        }
        self.interrupt();
    }

    fn work(&self) {
        loop {
            Run::new(self, &mut self.memory.lock().unwrap()).run();
            let mut s = self.sh.lock().unwrap();
            (s.held, s.blocked) = (false, None);
            s.stopping = false;
            // A message that came while the last task was ending starts a new one.
            if s.inbox.is_empty() {
                s.running = false;
                drop(s);
                self.woken.notify_all();
                return;
            }
        }
    }

    /// Reminders and the like are only written down, which disturbs nothing that is going on.
    fn note(&self, text: &str) -> bool {
        let taught = self.w.prefs().lessons;
        // What the user taught comes first.
        if lessons::read(text).is_some_and(|l| !l.when.is_empty()) || lessons::apply(text, &taught).text != text {
            return false;
        }
        let Some(heard) = self.w.timer(text) else { return false };
        self.w.write(Entry { kind: "task", text, ..Entry::default() });
        self.w.write(Entry { kind: "answer", text: &heard.said, ..Entry::default() });
        self.live.say(Role::Agent, &heard.said, heard.id.is_some().then_some(Fix::Timers), Vec::new());
        self.w.say(&heard.said, Aloud::Answer);
        if self.running() {
            return true;
        }
        let mut m = self.memory.lock().unwrap();
        m.story.user(text);
        m.story.said(heard.said.clone());
        if let Some(timer) = heard.id {
            m.past.add(text, vec![Deed { text: heard.said, back: Some(undo::Back::Timer { timer }), gone: false }], now());
        }
        true
    }

    pub fn stop(&self, reason: &str) {
        self.w.hush();
        self.w.disarm();
        {
            let mut s = self.sh.lock().unwrap();
            s.inbox.clear();
            if !s.running {
                return;
            }
            s.stopping = true;
            s.blocked = None;
        }
        self.w.write(Entry { kind: "stop", text: reason, ..Entry::default() });
        self.interrupt();
    }

    fn block(&self, by: Blocked) {
        {
            let mut s = self.sh.lock().unwrap();
            if !s.running || s.stopping || (by == Blocked::User && s.blocked.is_some()) {
                return;
            }
            s.blocked = Some(by);
        }
        self.w.disarm();
        self.w.hush();
        self.interrupt();
    }

    pub fn pause(&self) {
        self.block(Blocked::Paused);
    }

    /// The user clicked or typed somewhere else. The hands have locked themselves already.
    pub fn user_took_over(&self) {
        self.block(Blocked::User);
    }

    pub fn resume(&self) {
        self.sh.lock().unwrap().blocked = None;
        self.woken.notify_all();
    }

    /// While the user is speaking, what is going on is finished, but nothing new begins.
    pub fn hold(&self, on: bool) {
        self.sh.lock().unwrap().held = on;
        self.woken.notify_all();
    }

    pub fn approve(&self, id: &str, yes: bool) {
        if let Some(a) = self.sh.lock().unwrap().approval.as_mut().filter(|a| a.id == id) {
            a.said.get_or_insert(yes);
        }
        self.woken.notify_all();
    }

    pub fn answer(&self, id: &str, text: &str, echo: bool) {
        let there = self.sh.lock().unwrap().question.as_ref().is_some_and(|q| q.id == id);
        if !there {
            return;
        }
        if echo {
            self.live.say(Role::User, text, None, Vec::new());
        }
        if let Some(q) = self.sh.lock().unwrap().question.as_mut().filter(|q| q.id == id) {
            q.said.get_or_insert(text.into());
        }
        self.woken.notify_all();
    }

    pub fn new_conversation(&self) {
        self.stop("Stopped.");
        drop(self.woken.wait_while(self.sh.lock().unwrap(), |s| s.running));
        *self.memory.lock().unwrap() = Memory::default();
        self.w.over(Over::Clear);
        self.live.change(|s| {
            s.messages.clear();
            s.plan.clear();
            s.task = None;
        });
    }

    fn interrupt(&self) {
        let cut = self.sh.lock().unwrap().cut.clone();
        cut.cut();
        // Whoever looked just before that is waiting by now, and has to hear it.
        drop(self.sh.lock().unwrap());
        self.woken.notify_all();
    }

    /// Waits for what the user says, or until the turn is cut.
    fn hear<T>(&self, cut: &Cut, of: impl Fn(&mut Shared) -> &mut Option<Asked<T>>) -> Option<T> {
        let mut s = self.woken.wait_while(self.sh.lock().unwrap(), |s| !cut.is() && of(s).as_ref().is_some_and(|a| a.said.is_none())).unwrap();
        of(&mut s).take().and_then(|a| a.said)
    }
}

/// What came of something that was done.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outcome {
    pub text: String,
    /// The screen may have changed, so it takes a new picture before thinking again.
    pub look: bool,
    /// The rest of the moves is left out: what they counted on is not so.
    pub halt: bool,
}

impl Outcome {
    pub fn went(text: impl Into<String>) -> Outcome {
        Outcome { text: text.into(), look: true, halt: false }
    }
    pub fn not(text: impl Into<String>) -> Outcome {
        Outcome { text: text.into(), look: true, halt: true }
    }
}

/// What it typed last, and in which window.
#[derive(Default)]
pub struct Typed {
    pub text: String,
    pub window: String,
}

/// One task, from the first word to the answer.
pub struct Run<'e> {
    pub e: &'e Engine,
    pub w: &'e dyn World,
    pub m: &'e mut Memory,
    pub cut: Cut,
    /// The screen as it is known. The controls may be newer than the picture.
    pub seen: Option<Sight>,
    /// What Claude has seen last, with what was on the screen then.
    pub pictured: Option<Sight>,
    later: Option<Mutex<mpsc::Receiver<Elements>>>,
    pub screen: Option<f64>,
    /// Claude itself wants to look, and not because something was done.
    pub behind: bool,
    pub acted: bool,
    pub looked_at: i64,
    /// Claude wants a picture at this point of its moves. It is taken before the next one, or is the one that comes anyway.
    pub glance: bool,
    glances: Vec<String>,
    /// When the last thing was done.
    pub acted_at: i64,
    /// A window or page was just opened, and takes longer to be complete than a menu.
    pub opening: bool,
    pub batch: Batch,
    /// The rest of a wait that Claude may think through already.
    pub ahead: Option<Ahead>,
    /// How often in a row that was for nothing.
    pub in_vain: u32,
    pub drift_skips: u32,
    /// A click of this reply was made.
    pub clicked: bool,
    trail: Vec<String>,
    /// Everything is selected, by its own doing. What it types next takes the place of it all.
    pub selected: bool,
    pub told_to_add: bool,
    pub typed: Typed,
    pub told_twice: bool,
    /// What the user taught that matters for this task.
    pub taught: Vec<String>,
    /// Writes down what is done, for the next time. None when this is not worth it, or somebody stepped in.
    pub trace: Option<Trace>,
    /// What it will do from memory, as soon as it has the screen.
    pub recall: Option<Routine>,
    pub recalled: Option<Routine>,
    /// Doing a step from memory right now.
    pub by_heart: bool,
    pub deeds: Vec<Deed>,
    /// What this task is about, for when it is taken back.
    pub asked: String,
    /// Taking this back right now.
    pub undoing: Option<Done>,
    /// The kind of consequence the step has that was just let through.
    pub weight: Option<Category>,
    /// The user may not be there, so nothing with consequences happens without a yes.
    pub timed: bool,
    /// What the last step was done to. None when it did nothing.
    pub touch: Option<Touched>,
    pub touched_at: Option<Point>,
    pub clicked_on: Option<Element>,
}

impl<'e> Run<'e> {
    fn new(e: &'e Engine, m: &'e mut Memory) -> Run<'e> {
        Run {
            e,
            w: &*e.w,
            m,
            cut: Cut::default(),
            seen: None,
            pictured: None,
            later: None,
            screen: None,
            behind: false,
            acted: false,
            looked_at: 0,
            glance: false,
            glances: Vec::new(),
            acted_at: 0,
            opening: false,
            batch: Batch::default(),
            ahead: None,
            in_vain: 0,
            drift_skips: 0,
            clicked: false,
            trail: Vec::new(),
            selected: false,
            told_to_add: false,
            typed: Typed::default(),
            told_twice: false,
            taught: Vec::new(),
            trace: None,
            recall: None,
            recalled: None,
            by_heart: false,
            deeds: Vec::new(),
            asked: String::new(),
            undoing: None,
            weight: None,
            timed: false,
            touch: None,
            touched_at: None,
            clicked_on: None,
        }
    }

    fn stopping(&self) -> bool {
        self.e.sh.lock().unwrap().stopping
    }

    pub fn phase(&self, phase: Phase, status: &str) {
        self.e.live.phase(phase, status);
    }

    fn run(mut self) {
        // "No, that is wrong" is about the task before this one.
        self.recalled = self.m.recalled.take();
        self.e.live.change(|s| {
            s.task = Some(super::live::Going { steps: 0, started_at: now() });
            s.plan.clear();
        });
        self.phase(Phase::Thinking, "Thinking");
        self.w.over(Over::Clear);
        let r = self.turns();
        if let Err(why) = r {
            self.m.story.close("Not run: an error ended the task.");
            self.fail(why);
        } else if self.stopping() {
            self.m.story.close("Not run: the user stopped the task.");
            self.m.story.user("[I stopped the task here.]");
            self.e.live.say(Role::Notice, "Stopped", None, Vec::new());
            self.unlearn();
        }
        if self.undoing.is_none() {
            self.m.past.add(&self.asked, std::mem::take(&mut self.deeds), now());
        }
        self.m.recalled = self.recalled.take();
        self.w.sleep();
        self.w.unwatch();
        self.w.rest();
        self.w.over(Over::Mode { mode: "off" });
        self.w.over(Over::Target { rect: None });
        self.e.live.change(|s| {
            (s.phase, s.approval, s.question) = (Phase::Idle, None, None);
            s.status.clear();
        });
    }

    /// Everything until the end. An error ends the task.
    fn turns(&mut self) -> Result<(), Off> {
        let mut t = Turns { look: true, limit: self.w.prefs().max_steps, ..Turns::default() };
        while !self.stopping() {
            self.cut = Cut::default();
            self.e.sh.lock().unwrap().cut = self.cut.clone();
            match self.turn(&mut t) {
                Ok(true) => break,
                Ok(false) => {}
                Err(Off::Cut) => {
                    self.m.story.close("Not run: the user stepped in.");
                    (self.trace, self.recall) = (None, None);
                    t.look = true;
                }
                // It was cut in the middle of something that then went wrong.
                Err(_) if self.cut.is() => {
                    self.m.story.close("Not run: the user stepped in.");
                    (self.trace, self.recall) = (None, None);
                    t.look = true;
                }
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    fn news(&self) -> bool {
        !self.e.sh.lock().unwrap().inbox.is_empty()
    }

    /// One round. True when the task is over.
    fn turn(&mut self, t: &mut Turns) -> Result<bool, Off> {
        if let Some(waited) = self.gate(t.started)? {
            t.look = true;
            (self.trace, self.recall) = (None, None);
            t.note = if waited == Blocked::User { "The user took over for a while and has handed control back. Check what changed." } else { "The task was paused and has resumed." }.into();
        }
        let requests = std::mem::take(&mut self.e.sh.lock().unwrap().inbox);
        let mut left = t.started || requests.is_empty();
        for r in requests {
            left |= self.take(r, !t.started)?;
            t.look = true;
        }
        if !left {
            return Ok(true);
        }
        if !t.started {
            self.w.settled();
            self.check()?;
            let (can, ready) = self.e.live.see(|s| (s.can_think(), s.claude.status == "ready"));
            if !can {
                return Err(if ready { Kind::Limit } else { Kind::SignedOut }.into());
            }
            self.phase(Phase::Thinking, "Looking at your screen");
            let (eyes, hands) = both(|| self.w.watch(), || self.w.arm());
            eyes?;
            hands?;
            t.started = true;
            if self.opening {
                self.settle(false)?;
            }
        }
        if let Some(r) = self.recall.take() {
            let (did, end) = self.replay(r)?;
            match end {
                Replayed::Done if !self.news() => {
                    self.answered("Done.", self.undoable());
                    self.remember("Done.");
                    return Ok(true);
                }
                Replayed::Stuck(why) => t.note = format!("[From memory, this came next, and it did not go through: {why}]"),
                _ => {}
            }
            if !did.is_empty() {
                t.note = format!(
                    "{} [These steps are done already, the way they worked last time: {}. Do not do them again. See in the picture whether the task is finished, and go on from there if it is not.]",
                    t.note,
                    did.join("; ")
                )
                .trim()
                .into();
            }
        }
        if t.look {
            let status = self.status("Looking at your screen");
            self.phase(Phase::Thinking, &status);
            let note = std::mem::take(&mut t.note);
            self.look(&note)?;
            t.look = false;
        }
        let steps = self.e.live.see(|s| s.task.as_ref().map_or(0, |t| t.steps));
        if steps >= t.limit {
            self.go_on(&format!("That is {steps} steps so far. Keep going?"))?;
            t.limit += self.w.prefs().max_steps;
        }
        let vain = self.in_vain;
        let Some(reply) = self.think()? else {
            t.look = true;
            if self.in_vain > vain {
                self.wait_out()?;
                t.note = "[Nothing of your last answer was done, because the screen was still changing. This is how it is now.]".into();
                return Ok(false);
            }
            // It broke off after the first moves. They count, so it goes on from a new picture.
            t.stumbles += 1;
            if t.stumbles > 2 {
                return Err(Kind::Stopped.into());
            }
            return Ok(false);
        };
        self.e.live.change(|s| {
            if let Some(t) = &mut s.task {
                t.steps = steps + 1;
            }
        });
        if reply.calls.is_empty() {
            return self.finish(t, &reply.text);
        }
        t.empty = 0;
        self.m.story.add(Turn::Assistant { text: reply.text.clone(), calls: reply.calls.clone(), did: reply.next.clone() });
        self.w.say(&reply.next, Aloud::Narration);
        let done = reply.done.clone().unwrap_or_default();
        t.look = self.act(&reply.calls, !done.is_empty())?;
        if !done.is_empty() && self.went_well(&reply.calls) && !self.news() {
            let said = format!("{done}{}", self.stays());
            self.m.story.said(done.as_str());
            self.e.live.say(Role::Agent, &said, self.undoable(), Vec::new());
            self.w.say(&said, Aloud::Answer);
            self.w.write(Entry { kind: "answer", text: &done, ..Entry::default() });
            self.remember(&done);
            return Ok(true);
        }
        let times = self.repeats(&reply.calls);
        if times >= 6 {
            self.go_on("I have tried the same thing six times and it gets me no further. Keep going?")?;
            self.trail.clear();
        } else if times >= 3 {
            t.note = format!("You have now done exactly this {times} times and the task is not finished. Try a different way.");
        }
        Ok(false)
    }

    /// An answer without any moves.
    fn finish(&mut self, t: &mut Turns, text: &str) -> Result<bool, Off> {
        if text.is_empty() {
            t.empty += 1;
            if t.empty > 2 {
                return Err(Kind::BadOutput.into());
            }
            self.m.story.user("[Your reply was empty. Continue with a tool call, or say in words that you are finished.]");
            return Ok(false);
        }
        self.m.story.said(text);
        if self.news() {
            return Ok(false);
        }
        // It is on the screen already, so only what it did not say is added.
        let (more, fix) = (self.stays(), self.undoable());
        if !more.is_empty() || fix.is_some() {
            self.e.live.change(|s| {
                if let Some(m) = s.messages.last_mut().filter(|m| m.text == text) {
                    m.text.push_str(&more);
                    m.fix = fix.or(m.fix);
                }
            });
        }
        self.w.say(&format!("{text}{more}"), Aloud::Answer);
        self.w.write(Entry { kind: "answer", text, ..Entry::default() });
        self.remember(text);
        Ok(true)
    }

    /// What is written there now, or this.
    fn status(&self, or: &str) -> String {
        self.e.live.see(|s| if s.status.is_empty() { or.into() } else { s.status.clone() })
    }

    /// How often this step occurs among the last ten. Scrolling and waiting are meant to be repeated.
    fn repeats(&mut self, calls: &[Move]) -> usize {
        // The words change from one time to the next, and the place by a few pixels.
        fn print(v: &Value) -> String {
            match v {
                Value::Number(n) => {
                    let v = n.as_f64().unwrap_or(0.0);
                    format!("{}", if v.abs() <= 1.0 { (v * 60.0).round() } else { (v / 15.0).round() })
                }
                Value::Array(a) => a.iter().map(print).collect::<Vec<_>>().join(","),
                Value::Object(o) => o.iter().filter(|(k, _)| *k != "why").map(|(k, v)| format!("{k}:{}", print(v))).collect::<Vec<_>>().join(";"),
                v => v.to_string(),
            }
        }
        let count = ["click", "drag", "type_text", "press_keys", "open_app", "focus_window"];
        let step = calls.iter().filter(|c| count.contains(&c.name.as_str())).map(|c| format!("{}({})", c.name, print(&c.args))).collect::<Vec<_>>().join(" ");
        if step.is_empty() {
            return 0;
        }
        self.trail.push(step.clone());
        let over = self.trail.len().saturating_sub(10);
        self.trail.drain(..over);
        self.trail.iter().filter(|s| **s == step).count()
    }

    /// Waits out pauses, takeovers and speech. Says what it waited for, if anything.
    pub fn gate(&mut self, arm: bool) -> Result<Option<Blocked>, Off> {
        let (mut waited, mut shown, mut until) = (None, None, None::<Instant>);
        let mut s = self.e.sh.lock().unwrap();
        while !s.stopping && (s.blocked.is_some() || s.held) {
            if s.blocked != shown {
                shown = s.blocked;
                until = None;
                if let Some(by) = shown {
                    waited = shown;
                    drop(s);
                    let user = by == Blocked::User;
                    self.phase(if user { Phase::User } else { Phase::Paused }, if user { "You have control" } else { "Paused" });
                    self.w.over(Over::Mode { mode: "off" });
                    until = (user && self.w.prefs().control.after_takeover == Takeover::Resume).then(|| Instant::now() + Duration::from_millis(RESUME_MS));
                    s = self.e.sh.lock().unwrap();
                }
                continue;
            }
            s = match until {
                None => self.e.woken.wait(s).unwrap(),
                Some(t) if t <= Instant::now() => {
                    s.blocked = None;
                    s
                }
                Some(t) => self.e.woken.wait_timeout(s, t - Instant::now()).unwrap().0,
            };
        }
        if s.stopping {
            return Err(Off::Cut);
        }
        drop(s);
        // Every turn starts here, also after a question that was cut short while everything was locked.
        if arm {
            self.w.arm()?;
        }
        Ok(waited)
    }

    pub fn check(&self) -> Result<(), Off> {
        if self.cut.is() || self.stopping() { Err(Off::Cut) } else { Ok(()) }
    }

    pub fn wait(&self, ms: u64) -> Result<(), Off> {
        Ok(self.cut.sleep(if self.e.hasty { 0 } else { ms })?)
    }

    pub fn is_held(&self) -> bool {
        self.e.sh.lock().unwrap().held
    }

    // ---- Seeing ------------------------------------------------------------------------------------------------

    fn look(&mut self, note: &str) -> Result<(), Off> {
        let how = super::ports::Looking { screen: self.screen.take(), behind: std::mem::take(&mut self.behind), passing: false };
        self.glance = false;
        self.looked_at = now();
        let Seen { mut sight, later } = self.w.observe(how, &self.cut)?;
        self.check()?;
        self.acted = false;
        let mut images = std::mem::take(&mut self.glances);
        let before = images.len();
        let words = crate::mind::named::describe(&sight, note, before);
        // One is kept for the history. The others are only for Claude.
        let own = std::mem::take(&mut sight.images);
        sight.images = own.first().cloned().filter(|_| self.w.prefs().privacy.keep_screenshots).into_iter().collect();
        images.extend(own);
        self.later = later.map(Mutex::new);
        self.pictured = Some(sight.clone());
        self.seen = Some(sight);
        self.m.story.add(Turn::Observation { text: words, images });
        Ok(())
    }

    /// The controls of the picture, once they are read.
    pub fn ready(&mut self) {
        if let Some(all) = self.later.take().and_then(|l| l.into_inner().ok()?.recv().ok()) {
            if let Some(s) = &mut self.seen {
                s.elements.clone_from(&all);
            }
            if let Some(p) = &mut self.pictured {
                p.elements = all;
            }
        }
    }

    /// A picture between two moves of the same answer. Claude gets all of them together at the end.
    pub fn peek(&mut self) -> Result<(), Off> {
        (self.glance, self.behind) = (false, false);
        if self.glances.len() >= LOOKS {
            return Ok(());
        }
        self.settle(false)?;
        let seen = self.w.observe(super::ports::Looking { passing: true, ..Default::default() }, &self.cut)?;
        self.check()?;
        self.glances.extend(seen.sight.images);
        // Claude did not see this yet when it chose the next place to click.
        self.clicked = true;
        Ok(())
    }

    /// `any`: the first reaction will do.
    pub fn settle(&mut self, any: bool) -> Result<bool, Off> {
        let opening = std::mem::take(&mut self.opening);
        let quiet = if opening { 300 } else if any { 0 } else { 100 };
        // A screen that never rests is a video or a game, and waiting for it is no use.
        self.w.settle(Settling { since: self.acted_at, quiet, most: if opening { 3000 } else { 900 }, ..Settling::default() }, &self.cut)
    }

    /// The window as it is now, and how the last thing it touched looks.
    pub fn scene(&self) -> Result<Scene, Off> {
        let (now, control) = both(|| self.w.controls(&self.cut), || self.touched_at.map_or_else(|| self.w.focused(), |at| hit(self.w.control_at(at).as_ref()).cloned()));
        let now = now?;
        Ok(scene_at(now.front.as_ref(), &now.elements, control.as_ref()))
    }

    // ---- Thinking ----------------------------------------------------------------------------------------------

    /// Asks Claude, and makes each move as soon as it is known. None when the answer broke off after some of them, or was
    /// about a picture that came too early.
    ///
    /// While the screen may still change, Claude thinks about how it is so far. Nothing it wants is done before that wait is
    /// over and the screen has stayed the same.
    fn think(&mut self) -> Result<Option<Reply>, Off> {
        for attempt in 1.. {
            self.check()?;
            let status = self.status("Thinking");
            self.phase(Phase::Thinking, &status);
            (self.clicked, self.glance) = (false, false);
            self.batch = Batch::default();
            let (mut next, mut waits, mut broken) = (String::new(), false, None);
            let (w, live, cut, taught) = (self.w, &self.e.live, self.cut.clone(), self.taught.clone());
            // Nothing that is done meanwhile gets in there before the end.
            let turns = std::mem::take(&mut self.m.story.turns);
            let (ahead, withdraw, good, taken) = (self.ahead.take(), Cut::default(), OnceLock::new(), self.looked_at);
            let r = std::thread::scope(|s| {
                if let Some(a) = ahead {
                    let (cut, withdraw, good) = (&cut, &withdraw, &good);
                    s.spawn(move || {
                        let same = w.settle(Settling { most: a.left(), kept: Some(taken), ..a.how }, cut).unwrap_or(false);
                        if !*good.get_or_init(|| same) {
                            withdraw.cut();
                        }
                    });
                }
                w.think(
                    &turns,
                    &taught,
                    &cut,
                    &withdraw,
                    &mut |what| {
                        next = what.into();
                        live.phase(Phase::Thinking, what);
                    },
                    &mut |m| {
                        if ahead.is_some() && !*good.wait() {
                            return;
                        }
                        // The whole answer decides about words that stand there already.
                        waits |= self.types_again(std::slice::from_ref(m), true).is_some();
                        if !waits && broken.is_none() {
                            broken = self.step(m).err();
                        }
                    },
                )
            });
            self.m.story.turns = turns;
            if let Some(a) = ahead {
                if !*good.wait() {
                    self.check()?;
                    self.in_vain += 1;
                    self.ahead = Some(a);
                    return Ok(None);
                }
                self.in_vain = 0;
            }
            let e: Off = match (r, broken) {
                (Ok(_), Some(b)) => b,
                (Ok(reply), None) => match self.check() {
                    Ok(()) => {
                        if !reply.text.is_empty() {
                            self.e.live.say(Role::Agent, &reply.text, None, Vec::new());
                        }
                        return Ok(Some(reply));
                    }
                    Err(e) => e,
                },
                (Err(t), _) => t.into(),
            };
            let made = std::mem::take(&mut self.batch.ran);
            if !made.is_empty() {
                self.m.story.add(Turn::Assistant { text: String::new(), calls: made.iter().map(|r| r.0.clone()).collect(), did: next });
                for (call, text) in &made {
                    self.result(call, text);
                }
            }
            let Off::Trouble(t) = e else { return Err(e) };
            w.trouble(&t);
            // Nobody else can go on with the task, so a hiccup is given a second chance.
            if attempt > 1 || !matches!(t.kind, Kind::Stopped | Kind::Offline) {
                return Err(t.into());
            }
            if !made.is_empty() {
                return Ok(None);
            }
            if t.kind == Kind::Offline {
                self.phase(Phase::Thinking, "Connecting again");
                self.wait(2500)?;
            }
        }
        Ok(None)
    }

    pub fn result(&mut self, call: &Move, text: &str) {
        self.m.story.add(Turn::Tool { call_id: call.id.clone(), name: call.name.clone(), text: text.into() });
    }

    // ---- Asking ------------------------------------------------------------------------------------------------

    /// Whether the user says yes to it.
    pub fn approval(&mut self, category: Category, action: &str, detail: Option<String>, reason: &str) -> Result<bool, Off> {
        let id = uid();
        self.e.sh.lock().unwrap().approval = Some(Asked { id: id.clone(), said: None });
        self.e.live.change(|s| s.approval = Some(Approval { id, category, action: action.into(), detail, reason: reason.into() }));
        self.phase(Phase::Approval, "Waiting for your OK");
        let back = self.w.reveal();
        self.w.say(&format!("{action}? {reason}"), Aloud::Prompt);
        let yes = self.e.hear(&self.cut, |s| &mut s.approval).unwrap_or(false);
        self.w.hush();
        self.e.live.change(|s| s.approval = None);
        back();
        self.w.over(Over::Target { rect: None });
        Ok(yes)
    }

    pub fn ask(&mut self, text: &str, options: &[String]) -> Result<String, Off> {
        let id = uid();
        self.w.disarm();
        self.w.over(Over::Mode { mode: "asking" });
        self.e.live.say(Role::Agent, text, None, Vec::new());
        self.e.sh.lock().unwrap().question = Some(Asked { id: id.clone(), said: None });
        self.e.live.change(|s| s.question = Some(Question { id, text: text.into(), options: options.into() }));
        self.phase(Phase::Question, "Waiting for your answer");
        let back = self.w.reveal();
        self.w.say(text, Aloud::Prompt);
        let answer = self.e.hear(&self.cut, |s| &mut s.question).unwrap_or_default();
        self.w.hush();
        self.e.live.change(|s| s.question = None);
        back();
        self.check()?;
        self.w.arm()?;
        Ok(answer)
    }

    fn go_on(&mut self, question: &str) -> Result<(), Off> {
        let answer = self.ask(question, &["Keep going".into(), "Stop".into()])?;
        if re!(r"^(stop|no|cancel|quit)\b", "i").is(answer.trim()) {
            self.e.stop("Stopped.");
            return Err(Off::Cut);
        }
        Ok(())
    }

    // ---- Reporting ---------------------------------------------------------------------------------------------

    /// Ends a task that took no Claude.
    pub fn answered(&mut self, text: &str, fix: Option<Fix>) {
        self.m.story.said(text);
        self.e.live.say(Role::Agent, text, fix, Vec::new());
        self.w.say(text, Aloud::Answer);
        self.w.write(Entry { kind: "answer", text, ..Entry::default() });
    }

    pub fn log(&self, kind: &'static str, text: &str, outcome: &str) {
        let s = self.seen.as_ref();
        self.w.write(Entry { kind, text, outcome, app: s.and_then(|s| s.front.as_ref()).map_or("", |f| &f.app), picture: s.and_then(|s| s.images.first()).map(String::as_str) });
    }

    /// Whether the user gets a button to take it back. Opening something is no reason for one.
    pub fn undoable(&self) -> Option<Fix> {
        (self.undoing.is_none() && self.deeds.iter().any(|d| !d.gone && !d.text.starts_with("Opened "))).then_some(Fix::Undo)
    }

    fn stays(&self) -> String {
        self.undoing.as_ref().map_or(String::new(), |d| undo::stays(&d.deeds))
    }

    fn fail(&self, e: Off) {
        let (text, fix) = match e {
            Off::Cut => return,
            Off::Trouble(t) => {
                let until = self.e.live.see(|s| s.claude.until);
                let text = if t.kind == Kind::Limit && until > now() { format!("Your Claude limit is used up until {}.", say_when(until, now())) } else { t.words().into() };
                (text, (t.kind == Kind::SignedOut).then_some(Fix::Model))
            }
            Off::Said(s) => {
                let fix = re!("permission|allow|recording|monitoring", "i").is(&s).then_some(Fix::Permissions);
                (s, fix)
            }
        };
        self.e.live.say(Role::Error, &text, fix, Vec::new());
        self.w.write(Entry { kind: "error", text: &text, ..Entry::default() });
    }
}

/// A wait that is over only then.
#[derive(Clone, Copy)]
pub struct Ahead {
    pub how: Settling,
    pub until: Instant,
}

impl Ahead {
    pub fn left(&self) -> i64 {
        self.until.saturating_duration_since(Instant::now()).as_millis() as i64
    }
}

/// How the replay of something that worked before ended.
pub enum Replayed {
    /// Nothing is left to look at.
    Done,
    /// Claude has to go on.
    Open,
    Stuck(String),
}

#[derive(Default)]
struct Turns {
    /// Watching the screen and holding the mouse. What needs neither is done before that.
    started: bool,
    look: bool,
    empty: u32,
    stumbles: u32,
    note: String,
    limit: u32,
}

/// Two things that wait for something else than each other.
pub fn both<A: Send, B: Send>(a: impl FnOnce() -> A + Send, b: impl FnOnce() -> B + Send) -> (A, B) {
    std::thread::scope(|s| {
        let a = s.spawn(a);
        let b = b();
        (a.join().expect("the other half"), b)
    })
}
