//! What was said: whether it is a call, a word that works at once, or nothing at all.
use super::js::{Re, len, re};
use std::sync::LazyLock;

/// Words that must work instantly, without waiting for a model. Only when they are all that was said: "stop" stops,
/// "stop at the next page" is something to do.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Intent {
    Stop,
    Pause,
    Resume,
    Yes,
    No,
}

pub fn intent(text: &str) -> Option<Intent> {
    let t = re!(r"[^\p{L}\p{N}]+", "gu").put_all(&text.to_lowercase(), " ");
    let t = t.trim();
    if t.is_empty() {
        None
    } else if re!(r"^(stop|cancel|abort|halt|quit)( (it|that|this|now|everything|please|the task))*$").is(t) {
        Some(Intent::Stop)
    } else if re!(r"^((wait|pause|freeze)( (a (second|moment|minute|sec)|please|there|up|now|it))*|(hold|hang) on( a (second|moment|minute|sec))?|one (second|moment|sec))$").is(t) {
        Some(Intent::Pause)
    } else if re!(r"^(continue|resume|carry on|go on|keep going|you can continue|your turn|back to you)( please| now)?$").is(t) {
        Some(Intent::Resume)
    } else if re!(r"^(yes|yeah|yep|yup|sure|ok|okay|go ahead|do it|approve|allow( it)?|confirm|send it|please do)( please)?$").is(t) {
        Some(Intent::Yes)
    } else if re!(r"^((no|nope|nah)( no)*|decline|deny|not now|no thanks|no thank you|never ?mind)?( ?(don t|do not)( (do|send|buy|delete|share|allow)( (it|that|this))?)?)?( please)?$").is(t) {
        Some(Intent::No)
    } else {
        None
    }
}

/// Our name, in the spellings the speech model gave it.
const NAME: &str = r"gl[iy](?:ph|pp?|ff?)s?(?![\p{L}'])";
/// Behind a "hey" these can only be meant for us, however it was written down.
const CALLED: &str = r"(?:gl[iye](?:ph|pp?|ff?|mps?e?|s)s?|b?lips|clips|cliffs?)(?![\p{L}'])";
static BEFORE: LazyLock<Re> = LazyLock::new(|| Re::new(&format!(r"^[^\p{{L}}\p{{N}}]*(?:(?:hey|hi|hello|ok|okay)[^\p{{L}}\p{{N}}]+)?{NAME}[^\p{{L}}\p{{N}}]*"), "iu"));
static AFTER: LazyLock<Re> = LazyLock::new(|| Re::new(&format!(r"[,.!?]\s*(?:hey\s+)?{NAME}[^\p{{L}}\p{{N}}]*$"), "iu"));
static WAKE: LazyLock<Re> = LazyLock::new(|| Re::new(&format!(r"^[^\p{{L}}\p{{N}}]*(?:(?:um+|uh+|oh|so|well|and)[^\p{{L}}\p{{N}}]+)*(?:hey|hay|hi|hello|ok|okay|he|pi)[^\p{{L}}\p{{N}}]*{CALLED}"), "iu"));

/// "Glyphs, open Paint" and "Open Paint, Glyphs" both ask to open Paint. Everything else stays as it was said.
pub fn drop_name(text: &str) -> String {
    super::js::trim(&AFTER.put(&BEFORE.put(text, ""), "")).into()
}

/// What was said after "Hey Glyphs" or "Hey Glyphs, wake up". None when it does not begin with that.
pub fn wakes(text: &str) -> Option<String> {
    let rest = &text[WAKE.get(text)?.end()..];
    // "Wake up" belongs to the call. "Wake up my laptop at seven" does not.
    let rest = re!(r"^[^\p{L}\p{N}]*(?:please\s+)?wake[\s-]*up(?!\s+(?:my|the|me|him|her|us|in|at|on|every\w*)\b)(?!\p{L})", "iu").put(rest, "");
    let rest = re!(r"^[^\p{L}\p{N}]+", "u").put(&rest, "");
    Some(re!(r"^(?:and|then)\s+", "i").put(&rest, ""))
}

/// Speech models invent these from near-silence.
pub fn is_phantom(text: &str) -> bool {
    let t = re!("[.!?…]+$").put(super::js::trim(text), "");
    len(&t) < 2 || re!(r"^(thank you( for watching)?|thanks for watching|bye|cool|you|subtitles by.*|\[.*\]|\(.*\)|♪+)$", "i").is(&t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls_and_words() {
        assert_eq!(wakes("Hey, Glyphs. Wake up!").as_deref(), Some(""));
        assert_eq!(wakes("Um, hey glifs and open Paint").as_deref(), Some("open Paint"));
        assert_eq!((wakes("Glyphs open Paint"), wakes("Hey Glyphs, wake up my laptop at 7").as_deref()), (None, Some("wake up my laptop at 7")));
        assert_eq!((drop_name("Glyphs, open Paint").as_str(), drop_name("Open Paint, Glyphs.").as_str()), ("open Paint", "Open Paint"));
        assert_eq!((intent("Stop it!"), intent("Hold on a second"), intent("stop at the next page")), (Some(Intent::Stop), Some(Intent::Pause), None));
        assert!(is_phantom("Thank you.") && is_phantom("a") && !is_phantom("Open Paint"));
    }
}
