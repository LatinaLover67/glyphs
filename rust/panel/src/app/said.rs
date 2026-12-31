//! What the window for a screen reader says and does, the same on every system. Each builds it from its own fields and
//! buttons, see `plain`.
use super::{
    live::{Role, State},
    whole::{App, Side},
};
use serde_json::{Value, json};
use std::sync::Arc;

/// What stands on each button, and what it does. The letter behind & is pressed together with Alt.
pub const BUTTONS: [(&str, &str); 9] = [
    ("&Send", "send"),
    ("S&top", "agent:stop"),
    ("Allo&w", "yes"),
    ("&Don’t allow", "no"),
    ("Hand &back", "agent:resume"),
    ("&New conversation", "agent:new"),
    ("&Talk", "voice:toggle"),
    ("&Connect Claude", "claude:connect"),
    ("S&ettings", "settings"),
];

/// What has been said, one line for each.
fn all_said(s: &State) -> String {
    let mut out: String = s.messages.iter().map(|m| format!("{}: {}\n", match m.role { Role::User => "You", _ => "Glyphs" }, m.text)).collect();
    if let Some(q) = &s.question {
        out += &format!("Glyphs asks: {} {}\n", q.text, q.options.join(", "));
    }
    out
}

fn status(s: &State) -> String {
    match (&s.approval, s.claude.status) {
        (Some(a), _) => format!("May Glyphs do this? {}. {} {}", a.action, a.detail.as_deref().unwrap_or(""), a.reason),
        (_, "ready") if s.status.is_empty() => "Ready".into(),
        (_, "ready") => s.status.clone(),
        _ => "Connect Claude to start.".into(),
    }
}

/// Which buttons can be used now.
fn usable(s: &State) -> Vec<bool> {
    use super::live::Phase::*;
    let busy = s.phase != Idle;
    BUTTONS.iter().map(|b| match b.1 {
        "agent:stop" => busy,
        "yes" | "no" => s.approval.is_some(),
        "agent:resume" => matches!(s.phase, User | Paused),
        "claude:connect" => s.claude.status != "ready",
        _ => true,
    }).collect()
}

/// Only what has changed, or the reader would begin anew each time.
#[derive(Default)]
pub struct Change {
    pub said: Option<String>,
    /// This is to be read aloud.
    pub status: Option<String>,
    pub may: Vec<(usize, bool)>,
}

pub struct Said {
    pub app: Arc<App>,
    told: String,
    status: String,
    may: Vec<bool>,
}
impl Said {
    pub fn new(app: Arc<App>) -> Said {
        Said { app, told: String::new(), status: String::new(), may: Vec::new() }
    }

    pub fn ask(&self, what: &str, with: Vec<Value>) {
        let (app, what) = (self.app.clone(), what.to_owned());
        std::thread::spawn(move || {
            if let Err(e) = app.ask(Side::Panel, &what, &with) {
                eprintln!("plain: {e}");
            }
        });
    }

    /// True when the text was used and the field is to be empty again.
    pub fn press(&self, n: usize, text: &str) -> bool {
        match BUTTONS[n].1 {
            "send" if text.trim().is_empty() => {}
            "send" => {
                match self.app.live.see(|s| s.question.as_ref().map(|q| q.id.clone())) {
                    Some(id) => self.ask("agent:answer", vec![json!(id), json!(text)]),
                    None => self.ask("agent:send", vec![json!(text)]),
                }
                return true;
            }
            what @ ("yes" | "no") => {
                if let Some(id) = self.app.live.see(|s| s.approval.as_ref().map(|a| a.id.clone())) {
                    self.ask("agent:approve", vec![json!(id), json!(what == "yes")]);
                }
            }
            "settings" => self.app.settings_by_file(),
            what => self.ask(what, Vec::new()),
        }
        false
    }

    /// To be called several times a second.
    pub fn changes(&mut self) -> Change {
        let (said, now, may) = self.app.live.see(|s| (all_said(s), status(s), usable(s)));
        let mut c = Change::default();
        if said != self.told {
            // What is new is read aloud as well.
            c.status = Some(said.trim_end().rsplit('\n').next().unwrap_or_default().to_owned());
            c.said = Some(said.clone());
            self.told = said;
        } else if now != self.status {
            c.status = Some(now.clone());
            self.status = now;
        }
        c.may = may.iter().copied().enumerate().filter(|(i, on)| self.may.get(*i) != Some(on)).collect();
        self.may = may;
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::live::{Live, Question};

    #[test]
    fn everything_the_panel_shows_is_there_in_words() {
        let l = Live::new(State::default(), |_| {});
        l.say(Role::User, "Hi", None, Vec::new());
        l.change(|s| s.question = Some(Question { id: "1".into(), text: "Which one?".into(), options: vec!["A".into(), "B".into()] }));
        l.see(|s| {
            assert_eq!(all_said(s), "You: Hi\nGlyphs asks: Which one? A, B\n");
            assert_eq!(status(s), "Connect Claude to start.");
            assert_eq!(usable(s).iter().filter(|u| **u).count(), 5);
        });
    }
}
