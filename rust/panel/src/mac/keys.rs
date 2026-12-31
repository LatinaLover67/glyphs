//! The keys of a Mac. Everything here thinks in the numbers that Windows has for them, and the agent in names.

/// Its name for the agent, the number of macOS, and the one of Windows.
const KEYS: [(&str, u16, u16); 94] = [
    ("a", 0, 0x41), ("s", 1, 0x53), ("d", 2, 0x44), ("f", 3, 0x46), ("h", 4, 0x48), ("g", 5, 0x47), ("z", 6, 0x5a), ("x", 7, 0x58),
    ("c", 8, 0x43), ("v", 9, 0x56), ("b", 11, 0x42), ("q", 12, 0x51), ("w", 13, 0x57), ("e", 14, 0x45), ("r", 15, 0x52), ("y", 16, 0x59),
    ("t", 17, 0x54), ("1", 18, 0x31), ("2", 19, 0x32), ("3", 20, 0x33), ("4", 21, 0x34), ("6", 22, 0x36), ("5", 23, 0x35), ("=", 24, 0),
    ("9", 25, 0x39), ("7", 26, 0x37), ("-", 27, 0), ("8", 28, 0x38), ("0", 29, 0x30), ("]", 30, 0), ("o", 31, 0x4f), ("u", 32, 0x55),
    ("[", 33, 0), ("i", 34, 0x49), ("p", 35, 0x50), ("enter", 36, 0x0d), ("l", 37, 0x4c), ("j", 38, 0x4a), ("'", 39, 0), ("k", 40, 0x4b),
    (";", 41, 0), ("\\", 42, 0), (",", 43, 0), ("/", 44, 0), ("n", 45, 0x4e), ("m", 46, 0x4d), (".", 47, 0), ("tab", 48, 0x09),
    ("space", 49, 0x20), ("`", 50, 0), ("backspace", 51, 0x08), ("escape", 53, 0x1b), ("meta", 55, 0x5b), ("shift", 56, 0x10), ("capslock", 57, 0x14), ("alt", 58, 0x12),
    ("ctrl", 59, 0x11), ("f17", 64, 0x80), ("f18", 79, 0x81), ("f19", 80, 0x82), ("f20", 90, 0x83), ("f5", 96, 0x74), ("f6", 97, 0x75), ("f7", 98, 0x76),
    ("f3", 99, 0x72), ("f8", 100, 0x77), ("f9", 101, 0x78), ("f11", 103, 0x7a), ("f13", 105, 0x7c), ("f16", 106, 0x7f), ("f14", 107, 0x7d), ("f10", 109, 0x79),
    ("contextmenu", 110, 0x5d), ("f12", 111, 0x7b), ("f15", 113, 0x7e), ("insert", 114, 0x2d), ("home", 115, 0x24), ("pageup", 116, 0x21), ("delete", 117, 0x2e), ("f4", 118, 0x73),
    ("end", 119, 0x23), ("f2", 120, 0x71), ("pagedown", 121, 0x22), ("f1", 122, 0x70), ("left", 123, 0x25), ("right", 124, 0x27), ("down", 125, 0x28), ("up", 126, 0x26),
    ("enter2", 76, 0x0d), ("shift2", 60, 0x10), ("alt2", 61, 0x12), ("ctrl2", 62, 0x11), ("meta2", 54, 0x5b), ("fn", 63, 0),
];

/// What macOS calls the key that the agent wants.
pub fn code(name: &str) -> Option<u16> {
    KEYS.iter().find(|k| k.0 == name).map(|k| k.1)
}

/// Its number, 0 for one without, and what it is called in the settings. `sign` is what stands on it.
pub fn number(code: u16, sign: &str) -> (u16, String) {
    let vk = KEYS.iter().find(|k| k.1 == code).map_or(0, |k| k.2);
    // A letter is where the user's keyboard has it.
    if vk == 0 || (0x30..=0x5a).contains(&vk) {
        let c = sign.chars().next().unwrap_or('\0').to_ascii_uppercase();
        if c.is_ascii_graphic() {
            return (if c.is_ascii_alphanumeric() { c as u16 } else { 0 }, c.into());
        }
        // Keyboards that write other letters have their shortcuts where the Latin ones would be.
        return (vk, String::new());
    }
    (vk, crate::leaf::name_of(vk, matches!(code, 60 | 61 | 62)).unwrap_or_default())
}

/// The modifiers of an event, in the numbers of the system.
pub const SHIFT: usize = 1 << 17;
pub const CTRL: usize = 1 << 18;
pub const ALT: usize = 1 << 19;
pub const CMD: usize = 1 << 20;

/// Whether one that Windows has in its place is held. Cmd is what Ctrl is there.
pub fn held(flags: usize, vk: i32) -> bool {
    flags & match vk {
        0x10 => SHIFT,
        0x11 => CMD | CTRL,
        0x12 => ALT,
        _ => 0,
    } != 0
}

/// With Cmd the arrows go to the ends, for which others have keys of their own.
pub fn jump(vk: u16, flags: usize) -> u16 {
    match vk {
        0x25 | 0x26 if flags & CMD != 0 => 0x24,
        0x27 | 0x28 if flags & CMD != 0 => 0x23,
        _ => vk,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_have_their_names() {
        assert_eq!((code("c"), code("escape"), code("nothing")), (Some(8), Some(53), None));
        assert_eq!(number(6, "y"), (0x59, "Y".into()));
        assert_eq!(number(0, "ф"), (0x41, String::new()));
        assert_eq!((number(62, ""), number(120, "")), ((0x11, "ControlRight".into()), (0x71, "F2".into())));
        assert!(held(CMD, 0x11) && !held(ALT, 0x11));
        assert_eq!((jump(0x25, CMD), jump(0x25, ALT)), (0x24, 0x25));
    }
}
