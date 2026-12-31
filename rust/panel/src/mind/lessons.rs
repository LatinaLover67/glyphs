//! What the user teaches Glyphs. A lesson either stands for what was said ("homework" means "open Google Classroom") or
//! goes along with the task as a rule.
use super::js::{first, len, nfkc, re};
use serde::{Deserialize, Serialize};

const MOST_RULES: usize = 8;
const MOST_CHARS: usize = 900;
const MOST_LESSONS: usize = 60;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Lesson {
    pub when: String,
    pub then: String,
}

pub fn words(s: &str) -> Vec<String> {
    if s.is_ascii() {
        return s.replace('\'', "").to_ascii_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).map(Into::into).collect();
    }
    let flat = nfkc(&s.to_lowercase()).replace(['’', '\''], "");
    re!(r"[\p{L}\p{N}]+", "gu").all(&flat).iter().map(|h| h.all().into()).collect()
}

pub fn polite(word: &str) -> bool {
    ["please", "pls", "hey", "hi", "ok", "okay", "glyphs", "can", "could", "would", "will", "you", "just", "now", "thanks"].contains(&word)
}

/// What is left of a request without its politeness.
pub fn core(s: &str) -> String {
    words(s).into_iter().filter(|w| !polite(w)).collect::<Vec<_>>().join(" ")
}

const PREFIX: &str = r"^(?:(?:ok|okay|hey|hi|please|glyphs|so|and)[\s,]+)*(?:(?:from now on|in (?:the )?future|next time|remember(?: that| this)?|learn(?: that| this)?|keep in mind(?: that)?)[\s,:]+)";
const WHEN: &str = r"^(?:(?:every ?time|when(?:ever)?|if|next time)\s+i\s+(?:say|ask(?:\s+(?:you\s+)?(?:for|to))?|tell\s+you(?:\s+to)?|type|write|want(?:\s+to)?)\s+)";
/// What stands between the two halves when neither quotes nor a comma do.
const SPLIT: &str = r"\s*(?:,\s*(?:then\s+)?(?:you\s+(?:should|must|have\s+to|need\s+to)\s+|i\s+(?:mean|want\s+you\s+to)\s+|it\s+means\s+|that\s+means\s+)?|\s+(?:then|you\s+(?:should|must|have\s+to|need\s+to)|i\s+(?:mean|want\s+you\s+to)|it\s+means|that\s+means)\s+)";
const VERB: &str = r"\s+(?=(?:open|go\s+to|launch|start|click|press|type|search|play|close|show|use|do|run|write|turn)\s)";

fn tidy(s: &str) -> String {
    let t = re!("^[\"“]+|[\"”]+$", "g").put_all(s.trim(), "");
    let t = re!(r"^(?:then|please)\s+", "i").put(&t, "");
    re!(r"[\s.]+$").put(&t, "").trim().into()
}

fn lesson(when: &str, then: &str) -> Option<Lesson> {
    let w = re!("[,!?]+$").put(&tidy(when), "");
    let l = Lesson { when: first(&w, 120).into(), then: first(&tidy(then), 500).into() };
    (!l.then.is_empty() && core(&l.then) != core(&l.when)).then_some(l)
}

/// "When I say homework, open Google Classroom" and the like, or None for an ordinary request.
pub fn read(text: &str) -> Option<Lesson> {
    let said = text.trim();
    if said.is_empty() || len(said) > 700 || said.ends_with('?') {
        return None;
    }
    let rest = re!(PREFIX, "i").put(said, "");
    if let Some(when) = re!(WHEN, "i").get(&rest) {
        let body = &rest[when.end()..];
        if let Some(q) = re!("^[\"“](.+?)[\"”][\\s,]*(.+)$", "s").get(body) {
            return lesson(q.n(1)?, &re!(r"^(?:then|you\s+should|i\s+(?:mean|want\s+you\s+to)|it\s+means)\s+", "i").put(q.n(2)?, ""));
        }
        let at = re!(SPLIT, "i").get(body).or_else(|| re!(VERB, "i").get(body))?;
        return (at.at() > 0).then(|| lesson(&body[..at.at()], &body[at.end()..])).flatten();
    }
    if rest != said {
        // "Next time" and "from now on" come before a rule, and so may "remember to".
        return match re!("^[\"“]?(.{1,80}?)[\"”]?\\s+means\\s+(.+)$", "i").get(&rest) {
            Some(m) => lesson(m.n(1)?, m.n(2)?),
            None => lesson("", &re!(r"^to\s+", "i").put(&rest, "")),
        };
    }
    re!(r"^(?:always|never(?!\s*mind))\s+\S+\s+\S", "i").is(said).then(|| lesson("", said)).flatten()
}

/// The newest word counts: a lesson for the same words takes the place of the old one.
pub fn learn(all: &[Lesson], said: &Lesson) -> Vec<Lesson> {
    let Some(l) = lesson(&said.when, &said.then) else { return all.into() };
    let (when, then) = (core(&l.when), core(&l.then));
    let mut all: Vec<Lesson> = all.iter().filter(|o| if l.when.is_empty() { core(&o.then) != then } else { core(&o.when) != when }).cloned().collect();
    all.push(l);
    all.split_off(all.len().saturating_sub(MOST_LESSONS))
}

/// How a lesson is repeated back.
pub fn say(l: &Lesson) -> String {
    if l.when.is_empty() { format!("Got it. I will remember this: {}.", l.then) } else { format!("Got it. When you say “{}”, I will do this: {}.", l.when, l.then) }
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Meant {
    pub text: String,
    pub taught: Vec<String>,
}

/// What the user means, and the rules that go with it.
pub fn apply(text: &str, all: &[Lesson]) -> Meant {
    let asked = core(text);
    let same = all.iter().rposition(|l| !l.when.is_empty() && core(&l.when) == asked);
    let meant = same.map_or(text, |i| &all[i].then);
    let heard = words(&format!("{text} {meant}"));
    let fits: Vec<&Lesson> = all
        .iter()
        .enumerate()
        .filter(|(i, l)| Some(*i) != same && !l.then.is_empty() && words(&l.when).iter().filter(|w| !polite(w)).all(|w| heard.contains(w)))
        .map(|(_, l)| l)
        .collect();
    let mut taught: Vec<String> = Vec::new();
    let mut long = 0;
    // Those that name something in this request matter more than general ones, and newer ones more than older ones.
    for l in fits.iter().rev().filter(|l| !l.when.is_empty()).chain(fits.iter().rev().filter(|l| l.when.is_empty())) {
        let line = if l.when.is_empty() { l.then.clone() } else { format!("When the user says \"{}\", do this: {}", l.when, l.then) };
        if taught.len() < MOST_RULES && long + len(&line) <= MOST_CHARS {
            long += len(&line);
            taught.push(line);
        }
    }
    Meant { text: meant.into(), taught }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lessons_are_told_apart_from_requests() {
        let l = |w: &str, t: &str| Some(Lesson { when: w.into(), then: t.into() });
        assert_eq!(read("When I say homework, open Google Classroom."), l("homework", "open Google Classroom"));
        assert_eq!(read("from now on answer in German"), l("", "answer in German"));
        assert_eq!((read("open my homework"), read("never mind")), (None, None));
    }
}
