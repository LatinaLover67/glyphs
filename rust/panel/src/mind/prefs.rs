//! What the user has chosen. What is missing in the file is the default, and what cannot be is refused.
use super::{
    js::{len, re},
    lessons::Lesson,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One group of settings, with its defaults.
macro_rules! group {
    ($name:ident { $($(#[$about:meta])* $key:ident: $of:ty = $is:expr,)* }) => {
        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
        #[serde(default, rename_all = "camelCase")]
        pub struct $name {
            $($(#[$about])* pub $key: $of,)*
        }
        impl Default for $name {
            fn default() -> Self {
                $name { $($key: $is,)* }
            }
        }
    };
}

/// A choice of one of these words.
macro_rules! choice {
    ($name:ident { $first:ident $(, $more:ident)* }) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
        #[serde(rename_all = "lowercase")]
        pub enum $name {
            #[default]
            $first,
            $($more,)*
        }
    };
}

choice!(Effort { Low, Medium, High, Xhigh, Max });
choice!(Speed { Natural, Slow, Fast, Instant });
choice!(Takeover { Wait, Resume });
choice!(Rule { Ask, Allow });
choice!(Speak { Answers, Off, Everything });
choice!(Theme { System, Light, Dark });
choice!(Motion { On, System, Off });

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum History {
    #[default]
    #[serde(rename = "off")]
    Off,
    #[serde(rename = "1d")]
    Day,
    #[serde(rename = "7d")]
    Week,
    #[serde(rename = "30d")]
    Month,
}

group!(Claude {
    model: String = "opus".into(),
    effort: Effort = Effort::Low,
    /// The choice the user was told is slow. Once is enough.
    slow: String = String::new(),
});
group!(Capture {
    /// "auto" follows the active window. Otherwise one display.
    display: String = "auto".into(),
    /// Pictures per second that it checks for changes, and keeps to itself.
    rate: u32 = 30,
    read_controls: bool = true,
});
group!(Privacy {
    /// Windows of these apps are blacked out before a picture leaves the part that takes it.
    hidden_apps: Vec<String> = ["1Password", "Bitwarden", "KeePass", "KeePassXC", "LastPass", "Dashlane", "Keychain Access", "Passwords"].map(Into::into).into(),
    history: History = History::Off,
    keep_screenshots: bool = false,
    visible_in_recordings: bool = false,
});
group!(Control {
    cursor_speed: Speed = Speed::Natural,
    typing_delay_ms: u32 = 6,
    /// What to do after the user clicks or types somewhere else in the middle of a task.
    after_takeover: Takeover = Takeover::Wait,
});
group!(Approvals {
    send: Rule = Rule::Ask,
    share: Rule = Rule::Ask,
    delete: Rule = Rule::Ask,
    system: Rule = Rule::Ask,
});
group!(Voice {
    /// Empty: found out from what is said.
    language: String = String::new(),
    live_captions: bool = true,
    microphone: String = String::new(),
    /// Held down to talk, in any app. Empty: the usual one of this system.
    key: String = String::new(),
    /// While Glyphs waits in the tray it listens for "Hey Glyphs", and for nothing else.
    wake: bool = true,
    /// Takes fans, keyboards and the like out of the recording.
    noise: bool = true,
    speak: Speak = Speak::Answers,
    rate: f64 = 1.05,
    who: String = "af_heart".into(),
});
group!(Prefs {
    claude: Claude = Claude::default(),
    max_steps: u32 = 80,
    /// The first steps are done. Only asked where no installer goes through them.
    welcomed: bool = false,
    capture: Capture = Capture::default(),
    privacy: Privacy = Privacy::default(),
    control: Control = Control::default(),
    approvals: Approvals = Approvals::default(),
    voice: Voice = Voice::default(),
    /// What the user taught Glyphs. Without `when` it is a rule for every task.
    lessons: Vec<Lesson> = Vec::new(),
    /// Does again what worked before, without asking Claude for every step.
    remember: bool = true,
    /// Start with the computer, waiting in the tray.
    startup: bool = true,
    /// Fetches and installs new versions by itself, while it is not in use.
    auto_update: bool = true,
    shortcut: String = "CommandOrControl+Shift+Space".into(),
    theme: Theme = Theme::System,
    /// Not what Windows says by default: many people turn off its own window effects for speed, not to have stillness everywhere.
    motion: Motion = Motion::On,
    ink: String = "#8b3dff".into(),
    /// For the agent's cursor and drawings. Empty: the same as `ink`.
    cursor_ink: String = String::new(),
});

impl Prefs {
    pub fn read(v: Value) -> Result<Prefs, String> {
        let p: Prefs = serde_json::from_value(v).map_err(|e| e.to_string())?;
        let colour = |s: &str| re!("^#[0-9a-f]{6}$", "i").is(s);
        let wrong = [
            ("claude.model", !re!(r"^(?!default$)[a-z][a-z0-9.-]{1,60}$").is(&p.claude.model)),
            ("claude.slow", len(&p.claude.slow) > 80),
            ("maxSteps", !(5..=500).contains(&p.max_steps)),
            ("capture.rate", !(1..=30).contains(&p.capture.rate)),
            ("control.typingDelayMs", p.control.typing_delay_ms > 80),
            ("voice.language", len(&p.voice.language) > 5),
            ("voice.key", !re!(r"^(?:ControlRight|AltRight|F([1-9]|1\d|2[0-4])|Insert|Pause|ScrollLock)?$").is(&p.voice.key)),
            ("voice.rate", !(0.6..=2.0).contains(&p.voice.rate)),
            ("voice.who", !re!("^(?:system|[a-z]{2}_[a-z]{2,12})$").is(&p.voice.who)),
            ("lessons", p.lessons.len() > 60 || p.lessons.iter().any(|l| len(&l.when) > 120 || l.then.is_empty() || len(&l.then) > 600)),
            ("ink", !colour(&p.ink)),
            ("cursorInk", !p.cursor_ink.is_empty() && !colour(&p.cursor_ink)),
        ];
        match wrong.iter().find(|w| w.1) {
            Some((what, _)) => Err(format!("{what} cannot be that")),
            None => Ok(p),
        }
    }

    /// With a part of them changed.
    pub fn with(&self, patch: &Value) -> Result<Prefs, String> {
        let mut all = serde_json::to_value(self).map_err(|e| e.to_string())?;
        if patch.is_object() {
            merge(&mut all, patch);
        }
        Prefs::read(all)
    }
}

fn merge(into: &mut Value, patch: &Value) {
    match (into, patch) {
        (Value::Object(a), Value::Object(b)) => b.iter().for_each(|(k, v)| merge(a.entry(k.as_str()).or_insert(Value::Null), v)),
        (into, v) => *into = v.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_part_is_changed_and_nonsense_refused() {
        let p = Prefs::read(json!({"voice": {"key": "F2"}, "old": 1})).unwrap();
        assert_eq!((p.voice.key.as_str(), p.voice.rate, p.ink.as_str()), ("F2", 1.05, "#8b3dff"));
        let q = p.with(&json!({"voice": {"rate": 1.5}, "approvals": {"send": "allow"}})).unwrap();
        assert_eq!((q.voice.key.as_str(), q.voice.rate, q.approvals.send, q.approvals.delete), ("F2", 1.5, Rule::Allow, Rule::Ask));
        for no in [json!({"ink": "red"}), json!({"approvals": {"purchase": "allow", "send": "never"}}), json!({"maxSteps": 1}), json!({"voice": {"key": "A"}})] {
            assert!(p.with(&no).is_err(), "{no}");
        }
    }
}
