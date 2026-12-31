//! One conversation with Claude: Claude Code, started without any tools of its own and kept open, so that each question
//! is on its way at once. It can only answer in words. Nothing of it is written to the disk.
use super::{
    cut::Cut,
    trouble::{Kind, Trouble},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    io::{BufRead, BufReader, Read, Write},
    path::PathBuf,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};

/// A program with what always goes with it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Program {
    pub exe: PathBuf,
    pub args: Vec<String>,
}

impl Program {
    /// Without a window, and without the settings and keys for Claude that happen to be set on this computer. Those are
    /// not meant for us, and a key would even cost money.
    pub fn command(&self, account: &std::path::Path) -> Command {
        let mut c = Command::new(&self.exe);
        c.args(&self.args);
        for (k, _) in std::env::vars_os() {
            let name = k.to_string_lossy().to_uppercase();
            if ["ANTHROPIC", "CLAUDE", "MAX_THINKING"].iter().any(|p| name.starts_with(p)) {
                c.env_remove(k);
            }
        }
        c.env("CLAUDE_CONFIG_DIR", account).env("DISABLE_AUTOUPDATER", "1").env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1");
        quiet(&mut c);
        c
    }
}

/// No black window comes up for it.
pub fn quiet(c: &mut Command) {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(c, 0x0800_0000);
    #[cfg(not(windows))]
    let _ = c;
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Window {
    pub utilization: f64,
    pub resets_at: f64,
}

/// How much of the plan is used, as the program reports it now and then.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Limits {
    pub status: String,
    pub resets_at: f64,
    /// Which limit this is about, such as "five_hour" or "seven_day_opus".
    pub rate_limit_type: String,
    pub is_using_overage: bool,
    pub unified_windows: HashMap<String, Window>,
}

/// What it says, line by line.
enum Heard {
    Line(Value),
    /// It has ended, with its last words.
    Over(String),
    Cut,
    Withdrawn,
}

/// Takes back a question that is being answered. The conversation goes on after it.
const WITHDRAW: &str = "{\"type\":\"control_request\",\"request_id\":\"withdraw\",\"request\":{\"subtype\":\"interrupt\"}}\n";
/// That takes a few milliseconds.
const WITHDRAWN: Duration = Duration::from_secs(2);

pub struct Session {
    /// The turns it was already told, by their numbers.
    pub told: HashSet<u64>,
    pub pictures: usize,
    /// Which model and effort this is. A conversation keeps both until its end.
    pub as_: String,
    /// Silence for this long means that the line is dead.
    silence: u64,
    child: Arc<Mutex<Child>>,
    stdin: Option<ChildStdin>,
    say: mpsc::Sender<Heard>,
    heard: mpsc::Receiver<Heard>,
    over: Option<String>,
}

impl Session {
    pub fn open(as_: String, silence: u64, mut command: Command, on_limits: impl Fn(Limits) + Send + 'static) -> Result<Session, Trouble> {
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| Trouble::new(Kind::Stopped, &e.to_string()))?;
        let (say, heard) = mpsc::channel();
        let (stdin, stdout, stderr) = (child.stdin.take(), child.stdout.take().unwrap(), child.stderr.take().unwrap());
        let last = Arc::new(Mutex::new(String::new()));
        let words = last.clone();
        let complaints = std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok).filter(|l| !l.trim().is_empty()) {
                *words.lock().unwrap() = line.trim().chars().rev().take(400).collect::<Vec<_>>().into_iter().rev().collect();
            }
        });
        let child = Arc::new(Mutex::new(child));
        let (out, ends) = (say.clone(), child.clone());
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).split(b'\n').map_while(Result::ok) {
                let Ok(v) = serde_json::from_slice::<Value>(&line) else { continue };
                if v["type"] == "rate_limit_event"
                    && let Ok(l) = Limits::deserialize(&v["rate_limit_info"])
                {
                    on_limits(l);
                }
                if out.send(Heard::Line(v)).is_err() {
                    break;
                }
            }
            let _ = complaints.join();
            let code = ends.lock().unwrap().wait().ok().and_then(|s| s.code());
            let words = std::mem::take(&mut *last.lock().unwrap());
            let _ = out.send(Heard::Over(if words.is_empty() { format!("It ended with code {}.", code.map_or("null".into(), |c| c.to_string())) } else { words }));
        });
        Ok(Session { told: HashSet::new(), pictures: 0, as_, silence, child, stdin, say, heard, over: None })
    }

    /// Whether it has ended by itself or was stopped.
    pub fn ended(&mut self) -> bool {
        // Between two questions nobody else reads what it says.
        while let Ok(h) = self.heard.try_recv() {
            if let Heard::Over(why) = h {
                self.over = Some(why);
            }
        }
        self.over.is_some()
    }

    /// At once: an answer nobody waits for would still count towards the limit.
    pub fn stop(&mut self) {
        self.over.get_or_insert_default();
        self.stdin = None;
        // The thread that waits for its end holds the lock only once its output is over, and then there is nothing to stop.
        if let Ok(mut c) = self.child.try_lock() {
            let _ = c.kill();
        }
    }

    /// The whole answer. A question that was cut off ends the conversation: the next one starts anew. After one that was
    /// only withdrawn it goes on, and there is no answer.
    pub fn ask(&mut self, content: &[Value], cut: &Cut, withdraw: &Cut, on_text: &mut dyn FnMut(&str)) -> Result<Option<String>, Trouble> {
        if self.ended() {
            return Err(Trouble::new(Kind::Stopped, self.over.as_deref().unwrap_or("")));
        }
        let r = self.answer(content, cut, withdraw, on_text);
        if r.is_err() {
            self.stop();
        }
        r
    }

    fn answer(&mut self, content: &[Value], cut: &Cut, withdraw: &Cut, on_text: &mut dyn FnMut(&str)) -> Result<Option<String>, Trouble> {
        let mut question = json!({"type": "user", "message": {"role": "user", "content": content}}).to_string();
        question.push('\n');
        // Big files take a while to get there and to be read: 10 s for every million characters.
        let extra = question.len().saturating_sub(1_000_000) as u64 / 100;
        let say = self.say.clone();
        let _telling = cut.tell(move || drop(say.send(Heard::Cut)));
        let say = self.say.clone();
        let _too = withdraw.tell(move || drop(say.send(Heard::Withdrawn)));
        if cut.is() {
            return Err(Kind::Aborted.into());
        }
        // It may not read everything before it has something to say, so somebody else hands it over.
        if let Some(mut to) = self.stdin.take() {
            let (tx, back) = mpsc::channel();
            std::thread::spawn(move || {
                // Writing to a program that has just ended fails, and its end is told anyway.
                let _ = to.write_all(question.as_bytes()).and_then(|()| to.flush());
                let _ = tx.send(to);
            });
            let mut line = None;
            let r = self.listen(extra, on_text, withdraw, &mut || {
                line = back.recv_timeout(Duration::from_secs(1)).ok();
                line.as_mut().is_some_and(|to: &mut ChildStdin| to.write_all(WITHDRAW.as_bytes()).and_then(|()| to.flush()).is_ok())
            });
            self.stdin = line.or_else(|| back.recv_timeout(Duration::from_secs(1)).ok());
            return r;
        }
        Err(Kind::Stopped.into())
    }

    fn listen(&mut self, extra: u64, on_text: &mut dyn FnMut(&str), withdraw: &Cut, take_back: &mut dyn FnMut() -> bool) -> Result<Option<String>, Trouble> {
        // Once it is withdrawn: whether that was heard, and whether the answer has ended.
        let mut back: Option<(bool, bool)> = None;
        let (mut why, mut until) = (String::new(), Instant::now() + Duration::from_millis(self.silence + extra));
        loop {
            let Ok(h) = self.heard.recv_timeout(until.saturating_duration_since(Instant::now())) else {
                return Err(Trouble::new(Kind::Offline, "No answer came."));
            };
            let e = match h {
                Heard::Line(e) => e,
                Heard::Cut => return Err(Kind::Aborted.into()),
                // It may be about the question before, which was answered at the same moment.
                Heard::Withdrawn if !withdraw.is() || back.is_some() => continue,
                Heard::Withdrawn => {
                    if !take_back() {
                        return Err(Kind::Stopped.into());
                    }
                    (back, until) = (Some((false, false)), Instant::now() + WITHDRAWN);
                    continue;
                }
                Heard::Over(words) => {
                    let t = Trouble::new(Trouble::read(&format!("{why} {words}")), &words);
                    self.over = Some(words);
                    return Err(t);
                }
            };
            if let Some((heard, ended)) = &mut back {
                *heard |= e["type"] == "control_response" && e["response"]["request_id"] == "withdraw";
                *ended |= e["type"] == "result";
                if *heard && *ended {
                    return Ok(None);
                }
                continue;
            }
            if e["type"] == "stream_event" {
                if let Some(t) = e["event"]["delta"]["text"].as_str().filter(|_| e["event"]["delta"]["type"] == "text_delta") {
                    // What is done meanwhile takes its time, and that is not silence.
                    on_text(t);
                }
                until = Instant::now() + Duration::from_millis(self.silence);
            }
            let error = &e["error"];
            if e["type"] == "assistant" && !error.is_null() {
                why = error.as_str().map_or_else(|| error.to_string(), Into::into);
            }
            // Left alone it tries for minutes. Better to say so soon.
            if e["subtype"] == "api_retry" && e["attempt"].as_u64().unwrap_or(1) >= 2 {
                return Err(Trouble::new(Kind::Offline, error.as_str().unwrap_or("")));
            }
            if e["type"] == "result" {
                let said = e["result"].as_str().unwrap_or("");
                return if e["is_error"] == true { Err(Trouble::new(Trouble::read(&format!("{why} {said}")), said)) } else { Ok(Some(said.into())) };
            }
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Runs it to its end, at most for this long, and gives back what it said.
pub fn run(mut c: Command, most: Duration) -> Option<String> {
    let mut child = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut out = child.stdout.take()?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut s = String::new();
        let _ = out.read_to_string(&mut s);
        let _ = tx.send(s);
    });
    let said = rx.recv_timeout(most).ok();
    let _ = child.kill();
    let _ = child.wait();
    said
}
