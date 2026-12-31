//! One name for every key. Models write them in many ways ("cmd+S", "Control-Shift-T", "Return"), and all of them are read.
use super::js::{capital, len, re};
use serde::{Deserialize, Serialize};

pub const MODIFIERS: [&str; 4] = ["ctrl", "alt", "shift", "meta"];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Combo {
    pub modifiers: Vec<String>,
    pub key: String,
}

impl Combo {
    pub fn has(&self, modifier: &str) -> bool {
        self.modifiers.iter().any(|m| m == modifier)
    }
}

fn alias(key: &str) -> &str {
    match key {
        "control" | "ctl" => "ctrl",
        "option" | "opt" => "alt",
        "cmd" | "command" | "win" | "windows" | "super" => "meta",
        "return" => "enter",
        "esc" => "escape",
        "del" => "delete",
        "ins" => "insert",
        "bksp" | "back" => "backspace",
        "spacebar" | " " => "space",
        "pgup" | "page_up" | "prior" => "pageup",
        "pgdn" | "pgdown" | "page_down" | "next" => "pagedown",
        "arrowup" => "up",
        "arrowdown" => "down",
        "arrowleft" => "left",
        "arrowright" => "right",
        "plus" | "equal" | "equals" => "=",
        "minus" => "-",
        "comma" => ",",
        "period" | "dot" => ".",
        "slash" => "/",
        "backslash" => "\\",
        "semicolon" => ";",
        "quote" | "apostrophe" => "'",
        "backtick" | "grave" => "`",
        "bracketleft" => "[",
        "bracketright" => "]",
        "prtsc" | "print" => "printscreen",
        "apps" | "menu" => "contextmenu",
        other => other,
    }
}

const NAMED: &[&str] = &[
    "ctrl", "alt", "shift", "meta", "enter", "tab", "space", "backspace", "escape", "delete", "insert", "home", "end", "pageup", "pagedown", "up", "down", "left",
    "right", "capslock", "printscreen", "contextmenu", "volumeup", "volumedown", "nexttrack", "previoustrack", "playpause",
];

fn normal(raw: &str) -> Option<String> {
    let lower = if len(raw) == 1 { raw.to_lowercase() } else { raw.trim().to_lowercase() };
    let key = alias(&lower);
    let function = || key.strip_prefix('f').is_some_and(|n| !n.starts_with('0') && n.parse::<u8>().is_ok_and(|n| (1..=24).contains(&n)));
    let printable = || key.len() == 1 && key.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"`-=[]\\;',./".contains(&b));
    (NAMED.contains(&key) || function() || printable()).then(|| key.into())
}

/// Reads "ctrl+shift+t". What is wrong is said in words the model can act on.
pub fn combo(input: &str) -> Result<Combo, String> {
    let text = input.trim();
    if text.is_empty() {
        return Err("No key given.".into());
    }
    let parts: Vec<&str> = if len(text) == 1 {
        vec![text]
    } else if let Some(start) = text.strip_suffix("++") {
        start.split('+').chain(["plus"]).collect()
    } else if text.contains('+') {
        text.split('+').collect()
    } else if re!("^[a-z]+(-[a-z0-9]+)+$", "i").is(text) {
        text.split('-').collect()
    } else {
        vec![text]
    };
    let mut keys = parts.iter().map(|p| normal(p).ok_or_else(|| format!("Unknown key \"{}\" in \"{input}\".", p.trim()))).collect::<Result<Vec<_>, _>>()?;
    let key = keys.pop().unwrap_or_default();
    let mut modifiers = Vec::new();
    for m in keys {
        if !MODIFIERS.contains(&m.as_str()) {
            return Err(format!("\"{m}\" is not a modifier in \"{input}\". Press separate keys one at a time."));
        }
        if !modifiers.contains(&m) {
            modifiers.push(m);
        }
    }
    Ok(Combo { modifiers, key })
}

/// "ctrl+a, delete" as the combos to press one after the other.
pub fn sequence(input: &str) -> Result<Vec<Combo>, String> {
    let all = if len(input) > 1 { re!(r"\s*,\s+|\s+(?=\S)").split(input) } else { vec![input] };
    all.into_iter().filter(|s| !s.is_empty()).map(combo).collect()
}

pub fn row(all: &[String]) -> Result<Vec<Combo>, String> {
    all.iter().filter(|s| !s.is_empty()).map(|s| combo(s)).collect()
}

/// How it is shown to people. `system` is "win32", "darwin" or "linux".
pub fn name(c: &Combo, system: &str) -> String {
    let mac = system == "darwin";
    let named = |k: &str| match k {
        "ctrl" => Some(if mac { "⌃" } else { "Ctrl" }),
        "alt" => Some(if mac { "⌥" } else { "Alt" }),
        "shift" => Some(if mac { "⇧" } else { "Shift" }),
        "meta" => Some(if mac { "⌘" } else if system == "linux" { "Super" } else { "Win" }),
        _ => None,
    };
    let all: Vec<String> = c.modifiers.iter().chain([&c.key]).map(|k| named(k).map_or_else(|| capital(k), Into::into)).collect();
    all.join(if mac { "" } else { "+" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_ways_to_write_a_key() {
        let say = |s| combo(s).map(|c| name(&c, "win32"));
        assert_eq!(say("cmd+S").as_deref(), Ok("Win+S"));
        assert_eq!(say("Control-Shift-T").as_deref(), Ok("Ctrl+Shift+T"));
        assert_eq!(say("ctrl++").as_deref(), Ok("Ctrl+="));
        assert_eq!((say("-").as_deref(), say("F24").as_deref()), (Ok("-"), Ok("F24")));
        assert!(say("f25").is_err() && say("a+b").is_err() && say("").is_err());
        assert_eq!(sequence("ctrl+a, delete").unwrap().len(), 2);
    }
}
