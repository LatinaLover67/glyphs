//! "Remind me at 5 to call Mom", "open my homework every weekday at 4". Read and kept on this computer, without a model.
//! Something to be done later is a plain request that is made again when its time comes, with every check it always has.
use super::{
    js::{Re, capital, len, re},
    lessons::words,
    when::{self, Day, Every, When, next_of},
};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Reminder,
    Timer,
    Alarm,
    Task,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Reminder => "reminder",
            Kind::Timer => "timer",
            Kind::Alarm => "alarm",
            Kind::Task => "task",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Timer {
    pub id: String,
    pub kind: Kind,
    /// What to say, or for a task what to do, in the user's own words. For a timer how long it is, for an alarm nothing.
    pub what: String,
    pub at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub every: Option<Every>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum Heard {
    Set {
        kind: Kind,
        what: String,
        at: i64,
        #[serde(skip_serializing_if = "Option::is_none")]
        every: Option<Every>,
    },
    List,
    Drop { kind: Option<Kind>, all: bool, about: String },
    /// It is about time, but something is missing.
    Say { text: String },
}

const GREETING: &str = r"^(?:(?:hey|hi|ok|okay|glyphs|please|pls|so|and|just|from now on|can you|could you|would you|will you|i want you to|i need you to)[\s,!.:]+)+";
const THANKS: &str = r"[\s,]*(?:please|thanks|thank you|for me)?[\s.!?]*$";
/// These can only be meant as something to do at that time. "Write to Sam that we meet at 5" is not one of them.
const LATER: &str = r"^(?:open|launch|start|play|pause|stop|close|turn|switch|mute|unmute|lock|run|set)\b";
/// For these a bare "at 5" may belong to something else, such as the volume.
const LEVEL: &str = r"^(?:set|turn|switch)\b";
const OFTEN: &str = r"^(?:open|launch|start|play|pause|stop|close|turn|switch|mute|unmute|lock|run|set|check|read|show|tell|give|send|write|search|look|summari[sz]e|go|take|make|empty|clean|copy|download)\b";
const ORDER: &str = r"^(?:open|launch|start|play|pause|stop|close|turn|switch|mute|unmute|lock|run|set|check|read|show|tell|give|send|write|type|search|look|find|summari[sz]e|go|take|make|create|put|add|copy|paste|move|rename|download|upload|post|reply|answer|message|email|call|click|press|save|print|scroll|zoom|log|sign|join|buy|order|delete|remove|empty|clean)\b";
/// "Snooze", "remind me again in 5 minutes".
const AGAIN: &str = r"^(?:snooze(?: (?:it|this|that))?|remind me again)(?: (?:for|in) (.{1,40}))?$";
const REMIND: &str = r"^(?:(?:set|make|create|add) (?:me )?(?:a |an )?(?:new )?reminder|(?:remember to )?remind me|give me a reminder|reminder)\b(?! (?:what|how|who|where|why|when|which|whether|if|of (?:the|what|how))\b)\s*";
const WAKE: &str = r"^(?:(?:set|make|create|start|add) (?:me )?(?:a |an |the |my )?(?:new )?alarm(?: clock)?|alarm|wake me(?: up)?)\b\s*";
const TIMER: &str = r"^(?:(?:set|make|create|start|add|put on) (?:me )?)?(?:a |an |the )?(?:(.+?)[\s-]+)?timer\b(?: (?:for|of) (.+?))?(?: (?:called|named|for) (.+))?$";
const THINGS: &str = "((?:(?:timed|scheduled) )?tasks?|reminders?|timers?|alarms?)";
const MOST_AHEAD: i64 = 5 * 365 * 86_400_000;

static LIST: LazyLock<Re> = LazyLock::new(|| {
    Re::new(
        &format!(r"^(?:(?:what|which|show|list|see|do i have|are there|tell me)\b.{{0,20}})?\b(?:my |any |the |all )*(?:open |active |running )?{THINGS}(?: (?:do i have|are there|are (?:on|set|running)|have i set|did i set|i have))?(?: (?:left|right now|now|today))?$"),
        "i",
    )
});
static DROP: LazyLock<Re> = LazyLock::new(|| {
    Re::new(
        &format!(r"^(?:cancel|delete|remove|clear|stop|end|turn off|forget)(?: (all))?(?: of)?(?: (?:my|the|that|this))*(?: (.{{1,40}}?))? {THINGS}(?: (?:to|about|for|at|on|called|that says) (.+)| ((?:every|each|tomorrow|today|tonight)\b.*))?$"),
        "i",
    )
});

fn cut(s: &str) -> &str {
    let around = |c: char| c.is_whitespace() || ",;–-".contains(c);
    s.trim_start_matches(|c| around(c) || c == '.' || c == ':').trim_end_matches(around)
}

struct Taken {
    when: Option<When>,
    rest: String,
    lead: bool,
}

/// Takes the time off the beginning and the end. None when it is told twice.
fn take(text: &str) -> Option<Taken> {
    let mut rest = cut(text);
    let lead = when::read(rest, 0);
    if let Some((_, end)) = &lead {
        rest = cut(&rest[*end..]);
    }
    let (early, lead) = (lead.as_ref().map(|l| l.0.clone()), lead.is_some());
    for m in re!(r"(?<![\p{L}\p{N}:.])[\p{L}\p{N}]", "gu").all(rest) {
        if m.at() == 0 && !lead {
            continue;
        }
        let Some((trail, _)) = when::read(rest, m.at()).filter(|t| t.1 == rest.len()) else { continue };
        let both = match &early {
            Some(w) => when::join(w, &trail)?,
            None => trail,
        };
        return Some(Taken { when: Some(both), rest: cut(&rest[..m.at()]).into(), lead });
    }
    Some(Taken { when: early, rest: rest.into(), lead })
}

fn kind_of(s: &str) -> Option<Kind> {
    let s = s.to_lowercase();
    Some(match s.strip_suffix('s').unwrap_or(&s) {
        "reminder" => Kind::Reminder,
        "timer" => Kind::Timer,
        "alarm" => Kind::Alarm,
        "task" | "timed task" | "scheduled task" => Kind::Task,
        _ => return None,
    })
}

fn say(text: impl Into<String>) -> Option<Heard> {
    Some(Heard::Say { text: text.into() })
}

fn set(kind: Kind, what: &str, when: Option<&When>, now: i64) -> Option<Heard> {
    let Some(when) = when else {
        return say(match kind {
            Kind::Timer => "For how long? Say it again with a time, such as “set a timer for 10 minutes”.",
            Kind::Alarm => "When? Say it again with a time, such as “set an alarm for 7 am”.",
            _ => "When? Say it again with a time, such as “remind me at 5 pm to call Mom”.",
        });
    };
    match when::settle(when, now, kind == Kind::Alarm) {
        None => say("That time is over for today. Say it again with another one."),
        Some((at, _)) if at.saturating_sub(now) > MOST_AHEAD => say("That is too far ahead for me."),
        Some((at, every)) => Some(Heard::Set { kind, what: what.into(), at, every }),
    }
}

/// None when it is about something else.
pub fn read(said: &str, now: i64) -> Option<Heard> {
    let text = re!(GREETING, "i").put(said.trim(), "");
    let text = re!(THANKS, "i").put(&text, "").replace('’', "'");
    if text.is_empty() || len(&text) > 400 || text.contains('\n') {
        return None;
    }
    if LIST.is(&text) && !re!("^(?:reminder|timer|alarm|task)$", "i").is(&text) {
        let any = re!(r"^(?:.*\b)?tasks?\b", "i").is(&text) && !re!("(?:timed|scheduled) tasks?", "i").is(&text);
        return (!any).then_some(Heard::List);
    }
    if let Some(d) = DROP.get(&text)
        && let Some(thing) = d.n(3)
        && !re!("(?<!timed |scheduled )tasks?$", "i").is(thing)
    {
        let about: Vec<&str> = [2, 4, 5].into_iter().filter_map(|i| d.n(i)).collect();
        return Some(Heard::Drop { kind: kind_of(thing), all: d.n(1).is_some() || (thing.ends_with(['s', 'S']) && about.is_empty()), about: about.join(" ") });
    }
    if let Some(remind) = re!(REMIND, "i").get(&text) {
        if re!(r"\bevery (?:\d+|few|other|couple|half|hour|minute|second|two|three|five|ten)\b", "i").is(&text) {
            return say("I can remind you once, or at a set time on certain days, but not in steps like that.");
        }
        let Some(t) = take(&re!(r"^for (?=\S)", "i").put(&text[remind.end()..], "")) else { return say("I heard two times. Say it again with one.") };
        let what = re!(r"^(?:to|that|about|for)\s+", "i").put(&t.rest, "");
        return match cut(&what) {
            "" if t.when.is_some() => say("What should I remind you of?"),
            what => set(Kind::Reminder, what, t.when.as_ref().filter(|_| !what.is_empty()), now),
        };
    }
    if let Some(wake) = re!(WAKE, "i").get(&text) {
        let rest = re!(r"^for\s+(?!\d+ (?:min|hour|sec))", "i").put(&text[wake.end()..], "at ");
        let rest = re!("^at (?=today|tomorrow|tonight|every|each|on |next |this |in |the )", "i").put(&rest, "");
        return match take(&re!("^(tomorrow|today) for ", "i").put(&rest, "$1 at ")) {
            Some(t) if t.rest.is_empty() => set(Kind::Alarm, "", t.when.as_ref(), now),
            Some(Taken { when: Some(_), .. }) => None,
            _ => set(Kind::Alarm, "", None, now),
        };
    }
    if let Some(timer) = re!(TIMER, "i").get(&text)
        && (timer.n(1).is_some() || timer.n(2).is_some() || re!(r"^(?:set|start|make|create)\b", "i").is(&text))
    {
        let long = re!("^(?:for|of) ", "i").put(&timer.any(&[1, 2]).unwrap_or("").replace('-', " "), "");
        let when = if long.is_empty() {
            None
        } else {
            let t = take(&format!("in {long}"))?;
            Some(t.when.filter(|w| w.ahead.is_some_and(|a| a != 0) && t.rest.is_empty())?)
        };
        let what = match timer.n(3) {
            Some(name) => cut(name).to_string(),
            None => re!("^an? ", "i").put(&re!("^(?!an? |one |1 )(.*(?:second|sec|minute|min|hour|hr|day))$", "i").put(&long, "$1s"), ""),
        };
        return set(Kind::Timer, &what, when.as_ref(), now);
    }
    // Something to do later.
    if said.trim_end().ends_with('?') || re!(r"\bevery (?:\d+|few|other|couple|half)\b", "i").is(&text) {
        return None;
    }
    let t = take(&text)?;
    let (when, rest) = (t.when.as_ref()?, t.rest.as_str());
    if rest.is_empty() {
        return None;
    }
    let alone = when.day.is_none() && when.part.is_none() && when.every.is_none();
    let bare = alone && when.clock.as_ref().is_some_and(|c| !c.sure);
    let meant = if t.lead {
        let only_today = when.day == Some(Day::Ahead { ahead: 0 }) && when.clock.is_none() && when.part.is_none();
        re!(ORDER, "i").is(rest) && !only_today
    } else if when.every.is_some() {
        re!(OFTEN, "i").is(rest)
    } else {
        re!(LATER, "i").is(rest) && (when.clock.is_some() || when.ahead.is_some_and(|a| a != 0)) && !(bare && re!(LEVEL, "i").is(rest))
    };
    if meant { set(Kind::Task, rest, Some(when), now) } else { None }
}

pub fn say_what(t: &Timer) -> String {
    match t.kind {
        Kind::Alarm => "alarm".into(),
        Kind::Timer => format!("timer, {}", t.what),
        _ => t.what.clone(),
    }
}

pub fn say_timer(t: &Timer, now: i64) -> String {
    format!("{}: {}", when::say(t.at, t.every.as_ref(), now), say_what(t))
}

const MOST: usize = 100;

#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Answer {
    pub said: String,
    /// The one that was just set.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

/// All of them. Whoever holds it writes them down when `changed` is set, and calls `due` when `next` says so.
#[derive(Default)]
pub struct Timers {
    all: Vec<Timer>,
    count: u32,
    /// The one that came last, for "snooze".
    last: Option<Timer>,
    pub changed: bool,
}

impl Timers {
    pub fn new(all: Vec<Timer>) -> Timers {
        Timers { all, ..Timers::default() }
    }

    /// The next one first.
    pub fn list(&self) -> Vec<Timer> {
        let mut all = self.all.clone();
        all.sort_by_key(|t| t.at);
        all
    }

    /// Answers what is about reminders and the like. None for everything else.
    pub fn hear(&mut self, text: &str, now: i64) -> Option<Answer> {
        let only = |said: String| Some(Answer { said, id: None });
        let plain = re!(THANKS, "i").put(&re!(GREETING, "i").put(text.trim(), ""), "");
        let heard = if let Some(again) = re!(AGAIN, "i").get(&plain) {
            let Some(last) = &self.last else { return only("There is nothing to remind you of again.".into()) };
            let ahead = match again.n(1) {
                Some(long) => when::read(&format!("in {long}"), 0)?.0.ahead.filter(|a| *a != 0)?,
                None => 10 * 60_000,
            };
            Heard::Set { kind: if last.kind == Kind::Task { Kind::Task } else { Kind::Reminder }, what: say_what(last), at: now + ahead, every: None }
        } else {
            read(text, now)?
        };
        let (kind, what, at, every) = match heard {
            Heard::Say { text } => return only(text),
            Heard::List => return only(say_all(&self.list(), "You have no reminders or timed tasks.", now)),
            Heard::Drop { kind, all, about } => return only(self.cancel(kind, all, &about, now)),
            Heard::Set { .. } if self.all.len() >= MOST => return only(format!("There are {MOST} already. Take some away in Settings first.")),
            Heard::Set { kind, what, at, every } => (kind, what, at, every),
        };
        let id = format!("t{now:x}-{}", self.count);
        self.count += 1;
        let when = when::say(at, every.as_ref(), now);
        let said = match kind {
            Kind::Task => format!("Okay, {when} I will do this: {what}. The computer has to be on, and Glyphs in the tray is enough."),
            Kind::Reminder => format!("Okay, I will remind you {when}: {what}."),
            _ => format!("Okay, the {} is set for {}.", kind.name(), when.strip_prefix("today at ").unwrap_or(&when)),
        };
        self.all.push(Timer { id: id.clone(), kind, what, at, every });
        self.changed = true;
        Some(Answer { said, id: Some(id) })
    }

    fn cancel(&mut self, kind: Option<Kind>, all: bool, about: &str, now: i64) -> String {
        let mine: Vec<Timer> = self.list().into_iter().filter(|t| kind.is_none_or(|k| t.kind == k)).collect();
        let name = match kind {
            Some(Kind::Task) => "timed task",
            other => other.map_or("reminder", Kind::name),
        };
        let heard: Vec<String> = words(about).into_iter().filter(|w| !["to", "at", "the", "my", "about", "for", "me", "on"].contains(&w.as_str())).collect();
        let fits: Vec<Timer> = mine
            .iter()
            .filter(|t| {
                let has = words(&say_timer(t, now));
                (all && about.is_empty()) || heard.iter().all(|w| has.contains(w))
            })
            .cloned()
            .collect();
        match fits.as_slice() {
            [] if mine.is_empty() => format!("You have no {name}s."),
            [] => format!("I found no {name} like that. There {}:\n{}", if mine.len() > 1 { "are" } else { "is" }, say_all(&mine, "", now)),
            [_, _, ..] if !all => format!("Which one?\n{}", say_all(&fits, "", now)),
            _ => {
                self.all.retain(|t| !fits.iter().any(|f| f.id == t.id));
                self.changed = true;
                if fits.len() > 1 { format!("All {} are cancelled.", fits.len()) } else { format!("Cancelled: {}.", say_what(&fits[0])) }
            }
        }
    }

    pub fn drop(&mut self, id: &str) {
        let before = self.all.len();
        self.all.retain(|t| t.id != id);
        self.changed |= self.all.len() != before;
    }

    /// What is due. It is off the list by then, so that nothing comes twice.
    pub fn due(&mut self, now: i64) -> Vec<Timer> {
        let due: Vec<Timer> = self.list().into_iter().filter(|t| t.at <= now).collect();
        if !due.is_empty() {
            self.changed = true;
            self.all.retain(|t| t.at > now || t.every.is_some());
            for t in self.all.iter_mut().filter(|t| t.at <= now) {
                t.at = t.every.as_ref().map_or(i64::MAX, |e| next_of(e, now));
            }
            self.last = due.last().cloned();
        }
        due
    }

    /// When to look again. Never longer than half a minute: a computer that slept does not keep count.
    pub fn next(&self, now: i64) -> Option<i64> {
        self.all.iter().map(|t| t.at).min().map(|at| (at - now).clamp(20, 30_000))
    }
}

fn say_all(some: &[Timer], none: &str, now: i64) -> String {
    if some.is_empty() { none.into() } else { some.iter().map(|t| capital(&say_timer(t, now))).collect::<Vec<_>>().join("\n") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mind::clock;

    #[test]
    fn set_said_again_and_cancelled() {
        let now = clock::at(2026, 11, 30, 14, 0).unwrap();
        let mut t = Timers::default();
        assert!(t.hear("remind me at 5 to call Mom", now).unwrap().said.starts_with("Okay, I will remind you today at 5:00"));
        assert!(t.hear("set a timer for 10 minutes", now).unwrap().id.is_some());
        assert_eq!(t.hear("write to Sam that we meet at 5", now), None);
        assert_eq!(t.list()[0].what, "10 minutes");
        assert_eq!(t.due(now + 600_000).len(), 1);
        assert!(t.hear("snooze", now + 600_000).unwrap().id.is_some());
        assert_eq!(t.hear("cancel the reminder to call mom", now).unwrap().said, "Cancelled: call Mom.");
        assert!(t.changed && t.next(now) == Some(30_000));
    }
}
