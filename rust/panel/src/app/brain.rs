//! Claude as the brain behind Glyphs, through the user's own Claude plan. The unchanged Claude Code from Anthropic does
//! the talking, in the background, and the user signs in on Anthropic's own page. Glyphs never sees a password or key.
use super::{
    cut::Cut,
    download::{self, Fault, Remote, download, present},
    later::{Later, after},
    session::{Limits, Program, Session, run},
    trouble::{Kind, Trouble},
    web::Web,
};
use crate::mind::{
    clock::now,
    models::{self, EFFORTS, Model, ONLY_WORDS, family, included, known, silence},
    prefs::Effort,
    story::{Move, Turn},
    talk::{Moves, Reply, announced, instructions, read, tell},
};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Condvar, Mutex, Weak},
    time::{Duration, Instant},
};

/// One that has waited for so long is replaced by a fresh one.
const STALE: Duration = Duration::from_secs(3 * 3600);
/// Every picture stays in the conversation. Beyond this many it starts anew, with the story so far in words.
const PICTURES: usize = 40;
/// Glyphs never runs into use that costs extra, so it stops a hair before the end.
const FULL: f64 = 0.99;
/// New models turn up while Glyphs runs for weeks.
const DAY_MS: i64 = 24 * 3_600_000;
/// What feels slow for the first move of an answer, and of how many answers that is judged.
const SLOW_MS: u64 = 2500;
const ENOUGH: usize = 4;

/// What the interface shows of it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct State {
    pub status: &'static str,
    pub plan: String,
    pub done: u64,
    pub total: u64,
    pub error: String,
    /// The limit of the plan is used up until then. 0 when it is not.
    pub until: i64,
    pub models: Vec<Shown>,
    pub model: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Shown {
    pub id: String,
    pub name: String,
    pub older: bool,
    pub efforts: Vec<Effort>,
}

/// What to choose instead when the chosen one keeps the user waiting.
#[derive(Clone, Debug, PartialEq)]
pub struct Quicker {
    pub as_: String,
    pub now: String,
    pub seconds: u64,
    pub name: String,
}

pub struct Options {
    pub dir: PathBuf,
    pub web: Arc<dyn Web>,
    pub on_state: Box<dyn Fn(State) + Send + Sync>,
    /// Which Claude, and how hard it thinks.
    pub choice: Box<dyn Fn() -> (String, Effort) + Send + Sync>,
    /// Whether one is kept ready even while nobody asks for anything. Otherwise it is closed after a while.
    pub stay: bool,
    pub idle_ms: u64,
    /// Only tests replace the program.
    pub program: Option<Program>,
}

struct Job {
    cut: Cut,
    signing_in: bool,
}

#[derive(Default)]
struct Inner {
    job: Option<Job>,
    plan: String,
    signed_in: bool,
    /// Whether somebody is signed in is being found out.
    asking: bool,
    error: String,
    until: i64,
    /// Set when only this model is at its limit, not the whole plan.
    held_for: Option<String>,
    /// Every model Claude Code knows of, once it has said so.
    found: Vec<Model>,
    found_at: i64,
    shown_at: Option<Instant>,
    /// The conversation of the running task, and one that is ready for the next.
    session: Option<Session>,
    /// It is being asked right now, and not here.
    lent: bool,
    spare: Option<(Session, Instant)>,
    idle: Option<Later>,
    /// How long the first move of each of the last answers took, with the model and effort in use.
    pace: (String, Vec<u64>),
    /// Tells the interface when the limit is over.
    again: Option<Later>,
}

pub struct Brain {
    o: Options,
    file: Option<Remote>,
    me: Weak<Brain>,
    in_: Mutex<Inner>,
    settled: Condvar,
}

fn system() -> (&'static str, &'static str) {
    let os = if cfg!(windows) { "win32" } else if cfg!(target_os = "macos") { "darwin" } else { "linux" };
    (os, if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" })
}

impl Brain {
    pub fn new(o: Options) -> Arc<Brain> {
        let (os, arch) = system();
        let file = models::package(os, arch).map(|(url, name, size, sum)| Remote { name, url, size, sum: sum.into() });
        Arc::new_cyclic(|me| Brain { o, file, me: me.clone(), in_: Mutex::default(), settled: Condvar::new() })
    }

    /// What it does by itself later on, unless it is gone by then.
    fn then(&self, ms: u64, f: impl FnOnce(&Brain) + Send + 'static) -> Later {
        let me = self.me.clone();
        after(ms, move || {
            if let Some(b) = me.upgrade() {
                f(&b);
            }
        })
    }

    fn aside(&self, f: impl FnOnce(&Brain) + Send + 'static) {
        self.then(0, f).surely();
    }

    // ---- What is here ----------------------------------------------------------------------------------------

    fn folder(&self) -> PathBuf {
        self.o.dir.join(format!("claude-{}", models::VERSION))
    }
    fn archive(&self) -> PathBuf {
        self.o.dir.join(self.file.as_ref().map_or("none", |f| &f.name))
    }
    fn account(&self) -> PathBuf {
        self.o.dir.join("account")
    }

    fn program(&self) -> Option<Program> {
        self.o.program.clone().or_else(|| {
            let exe = download::find(&self.folder(), if cfg!(windows) { "claude.exe" } else { "claude" })?;
            Some(Program { exe, args: Vec::new() })
        })
    }

    pub fn state(&self) -> State {
        self.state_of(&self.in_.lock().unwrap())
    }

    fn state_of(&self, i: &Inner) -> State {
        let status = match &i.job {
            _ if self.file.is_none() => "unsupported",
            Some(j) if j.signing_in => "signing-in",
            Some(_) => "installing",
            None if self.program().is_none() => "absent",
            None if i.signed_in => "ready",
            None if i.asking => "checking",
            None => "signed-out",
        };
        let models = Self::models(i);
        State {
            status,
            plan: i.plan.clone(),
            done: self.file.as_ref().map_or(0, |f| present(f, &self.archive())),
            total: self.file.as_ref().map_or(0, |f| f.size),
            error: i.error.clone(),
            until: i.until,
            model: self.model(i).id,
            models: models.into_iter().map(|m| Shown { id: m.id, name: m.name, older: m.older, efforts: m.efforts }).collect(),
        }
    }

    /// What the plan includes, and nothing that would cost extra.
    fn models(i: &Inner) -> Vec<Model> {
        let all = if i.found.is_empty() { known() } else { i.found.clone() };
        all.into_iter().filter(|m| included(&m.id, &i.plan)).collect()
    }

    /// The chosen one. If it is not there (anymore), the newest of its kind, or else Opus.
    fn model(&self, i: &Inner) -> Model {
        let (models, (chosen, _)) = (Self::models(i), (self.o.choice)());
        let one = |id: &str| models.iter().find(|m| m.id == id).cloned();
        one(&chosen).or_else(|| one(family(&chosen))).or_else(|| one("opus")).or_else(|| models.first().cloned()).unwrap_or_else(|| known().remove(0))
    }

    /// The chosen effort, or the next lower one this model has.
    fn effort(&self, i: &Inner) -> Option<Effort> {
        let (efforts, (_, chosen)) = (self.model(i).efforts, (self.o.choice)());
        let place = |e: &Effort| EFFORTS.iter().position(|x| x == e);
        efforts.iter().rev().find(|e| place(e) <= place(&chosen)).or(efforts.first()).copied()
    }

    fn as_(&self, i: &Inner) -> String {
        let effort = self.effort(i).and_then(|e| serde_json::to_value(e).ok());
        format!("{}/{}", self.model(i).is, effort.as_ref().and_then(Value::as_str).unwrap_or(""))
    }

    /// The one that makes its first move soonest, with low effort. Measured, and not the smallest: that one thinks for
    /// longer first.
    fn quickest_of(i: &Inner) -> Option<Model> {
        let all = Self::models(i);
        ["opus", "sonnet"].iter().filter_map(|id| all.iter().find(|m| m.id == *id)).find(|m| m.efforts.contains(&Effort::Low)).cloned()
    }

    pub fn quickest(&self) -> Option<Model> {
        Self::quickest_of(&self.in_.lock().unwrap())
    }

    /// None while it is quick, and when there is nothing quicker.
    pub fn quicker(&self) -> Option<Quicker> {
        let i = self.in_.lock().unwrap();
        let ((as_, ms), best) = (&i.pace, Self::quickest_of(&i)?);
        if *as_ != self.as_(&i) || ms.len() < ENOUGH || *as_ == format!("{}/low", best.is) {
            return None;
        }
        let mut ms = ms.clone();
        ms.sort_unstable();
        let usual = ms[ms.len() / 2];
        (usual >= SLOW_MS).then(|| Quicker { as_: as_.clone(), now: self.model(&i).name, seconds: (usual + 500) / 1000, name: best.name })
    }

    /// Tells the interface.
    fn show(&self, done: Option<u64>) {
        let s = {
            let mut i = self.in_.lock().unwrap();
            i.shown_at = Some(Instant::now());
            self.state_of(&i)
        };
        (self.o.on_state)(State { done: done.unwrap_or(s.done), ..s });
    }

    /// The user chose another model or effort. A running task goes on with it from its next step.
    pub fn changed(&self) {
        let stale = {
            let mut i = self.in_.lock().unwrap();
            if i.held_for.as_deref().is_some_and(|f| f != family(&self.model(&i).id)) {
                i.until = 0;
                i.held_for = None;
            }
            let as_ = self.as_(&i);
            i.spare.take_if(|s| s.0.as_ != as_).is_some()
        };
        if stale {
            self.wake();
        }
        self.show(None);
    }

    // ---- Connecting ------------------------------------------------------------------------------------------

    /// Finds out whether somebody is signed in.
    pub fn refresh(&self) {
        {
            let mut i = self.in_.lock().unwrap();
            i.signed_in = false;
            if i.asking {
                return;
            }
            i.asking = true;
        }
        self.show(None);
        let said = self.program().and_then(|p| {
            let mut c = p.command(&self.account());
            c.args(["auth", "status"]);
            // Signed out is reported as a failure, with the same answer.
            serde_json::from_str::<Value>(&run(c, Duration::from_secs(20))?).ok()
        });
        let signed_in = {
            let mut i = self.in_.lock().unwrap();
            let s = said.unwrap_or_default();
            i.signed_in = s["loggedIn"] == true && s["authMethod"] == "claude.ai";
            i.plan = if i.signed_in { s["subscriptionType"].as_str().unwrap_or("").into() } else { String::new() };
            i.asking = false;
            i.signed_in
        };
        self.settled.notify_all();
        self.show(None);
        if signed_in {
            self.aside(Brain::find);
        }
    }

    /// Once it is known whether somebody is signed in.
    pub fn settled(&self) {
        let _done = self.settled.wait_while(self.in_.lock().unwrap(), |i| i.asking);
    }

    /// Looks which models there are. Until that is known, and when it fails, the usual ones are offered.
    fn find(&self) {
        let Some(p) = self.program() else { return };
        {
            let mut i = self.in_.lock().unwrap();
            if now() - i.found_at < DAY_MS {
                return;
            }
            i.found_at = now();
        }
        let found = self.ask_models(&p).unwrap_or_default();
        {
            let mut i = self.in_.lock().unwrap();
            if found.is_empty() {
                // Soon again.
                i.found_at = now() - DAY_MS + 600_000;
                return;
            }
            if !i.signed_in {
                return;
            }
            i.found = found;
        }
        self.changed();
    }

    /// Asks Claude Code which models there are for this account. That is only a greeting: no model is asked, and nothing
    /// counts towards the limit.
    fn ask_models(&self, p: &Program) -> Option<Vec<Model>> {
        use std::io::{BufRead, BufReader, Write};
        let mut c = p.command(&self.account());
        // Only then does it fetch the list from Anthropic. Otherwise it knows no more than when it was made.
        c.env_remove("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC").env("DISABLE_ERROR_REPORTING", "1");
        c.arg("-p").args(ONLY_WORDS).current_dir(self.nowhere());
        let mut child = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
        let (mut to, from) = (child.stdin.take()?, child.stdout.take()?);
        let child = Arc::new(Mutex::new(child));
        let late = child.clone();
        let _late = after(20_000, move || drop(late.lock().unwrap().kill()));
        let _ = writeln!(to, "{}", json!({"type": "control_request", "request_id": "models", "request": {"subtype": "initialize"}}));
        let found = BufReader::new(from).split(b'\n').map_while(Result::ok).find_map(|l| {
            let e: Value = serde_json::from_slice(&l).ok()?;
            (e["type"] == "control_response").then(|| models::read(&e["response"]["response"]["models"]))
        });
        let mut child = child.lock().unwrap();
        let _ = child.kill();
        let _ = child.wait();
        found
    }

    /// An empty folder to work in: there is nothing it could pick up.
    fn nowhere(&self) -> PathBuf {
        let d = self.o.dir.join("empty");
        let _ = fs::create_dir_all(&d);
        d
    }

    /// Fetches Claude Code if it is not here, then opens Anthropic's page to sign in. Takes as long as the user does.
    pub fn connect(&self) {
        let cut = Cut::default();
        {
            let mut i = self.in_.lock().unwrap();
            if i.job.is_some() || self.file.is_none() || i.signed_in {
                drop(i);
                return self.show(None);
            }
            i.job = Some(Job { cut: cut.clone(), signing_in: false });
            i.error.clear();
        }
        self.show(None);
        let r = self.connecting(&cut);
        {
            let mut i = self.in_.lock().unwrap();
            if let Err(Some(why)) = r {
                i.error = why;
            } else if r.is_ok() && !i.signed_in && !cut.is() {
                i.error = "The sign-in was not finished. Try again.".into();
            }
            i.job = None;
        }
        self.show(None);
    }

    fn connecting(&self, cut: &Cut) -> Result<(), Fault> {
        let odd = |e: std::io::Error| Some(format!("Connecting did not work. {e}"));
        fs::create_dir_all(self.account()).map_err(odd)?;
        if self.program().is_none() {
            self.install(cut)?;
        }
        if let Some(j) = &mut self.in_.lock().unwrap().job {
            j.signing_in = true;
        }
        self.show(None);
        // The program opens the browser itself and ends when the user is done there.
        let mut c = self.program().ok_or(Fault::None)?.command(&self.account());
        let mut child = c.args(["auth", "login", "--claudeai"]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(odd)?;
        let end = Instant::now() + Duration::from_secs(300);
        while child.try_wait().map_err(odd)?.is_none() {
            if cut.sleep(150).is_err() || Instant::now() > end {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        cut.check().map_err(|_| Fault::None)?;
        self.refresh();
        Ok(())
    }

    pub fn cancel(&self) {
        let cut = self.in_.lock().unwrap().job.as_ref().map(|j| j.cut.clone());
        if let Some(c) = cut {
            c.cut();
        }
    }

    /// Signs out and removes everything this put there.
    pub fn disconnect(&self) {
        self.cancel();
        self.stop();
        if let Some(p) = self.program() {
            let mut c = p.command(&self.account());
            c.args(["auth", "logout"]);
            run(c, Duration::from_secs(20));
        }
        for d in [self.folder(), download::part_of(&self.folder()), self.account(), self.o.dir.join("empty")] {
            download::clear(&d);
        }
        for f in [self.archive(), download::part_of(&self.archive())] {
            let _ = fs::remove_file(f);
        }
        {
            let mut i = self.in_.lock().unwrap();
            let job = i.job.take();
            *i = Inner { job, ..Inner::default() };
        }
        self.show(None);
    }

    fn install(&self, cut: &Cut) -> Result<(), Fault> {
        let f = self.file.as_ref().ok_or(Fault::None)?;
        if download::room(&self.o.dir) < 1_500_000_000 {
            return Err(Some("This needs 1.5 GB of free disk space.".into()));
        }
        let archive = self.archive();
        download(f, &archive, &*self.o.web, cut, &mut |have| {
            if self.in_.lock().unwrap().shown_at.is_none_or(|t| t.elapsed().as_millis() > 250) {
                self.show(Some(have));
            }
        })?;
        settle_in(&archive, &self.folder()).map_err(|_| Some("Claude Code could not be unpacked.".to_string()))?;
        if self.program().is_none() {
            return Err(Some("Claude Code could not be unpacked.".into()));
        }
        let _ = fs::remove_file(archive);
        Ok(())
    }

    // ---- Asking ------------------------------------------------------------------------------------------------

    fn open(&self, i: &Inner) -> Result<Session, Trouble> {
        let p = self.program().ok_or(Kind::SignedOut)?;
        let effort = self.effort(i);
        let mut c = p.command(&self.account());
        c.arg("-p").args(ONLY_WORDS).args(["--include-partial-messages", "--model", &self.model(i).is]);
        if let Some(e) = effort.and_then(|e| serde_json::to_value(e).ok()) {
            c.args(["--effort", e.as_str().unwrap_or("low")]);
        }
        c.arg("--system-prompt").arg(instructions(system().0)).current_dir(self.nowhere());
        let me = self.me.clone();
        Session::open(self.as_(i), silence(effort.unwrap_or(Effort::High)), c, move |l| {
            if let Some(b) = me.upgrade() {
                b.limits(&l);
            }
        })
    }

    fn limits(&self, l: &Limits) {
        {
            let mut i = self.in_.lock().unwrap();
            // The plan has limits for other models too. Those say nothing about this one.
            let family = family(&self.model(&i).id).to_string();
            let mut own = vec![format!("five_hour_{family}"), format!("seven_day_{family}")];
            if family == "fable" {
                own.push("seven_day_overage_included".into());
            }
            let all = ["five_hour".to_string(), "seven_day".into()];
            let full = l.unified_windows.iter().find(|(n, w)| (all.contains(n) || own.contains(n)) && w.utilization >= FULL);
            if l.status != "rejected" && !l.is_using_overage && full.is_none() {
                return;
            }
            let name = full.map_or(&l.rate_limit_type, |f| f.0);
            let resets = (full.map(|f| f.1.resets_at).filter(|r| *r > 0.0).unwrap_or(l.resets_at) * 1000.0) as i64;
            i.until = if resets > now() { resets } else { now() + 15 * 60_000 };
            i.held_for = own.contains(name).then_some(family);
            i.again = Some(self.then((i.until - now()).max(0) as u64 + 500, |b| b.show(None)));
        }
        self.show(None);
    }

    /// What to do next. `turns` is the whole conversation; Claude is told only what is new to it. `on_move` gets each move
    /// while the answer is still being written. `withdraw` takes the question back, and the conversation goes on.
    pub fn next(&self, turns: &[(u64, Turn)], taught: &[String], cut: &Cut, withdraw: &Cut, on_next: &mut dyn FnMut(&str), on_move: &mut dyn FnMut(&Move)) -> Result<Reply, Trouble> {
        if self.in_.lock().unwrap().until > now() {
            return Err(Kind::Limit.into());
        }
        if !self.o.web.online() {
            return Err(Kind::Offline.into());
        }
        let mut session = {
            let mut i = self.in_.lock().unwrap();
            i.idle = None;
            let as_ = self.as_(&i);
            let old = i.session.take().filter(|s| s.as_ == as_ && s.pictures < PICTURES);
            let s = match old.map(|mut s| (s.ended(), s)) {
                Some((false, s)) => s,
                _ => match Self::ready(&mut i, &as_) {
                    Some(s) => s,
                    None => self.open(&i)?,
                },
            };
            i.lent = true;
            s
        };
        let fresh = session.told.is_empty();
        let content = tell(turns.iter().filter(|t| !session.told.contains(&t.0)).map(|t| &t.1), fresh, if fresh { taught } else { &[] });
        session.told.extend(turns.iter().map(|t| t.0));
        session.pictures += content.iter().filter(|c| c["type"] != "text").count();
        let (mut heard, mut shown, mut first, mut moves, asked) = (String::new(), false, None, Moves::default(), Instant::now());
        let r = session.ask(&content, cut, withdraw, &mut |more| {
            heard.push_str(more);
            if !shown {
                let what = announced(&heard);
                if !what.is_empty() {
                    shown = true;
                    on_next(&what);
                }
            }
            for m in moves.hear(more) {
                first.get_or_insert_with(|| asked.elapsed());
                on_move(&m);
            }
        });
        let (as_, took) = (session.as_.clone(), first.unwrap_or_else(|| asked.elapsed()).as_millis() as u64);
        let mut i = self.in_.lock().unwrap();
        // Everything may have been closed meanwhile.
        if std::mem::take(&mut i.lent) {
            i.session = Some(session);
        }
        match r {
            Ok(None) => Err(Kind::Aborted.into()),
            Ok(Some(said)) => {
                if i.pace.0 != as_ {
                    i.pace = (as_, Vec::new());
                }
                i.pace.1.push(took);
                let n = i.pace.1.len().saturating_sub(8);
                i.pace.1.drain(..n);
                let mut reply = read(&said);
                // The ones that were handed over already keep their names.
                let rest = reply.calls.split_off(moves.calls.len().min(reply.calls.len()));
                reply.calls = moves.calls;
                reply.calls.extend(rest);
                Ok(reply)
            }
            Err(t) => {
                let limited = i.until > now();
                if t.kind == Kind::SignedOut {
                    i.signed_in = false;
                }
                drop(i);
                match t.kind {
                    Kind::Limit if !limited => self.limits(&Limits { status: "rejected".into(), ..Limits::default() }),
                    Kind::SignedOut => self.show(None),
                    _ => {}
                }
                Err(t)
            }
        }
    }

    /// The one that was started ahead, if it is still what the user wants.
    fn ready(i: &mut Inner, as_: &str) -> Option<Session> {
        let (mut s, _) = i.spare.take()?;
        (s.as_ == as_ && !s.ended()).then_some(s)
    }

    /// Starts it while the user is still typing or taking a breath.
    pub fn wake(&self) {
        let mut i = self.in_.lock().unwrap();
        if self.state_of(&i).status != "ready" || i.session.is_some() || i.lent {
            return;
        }
        let (as_, since) = (self.as_(&i), i.spare.as_ref().map(|s| s.1));
        i.spare = match (Self::ready(&mut i, &as_), since) {
            (Some(s), Some(t)) => Some((s, t)),
            _ => self.open(&i).ok().map(|s| (s, Instant::now())),
        };
        // It is closed when nobody has needed it for long, or kept fresh.
        i.idle = Some(self.then(self.o.idle_ms, |b| {
            if !b.o.stay {
                return b.stop();
            }
            let old = b.in_.lock().unwrap().spare.as_ref().is_some_and(|s| s.1.elapsed() > STALE);
            if old { b.renew() } else { b.wake() }
        }));
        drop(i);
        self.aside(Brain::find);
    }

    /// The one that is ready may have lost its connection, for example because the computer has slept.
    pub fn renew(&self) {
        let had = self.in_.lock().unwrap().spare.take().is_some();
        if had {
            self.wake();
        }
    }

    /// The task is over. The next one gets a conversation of its own, which keeps the use of the plan low.
    pub fn rest(&self) {
        let had = self.in_.lock().unwrap().session.take().is_some();
        if had {
            self.wake();
        }
    }

    pub fn stop(&self) {
        let mut i = self.in_.lock().unwrap();
        i.idle = None;
        i.lent = false;
        i.session = None;
        i.spare = None;
    }
}

/// Unpacks it beside its place first, so that what is in its place is whole.
pub fn settle_in(archive: &Path, folder: &Path) -> std::io::Result<()> {
    let into = download::part_of(folder);
    download::clear(&into);
    fs::create_dir_all(&into)?;
    download::unpack(archive, &into)?;
    download::clear(folder);
    fs::rename(into, folder)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{download::tests::folder, web::Page};

    struct Nothing;
    impl Web for Nothing {
        fn get(&self, _: &str, _: u64) -> std::io::Result<Page> {
            panic!("nothing may be fetched")
        }
    }

    /// The same stand-in for Claude Code that the other tests use. It runs with Node.js, which is not everywhere.
    fn rig(name: &str, model: &str) -> Option<(Arc<Brain>, PathBuf)> {
        std::process::Command::new("node").arg("--version").output().ok()?;
        let dir = folder(name);
        fs::create_dir_all(dir.join("account")).unwrap();
        fs::write(dir.join("account/signed-in"), "").unwrap();
        let fake = concat!(env!("CARGO_MANIFEST_DIR"), "/../../test/unit/fake-claude.mjs");
        let model = model.to_string();
        let b = Brain::new(Options {
            dir: dir.clone(),
            web: Arc::new(Nothing),
            on_state: Box::new(|_| {}),
            choice: Box::new(move || (model.clone(), Effort::Low)),
            stay: false,
            idle_ms: 600_000,
            program: Some(Program { exe: "node".into(), args: vec![fake.into()] }),
        });
        b.refresh();
        Some((b, dir))
    }

    fn user(n: u64, text: &str) -> (u64, Turn) {
        (n, Turn::User { text: text.into(), files: Vec::new() })
    }

    fn ask(b: &Brain, turns: &[(u64, Turn)]) -> Result<String, Kind> {
        b.next(turns, &[], &Cut::default(), &Cut::default(), &mut |_| {}, &mut |_| {}).map(|r| r.text).map_err(|t| t.kind)
    }

    /// Fetches Claude Code for this system and starts it, without anybody signed in.
    #[test]
    #[ignore = "it fetches 200 MB"]
    fn for_real_claude_code_starts() {
        let dir = folder("brain-real");
        fs::create_dir_all(dir.join("account")).unwrap();
        let b = Brain::new(Options { dir: dir.clone(), web: Arc::new(crate::app::web::Net), on_state: Box::new(|_| {}), choice: Box::new(|| ("opus".into(), Effort::Low)), stay: false, idle_ms: 600_000, program: None });
        assert_eq!(b.state().status, "absent");
        let now = Instant::now();
        b.install(&Cut::default()).unwrap();
        println!("fetched after {:.1?}", now.elapsed());
        let out = b.program().unwrap().command(&b.account()).arg("--version").output().unwrap();
        println!("{}", String::from_utf8_lossy(&out.stdout));
        assert!(out.status.success());
        b.refresh();
        assert_eq!(b.state().status, "signed-out");
        b.stop();
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_conversation_hears_only_what_is_new() {
        let Some((b, dir)) = rig("brain-story", "opus") else { return };
        assert_eq!((b.state().status, b.state().plan.as_str()), ("ready", "pro"));
        let mut turns = vec![user(1, "one")];
        assert_eq!(ask(&b, &turns), Ok("1: 0 pictures, User: one".into()));
        turns.push(user(2, "two"));
        assert_eq!(ask(&b, &turns), Ok("2: 0 pictures, User: two".into()));
        // The next task begins from nothing, and with the one that was made ready.
        b.rest();
        assert_eq!(ask(&b, &turns), Ok("1: 0 pictures, User: one\nUser: two".into()));
        b.stop();
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn trouble_is_told_apart() {
        let Some((b, dir)) = rig("brain-trouble", "opus") else { return };
        assert_eq!(ask(&b, &[user(1, "CRASH")]), Err(Kind::Stopped));
        assert_eq!(ask(&b, &[user(2, "OFFLINE")]), Err(Kind::Offline));
        // The limit of another model says nothing about this one, unless it is this one.
        assert!(ask(&b, &[user(3, "OTHERS")]).is_ok());
        assert!(b.state().until > now());
        assert_eq!(ask(&b, &[user(4, "more")]), Err(Kind::Limit));
        b.in_.lock().unwrap().until = 0;
        assert_eq!(ask(&b, &[user(5, "EXPIRED")]), Err(Kind::SignedOut));
        assert_eq!(b.state().status, "signed-out");
        b.stop();
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_question_can_be_withdrawn() {
        let Some((b, dir)) = rig("brain-back", "opus") else { return };
        let (withdraw, begun) = (Cut::default(), Instant::now());
        let other = withdraw.clone();
        after(300, move || other.cut()).surely();
        let mut turns = vec![user(1, "SILENT")];
        assert_eq!(b.next(&turns, &[], &Cut::default(), &withdraw, &mut |_| {}, &mut |_| {}).unwrap_err().kind, Kind::Aborted);
        assert!(begun.elapsed().as_secs() < 5);
        // It is still the same conversation, which hears only what is new.
        turns.push(user(2, "two"));
        assert_eq!(ask(&b, &turns), Ok("2: 0 pictures, User: two".into()));
        b.stop();
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn it_can_be_broken_off() {
        let Some((b, dir)) = rig("brain-cut", "sonnet") else { return };
        let (cut, begun) = (Cut::default(), Instant::now());
        let other = cut.clone();
        after(300, move || other.cut()).surely();
        let r = b.next(&[user(1, "SILENT")], &[], &cut, &Cut::default(), &mut |_| {}, &mut |_| {});
        assert_eq!(r.unwrap_err().kind, Kind::Aborted);
        assert!(begun.elapsed().as_secs() < 10);
        // What it is started with: no tools, and no keys of the user.
        let said = ask(&b, &[user(2, "ARGS")]).unwrap();
        let v: Value = serde_json::from_str(&said).unwrap();
        let args: Vec<&str> = v["args"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        assert!(args.windows(2).any(|w| w == ["--tools", ""]) && args.windows(2).any(|w| w == ["--model", "claude-sonnet-5-6"]));
        assert_eq!(v["env"], json!(["CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "CLAUDE_CONFIG_DIR"]));
        b.stop();
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn models_come_from_the_program() {
        let Some((b, dir)) = rig("brain-models", "claude-opus-4-6") else { return };
        for _ in 0..100 {
            if b.state().models.len() > 4 {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let s = b.state();
        assert_eq!((s.model.as_str(), s.models.iter().any(|m| m.id.contains("fable"))), ("claude-opus-4-6", false));
        assert_eq!(b.quickest().map(|m| m.id), Some("opus".into()));
        b.disconnect();
        assert_eq!(b.state().status, "signed-out");
        let _ = fs::remove_dir_all(dir);
    }
}
