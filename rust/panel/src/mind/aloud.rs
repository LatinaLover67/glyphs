//! Gets a text ready to be spoken by the natural voice, and its sound ready to be played.
use super::js::{len, re};

pub const RATE: usize = 24_000;

/// The natural voice only knows English. Everything else is read by the voice of the system.
pub fn is_english(text: &str) -> bool {
    let (mut letters, mut foreign) = (0usize, 0usize);
    for h in re!(r"\p{L}", "gu").all(text) {
        letters += 1;
        foreign += usize::from(h.all() > "z");
    }
    if letters == 0 || foreign as f64 > (letters as f64 * 0.04).max(2.0) {
        return false;
    }
    // A few words may well be the name of something.
    text.split_whitespace().count() < 6
        || re!(r"\b(?:the|a|an|is|are|was|to|of|in|on|and|or|for|you|your|it|its|i|i'm|this|that|there|here|not|no|yes|done|with|what|which|now|at|be|have|has|did|do|can|will|opened|undone|by|from)\b", "i").is(text)
}

/// Without the marks of a chat.
pub fn unmarked(text: &str) -> String {
    re!(r"\[([^\]]+)\]\([^)]+\)", "g").put_all(&re!("[*_`#>]+", "g").put_all(text, ""), "$1")
}

/// What is written differently than it is said.
pub fn spoken(text: &str) -> String {
    let t = unmarked(text);
    let t = re!(r"https?:\/\/(?:www\.)?([^\s/]+)\S*", "gi").put_all(&t, "$1");
    let t = t.replace(['“', '”', '„'], "\"").replace(['‘', '’'], "'").replace('…', "...");
    let t = re!(r"(\d)\s*[×x]\s*(?=\d)", "g").put_all(&t, "$1 times ");
    let t = re!(r"(\d)\s*÷\s*(?=\d)", "g").put_all(&t, "$1 divided by ");
    let t = re!(r"\s=\s", "g").put_all(&t, " is ");
    let t = re!(r"(\d)\s*°\s*C\b", "g").put_all(&t, "$1 degrees Celsius");
    let t = re!(r"(\d)\s*°\s*F\b", "g").put_all(&t, "$1 degrees Fahrenheit");
    let mut t = re!(r"(\d)\s?km\/h\b", "g").put_all(&t, "$1 kilometers per hour");
    for (unit, said) in [
        (re!(r"(\d)\s?km\b", "g"), "$1 kilometers"),
        (re!(r"(\d)\s?cm\b", "g"), "$1 centimeters"),
        (re!(r"(\d)\s?mm\b", "g"), "$1 millimeters"),
        (re!(r"(\d)\s?kg\b", "g"), "$1 kilograms"),
        (re!(r"(\d)\s?GB\b", "g"), "$1 gigabytes"),
        (re!(r"(\d)\s?MB\b", "g"), "$1 megabytes"),
        (re!(r"(\d)\s?ft\b", "g"), "$1 feet"),
        (re!(r"(\d)\s?m\b", "g"), "$1 meters"),
    ] {
        t = unit.put_all(&t, said);
    }
    let t = re!(r"\bCtrl\b", "gi").put_all(&t, "Control");
    let t = re!(r"\b(Control|Alt|Shift|Win|Windows|Cmd)\s?\+\s?(?=\w)", "gi").put_all(&t, "$1 ");
    // A file is said "summary dot text", not "summary." and then something else.
    let t = re!(r"([\p{L}\p{N}_-])\.(?=[a-z][a-z0-9]{1,4}\b)", "giu").put_all(&t, "$1 dot ");
    let t = re!(r"\s*\n+\s*", "g").put_all(&t, ". ");
    let t = re!(r"([.!?:,;])\s*\.(?=\s|$)", "g").put_all(&t, "$1");
    let t = re!(r"[\p{Extended_Pictographic}\u{fe0f}]", "gu").put_all(&t, "");
    super::js::trim(&re!(r"\s+", "g").put_all(&t, " ")).into()
}

/// Letters in the first part, the second and so on. A part takes about half as long to make as to say, so each one buys
/// the time for a longer one.
const MOST: [usize; 5] = [45, 60, 80, 110, 160];

/// Cuts a text where a speaker breathes, so that the first part can be heard while the others are being made.
pub fn parts(text: &str) -> Vec<String> {
    let mut sentences: Vec<String> = Vec::new();
    for m in re!(r#".+?(?:[.!?]+["')]*(?=\s|$)|$)"#, "gs").all(text) {
        let s = super::js::trim(m.all());
        if s.is_empty() {
            continue;
        }
        // A dot after these ends no sentence, and neither does one in front of a small letter, as in "9 a.m. on Friday".
        let goes_on = |b: &str| re!(r#"(?:^|[\s("'])(?:Dr|Mr|Mrs|Ms|Prof|St|Jr|Sr|vs|etc|approx|No|Nr|Fig|e\.g|i\.e|[A-Z])\.$"#).is(b) || (b.ends_with('.') && re!(r"^\p{Ll}", "u").is(s));
        match sentences.last_mut() {
            Some(before) if goes_on(before) => *before = format!("{before} {s}"),
            _ => sentences.push(s.into()),
        }
    }
    let mut out: Vec<String> = Vec::new();
    for s in &sentences {
        let mut rest = s.as_str();
        loop {
            let most = MOST[out.len().min(MOST.len() - 1)];
            if len(rest) <= most {
                break;
            }
            let Some(at) = cut(rest, most) else { break };
            out.push(super::js::trim(&rest[..at]).into());
            rest = super::js::trim(&rest[at..]);
        }
        let many = out.len() > 1;
        match out.last_mut() {
            // Very short sentences sound better together, but not at the cost of the first one.
            Some(last) if many && len(last) + len(rest) < 70 && re!(r#"[.!?]["')]*$"#).is(last) => *last = format!("{last} {rest}"),
            _ => out.push(rest.into()),
        }
    }
    out
}

/// The place of the last breath before `most`, or the first one after it.
fn cut(text: &str, most: usize) -> Option<usize> {
    let whole = len(text);
    let all: Vec<(usize, usize)> = re!(r#"[,;:]["')]*\s|\s[-–—]\s|\s(?=(?:and|but|because|so|which|while|then)\s)"#, "g")
        .all(text)
        .iter()
        .map(|h| (h.end(), len(&text[..h.end()])))
        .filter(|(_, n)| *n >= 12 && whole - n >= 12)
        .collect();
    all.iter().rfind(|(_, n)| *n <= most).or_else(|| all.iter().find(|(_, n)| *n <= most * 2)).map(|(at, _)| *at)
}

/// Takes the silence off both ends, leaves a breath at the end of a sentence, and makes it as loud as other voices.
/// 16 bits, one channel, 24 kHz.
pub fn trim(pcm: &[u8], ends: bool) -> Vec<u8> {
    let all: Vec<i16> = pcm.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect();
    let peak = all.iter().map(|v| (*v as f64).abs()).fold(0.0, f64::max);
    if peak < 200.0 {
        return Vec::new();
    }
    let (heard, ms) = (|v: &i16| (*v as f64).abs() > peak * 0.02, RATE / 1000);
    let (first, last) = (all.iter().position(heard).unwrap_or(0), all.iter().rposition(heard).unwrap_or(0));
    let breath = if ends { 260 } else { 90 };
    let (from, to) = (first.saturating_sub(25 * ms), all.len().min(last + breath * ms));
    let gain = (0.72 * 32_767.0 / peak).min(3.0);
    all[from..to].iter().flat_map(|v| ((*v as f64 * gain + 0.5).floor() as i16).to_le_bytes()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_said_the_way_people_say_it() {
        assert_eq!(spoken("**Saved** as [notes.txt](file:///x), 3x4 = 12…"), "Saved as notes dot txt, 3 times 4 is 12..");
        assert_eq!(spoken("Press Ctrl + S. It is 20°C, 5 km away 😀\nDone."), "Press Control S. It is 20 degrees Celsius, 5 kilometers away . Done.");
        assert!(is_english("Done.") && !is_english("Привет, как дела") && !is_english("Das hier ist kein englischer Satz sondern deutsch"));
    }

    #[test]
    fn it_is_cut_where_one_breathes() {
        assert_eq!(parts("Dr. Smith comes at 9 a.m. on Friday. Fine."), ["Dr. Smith comes at 9 a.m. on Friday.", "Fine."]);
        let long = parts("I opened the page that you asked for, and after that I looked at every single price on it, because you wanted the cheapest one.");
        assert_eq!(long[0], "I opened the page that you asked for,");
        assert_eq!(long.join(" ").len(), 127);
    }

    #[test]
    fn silence_goes_and_quiet_gets_louder() {
        let mut s = vec![0i16; 24_000];
        s[10_000..12_000].fill(4000);
        let out = trim(&s.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>(), true);
        assert_eq!(out.len() / 2, 600 + 2000 - 1 + 260 * 24);
        assert_eq!(i16::from_le_bytes([out[1400], out[1401]]), 12_000);
        assert!(trim(&[0; 100], true).is_empty());
    }
}
