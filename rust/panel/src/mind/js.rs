//! Text and patterns by the rules of JavaScript.
use std::ops::Range;
use unicode_normalization::UnicodeNormalization;

pub struct Re(regress::Regex);

/// A pattern that is made once. `re!("^a", "i")`
macro_rules! re {
    ($pattern:expr) => {
        re!($pattern, "")
    };
    ($pattern:expr, $flags:expr) => {{
        static RE: std::sync::LazyLock<$crate::mind::js::Re> = std::sync::LazyLock::new(|| $crate::mind::js::Re::new($pattern, $flags));
        &*RE
    }};
}
pub(crate) use re;

pub struct Hit<'t> {
    text: &'t str,
    is: regress::Match,
}

impl<'t> Hit<'t> {
    pub fn at(&self) -> usize {
        self.is.range().start
    }
    pub fn end(&self) -> usize {
        self.is.range().end
    }
    pub fn all(&self) -> &'t str {
        &self.text[self.is.range()]
    }
    /// What stood in a pair of brackets, counted from one.
    pub fn n(&self, i: usize) -> Option<&'t str> {
        self.is.group(i).map(|r: Range<usize>| &self.text[r])
    }
    /// The first of these that caught something.
    pub fn any(&self, of: &[usize]) -> Option<&'t str> {
        of.iter().find_map(|i| self.n(*i))
    }
}

/// Without the space around it. The mark that some files begin with counts as space.
pub fn trim(s: &str) -> &str {
    s.trim_matches(|c: char| c == '\u{feff}' || c.is_whitespace() && c != '\u{85}')
}

impl Re {
    pub fn new(pattern: &str, flags: &str) -> Re {
        Re(regress::Regex::with_flags(pattern, flags).unwrap_or_else(|e| panic!("{pattern}: {e}")))
    }
    pub fn is(&self, text: &str) -> bool {
        self.0.find(text).is_some()
    }
    pub fn get<'t>(&self, text: &'t str) -> Option<Hit<'t>> {
        self.0.find(text).map(|is| Hit { text, is })
    }
    pub fn all<'t>(&self, text: &'t str) -> Vec<Hit<'t>> {
        self.0.find_iter(text).map(|is| Hit { text, is }).collect()
    }
    /// The first one only. `$1` is the first pair of brackets.
    pub fn put(&self, text: &str, with: &str) -> String {
        self.0.replace(text, with)
    }
    pub fn put_all(&self, text: &str, with: &str) -> String {
        self.0.replace_all(text, with)
    }
    pub fn put_each(&self, text: &str, with: impl Fn(&str) -> String) -> String {
        let (mut out, mut from) = (String::new(), 0);
        for h in self.all(text) {
            out.push_str(&text[from..h.at()]);
            out.push_str(&with(h.all()));
            from = h.end();
        }
        out.push_str(&text[from..]);
        out
    }
    pub fn split<'t>(&self, text: &'t str) -> Vec<&'t str> {
        let (mut out, mut from) = (Vec::new(), 0);
        for h in self.all(text) {
            out.push(&text[from..h.at()]);
            from = h.end();
        }
        out.push(&text[from..]);
        out
    }
}

/// The length as JavaScript counts it.
pub fn len(s: &str) -> usize {
    if s.is_ascii() { s.len() } else { s.encode_utf16().count() }
}

/// The first `n` of that length.
pub fn first(s: &str, n: usize) -> &str {
    let mut room = n;
    for (at, c) in s.char_indices() {
        if c.len_utf16() > room {
            return &s[..at];
        }
        room -= c.len_utf16();
    }
    s
}

pub fn nfkc(s: &str) -> String {
    if s.is_ascii() { s.into() } else { s.nfkc().collect() }
}

/// Spaces in a row become one, and those around it go.
pub fn squeeze(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// A number written the way JavaScript understands it, and nothing endless.
pub fn number(s: &str) -> Option<f64> {
    let t = s.trim();
    (!t.is_empty() && t.bytes().all(|b| b.is_ascii_digit() || b"+-.eE".contains(&b))).then(|| t.parse().ok()).flatten().filter(|n: &f64| n.is_finite())
}

pub fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// None when it is not well written.
pub fn decode(s: &str) -> Option<String> {
    let (b, mut out, mut i) = (s.as_bytes(), Vec::new(), 0);
    while i < b.len() {
        if b[i] == b'%' {
            let hex = b.get(i + 1..i + 3).filter(|h| h.iter().all(u8::is_ascii_hexdigit))?;
            out.push(u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_as_javascript_has_it() {
        assert_eq!((len("a😀"), first("a😀b", 2), first("a😀b", 3)), (3, "a", "a😀"));
        assert_eq!(re!(r"\s+(?=\S)").split("a  b c"), ["a", "b", "c"]);
        assert_eq!(re!("(b)", "g").put_all("abcb", "<$1>"), "a<b>c<b>");
        assert_eq!(re!("[a-c]").put_each("xaby", |s| s.to_uppercase()), "xABy");
        assert_eq!((encode("a b&ü"), decode("a%20b%C3%BC"), decode("100%")), ("a%20b%26%C3%BC".into(), Some("a bü".into()), None));
        assert_eq!((number(" 1e3 "), number("inf"), number("")), (Some(1000.0), None, None));
    }
}
