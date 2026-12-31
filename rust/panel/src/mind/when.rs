//! Reads times the way people say them: "tomorrow at half past 4", "in an hour and a half", "every weekday at 9 am".
use super::{
    clock::{self, DAYS, MONTHS},
    js::{Hit, Re, capital},
};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Part {
    Morning,
    Afternoon,
    Evening,
    Night,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Clock {
    pub h: i64,
    pub m: i64,
    /// Said with "pm", a colon or the like, so there is only one way to read it.
    pub sure: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub half: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Day {
    Ahead {
        ahead: i64,
    },
    Weekday {
        weekday: i64,
    },
    Date {
        #[serde(skip_serializing_if = "Option::is_none")]
        month: Option<i64>,
        date: i64,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct When {
    /// Milliseconds from now.
    #[serde(rename = "in", skip_serializing_if = "Option::is_none")]
    pub ahead: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock: Option<Clock>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part: Option<Part>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub day: Option<Day>,
    /// Days of the week, Sunday is 0.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub every: Option<Vec<i64>>,
}

/// On these days at this time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Every {
    pub days: Vec<i64>,
    pub h: i64,
    pub m: i64,
}

const NUMBERS: [(&str, i64); 23] = [
    ("forty five", 45), ("forty-five", 45), ("fifteen", 15), ("eleven", 11), ("twelve", 12), ("twenty", 20), ("thirty", 30), ("ninety", 90), ("three", 3), ("seven", 7), ("eight", 8),
    ("forty", 40), ("fifty", 50), ("sixty", 60), ("four", 4), ("five", 5), ("nine", 9), ("one", 1), ("two", 2), ("six", 6), ("ten", 10), ("an", 1), ("a", 1),
];

fn num(s: &str) -> i64 {
    let s = s.to_lowercase();
    NUMBERS.iter().find(|(n, _)| *n == s).map_or_else(|| s.parse().unwrap_or(0), |(_, v)| *v)
}

fn unit(s: &str) -> i64 {
    match s.to_lowercase().as_str() {
        "second" | "sec" => 1000,
        "minute" | "min" => 60_000,
        "hour" | "hr" => 3_600_000,
        "day" => 86_400_000,
        _ => 604_800_000,
    }
}

fn part(s: Option<&str>) -> Option<Part> {
    Some(match s?.to_lowercase().as_str() {
        "morning" => Part::Morning,
        "afternoon" => Part::Afternoon,
        "evening" => Part::Evening,
        _ => Part::Night,
    })
}

fn half(s: Option<&str>) -> Option<&'static str> {
    s.map(|s| if s.starts_with(['a', 'A']) { "am" } else { "pm" })
}

fn on_clock(h: i64, m: i64, mer: Option<&str>, sure: bool) -> Option<When> {
    let fine = m < 60 && if mer.is_some() { (1..=12).contains(&h) } else { h <= 23 };
    fine.then(|| When { clock: Some(Clock { h, m, sure: sure || h > 12 || h == 0, half: half(mer) }), ..When::default() })
}

fn on_date(d: &str, month: Option<&str>) -> Option<When> {
    let date = d.parse().ok().filter(|d| (1..=31).contains(d))?;
    let month = month.and_then(|m| MONTHS.iter().position(|x| x.starts_with(&m.to_lowercase()[..3]))).map(|m| m as i64);
    Some(When { day: Some(Day::Date { month, date }), ..When::default() })
}

fn on_day(day: Day, of: Option<&str>) -> Option<When> {
    Some(When { day: Some(day), part: part(of), ..When::default() })
}

fn after(ms: i64) -> Option<When> {
    Some(When { ahead: Some(ms), ..When::default() })
}

fn each(days: &[i64], of: Option<&str>) -> Option<When> {
    Some(When { every: Some(days.into()), part: part(of), ..When::default() })
}

type Make = fn(&Hit) -> Option<When>;

const PART: &str = "(morning|afternoon|evening|night)";

/// All of them begin at the start of what they are given.
static PIECES: LazyLock<Vec<(Re, Make)>> = LazyLock::new(|| {
    let names: Vec<&str> = NUMBERS.iter().map(|(n, _)| *n).collect();
    let num_ = format!(r"(\d{{1,4}}|{})", names.join("|"));
    let units = "(second|sec|minute|min|hour|hr|day|week)s?";
    let day = format!("({})s?", DAYS.join("|"));
    let month = format!("({})", MONTHS.map(|m| format!("{m}|{}", &m[..3])).join("|"));
    let half_ = r"(a\.?m\.?|p\.?m\.?)(?![a-z])";
    let on_days = DAYS.map(|d| format!("{d}s")).join("|on ");
    let all: Vec<(String, Make)> = vec![
        ("in (?:about )?half an hour".into(), |_| after(1_800_000)),
        ("in (?:about )?(?:a )?quarter of an hour".into(), |_| after(900_000)),
        (format!("in (?:about )?{num_} {units}( and a half)?(?:,? (?:and )?{num_} {units})?"), |m| {
            let one = unit(m.n(2)?);
            after(num(m.n(1)?) * one + if m.n(3).is_some() { one / 2 } else { 0 } + m.n(4).map_or(0, |n| num(n) * m.n(5).map_or(0, unit)))
        }),
        ("(?:every|each) (?:single )?day|daily".into(), |_| each(&[0, 1, 2, 3, 4, 5, 6], None)),
        (format!("(?:every|each) (?:single )?{PART}"), |m| each(&[0, 1, 2, 3, 4, 5, 6], m.n(1))),
        ("(?:every|each) (?:weekday|school day|work ?day)|on (?:weekdays|school days|work ?days)".into(), |_| each(&[1, 2, 3, 4, 5], None)),
        ("(?:every|each) weekend|on (?:the )?weekends".into(), |_| each(&[0, 6], None)),
        (format!("(?:every|each) {day}(?:(?:,? and |, ?| ){day})*(?: {PART})?|on {on_days}"), |m| {
            let text = m.all().to_lowercase();
            let days: Vec<i64> = (0..7).filter(|i| text.contains(DAYS[*i as usize])).collect();
            each(&days, ["morning", "afternoon", "evening", "night"].into_iter().filter_map(|p| Some((text.find(p)?, p))).min().map(|(_, p)| p))
        }),
        ("(?:at |by |around )?(noon|midday|midnight)".into(), |m| on_clock(if m.n(1)?.eq_ignore_ascii_case("midnight") { 0 } else { 12 }, 0, None, true)),
        (format!("(?:at |by |around )?(half|(?:a )?quarter|{num_}(?: minutes?)?) (past|after|to|before|til) {num_}(?: o.?clock)?(?: ?{half_})?"), |m| {
            let (much, way) = (m.n(1)?.to_lowercase(), m.n(3)?.to_lowercase());
            let by = if much.contains("half") { 30 } else if much.contains("quarter") { 15 } else { num(m.n(2)?) };
            let (h, late) = (num(m.n(4)?), way == "past" || way == "after");
            if !(1..=12).contains(&h) || by >= 60 {
                return None;
            }
            let clock = Clock { h: if late { h } else if h == 1 { 12 } else { h - 1 }, m: if late { by } else { 60 - by }, sure: m.n(5).is_some(), half: half(m.n(5)) };
            Some(When { clock: Some(clock), ..When::default() })
        }),
        (format!(r"(?:at |by |around )?(\d{{1,2}})[:.h](\d{{2}})(?: ?{half_})?"), |m| on_clock(num(m.n(1)?), num(m.n(2)?), m.n(3), true)),
        (format!("(?:at |by |around )?{num_} ?{half_}"), |m| on_clock(num(m.n(1)?), 0, m.n(2), true)),
        (format!("(?:at |by |around ){num_}(?: o.?clock)?"), |m| Some(num(m.n(1)?)).filter(|h| *h <= 12).and_then(|h| on_clock(h, 0, None, false))),
        (format!("{num_} o.?clock"), |m| on_clock(num(m.n(1)?), 0, None, true)),
        ("tonight".into(), |_| on_day(Day::Ahead { ahead: 0 }, Some("night"))),
        (format!("(?:the )?day after tomorrow(?: {PART})?"), |m| on_day(Day::Ahead { ahead: 2 }, m.n(1))),
        (format!("(today|tomorrow)(?: {PART})?"), |m| on_day(Day::Ahead { ahead: i64::from(!m.n(1)?.eq_ignore_ascii_case("today")) }, m.n(2))),
        (format!("this {PART}"), |m| on_day(Day::Ahead { ahead: 0 }, m.n(1))),
        (format!("(?:in the|at) {PART}"), |m| Some(When { part: part(m.n(1)), ..When::default() })),
        (format!("(?:on |next |this |on the next )?{day}(?: {PART})?"), |m| {
            let name = m.n(1)?.to_lowercase();
            on_day(Day::Weekday { weekday: DAYS.iter().position(|d| *d == name)? as i64 }, m.n(2))
        }),
        (format!(r"(?:on )?{month} (?:the )?(\d{{1,2}})(?:st|nd|rd|th)?"), |m| on_date(m.n(2)?, m.n(1))),
        (format!(r"(?:on )?(?:the )?(\d{{1,2}})(?:st|nd|rd|th)? (?:of )?{month}"), |m| on_date(m.n(1)?, m.n(2))),
        (r"on the (\d{1,2})(?:st|nd|rd|th)".into(), |m| on_date(m.n(1)?, None)),
    ];
    all.into_iter().map(|(p, make)| (Re::new(&format!(r"^(?:{p})(?![\p{{L}}\p{{N}}:%]|[.,]\d)"), "iu"), make)).collect()
});

/// Puts two halves of a time together. None when they say the same thing twice.
pub fn join(a: &When, b: &When) -> Option<When> {
    if (a.ahead.is_some() && b.ahead.is_some()) || (a.clock.is_some() && b.clock.is_some()) || (a.part.is_some() && b.part.is_some()) || (a.day.is_some() && b.day.is_some()) || (a.every.is_some() && b.every.is_some()) {
        return None;
    }
    let w = When {
        ahead: a.ahead.or(b.ahead),
        clock: a.clock.clone().or_else(|| b.clock.clone()),
        part: a.part.or(b.part),
        day: a.day.clone().or_else(|| b.day.clone()),
        every: a.every.clone().or_else(|| b.every.clone()),
    };
    let more = w.clock.is_some() || w.part.is_some() || w.day.is_some() || w.every.is_some();
    (!(w.ahead.is_some() && more) && !(w.every.is_some() && w.day.is_some())).then_some(w)
}

/// The time that begins right here, as long as it goes on, and where it ends.
pub fn read(text: &str, from: usize) -> Option<(When, usize)> {
    let (mut when, mut end, mut at) = (When::default(), None, from);
    loop {
        let rest = &text[at..];
        let next = PIECES.iter().find_map(|(piece, make)| {
            let m = piece.get(rest)?;
            Some((join(&when, &make(&m)?)?, at + m.end()))
        });
        let Some((more, to)) = next else { break };
        (when, end) = (more, Some(to));
        at = to + text[to..].find(|c: char| c != ',' && !c.is_whitespace()).unwrap_or(text.len() - to);
    }
    end.map(|end| (when, end))
}

/// `morning`: for getting up, "7" is seven in the morning.
fn hours(c: &Clock, part: Option<Part>, morning: bool) -> Vec<i64> {
    if let Some(half) = c.half {
        return vec![c.h % 12 + if half == "pm" { 12 } else { 0 }];
    }
    if c.h > 12 || c.h == 0 {
        return vec![c.h];
    }
    let (am, pm) = (c.h % 12, c.h % 12 + 12);
    match part {
        Some(Part::Morning) => vec![am],
        Some(Part::Night) if am < 5 => vec![am],
        Some(_) => vec![pm],
        // First the more likely one: between seven in the morning and seven in the evening.
        None if morning => if am >= 5 { vec![am] } else { vec![pm, am] },
        None => if am >= 7 { vec![am, pm] } else { vec![pm, am] },
    }
}

/// i64::MAX when there is none.
pub fn next_of(e: &Every, after: i64) -> i64 {
    let d = clock::read(after);
    (0..=8).filter(|i| e.days.contains(&((d.weekday + i) % 7))).find_map(|i| clock::at(d.year, d.month, d.date + i, e.h, e.m).filter(|t| *t > after)).unwrap_or(i64::MAX)
}

/// The moment that is meant. None when it is over for today.
pub fn settle(w: &When, now: i64, morning: bool) -> Option<(i64, Option<Every>)> {
    if let Some(ahead) = w.ahead {
        return Some((now + ahead, None));
    }
    let (hours, m) = match &w.clock {
        Some(c) => (hours(c, w.part, morning), c.m),
        None => (
            vec![match w.part {
                None | Some(Part::Morning) => 9,
                Some(Part::Afternoon) => 15,
                Some(Part::Evening) => 18,
                Some(Part::Night) => 20,
            }],
            0,
        ),
    };
    if let Some(days) = &w.every {
        let every = Every { days: days.clone(), h: hours[0], m };
        return Some((next_of(&every, now), Some(every)));
    }
    let d = clock::read(now);
    let on = |ahead: i64, h: i64| clock::at(d.year, d.month, d.date + ahead, h, m).unwrap_or(i64::MAX);
    let today = |same_day: bool| {
        let mut left: Vec<i64> = hours.iter().map(|h| on(0, *h)).filter(|t| *t > now).collect();
        left.sort();
        // Soon is always meant. Otherwise not in the middle of the night, unless the day is certain.
        left.into_iter().find(|t| *t - now < 3 * 3_600_000 || same_day || hours.len() == 1 || (7..22).contains(&clock::read(*t).hour))
    };
    let at = match w.day {
        None => today(false).unwrap_or_else(|| on(1, hours[0])),
        // "Tonight at 1" is after midnight.
        Some(Day::Ahead { ahead: 0 }) => if w.part == Some(Part::Night) && hours[0] < 5 { on(1, hours[0]) } else { today(true)? },
        Some(Day::Ahead { ahead }) => on(ahead, hours[0]),
        Some(Day::Weekday { weekday }) => match (weekday - d.weekday).rem_euclid(7) {
            0 => today(true).unwrap_or_else(|| on(7, hours[0])),
            ahead => on(ahead, hours[0]),
        },
        Some(Day::Date { month, date }) => (0..24).find_map(|i| {
            let t = match month {
                None => clock::at(d.year, d.month + i, date, hours[0], m),
                Some(month) => clock::at(d.year + i as i32, month, date, hours[0], m),
            }?;
            // The 31st is not in every month.
            (clock::read(t).date == date && t > now).then_some(t)
        })?,
    };
    Some((at, None))
}

/// "today at 5:00 PM", "every weekday at 4:00 PM".
pub fn say(at: i64, every: Option<&Every>, now: i64) -> String {
    let time = clock::time(at);
    if let Some(Every { days, .. }) = every {
        let (mut all, mut week) = (days.clone(), days.clone());
        all.sort();
        week.sort_by_key(|d| (d + 6) % 7);
        let names: Vec<String> = week.iter().map(|d| capital(DAYS[*d as usize % 7])).collect();
        let which = match all.as_slice() {
            [0, 1, 2, 3, 4, 5, 6] => "day".into(),
            [1, 2, 3, 4, 5] => "weekday".into(),
            [0, 6] => "weekend day".into(),
            _ => match names.split_last() {
                Some((last, more)) if !more.is_empty() => format!("{} and {last}", more.join(", ")),
                _ => names.concat(),
            },
        };
        return format!("every {which} at {time}");
    }
    let (d, today) = (clock::read(at), clock::read(now));
    let midnight = |m: &clock::Moment| clock::at(m.year, m.month, m.date, 0, 0).unwrap_or(0);
    let ahead = ((midnight(&d) - midnight(&today)) as f64 / 86_400_000.0).round() as i64;
    let day = match ahead {
        0 => "today".into(),
        1 => "tomorrow".into(),
        2..7 => format!("on {}", capital(DAYS[d.weekday as usize])),
        _ => format!("on {} {}{}", capital(MONTHS[d.month as usize]), d.date, if d.year == today.year { String::new() } else { format!(", {}", d.year) }),
    };
    format!("{day} at {time}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(text: &str) -> String {
        let now = clock::at(2026, 11, 30, 14, 0).unwrap();
        let (w, end) = read(text, 0).unwrap();
        assert_eq!(end, text.len(), "{text}");
        settle(&w, now, false).map_or("over".into(), |(at, every)| {
            let m = clock::read(at);
            format!("{}-{} {}{}", m.month + 1, m.date, m.hour, if every.is_some() { " again" } else { "" })
        })
    }

    #[test]
    fn times_as_they_are_said() {
        for (text, is) in [
            ("tomorrow at half past 4", "12-31 16"), ("in an hour and a half", "12-30 15"), ("every weekday at 9 am", "12-31 9 again"), ("at 5", "12-30 17"), ("on friday morning", "1-1 9"),
            ("tonight at 1", "12-31 1"), ("today at 9 am", "over"), ("on january 5th at noon", "1-5 12"), ("on the 31st", "12-31 9"), ("every monday and friday evening", "1-1 18 again"),
        ] {
            assert_eq!(said(text), is, "{text}");
        }
    }
}
