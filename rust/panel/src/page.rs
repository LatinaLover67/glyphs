//! What the settings say: every section with its rows, made anew from the settings and the state of the app.
use crate::paint::Rgba;
use serde_json::{Value, json};
use std::collections::HashMap;

/// What happens when something is used.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Save(Value),
    Call(&'static str, Vec<Value>),
    Both(Vec<Act>),
    /// Opens or closes a fold, or goes to a section.
    Fold(String),
    Go(&'static str),
    /// Shows the list of what can be chosen.
    List,
    /// Waits for a key to be pressed.
    Record,
    Type,
    /// A place on the line of all colours. True for the one of the cursor.
    Hue(bool),
}

#[derive(Clone, Debug)]
pub struct Choice {
    pub text: String,
    pub note: String,
    pub act: Act,
}

pub enum Control {
    Switch(bool, Act),
    Pick(Vec<Choice>, Option<usize>),
    Button(String, bool, Act),
    Fixed(String, Tone),
    /// Names that are written, and the only one of its kind here.
    Entry,
    /// It shows a key, and takes another one.
    Key(String, &'static str),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tone {
    Quiet,
    Good,
    Bad,
}

pub enum Now {
    Words(String, Tone),
    Dot(Rgba),
}

pub enum Item {
    Lead(String),
    Row { name: String, hint: String, with: Vec<Control> },
    Fold { id: &'static str, title: String, now: Now, items: Vec<Item> },
    /// Something that is being fetched, or has to be.
    Fetch { title: String, text: String, part: Option<f32>, error: String, with: Vec<Control> },
    Inks(bool),
}

pub struct Section {
    pub id: &'static str,
    pub title: &'static str,
    pub items: Vec<Item>,
}

pub const SECTIONS: [(&str, &str); 5] = [("model", "Claude"), ("voice", "Voice"), ("control", "Control"), ("privacy", "Privacy"), ("app", "App")];

pub const INKS: [(&str, &str); 10] = [
    ("#8b3dff", "Purple"),
    ("#5b5bff", "Indigo"),
    ("#0a7cff", "Blue"),
    ("#00b8d9", "Cyan"),
    ("#00b86b", "Green"),
    ("#ffc400", "Yellow"),
    ("#ff4f00", "Orange"),
    ("#f5222d", "Red"),
    ("#ff5ca8", "Pink"),
    ("#e5006d", "Magenta"),
];

const SHARED: &str = "What you ask, the files you give it, and pictures of your screen during a task go to Anthropic.";
const EFFORTS: [(&str, &str); 5] = [("low", "Low"), ("medium", "Medium"), ("high", "High"), ("xhigh", "Extra high"), ("max", "Max")];
const VOICES: [(&str, &str); 10] = [
    ("af_heart", "Heart"),
    ("af_bella", "Bella"),
    ("af_nicole", "Nicole"),
    ("af_sarah", "Sarah"),
    ("am_michael", "Michael"),
    ("am_fenrir", "Fenrir"),
    ("am_puck", "Puck"),
    ("bf_emma", "Emma, British"),
    ("bm_george", "George, British"),
    ("system", if cfg!(windows) { "The one of Windows" } else if cfg!(target_os = "macos") { "The one of macOS" } else { "The one of the system" }),
];
const LANGUAGES: [(&str, &str); 15] = [
    ("", "Find out by itself"),
    ("ar", "Arabic"),
    ("zh", "Chinese"),
    ("nl", "Dutch"),
    ("en", "English"),
    ("fr", "French"),
    ("de", "German"),
    ("el", "Greek"),
    ("it", "Italian"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
    ("pl", "Polish"),
    ("pt", "Portuguese"),
    ("es", "Spanish"),
    ("vi", "Vietnamese"),
];
/// Payments and secrets always ask, so there is no switch for those.
const RISKS: [(&str, &str); 4] = [("send", "Sending messages or posts"), ("share", "Sharing files or access"), ("delete", "Deleting things"), ("system", "Installs, commands and system settings")];

/// What the app told. Everything in it may be missing.
#[derive(Default)]
pub struct Facts {
    pub settings: Value,
    pub state: Value,
    /// Microphones, screens, reminders, remembered tasks and permissions.
    pub lists: Value,
}

fn mb(bytes: f64) -> String {
    format!("{} MB", (bytes / 1e6).round())
}

/// Starts with a capital letter.
fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

const MAC: bool = cfg!(target_os = "macos");
/// "CommandOrControl+Shift+Space" the way it stands on the keyboard.
pub fn keys_shown(shortcut: &str) -> String {
    shortcut.split('+').map(|k| match k {
        "CommandOrControl" if MAC => "⌘",
        "CommandOrControl" | "Control" => "Ctrl",
        k => k,
    }).collect::<Vec<_>>().join(" + ")
}

/// `{"a":{"b":v}}` from "a/b".
pub fn patch(path: &str, v: Value) -> Value {
    path.rsplit('/').fold(v, |v, key| json!({ key: v }))
}

/// Whether a key can be held to talk: nobody misses these while they write.
pub fn can_talk(code: &str) -> bool {
    matches!(code, "ControlRight" | "Insert" | "Pause" | "ScrollLock") || (MAC && code == "AltRight") || code.strip_prefix('F').and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| (1..=24).contains(&n))
}

pub fn key_name(code: &str) -> String {
    match code {
        "" | "ControlRight" => "Right Ctrl".into(),
        "AltRight" => if MAC { "Right Option" } else { "Right Alt" }.into(),
        "ScrollLock" => "Scroll Lock".into(),
        c => c.into(),
    }
}

fn button(words: &str, call: &'static str) -> Control {
    Control::Button(words.into(), false, Act::Call(call, vec![]))
}

fn row(name: impl Into<String>, hint: impl Into<String>, with: Control) -> Item {
    Item::Row { name: name.into(), hint: hint.into(), with: vec![with] }
}

fn words(s: impl Into<String>) -> Now {
    Now::Words(s.into(), Tone::Quiet)
}

fn text<'a>(of: &'a Value, path: &str) -> &'a str {
    of.pointer(path).and_then(Value::as_str).unwrap_or_default()
}
fn number(of: &Value, path: &str) -> f64 {
    of.pointer(path).and_then(Value::as_f64).unwrap_or(0.0)
}
fn yes(of: &Value, path: &str) -> bool {
    of.pointer(path).and_then(Value::as_bool).unwrap_or(false)
}
fn list<'a>(of: &'a Value, path: &str) -> &'a [Value] {
    of.pointer(path).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

impl Facts {
    pub fn set(&self, path: &str) -> &str {
        text(&self.settings, &format!("/{path}"))
    }

    fn switch(&self, path: &str, name: &str, hint: &str) -> Item {
        let on = yes(&self.settings, &format!("/{path}"));
        row(name, hint, Control::Switch(on, Act::Save(patch(path, json!(!on)))))
    }

    fn pick<'a>(&self, path: &str, name: &str, hint: impl Into<String>, all: impl IntoIterator<Item = (&'a str, &'a str)>) -> Item {
        let now = self.set(path);
        let all: Vec<_> = all.into_iter().collect();
        let used = all.iter().position(|c| c.0 == now);
        let choices = all.into_iter().map(|(v, t)| Choice { text: t.into(), note: String::new(), act: Act::Save(patch(path, json!(v))) }).collect();
        row(name, hint, Control::Pick(choices, used))
    }

    /// The one that comes closest is shown, for values that were set by hand.
    fn near(&self, path: &str, name: &str, hint: &str, all: &[(f64, &str)]) -> Item {
        let now = number(&self.settings, &format!("/{path}"));
        let far = |i: &usize| (all[*i].0 - now).abs();
        let used = (0..all.len()).min_by(|a, b| far(a).total_cmp(&far(b)));
        let value = |v: f64| if v.fract() == 0.0 { json!(v as i64) } else { json!(v) };
        let choices = all.iter().map(|&(v, t)| Choice { text: t.into(), note: String::new(), act: Act::Save(patch(path, value(v))) }).collect();
        row(name, hint, Control::Pick(choices, used))
    }

    fn model(&self) -> Vec<Item> {
        let c = &self.state["claude"];
        let (status, done, total) = (text(c, "/status"), number(c, "/done"), number(c, "/total"));
        if status == "unsupported" {
            return vec![Item::Lead("There is no Claude for this kind of computer.".into())];
        }
        if status == "checking" {
            return vec![Item::Lead("One moment.".into())];
        }
        if status != "ready" {
            let (loading, signing) = (status == "installing", status == "signing-in");
            let once = if status == "absent" { format!(" Fetches Claude Code once, {}.", mb(total)) } else { String::new() };
            return vec![Item::Fetch {
                title: if signing {
                    "Sign in with your browser".into()
                } else if loading {
                    format!("Getting Claude, {} of {}", mb(done), mb(total))
                } else {
                    "Connect your Claude plan".into()
                },
                text: if signing { "Finish on the page from Anthropic that just opened, then come back here.".into() } else { format!("It does the thinking for Glyphs. {SHARED}{once}") },
                part: loading.then_some((done / total.max(1.0)) as f32),
                error: if loading || signing { String::new() } else { text(c, "/error").into() },
                with: vec![if loading || signing {
                    button("Cancel", "claude:cancel")
                } else {
                    Control::Button(if status == "absent" { "Connect" } else { "Sign in" }.into(), true, Act::Call("claude:connect", vec![]))
                }],
            }];
        }
        let models = list(c, "/models");
        let used = models.iter().position(|m| m["id"] == c["model"]);
        let mut all = vec![Item::Lead(match text(c, "/limited") {
            "" => SHARED.into(),
            until => format!("Your limit is used up until {until}. Glyphs can still open things until then."),
        })];
        let best = if models.iter().any(|m| m["id"] == "fable") { "Fable is the smartest, Opus the quickest to act." } else { "Opus is the smartest and the quickest to act." };
        let choices = models.iter().map(|m| Choice {
            text: text(m, "/name").into(),
            note: if yes(m, "/older") { "Older".into() } else { String::new() },
            act: Act::Save(json!({ "claude": { "model": m["id"] } })),
        });
        all.push(row("Model", format!("{best} Haiku uses the least of your limit."), Control::Pick(choices.collect(), used)));
        let can = used.map_or(&[][..], |i| list(&models[i], "/efforts"));
        if !can.is_empty() {
            all.push(self.pick("claude/effort", "Effort", "More helps with tricky tasks, but takes longer.", EFFORTS.into_iter().filter(|e| can.iter().any(|c| c == e.0))));
        }
        let plan = text(c, "/plan");
        all.push(Item::Fold {
            id: "account",
            title: "Account".into(),
            now: words(if plan.is_empty() { "Connected".into() } else { format!("{} plan", capital(plan)) }),
            items: vec![row("Connected", "Counts towards your Claude limit, never costs extra. No chats are saved.", button("Disconnect", "claude:disconnect"))],
        });
        all
    }

    /// What was said to be remembered, and tasks that worked.
    fn memory(&self) -> Option<Item> {
        let (lessons, known) = (list(&self.settings, "/lessons"), list(&self.lists, "/memory"));
        let forget = |act| Control::Button("Forget".into(), false, act);
        let mut items: Vec<Item> = lessons.iter().enumerate().map(|(i, l)| {
            let when = text(l, "/when");
            let rest: Vec<&Value> = lessons.iter().enumerate().filter(|(n, _)| *n != i).map(|(_, l)| l).collect();
            row(if when.is_empty() { "Always".into() } else { format!("“{when}”") }, text(l, "/then"), forget(Act::Save(json!({ "lessons": rest }))))
        }).collect();
        items.extend(known.iter().map(|k| {
            let steps: Vec<&str> = list(k, "/steps").iter().filter_map(Value::as_str).collect();
            row(capital(text(k, "/ask")), steps.join(", "), forget(Act::Call("memory:forget", vec![k["ask"].clone()])))
        }));
        if known.len() > 1 {
            items.push(row("All tasks that worked", "", button("Forget all", "memory:forget")));
        }
        let many = lessons.len() + known.len();
        (many > 0).then(|| Item::Fold { id: "memory", title: "What it remembers".into(), now: words(many.to_string()), items })
    }

    fn timers(&self) -> Item {
        let timers = list(&self.lists, "/timers");
        let mut items = vec![Item::Lead("Just say it: “Remind me at 5 to call Mom”, “Set a timer for 10 minutes”, or “Open my homework every weekday at 4”. The computer has to be on. A timed task asks you before it sends, buys or deletes anything.".into())];
        items.extend(timers.iter().map(|t| row(capital(text(t, "/what")), capital(text(t, "/when")), Control::Button("Remove".into(), false, Act::Call("timers:remove", vec![t["id"].clone()])))));
        Item::Fold { id: "timers", title: "Reminders and timed tasks".into(), now: words(if timers.is_empty() { "None".into() } else { timers.len().to_string() }), items }
    }

    /// Getting what writes down speech. Nothing to see once it is there.
    fn speech(&self) -> Option<Item> {
        let l = &self.state["local"];
        let (status, done, total) = (text(l, "/status"), number(l, "/done"), number(l, "/total"));
        let loading = status == "downloading";
        if status == "ready" {
            return None;
        }
        if status == "unsupported" {
            return Some(Item::Lead("Voice does not work on this kind of computer.".into()));
        }
        let begun = done > 0.0;
        Some(Item::Fetch {
            title: if loading { format!("{} of {}", mb(done), mb(total)) } else if begun { format!("Paused at {} of {}", mb(done), mb(total)) } else { format!("Download voice, {}", mb(total)) },
            text: if loading || begun {
                "You can close this window meanwhile.".into()
            } else {
                "Writes down what you say on this computer, so recordings never leave it. A natural voice for the answers follows, 270 MB. Free: Cohere Transcribe and Kokoro from huggingface.co, llama.cpp from github.com.".into()
            },
            part: (loading || begun).then_some((done / total.max(1.0)) as f32),
            error: if loading { String::new() } else { text(l, "/error").into() },
            with: if loading {
                vec![button("Pause", "local:pause")]
            } else {
                let go = Control::Button(if begun { "Continue" } else { "Download" }.into(), true, Act::Call("local:install", vec![]));
                if begun { vec![go, button("Discard", "local:remove")] } else { vec![go] }
            },
        })
    }

    fn voice(&self) -> Vec<Item> {
        let mut all: Vec<Item> = self.speech().into_iter().collect();
        all.push(row("Hold to talk", format!("In any app. It can be {}right Ctrl, F1 to F24, Insert, Pause or Scroll Lock.", if MAC { "right Option, " } else { "" }), Control::Key(key_name(self.set("voice/key")), "Press a key")));
        all.push(self.switch("voice/wake", "Come when I say “Hey Glyphs, wake up”", if MAC { "Only while it is in the menu bar. The microphone stays open there to listen for it, and nothing leaves this computer." } else { "Only while it is in the system tray. The microphone stays open there to listen for it, and nothing leaves this computer." }));
        all.push(self.pick("voice/speak", "Speak aloud", "", [("off", "Never"), ("answers", "Answers and questions"), ("everything", "Everything it says")]));
        let s = &self.state["speaker"];
        let (status, done, total) = (text(s, "/status"), number(s, "/done"), number(s, "/total"));
        if self.set("voice/speak") != "off" {
            let hint = if self.set("voice/who") == "system" {
                String::new()
            } else if status == "ready" {
                "Made on this computer. It reads English, everything else is read by the voice of the system.".into()
            } else if !text(s, "/error").is_empty() {
                text(s, "/error").into()
            } else if status == "downloading" || done > 0.0 {
                format!("{} of {} are here. Until then the voice of the system speaks.", mb(done), mb(total))
            } else {
                format!("Comes by itself, {}, once voice is set up. Until then the voice of the system speaks.", mb(total))
            };
            let used = VOICES.iter().position(|v| v.0 == self.set("voice/who"));
            // Whoever chooses a voice wants to hear it.
            let choices = VOICES.iter().map(|&(id, name)| {
                let save = Act::Save(patch("voice/who", json!(id)));
                let act = if status == "ready" || id == "system" { Act::Both(vec![save, Act::Call("voice:sample", vec![])]) } else { save };
                Choice { text: name.into(), note: String::new(), act }
            });
            all.push(row("Voice", hint, Control::Pick(choices.collect(), used)));
        }
        let mics: Vec<(String, String)> = std::iter::once((String::new(), "System default".into()))
            .chain(list(&self.lists, "/mics").iter().enumerate().map(|(i, m)| (text(m, "/id").into(), Some(text(m, "/name")).filter(|n| !n.is_empty()).map_or(format!("Microphone {}", i + 1), Into::into))))
            .collect();
        let mut more = vec![
            self.pick("voice/microphone", "Microphone", "", mics.iter().map(|m| (m.0.as_str(), m.1.as_str()))),
            self.pick("voice/language", "Language", "Choosing yours avoids mix-ups in short sentences.", LANGUAGES),
            self.switch("voice/noise", "Reduce background noise", "Try without it if words go missing."),
            self.switch("voice/liveCaptions", "Captions while I speak", ""),
            self.near("voice/rate", "Speaking speed", "", &[(0.8, "Slow"), (1.05, "Normal"), (1.3, "Fast"), (1.6, "Very fast")]),
        ];
        if yes(&self.state, "/local/hears") {
            let and = if done > 0.0 { " and reads the answers" } else { "" };
            more.push(row("Download for voice", format!("{}. It writes down what you say{and}, on this computer.", mb(number(&self.state, "/local/total") + done)), button("Remove", "local:remove")));
        }
        all.push(Item::Fold { id: "more-voice", title: "More".into(), now: words(""), items: more });
        all
    }

    fn control(&self) -> Vec<Item> {
        let on = RISKS.iter().filter(|r| self.set(&format!("approvals/{}", r.0)) == "ask").count();
        let mut asks: Vec<Item> = RISKS.iter().map(|&(id, name)| {
            let path = format!("approvals/{id}");
            let ask = self.set(&path) == "ask";
            row(name, "", Control::Switch(ask, Act::Save(patch(&path, json!(if ask { "allow" } else { "ask" })))))
        }).collect();
        asks.push(row("Payments, passwords and card details", "", Control::Fixed("Always asks".into(), Tone::Quiet)));
        let screens: Vec<(String, String)> = std::iter::once(("auto".into(), "Follow the active window".into()))
            .chain(list(&self.lists, "/displays").iter().map(|d| (text(d, "/id").into(), format!("{}{}", text(d, "/label"), if yes(d, "/primary") { " (main)" } else { "" }))))
            .collect();
        vec![
            self.pick("control/cursorSpeed", "Cursor speed", "", [("slow", "Slow, easy to follow"), ("natural", "Natural"), ("fast", "Fast"), ("instant", "Instant")]),
            self.pick("control/afterTakeover", "When I click or type elsewhere", "", [("wait", "Wait until I hand back"), ("resume", "Carry on after 5 seconds")]),
            Item::Fold { id: "asks", title: "Ask me before".into(), now: words(if on == RISKS.len() { "Anything risky".into() } else { format!("{} of {}", on + 2, RISKS.len() + 2) }), items: asks },
            self.timers(),
            Item::Fold {
                id: "more-control",
                title: "More".into(),
                now: words(""),
                items: vec![
                    self.pick("capture/display", "Screen", "", screens.iter().map(|s| (s.0.as_str(), s.1.as_str()))),
                    self.near("control/typingDelayMs", "Typing speed", "", &[(60.0, "Slow, easy to follow"), (25.0, "Natural"), (6.0, "Fast"), (0.0, "Instant")]),
                    self.near("maxSteps", "Check in with me", "It asks whether to keep going.", &[(20.0, "After 20 steps"), (40.0, "After 40 steps"), (80.0, "After 80 steps"), (160.0, "After 160 steps"), (500.0, "After 500 steps")]),
                    self.near("capture/rate", "Checks per second", "How soon it notices that the screen has changed.", &[(4.0, "4"), (8.0, "8"), (15.0, "15"), (30.0, "30")]),
                    self.switch("capture/readControls", "Read button and field names", "Makes clicks more precise and the approvals safer."),
                ],
            },
        ]
    }

    fn privacy(&self) -> Vec<Item> {
        let mut all = vec![
            row("Black out these apps", "In every picture of your screen. Separate names with commas.", Control::Entry),
            self.pick("privacy/history", "Keep a history on this computer", "", [("off", "Off"), ("1d", "1 day"), ("7d", "7 days"), ("30d", "30 days")]),
        ];
        if self.set("privacy/history") != "off" {
            all.push(self.switch("privacy/keepScreenshots", "Include screenshots", ""));
        }
        all.push(self.switch("remember", "Remember tasks that worked", "It does them again right away, and asks Claude only when something on the screen is different. Kept on this computer."));
        all.extend(self.memory());
        let rights = list(&self.lists, "/permissions");
        let mut items: Vec<Item> = rights.iter().map(|p| {
            let status = text(p, "/status");
            let (says, tone) = match status {
                "granted" => ("Allowed", Tone::Good),
                "denied" => ("Not allowed", Tone::Bad),
                "unknown" => ("Not checked", Tone::Quiet),
                _ => ("Not needed here", Tone::Quiet),
            };
            let mut with = vec![Control::Fixed(says.into(), tone)];
            let ask = text(p, "/ask");
            if !ask.is_empty() || matches!(status, "denied" | "unknown") {
                with.push(Control::Button(if !ask.is_empty() { ask } else if MAC { "Allow" } else { "Open system settings" }.into(), false, Act::Call("permissions:request", vec![p["id"].clone()])));
            }
            Item::Row { name: text(p, "/title").into(), hint: text(p, "/why").into(), with }
        }).collect();
        if cfg!(windows) {
            items.push(Item::Lead("Glyphs cannot control windows that run as administrator. Windows does not allow it.".into()));
        }
        let now = if rights.is_empty() {
            words("")
        } else if rights.iter().any(|p| text(p, "/status") == "denied") {
            Now::Words("Something is missing".into(), Tone::Bad)
        } else {
            words("All fine")
        };
        // Where every app may do everything, there is nothing to say.
        if !items.is_empty() {
            all.push(Item::Fold { id: "permissions", title: "Permissions".into(), now, items });
        }
        all.push(Item::Fold {
            id: "more-privacy",
            title: "More".into(),
            now: words(""),
            items: vec![
                Item::Row { name: "History folder".into(), hint: "Also notes why Claude could not answer, without anything you said.".into(), with: vec![button("Open", "history:open"), button("Delete all", "history:clear")] },
                // No Linux desktop can keep a window from other programs, and not every recorder on a Mac holds to it.
                if cfg!(target_os = "linux") {
                    self.switch("privacy/visibleInRecordings", "Show Glyphs to Claude", "Screen recorders and calls on Linux always see it.")
                } else if MAC {
                    self.switch("privacy/visibleInRecordings", "Show Glyphs in recordings", "Claude sees it then, too. Some screen recorders always do.")
                } else {
                    self.switch("privacy/visibleInRecordings", "Show Glyphs in recordings", "Screen recorders and calls see it then, and so does Claude.")
                },
            ],
        });
        all
    }

    fn updates(&self) -> Vec<Item> {
        let u = &self.state["update"];
        let (status, version, next, error) = (text(u, "/status"), text(u, "/version"), text(u, "/next"), text(u, "/error"));
        let (done, total, by_hand) = (number(u, "/done"), number(u, "/total"), yes(u, "/byHand"));
        if status == "off" {
            return vec![row(format!("Glyphs {version}"), "", Control::Fixed("This copy does not update itself".into(), Tone::Quiet))];
        }
        let (loading, here) = (status == "loading", matches!(status, "found" | "ready"));
        let by = if by_hand {
            if MAC { "macOS asks for its permissions once more afterwards. " } else { "The system asks for your password. " }
        } else if yes(&self.settings, "/autoUpdate") && error.is_empty() && status == "ready" {
            "It installs itself once you are not using it. "
        } else {
            ""
        };
        let mut all = vec![Item::Fetch {
            title: if loading {
                format!("Getting Glyphs {next}, {} of {}", mb(done), mb(total))
            } else if status == "installing" {
                format!("Updating to {next}")
            } else if here {
                format!("Glyphs {next} is here")
            } else {
                format!("Glyphs {version}")
            },
            text: if loading {
                "You can close this window meanwhile.".into()
            } else if status == "installing" {
                "Glyphs closes for a few seconds and comes back.".into()
            } else if here {
                format!("{by}You have {version}. Your settings stay as they are.")
            } else if status == "checking" {
                "Looking for a new version.".into()
            } else {
                match text(u, "/when") {
                    "" => "Not checked yet.".into(),
                    when => format!("Up to date. Last checked {when}."),
                }
            },
            part: loading.then_some((done / total.max(1.0)) as f32),
            error: error.into(),
            with: if here {
                vec![Control::Button("Update now".into(), true, Act::Call("update:install", vec![]))]
            } else if status == "idle" {
                vec![button("Check for updates", "update:check")]
            } else {
                vec![]
            },
        }];
        if !by_hand {
            all.push(self.switch("autoUpdate", "Update automatically", "Gets new versions and installs them while you are not using it."));
        }
        all
    }

    fn app(&self) -> Vec<Item> {
        let on_off = [("on", "On"), ("system", "Match the system"), ("off", "Off")];
        let ink = |path: &str| Rgba::parse(self.set(path)).or_else(|| Rgba::parse(self.set("ink"))).unwrap_or(Rgba::hex(0x8b3dff));
        let mut all = self.updates();
        all.extend([
            row("Shortcut", "Opens the panel, or stops a running task.", Control::Key(keys_shown(self.set("shortcut")), "Press the new keys")),
            self.switch("startup", if cfg!(windows) { "Start with Windows" } else { "Start with the computer" }, ""),
            self.pick("theme", "Appearance", "", [("system", "Match the system"), ("light", "Light"), ("dark", "Dark")]),
            self.pick("motion", "Animations", "", on_off),
            Item::Fold { id: "ink", title: "Accent colour".into(), now: Now::Dot(ink("ink")), items: vec![Item::Inks(false)] },
            Item::Fold { id: "cursorInk", title: "Cursor colour".into(), now: Now::Dot(ink("cursorInk")), items: vec![Item::Inks(true)] },
            row("Quit Glyphs", if MAC { "The cross on the panel only puts it in the menu bar." } else { "The cross on the panel only puts it in the system tray." }, button("Quit", "app:quit")),
        ]);
        if yes(&self.state, "/installed") {
            all.push(if cfg!(windows) {
                row("Uninstall Glyphs", "Asks you once more first, and whether your settings should go, too.", button("Uninstall", "app:uninstall"))
            } else {
                let with = [("Keep settings", false), ("Remove all", true)].map(|(name, all)| Control::Button(name.into(), false, Act::Call("app:uninstall", vec![json!(all)]))).into();
                let ask = Item::Row { name: "Take Glyphs off this computer?".into(), hint: "It closes right away. Your settings can stay for the next time.".into(), with };
                Item::Fold { id: "uninstall", title: "Uninstall Glyphs".into(), now: words(""), items: vec![ask] }
            });
        }
        all
    }

    pub fn sections(&self) -> Vec<Section> {
        SECTIONS
            .into_iter()
            .map(|(id, title)| {
                let items = match id {
                    "model" => self.model(),
                    "voice" => self.voice(),
                    "control" => self.control(),
                    "privacy" => self.privacy(),
                    _ => self.app(),
                };
                Section { id, title, items }
            })
            .collect()
    }

    /// There is a new version, and it will not install itself.
    pub fn news(&self) -> bool {
        let u = &self.state["update"];
        text(u, "/status") == "found" || text(u, "/status") == "ready" && (!yes(&self.settings, "/autoUpdate") || !text(u, "/error").is_empty())
    }

    /// In which section a fold is.
    pub fn owners(&self) -> HashMap<&'static str, &'static str> {
        self.sections().iter().flat_map(|s| s.items.iter().filter_map(|i| if let Item::Fold { id, .. } = i { Some((*id, s.id)) } else { None })).collect()
    }
}

/// The colours between those there are to choose from.
pub fn hue_to_hex(h: f32) -> String {
    let part = |n: f32| {
        let k = (n + h / 30.0) % 12.0;
        ((0.55 - 0.43 * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)) * 255.0).round() as u8
    };
    format!("#{:02x}{:02x}{:02x}", part(0.0), part(8.0), part(4.0))
}

pub fn hue_of(c: Rgba) -> f32 {
    let (r, g, b) = (c.0, c.1, c.2);
    let max = r.max(g).max(b);
    let d = Some(max - r.min(g).min(b)).filter(|d| *d > 0.0).unwrap_or(1.0);
    let at = if max == r { (g - b) / d + 6.0 } else if max == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    (at * 60.0).round() % 360.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_and_their_place_on_the_line() {
        for (hex, _) in INKS {
            let h = hue_of(Rgba::parse(hex).unwrap());
            let back = hue_of(Rgba::parse(&hue_to_hex(h)).unwrap());
            assert!((h - back).abs() <= 1.0, "{hex} {h} {back}");
        }
        assert_eq!(hue_to_hex(0.0), "#fa1f1f");
    }

    #[test]
    fn what_is_changed_goes_where_it_belongs() {
        assert_eq!(patch("voice/key", json!("F2")), json!({ "voice": { "key": "F2" } }));
        assert_eq!(patch("theme", json!("dark")), json!({ "theme": "dark" }));
        assert_eq!((key_name(""), key_name("F2")), ("Right Ctrl".into(), "F2".into()));
    }

    #[test]
    fn without_anything_it_is_still_a_page() {
        assert_eq!(Facts::default().sections().len(), 5);
        assert_eq!(Facts::default().owners()["timers"], "control");
    }
}
