//! Keyboards on Wayland: one of our own that has every character, and what is on the one of the user.
use std::{collections::HashMap, ffi::c_void, os::unix::fs::FileExt};

/// The keys by the names that the agent uses, with the numbers that Linux itself gives them (evdev), and what XKB calls
/// them. Wayland and X count from 8 more.
const KEYS: [(&str, u32, &str); 27] = [
    ("escape", 1, "Escape"),
    ("backspace", 14, "BackSpace"),
    ("tab", 15, "Tab"),
    ("enter", 28, "Return"),
    ("ctrl", 29, "Control_L"),
    ("shift", SHIFT, "Shift_L"),
    ("alt", 56, "Alt_L"),
    ("space", 57, "space"),
    ("capslock", 58, "Caps_Lock"),
    ("printscreen", 99, "Print"),
    ("home", 102, "Home"),
    ("up", 103, "Up"),
    ("pageup", 104, "Prior"),
    ("left", 105, "Left"),
    ("right", 106, "Right"),
    ("end", 107, "End"),
    ("down", 108, "Down"),
    ("pagedown", 109, "Next"),
    ("insert", 110, "Insert"),
    ("delete", 111, "Delete"),
    ("volumedown", 114, "XF86AudioLowerVolume"),
    ("volumeup", 115, "XF86AudioRaiseVolume"),
    ("meta", 125, "Super_L"),
    ("contextmenu", 127, "Menu"),
    ("nexttrack", 163, "XF86AudioNext"),
    ("playpause", 164, "XF86AudioPlay"),
    ("previoustrack", 165, "XF86AudioPrev"),
];
pub const SHIFT: u32 = 42;
const ALTGR: u32 = 100;

fn function(n: u32) -> u32 {
    match n {
        1..=10 => 58 + n,
        11 | 12 => 76 + n,
        _ => 170 + n,
    }
}
/// The number of a key by its name. None for one that is known by what it writes.
pub fn code(key: &str) -> Option<u32> {
    if let Some(n) = key.strip_prefix('f').and_then(|n| n.parse().ok()).filter(|n| (1..=24).contains(n)) {
        return Some(function(n));
    }
    KEYS.iter().find(|k| k.0 == key).map(|k| k.1)
}
/// What a held key means to the letters pressed with it.
pub fn mask(code: u32) -> u32 {
    match code {
        SHIFT => 1,
        29 => 4,
        56 => 8,
        125 => 64,
        _ => 0,
    }
}

const ROWS: [(u32, &str, &str); 4] = [(2, "1234567890-=", "!@#$%^&*()_+"), (16, "qwertyuiop[]", "QWERTYUIOP{}"), (30, "asdfghjkl;'`", "ASDFGHJKL:\"~"), (43, "\\zxcvbnm,./", "|ZXCVBNM<>?")];
/// From here on nothing has a meaning that any program would know.
const SPARE: std::ops::Range<u32> = 200..240;

/// A keyboard that has every character. Those that no real one has take turns on keys that nothing uses. It says of itself
/// what its keys mean, so the user's own keyboard and its language stay as they are.
pub struct Keymap {
    /// Where a character is, and whether Shift belongs to it.
    at: HashMap<char, (u32, bool)>,
    lent: HashMap<u32, char>,
    turn: u32,
}

impl Default for Keymap {
    fn default() -> Self {
        let mut at = HashMap::from([(' ', (57, false))]);
        for (first, plain, shifted) in ROWS {
            for (all, shift) in [(plain, false), (shifted, true)] {
                at.extend(all.chars().zip(first..).map(|(c, code)| (c, (code, shift))));
            }
        }
        Keymap { at, lent: HashMap::new(), turn: 0 }
    }
}

impl Keymap {
    /// The last one says that the keyboard has to be handed out anew first.
    pub fn find(&mut self, c: char) -> (u32, bool, bool) {
        if let Some((code, shifted)) = self.at.get(&c) {
            return (*code, *shifted, false);
        }
        let code = SPARE.start + self.turn % SPARE.len() as u32;
        self.turn += 1;
        if let Some(old) = self.lent.insert(code, c) {
            self.at.remove(&old);
        }
        self.at.insert(c, (code, false));
        (code, false, true)
    }

    /// It in the words of XKB.
    pub fn text(&self) -> String {
        let mut keys: Vec<(u32, [String; 2])> = KEYS.iter().map(|k| (k.1, [k.2.to_owned(), String::new()])).collect();
        keys.extend((1..=24).map(|n| (function(n), [format!("F{n}"), String::new()])));
        for (c, (code, shifted)) in self.at.iter().filter(|a| *a.0 != ' ') {
            let i = keys.iter().position(|k| k.0 == *code).unwrap_or_else(|| {
                keys.push((*code, Default::default()));
                keys.len() - 1
            });
            keys[i].1[*shifted as usize] = format!("U{:04X}", *c as u32);
        }
        keys.sort();
        let (mut codes, mut signs) = (String::new(), String::new());
        for (c, [plain, shifted]) in &keys {
            codes += &format!("<K{c}> = {};\n", c + 8);
            signs += &format!("key <K{c}> {{ [ {plain}{}{shifted} ] }};\n", if shifted.is_empty() { "" } else { ", " });
        }
        format!(
            r#"xkb_keymap {{
xkb_keycodes "glyphs" {{ minimum = 8; maximum = 255;
{codes}}};
xkb_types "glyphs" {{ include "complete" }};
xkb_compatibility "glyphs" {{ include "complete" }};
xkb_symbols "glyphs" {{
{signs}modifier_map Shift {{ <K42> }};
modifier_map Lock {{ <K58> }};
modifier_map Control {{ <K29> }};
modifier_map Mod1 {{ <K56> }};
modifier_map Mod4 {{ <K125> }};
}};
}};
"#
        )
    }
}

// ---- The keyboard of the user --------------------------------------------------------------------------------------------

/// Where a letter is on it, and what has to be held for it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub code: u32,
    shift: bool,
    altgr: bool,
}
impl Place {
    /// The keys to press for it, in this order. They are let go the other way round.
    pub fn keys(&self) -> Vec<u32> {
        [self.altgr.then_some(ALTGR), self.shift.then_some(SHIFT), Some(self.code)].into_iter().flatten().collect()
    }
}

/// The keys with letters and signs on them, and the space bar.
fn typed() -> impl Iterator<Item = u32> {
    (2..14).chain(16..28).chain(30..42).chain(43..54).chain([57, 86])
}

/// `signs(code, layout, level)` gives the letter there, `layouts` how many languages the user switches between.
fn places(layouts: u32, third: bool, signs: &dyn Fn(u32, u32, u32) -> Option<char>) -> HashMap<char, Place> {
    let mut each = (0..layouts.max(1)).map(|layout| {
        let mut at = HashMap::new();
        // The easiest way to a letter counts.
        for level in 0..if third { 4 } else { 2 } {
            for code in typed() {
                if let Some(c) = signs(code, layout, level) {
                    at.entry(c).or_insert(Place { code, shift: level % 2 == 1, altgr: level > 1 });
                }
            }
        }
        at
    });
    let mut first = each.next().unwrap_or_default();
    // Which of them is on right now is told to nobody but the window in front. So only what all agree on is certain.
    for other in each {
        first.retain(|c, p| other.get(c) == Some(p));
    }
    first
}

/// GNOME and KDE press keys of the user's own keyboard for us, and drop every letter that is not on it without a word. So
/// this looks up what is on it.
#[derive(Default)]
pub struct Layout(Option<HashMap<char, Place>>);

impl Layout {
    /// `kind` is 1 when it is described in the words of XKB.
    pub fn take(&mut self, kind: u32, file: std::os::fd::OwnedFd, size: usize) {
        let mut b = vec![0; size.min(1 << 24)];
        let read = kind == 1 && std::fs::File::from(file).read_exact_at(&mut b, 0).is_ok();
        self.0 = read.then(|| Layout::read(&b)).flatten();
        if super::bus::tracing() {
            eprintln!("wayland: the keyboard has {}", self.0.as_ref().map_or("not said what is on it".into(), |p| p.keys().collect::<String>()));
        }
    }

    /// Whatever makes windows there knows this library, too.
    fn read(text: &[u8]) -> Option<HashMap<char, Place>> {
        type P = *mut c_void;
        let end = text.iter().position(|b| *b == 0).unwrap_or(text.len());
        let text = std::ffi::CString::new(&text[..end]).ok()?;
        // SAFETY: the functions are described as the library has them, and everything is given back at the end.
        unsafe {
            let x = libloading::Library::new("libxkbcommon.so.0").ok()?;
            let new_context = x.get::<unsafe extern "C" fn(i32) -> P>(b"xkb_context_new").ok()?;
            let new_keymap = x.get::<unsafe extern "C" fn(P, *const i8, i32, i32) -> P>(b"xkb_keymap_new_from_string").ok()?;
            let signs = x.get::<unsafe extern "C" fn(P, u32, u32, u32, *mut *const u32) -> i32>(b"xkb_keymap_key_get_syms_by_level").ok()?;
            let letter = x.get::<unsafe extern "C" fn(u32) -> u32>(b"xkb_keysym_to_utf32").ok()?;
            let count = x.get::<unsafe extern "C" fn(P) -> u32>(b"xkb_keymap_num_layouts").ok()?;
            let (end_keymap, end_context) = (x.get::<unsafe extern "C" fn(P)>(b"xkb_keymap_unref").ok()?, x.get::<unsafe extern "C" fn(P)>(b"xkb_context_unref").ok()?);
            let context = new_context(0);
            if context.is_null() {
                return None;
            }
            let keymap = new_keymap(context, text.as_ptr().cast(), 1, 0);
            let mut out = None;
            if !keymap.is_null() {
                let sign = |code: u32, layout: u32, level: u32| {
                    let mut to = std::ptr::null();
                    if signs(keymap, code + 8, layout, level, &mut to) == 1 && !to.is_null() { *to } else { 0 }
                };
                // ISO_Level3_Shift is what makes the right Alt key an AltGr.
                let third = sign(ALTGR, 0, 0) == 0xfe03;
                out = Some(places(count(keymap), third, &|c, l, n| char::from_u32(letter(sign(c, l, n))).filter(|c| *c >= ' ' && *c != '\u{7f}')));
                end_keymap(keymap);
            }
            end_context(context);
            out
        }
    }

    pub fn find(&self, c: char) -> Option<Place> {
        self.0.as_ref()?.get(&c).copied()
    }
    /// Nobody said what is on the keyboard.
    pub fn unknown(&self) -> bool {
        self.0.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_character_has_a_key() {
        let mut k = Keymap::default();
        assert_eq!((k.find('a'), k.find('A'), k.find('?')), ((30, false, false), (30, true, false), (53, true, false)));
        assert_eq!((k.find('é'), k.find('é'), k.find('€')), ((200, false, true), (200, false, false), (201, false, true)));
        for c in ('一'..).take(39) {
            k.find(c);
        }
        assert!(k.find('é').2, "it had to give way");
        let t = k.text();
        assert!(t.contains("key <K30> { [ U0061, U0041 ] };") && t.contains("<K30> = 38;") && t.contains("key <K1> { [ Escape ] };") && t.contains("key <K88> { [ F12 ] };"));
        assert_eq!((code("f1"), code("f11"), code("f13"), code("enter"), code("a"), mask(29)), (Some(59), Some(87), Some(183), Some(28), None, 4));
    }

    #[test]
    fn letters_are_found_where_all_languages_have_them() {
        // The first language has a and b, the second one has them the other way round, and both have 1.
        let signs = |code: u32, layout: u32, level: u32| match (code, layout, level) {
            (30, 0, 0) | (31, 1, 0) => Some('a'),
            (31, 0, 0) | (30, 1, 0) => Some('b'),
            (2, _, 0) => Some('1'),
            (2, _, 1) => Some('!'),
            (18, _, 2) => Some('€'),
            _ => None,
        };
        let p = places(1, true, &signs);
        assert_eq!((p[&'a'].keys(), p[&'!'].keys(), p[&'€'].keys()), (vec![30], vec![SHIFT, 2], vec![ALTGR, 18]));
        let p = places(2, false, &signs);
        assert!(!p.contains_key(&'a') && p.contains_key(&'1') && !p.contains_key(&'€'));
    }

    #[test]
    fn a_real_description_can_be_read() {
        // Only where the library is there, which it is wherever windows are.
        if let Some(p) = Layout::read(Keymap::default().text().as_bytes()) {
            assert_eq!((p[&'q'].keys(), p[&'Q'].keys()), (vec![16], vec![SHIFT, 16]));
        }
    }
}
