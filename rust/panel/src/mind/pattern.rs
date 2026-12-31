//! "Rename report to summary" also says how to rename notes to ideas. The words of a request that turn up in its steps,
//! as a name that was clicked or a text that was typed, may be others the next time. Every other word has to be the
//! same, because nobody knows what it was good for.
use super::{
    js::{Re, re, squeeze},
    lessons::{polite, words},
    routines::{Doing, Routine, Step},
};
use std::collections::HashMap;

/// A word, and where it stands in what was said.
#[derive(Clone)]
struct Word {
    w: String,
    from: usize,
    to: usize,
}

const MOST_WORDS: usize = 6;

fn is_article(w: &str) -> bool {
    ["the", "a", "an", "my"].contains(&w)
}

/// One word for all that mean the same.
fn alike(w: &str) -> &str {
    match w {
        "create" => "make",
        "launch" => "open",
        "named" => "called",
        "directory" => "folder",
        "shut" => "close",
        other => other,
    }
}

/// They join more to a name than belongs to it, or ask for something to be made up.
const MORE: &str = "^(?:and|or|but|then|also|too|with|without|in|on|at|from|into|onto|inside|under|over|after|before|until|except|if|when|while|because|like|about|for|of|by|to|as|called|something|anything|everything|nothing|whatever|whichever|whoever|someone|any|all|every|each|both|some|no|not|only|name|better|whole|entire|you|your|me|i|we|us|our|mine|new)$";

fn read(said: &str) -> Vec<Word> {
    let all: Vec<Word> = re!(r"[\p{L}\p{N}]+(?:[’'][\p{L}\p{N}]+)*", "gu")
        .all(said)
        .iter()
        .map(|m| Word { w: words(m.all()).concat(), from: m.at(), to: m.end() })
        .filter(|x| !x.w.is_empty() && !polite(&x.w))
        .map(|x| Word { w: alike(&x.w).into(), ..x })
        .collect();
    let Some(first) = all.first() else { return all };
    let is = |w: &str| Word { w: w.into(), ..first.clone() };
    let on = match first.w.as_str() {
        "enable" | "activate" => "on",
        "disable" | "deactivate" => "off",
        _ => "",
    };
    if !on.is_empty() {
        return [is("turn"), is(on)].into_iter().chain(all[1..].iter().cloned()).collect();
    }
    if (first.w != "turn" && first.w != "switch") || all.len() < 3 {
        return all;
    }
    // "Turn Bluetooth on" is "turn on Bluetooth".
    let way = |i: usize| all[i].w == "on" || all[i].w == "off";
    let Some(way) = [1, all.len() - 1].into_iter().find(|i| way(*i)) else { return all };
    let rest = all.iter().enumerate().skip(1).filter(|(i, _)| *i != way).map(|(_, x)| x.clone());
    [is("turn"), all[way].clone()].into_iter().chain(rest).collect()
}

#[derive(Debug, PartialEq, serde::Serialize)]
pub struct Bare {
    pub said: String,
    pub ext: String,
}

/// "report.txt" is said as "report".
pub fn bare(name: &str) -> Bare {
    let name = name.trim();
    let ext = re!(r"\S(\.[a-z]\w{0,4})$", "i").get(name).and_then(|m| m.n(1)).unwrap_or("");
    Bare { said: words(&name[..name.len() - ext.len()]).join(" "), ext: ext.to_lowercase() }
}

/// Words `from` up to `to` of the request that may be others.
struct Slot {
    from: usize,
    to: usize,
    typed: bool,
}

/// The place of these words in the request. None when they are not there side by side, or more than once.
fn place(phrase: &str, ask: &[Word]) -> Option<usize> {
    let look: Vec<&str> = phrase.split(' ').map(alike).collect();
    let mut at = (0..ask.len()).filter(|i| look.iter().enumerate().all(|(n, w)| ask.get(i + n).is_some_and(|x| x.w == *w)));
    at.next().filter(|_| at.next().is_none())
}

/// What a step took from the request, and whether it was typed.
fn taken(s: &Step) -> Option<(String, bool)> {
    match &s.does {
        Doing::Type { text, .. } => Some((bare(text).said, true)),
        Doing::Click { on, .. } => match &on.about {
            Some(about) if !about.is_empty() => Some((about.clone(), false)),
            _ => (!on.name.is_empty() && !on.name.contains('#')).then(|| (words(&on.name).join(" "), false)),
        },
        _ => None,
    }
}

/// None when it is not clear where its words went.
fn slots(r: &Routine, ask: &[Word]) -> Option<Vec<Slot>> {
    let mut all: Vec<Slot> = Vec::new();
    for (said, typed) in r.steps.iter().filter_map(taken).filter(|t| !t.0.is_empty()) {
        let Some(at) = place(&said, ask) else {
            // Its words are all there, but not as one name. Changing one of them could mean anything.
            if typed || said.split(' ').all(|w| ask.iter().any(|x| x.w == w)) {
                return None;
            }
            continue;
        };
        // The word that says what to do stays, also when a button has that name.
        if at == 0 {
            continue;
        }
        let to = at + said.split(' ').count();
        if let Some(same) = all.iter_mut().find(|o| o.from == at && o.to == to) {
            same.typed |= typed;
        } else if all.iter().any(|o| at < o.to && o.from < to) {
            return None;
        } else {
            all.push(Slot { from: at, to, typed });
        }
    }
    all.sort_by_key(|s| s.from);
    // Two in a row have no border.
    (!all.windows(2).any(|s| s[1].from == s[0].to)).then_some(all)
}

type Laid = Vec<(usize, usize)>;

/// Every way to lay the new words over the old ones, or the first two of them. Articles may come and go.
fn lay(ask: &[Word], open: &[Slot], said: &[Word], (i, j): (usize, usize), got: &mut Laid, ways: &mut Vec<Laid>) {
    if ways.len() > 1 {
        return;
    }
    if let Some(slot) = open.iter().find(|s| s.from == i) {
        for to in j + 1..=said.len().min(j + MOST_WORDS + 1) {
            got.push((j, to));
            lay(ask, open, said, (slot.to, to), got, ways);
            got.pop();
        }
        return;
    }
    if ask.get(i).is_some_and(|x| is_article(&x.w)) {
        return lay(ask, open, said, (i + 1, j), got, ways);
    }
    let Some(old) = ask.get(i) else {
        if j >= said.len() {
            ways.push(got.clone());
        }
        return;
    };
    match said.get(j) {
        Some(x) if x.w == old.w => lay(ask, open, said, (i + 1, j + 1), got, ways),
        Some(x) if is_article(&x.w) => lay(ask, open, said, (i, j + 1), got, ways),
        _ => {}
    }
}

struct Fresh {
    said: String,
    raw: String,
}

fn joined(some: &[Word]) -> String {
    some.iter().map(|x| x.w.as_str()).collect::<Vec<_>>().join(" ")
}

/// The routine for a request that differs from its own only in names. None when it does not fit. The routine itself when
/// there is no difference that matters.
pub fn vary(r: &Routine, text: &str) -> Option<Routine> {
    let (ask, said) = (read(&r.ask), read(text));
    let open = slots(r, &ask)?;
    let mut ways = Vec::new();
    lay(&ask, &open, &said, (0, 0), &mut Vec::new(), &mut ways);
    let [way] = ways.as_slice() else { return None };
    let mut fresh: HashMap<String, Fresh> = HashMap::new();
    for (slot, (from, to)) in open.iter().zip(way) {
        let (old, mut from) = (joined(&ask[slot.from..slot.to]), *from);
        while !slot.typed && to - from > 1 && is_article(&said[from].w) {
            from += 1;
        }
        let now = &said[from..*to];
        if joined(now) == old {
            continue;
        }
        let raw = &text[now[0].from..now[now.len() - 1].to];
        let before = &ask[..slot.from].iter().rfind(|x| !is_article(&x.w))?.w;
        // Something in between was left out, such as "please".
        if words(raw).len() != now.len() || now.len() > MOST_WORDS {
            return None;
        }
        // What comes behind these is a name, to be written the way it was said.
        let naming = ["called", "to", "as", "saying", "titled"].contains(&before.as_str()) || (before == "for" && ["search", "find", "look", "google"].contains(&ask[0].w.as_str()));
        if slot.typed && (is_article(&now[0].w) || now.iter().any(|x| re!(MORE).is(&x.w)) || !naming) {
            return None;
        }
        fresh.insert(old, Fresh { said: words(raw).join(" "), raw: raw.into() });
    }
    if fresh.is_empty() {
        return Some(r.clone());
    }
    // All names at once, so that a new one is not taken for the old one of another.
    let mut olds: Vec<&String> = fresh.keys().collect();
    olds.sort_by_key(|o| std::cmp::Reverse(super::js::len(o)));
    let olds: Vec<String> = olds.iter().map(|o| o.replace(' ', r"\s+")).collect();
    let old = Re::new(&format!(r"(?<![\p{{L}}\p{{N}}])(?:{})(?![\p{{L}}\p{{N}}])", olds.join("|")), "giu");
    let mut steps = Vec::new();
    for s in &r.steps {
        let mut s = s.clone();
        s.why = old.put_each(&s.why, |w| fresh.get(&squeeze(&w.to_lowercase())).map_or_else(|| w.into(), |f| f.raw.clone()));
        let now = taken(&s).and_then(|t| fresh.get(&t.0.split(' ').map(alike).collect::<Vec<_>>().join(" ")));
        match (&mut s.does, now) {
            (Doing::Type { text, .. }, Some(now)) => {
                let ext = bare(text).ext;
                if !ext.is_empty() && !bare(&now.raw).ext.is_empty() {
                    return None;
                }
                let t = text.trim();
                *text = format!("{}{}", now.raw, &t[t.len() - ext.len()..]);
            }
            (Doing::Click { on, .. }, Some(now)) => {
                if on.about.as_ref().is_some_and(|a| !a.is_empty()) {
                    on.about = Some(now.said.clone());
                } else {
                    on.says = Some(now.said.clone());
                }
            }
            _ => {}
        }
        steps.push(s);
    }
    Some(Routine { steps, varied: true, ..r.clone() })
}
