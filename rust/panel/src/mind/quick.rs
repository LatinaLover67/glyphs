//! Small things everybody says the same way. They need no look at the screen and no model, so they happen at once. Only
//! when they are the whole request, and only where they mean the same everywhere: "go back" is a key in a browser, and
//! a question for Claude in any other app.
use super::{
    clock,
    js::{Re, len, re},
    lists::ROWS,
    places::is_browser,
    sums,
};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

/// What the system itself can be told, without a mouse.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "kebab-case")]
pub enum System {
    Volume { to: u32 },
    Mute { on: bool },
    Dark { on: bool },
    Folder {
        name: String,
        #[serde(rename = "in")]
        place: String,
    },
    /// Takes away a folder it made itself, as long as nothing is in it.
    Unfolder { path: String },
    /// The same for one that was made by hand in this window of File Explorer.
    UnfolderHere { window: String, name: String, since: i64 },
    Lock,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Quick {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keys: Option<Vec<String>>,
    /// Typed into the field those keys bring up, and followed by Enter.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    /// The keys that take it back. Without them, and unless it changes nothing, taking it back needs a look.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub back: Option<Vec<String>>,
    /// Leaves everything as it was, so there is nothing to undo.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub idle: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system: Option<System>,
    /// Notches of the mouse wheel, down when positive.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scroll: Option<i32>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub types: Option<String>,
    /// All there is to it, when nothing else is given.
    pub said: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Front {
    pub app: String,
    pub name: String,
    pub title: String,
}

const MEDIA: [&str; 5] = ["volumeup", "volumedown", "playpause", "nexttrack", "previoustrack"];
const AROUND: &str = r"^(?:(?:hey|hi|ok|okay|glyphs|please|pls|just|now|can you|could you|would you|will you)[\s,!.:]+)+|(?:[\s,]+(?:please|pls|for me|now|thanks|thank you))+$";
const KEY: &str = r"^(?:(?:ctrl|control|alt|shift|win|windows|cmd|command)\s*\+\s*)*(?:[a-z0-9]|enter|return|esc|escape|tab|space|spacebar|backspace|delete|home|end|page ?up|page ?down|up|down|left|right|f\d{1,2})$";
const LEVEL: &str = r"^(?:(?:set|turn|put|change|make) )?(?:the |my )?(?:volume|sound)(?:(?: up| down)? to| at)? (\d{1,3})(?: ?%| ?percent)?$|^(?:set|turn|put|change) (?:the |my )?(?:volume|sound) (?:up |down )?(?:to|at) (?:the )?(max|maximum|full|half)$|^(max|maximum|full|half) volume$";
const DARK: &str = r"^(?:turn |switch |put )?(on|off) (?:the )?(dark|light) mode$|^(?:turn |switch |put )?(?:the )?(dark|light) mode (on|off)$|^(enable|disable|activate|deactivate) (?:the )?(dark|light) mode$|^(?:(?:switch|change|go|set (?:it|windows)|turn) (?:it |windows )?(?:to|into) )?(?:the )?(dark|light) mode$";
const NEW_FOLDER: &str = r"^(?:make|create|add)(?: me)? (?:a |an )?(?:new |empty )?folder(?: (here|(?:on|in) (?:my |the )?(desktop|documents?|downloads?|pictures|music|videos)(?: folder)?))? (?:called|named|with the name) (.+?)(?: (here|(?:on|in) (?:my |the )?(desktop|documents?|downloads?|pictures|music|videos)(?: folder)?))?$";

fn folder(name: &str) -> &str {
    match name {
        "document" => "documents",
        "download" => "downloads",
        other => other,
    }
}

fn system(what: System) -> Option<Quick> {
    Some(Quick { idle: what == System::Lock, system: Some(what), ..Quick::default() })
}

fn says(said: String) -> Option<Quick> {
    Some(Quick { said, idle: true, ..Quick::default() })
}

fn keys(all: &[&str]) -> Option<Vec<String>> {
    (!all.is_empty()).then(|| all.iter().map(|k| (*k).into()).collect())
}

/// What Windows can be told without a mouse, and what needs no computer at all.
fn told(asked: &str, plain: &str, app: &str, title: &str, now: i64) -> Option<Quick> {
    if let Some(level) = re!(LEVEL).get(plain) {
        let to = match level.any(&[2, 3]) {
            Some("half") => 50,
            Some(_) => 100,
            None => level.n(1)?.parse().ok()?,
        };
        return if to <= 100 { system(System::Volume { to }) } else { None };
    }
    // In a call it may well be the microphone.
    if let Some(quiet) = re!(r"^(un)?mute(?: (?:it|(?:the |my )?(?:sound|volume|audio|computer|pc|speakers?)))?$|^turn (on|off) (?:the |my )?sound$").get(plain)
        && !(re!("^(slack|discord|teams|ms-teams|zoom|skype|whatsapp|webex)", "i").is(app) && plain.ends_with("mute"))
    {
        return system(System::Mute { on: quiet.n(2).map_or(quiet.n(1).is_none(), |w| w == "off") });
    }
    if let Some(m) = re!(DARK).get(plain) {
        let on = !["off", "disable", "deactivate"].contains(&m.any(&[1, 4, 5]).unwrap_or("on"));
        return system(System::Dark { on: on == (m.any(&[2, 3, 6, 7]) == Some("dark")) });
    }
    if re!("^lock (?:my |the |this )?(?:computer|pc|screen|laptop)$").is(plain) {
        return system(System::Lock);
    }
    let asked = re!("[.!?]+$").put(asked, "");
    if let Some(m) = re!(NEW_FOLDER, "i").get(&asked) {
        let name = re!("^[\"“'‘]|[\"”'’]$", "g").put_all(m.n(3)?.trim(), "");
        // Windows keeps some names to itself.
        if name.is_empty()
            || len(&name) > 80
            || re!("[\\\\/:*?\"<>|]|[. ]$|^\\.|^(?:con|prn|aux|nul|com\\d|lpt\\d)$", "i").is(&name)
            || re!(r"\b(?:and|then|in|on|inside|with|something|whatever)\b", "i").is(&name)
        {
            return None;
        }
        if let Some(place) = m.any(&[2, 5]) {
            return system(System::Folder { name, place: folder(&place.to_lowercase()).into() });
        }
        if !re!("^explorer", "i").is(app) {
            return None;
        }
        if title.eq_ignore_ascii_case("program manager") {
            return system(System::Folder { name, place: "desktop".into() });
        }
        return Some(Quick { keys: keys(&["ctrl+shift+n"]), said: format!("The folder “{name}” is there."), fill: Some(name), ..Quick::default() });
    }
    known(plain, now)
}

fn known(plain: &str, now: i64) -> Option<Quick> {
    if re!("^(?:what(?:s| is) the (?:current )?time|what time is it|tell me the time)(?: now| right now)?$").is(plain) {
        return says(format!("It is {}.", clock::time(now)));
    }
    if re!("^(?:what(?:s| is) (?:the |todays )(?:current )?date(?: today)?|what day is (?:it|today)(?: today)?|what(?:s| is) today)$").is(plain) {
        return says(format!("It is {}.", clock::date(now)));
    }
    let sum = re!(r"^(?:what(?:s| is)|how much is|calculate|work out|compute)\s+").put(plain, "");
    sums::sum(&re!(r"\s*=$").put(&sum, "")).and_then(|v| says(format!("{}.", sums::written(v))))
}

fn bare(s: &str) -> String {
    let t = re!(r"\.(exe|app)$").put(&s.to_lowercase(), "");
    re!("^(?:google|microsoft|windows) ").put(&t, "")
}

static IS: LazyLock<Vec<Re>> = LazyLock::new(|| ROWS.iter().map(|r| Re::new(r.is, "")).collect());

/// `front` is the window in front, `system` "win32", "darwin" or "linux". None when it takes more than a key.
pub fn read(text: &str, front: Option<&Front>, on: &str, now: i64) -> Option<Quick> {
    let (app, title) = front.map_or(("", ""), |f| (&f.app, &f.title));
    let mac = on == "darwin";
    let asked = re!(AROUND, "gi").put_all(text.trim(), "");
    let asked = asked.trim();
    if let Some(typed) = re!("^(?:type|write) (?:\"([^\"]{1,400})\"|“([^”]{1,400})”)$", "i").get(asked) {
        return Some(Quick { types: typed.any(&[1, 2]).map(Into::into), back: keys(&["ctrl+z"]), said: "Typed it.".into(), ..Quick::default() });
    }
    let end = re!("[.!?]+$").put(asked, "");
    let plain = end.to_lowercase().replace(['’', '\''], "");
    if let Some(pressed) = re!("^(?:press|hit) (?:the )?(.{1,40}?)(?: key| button)?$").get(&plain).and_then(|h| h.n(1))
        && re!(KEY, "i").is(pressed)
    {
        let key = re!("^page ").put(&re!(r"\s*\+\s*", "g").put_all(pressed, "+"), "page");
        return Some(Quick { keys: Some(vec![key]), said: "Pressed.".into(), ..Quick::default() });
    }
    if let (Some(f), Some(closed)) =
        (front, re!("^(?:close|quit|exit) (?:the )?(?:(this|current|window)(?: (?:window|app|program))?|(.{2,40}?)(?: (?:window|app|program))?)$").get(&plain))
        && (closed.n(1).is_some() || closed.n(2).is_some_and(|n| [bare(&f.name), bare(&f.app)].contains(&bare(n))))
    {
        // It asks by itself when something is not saved yet.
        return Some(Quick { keys: keys(&[if mac { "cmd+q" } else { "alt+f4" }]), said: format!("Closed {}, unless it asks you something first.", f.name), ..Quick::default() });
    }
    if let Some(row) = IS.iter().position(|re| re.is(&plain)).map(|i| &ROWS[i])
        && row.browser.is_none_or(|b| b == is_browser(app))
        && (!row.windows || on == "win32" || (on == "linux" && row.keys.iter().all(|k| MEDIA.contains(k))))
    {
        let other = mac && !row.mac.is_empty();
        return Some(Quick {
            keys: keys(if other { row.mac } else { row.keys }),
            back: if other { None } else { keys(row.back) },
            scroll: (row.scroll != 0).then_some(row.scroll),
            idle: row.idle,
            said: row.said.into(),
            ..Quick::default()
        });
    }
    // The page may hold it more than once. The first one is shown, and Enter goes on to the next.
    if is_browser(app)
        && let Some(find) = re!("^(?:find|search for|look for) [\"“']?(.{1,80}?)[\"”']? (?:on|in) (?:this|the) (?:page|site|website|article)$", "i").get(&end)
    {
        let what = find.n(1)?;
        return Some(Quick { keys: keys(&[if mac { "cmd+f" } else { "ctrl+f" }]), fill: Some(what.into()), idle: true, said: format!("Looking for “{what}” on this page."), ..Quick::default() });
    }
    // Every Linux desktop keeps its colours somewhere else, so that one takes a look.
    told(asked, &plain, app, title, now).filter(|q| on != "linux" || !matches!(q.system, Some(System::Dark { .. })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_where_it_means_the_same() {
        let chrome = Front { app: "chrome.exe".into(), name: "Google Chrome".into(), title: "Cats".into() };
        let keys = |s: &str, f| read(s, f, "win32", 0).and_then(|q| q.keys).map(|k| k.join(" "));
        assert_eq!(keys("Hey Glyphs, go back please", Some(&chrome)).as_deref(), Some("alt+left"));
        assert_eq!(keys("go back", None), None);
        assert_eq!(keys("close chrome", Some(&chrome)).as_deref(), Some("alt+f4"));
        assert_eq!(read("volume to 30%", None, "win32", 0).unwrap().system, Some(System::Volume { to: 30 }));
        assert_eq!(read("turn off dark mode", None, "win32", 0).unwrap().system, Some(System::Dark { on: false }));
        assert_eq!(read("what is 18 times 240?", None, "win32", 0).unwrap().said, "4,320.");
    }
}
