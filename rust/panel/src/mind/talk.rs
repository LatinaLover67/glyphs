//! What Claude is told, and how its answers are read.
use super::{
    js::{first, len, number, re},
    story::{Given, Move, Turn},
    view::FRAME,
};
use serde_json::{Map, Value, json};
use std::{
    collections::HashSet,
    sync::atomic::{AtomicU64, Ordering},
};

/// What Claude has to know. Its answers are kept short on purpose: every word it writes is time the user waits.
pub fn instructions(platform: &str) -> String {
    let (computer, copy, places) = match platform {
        "darwin" => ("Mac", "cmd+c", " or a website"),
        "linux" => ("Linux computer", "ctrl+c", " or a website"),
        _ => ("Windows 11 computer", "ctrl+c", ", a website or a page of its settings, such as ms-settings:display or ms-settings:colors"),
    };
    include_str!("instructions.txt")
        .replace("{computer}", computer)
        .replace("{copy}", copy)
        .replace("{places}", places)
        .replace("{WIDTH}", &FRAME.0.to_string())
        .replace("{HEIGHT}", &FRAME.1.to_string())
}

/// Room for what the user gave, in letters. All of it is told again with every new request, and it counts towards the
/// plan.
const ROOM: f64 = 240_000.0;

fn weight(f: &Given) -> f64 {
    match f {
        Given::Text { text, .. } => len(text) as f64,
        Given::Pdf { pdf, .. } => (pdf.len() as f64 / 100.0).max(20_000.0),
        Given::Image { .. } => 8000.0,
    }
}

fn words(text: impl Into<String>) -> Value {
    json!({"type": "text", "text": text.into()})
}

fn source(kind: &str, media: &str, data: &str) -> Value {
    json!({"type": kind, "source": {"type": "base64", "media_type": media, "data": data}})
}

fn picture(url: &str) -> Option<Value> {
    let (media, data) = url.strip_prefix("data:")?.split_once(";base64,")?;
    let name = media.strip_prefix("image/")?;
    let good = !name.is_empty() && !data.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    good.then(|| source("image", media, data))
}

/// A file cannot end its own frame and go on in the voice of somebody else.
fn framed(name: &str, text: &str) -> String {
    format!("<file name=\"{name}\">\n{}\n</file>", re!(r"<(?=\/?file\b)", "gi").put_all(text, "‹"))
}

fn clip(text: &str, n: usize) -> String {
    if len(text) > n { format!("{}…", first(text, n)) } else { text.into() }
}

/// One message with everything Claude has not heard yet. A `fresh` Claude knows nothing, so it also hears what was said
/// and done before it came.
pub fn tell<'a>(turns: impl Iterator<Item = &'a Turn>, fresh: bool, taught: &[String]) -> Vec<Value> {
    let turns: Vec<&Turn> = turns.collect();
    let newest = turns.iter().rposition(|t| matches!(t, Turn::Observation { .. }));
    // The newest things the user gave, as many as there is room for.
    let all: Vec<&Given> = turns.iter().flat_map(|t| if let Turn::User { files, .. } = t { files.as_slice() } else { &[] }).collect();
    let (mut kept, mut room) = (HashSet::new(), ROOM);
    for f in all.iter().rev() {
        room -= weight(f);
        if room >= 0.0 {
            kept.insert(std::ptr::from_ref(*f));
        }
    }
    let is_kept = |f: &Given| kept.contains(&std::ptr::from_ref(f));
    let mut out: Vec<Value> = match newest.map(|i| turns[i]) {
        Some(Turn::Observation { images, .. }) => images.iter().filter_map(|i| picture(i)).collect(),
        _ => Vec::new(),
    };
    for f in all.iter().filter(|f| is_kept(f)) {
        if let Given::Text { name, text } = f {
            out.push(words(framed(name, text)));
            continue;
        }
        out.push(words(format!("\"{}\", given by the user, not the screen:", f.name())));
        match f {
            Given::Image { image, .. } => out.extend(picture(image)),
            Given::Pdf { pdf, .. } => out.push(source("document", "application/pdf", pdf)),
            Given::Text { .. } => {}
        }
    }
    let mut lines: Vec<String> = Vec::new();
    for (i, t) in turns.iter().enumerate() {
        match t {
            Turn::User { text, files } => {
                lines.push(if re!(r"^\[.*\]$", "s").is(text) { text.clone() } else { format!("User: {}", clip(text, 8000)) });
                lines.extend(files.iter().map(|f| {
                    format!("(With it the user gave you \"{}\"{}.)", f.name(), if is_kept(f) { "" } else { ", for which there is no room anymore" })
                }));
            }
            // What says nothing the next picture does not show is left out.
            Turn::Tool { text, .. } if !re!("^(Clicked|Moved|Dragged|Scrolled|Typed|Pressed|Opening|Waited|A new image)").is(text) => lines.push(clip(text, 600)),
            Turn::Observation { text, .. } if newest == Some(i) && !text.is_empty() => lines.push(text.clone()),
            // It remembers its own words.
            Turn::Assistant { text, calls, did } if fresh => {
                let said = if calls.is_empty() || did.is_empty() { text } else { did };
                if !said.is_empty() {
                    lines.push(format!("{}: {}", if calls.is_empty() { "You" } else { "You did" }, clip(said, 400)));
                }
            }
            _ => {}
        }
    }
    let mut text = Vec::new();
    if !taught.is_empty() {
        text.push(format!("The user taught you this, so follow it:\n{}", taught.iter().map(|t| format!("- {t}")).collect::<Vec<_>>().join("\n")));
    }
    text.extend(lines.drain(lines.len().saturating_sub(60)..));
    let text = text.join("\n");
    out.push(words(if text.is_empty() { "The screen now.".into() } else { text }));
    out
}

/// What it does next, as soon as that much of the answer is there.
pub fn announced(reply: &str) -> String {
    let said = re!(r#""say"\s*:\s*("(?:[^"\\]|\\.)*")"#).get(reply).and_then(|h| serde_json::from_str::<String>(h.n(1)?).ok());
    said.map_or(String::new(), |s| clip(&s, 78))
}

/// Any value as the words it would be on a page.
fn plain(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.as_f64().map_or_else(|| n.to_string(), |f| f.to_string()),
        Value::Array(all) => all.iter().map(|v| if v.is_null() { String::new() } else { plain(v) }).collect::<Vec<_>>().join(","),
        Value::Object(_) => "[object Object]".into(),
        v => v.to_string(),
    }
}

fn count(v: Option<&Value>) -> Option<f64> {
    match v? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => number(s),
        _ => None,
    }
}

/// One action in the words of our own list, so that the same checks and approvals apply. None when it makes no sense.
fn translate(action: &Value, why: &str) -> Option<(&'static str, Value)> {
    let all = action.as_array()?;
    let kind = all.first()?.as_str()?;
    let last = all.last()?.as_str().unwrap_or("");
    // Typed text can be the word "send" itself.
    let marked = all.len() > if all.get(1).is_some_and(Value::is_string) { 2 } else { 1 } && ["send", "purchase", "share", "delete", "system", "credentials"].contains(&last);
    let a = &all[1..all.len() - usize::from(marked)];
    let at = |x: usize, y: usize| Some(json!({"x": count(a.get(x))? / FRAME.0 * 1000.0, "y": count(a.get(y))? / FRAME.1 * 1000.0}));
    let with = |mut v: Value, effect: bool, more: &[(&str, Value)]| {
        if let Some(o) = v.as_object_mut() {
            o.extend(more.iter().map(|(k, v)| ((*k).to_string(), v.clone())));
            o.insert("why".into(), why.into());
            if effect && marked {
                o.insert("effect".into(), last.into());
            }
        }
        v
    };
    let here = at(0, 1);
    let named = a.first().and_then(Value::as_str).filter(|s| !s.trim().is_empty() && number(s).is_none());
    Some(match kind {
        "click" if named.is_some() => ("click", with(json!({"called": first(named?.trim(), 200)}), true, &[])),
        "click" => ("click", with(here?, true, &[])),
        "double" => ("click", with(here?, true, &[("count", 2.into())])),
        "triple" => ("click", with(here?, true, &[("count", 3.into())])),
        "right" => ("click", with(here?, true, &[("button", "right".into())])),
        "move" => ("move", with(here?, false, &[])),
        "drag" => ("drag", with(json!({"from": here?, "to": at(2, 3)?}), true, &[])),
        "type" => ("type_text", with(json!({"text": plain(a.first()?)}), true, &[])),
        "key" if !a.is_empty() => ("press_keys", with(json!({"keys": a.iter().map(plain).collect::<Vec<_>>()}), true, &[])),
        "scroll" => {
            let way = a.get(2).map(plain).filter(|w| ["up", "down", "left", "right"].contains(&w.as_str())).unwrap_or("down".into());
            let much = count(a.get(3)).filter(|n| *n != 0.0).unwrap_or(5.0);
            ("scroll", with(here?, false, &[("direction", way.into()), ("amount", json!((much + 0.5).floor().clamp(1.0, 30.0)))]))
        }
        "look" => ("look", json!({})),
        "wait" => ("wait", with(json!({"seconds": count(a.first()).filter(|n| *n != 0.0).unwrap_or(1.0).clamp(0.2, 30.0)}), false, &[])),
        "open" => {
            let name = a.first().filter(|v| !matches!(v, Value::Null | Value::Bool(false)) && v.as_f64() != Some(0.0)).map(plain).filter(|n| !n.is_empty())?;
            ("open_app", with(json!({"name": first(&name, 100)}), false, &[]))
        }
        _ => return None,
    })
}

fn make((name, args): (&'static str, Value)) -> Move {
    static N: AtomicU64 = AtomicU64::new(0);
    Move { id: format!("claude_{}_{}", super::clock::now(), N.fetch_add(1, Ordering::Relaxed)), name: name.into(), args }
}

/// Either an answer (`text`), or the next moves with what they are for (`next`). Both empty: it has to be asked again.
/// `done` is what to say if these moves go well: they are the last ones.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reply {
    pub text: String,
    pub calls: Vec<Move>,
    pub next: String,
    pub done: Option<String>,
}

/// Hands over each move as soon as it is written down, while the rest of the answer is still on its way. Stops at one
/// that makes no sense, like `read`.
#[derive(Default)]
pub struct Moves {
    pub calls: Vec<Move>,
    text: String,
    /// Where to go on reading, and how deep in lists that is. None: the moves have not begun.
    at: Option<usize>,
    from: usize,
    depth: usize,
    quoted: bool,
    over: bool,
}

impl Moves {
    /// The moves that this piece completes.
    pub fn hear(&mut self, more: &str) -> Vec<Move> {
        self.text.push_str(more);
        if self.over {
            return Vec::new();
        }
        // Behind the words for the user, which are never mistaken for moves.
        let begin = || re!(r#"^\s*(?:```\w*\s*)?\{\s*(?:"say"\s*:\s*"(?:[^"\\]|\\.)*"\s*,\s*)?"do"\s*:\s*\["#).get(&self.text).map(|h| h.end());
        let Some(mut at) = self.at.or_else(begin) else { return Vec::new() };
        let (why, mut fresh) = (announced(&self.text), Vec::new());
        let text = self.text.as_bytes();
        while at < text.len() && !self.over {
            match text[at] {
                b'\\' if self.quoted => {
                    // What it stands for may not be here yet.
                    if at + 1 >= text.len() {
                        break;
                    }
                    at += 1;
                }
                b'"' => self.quoted = !self.quoted,
                _ if self.quoted => {}
                b'[' => {
                    if self.depth == 0 {
                        self.from = at;
                    }
                    self.depth += 1;
                }
                b']' if self.depth > 1 => self.depth -= 1,
                b']' => {
                    // One too many ends the list.
                    let whole = self.depth == 1;
                    self.depth = 0;
                    let read = whole.then(|| serde_json::from_slice(&text[self.from..=at]).ok()).flatten();
                    match read.and_then(|v| translate(&v, &why)) {
                        Some(m) => fresh.push(make(m)),
                        None => self.over = true,
                    }
                }
                _ => {}
            }
            at += 1;
        }
        self.at = Some(at);
        self.calls.extend(fresh.iter().cloned());
        fresh
    }
}

/// The whole answer.
pub fn read(reply: &str) -> Reply {
    let Some(from) = reply.find('{') else { return Reply { text: reply.trim().into(), ..Reply::default() } };
    let Some(o) = reply.rfind('}').filter(|to| *to > from).and_then(|to| serde_json::from_str::<Map<String, Value>>(&reply[from..=to]).ok()) else {
        return Reply::default();
    };
    let text = |k: &str| o.get(k).and_then(Value::as_str).map(str::trim);
    if let Some(ask) = text("ask").filter(|a| !a.is_empty()) {
        let options: Vec<String> = o.get("options").and_then(Value::as_array).map_or(Vec::new(), |all| all.iter().take(4).map(|v| clip(&plain(v), 60)).collect());
        return Reply { calls: vec![make(("ask_user", json!({"question": clip(ask, 290), "options": options})))], ..Reply::default() };
    }
    let next = clip(text("say").unwrap_or(""), 78);
    let moves = o.get("do").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    // What comes after a move that cannot be read was meant for a screen that will not be there.
    let calls: Vec<Move> = moves.iter().map_while(|m| translate(m, &next)).map(make).collect();
    let done = text("done");
    if !calls.is_empty() {
        let done = done.filter(|d| !d.is_empty() && calls.len() == moves.len()).map(Into::into);
        return Reply { calls, next, done, ..Reply::default() };
    }
    Reply { text: done.map_or("", |d| if d.is_empty() { "Done." } else { d }).into(), ..Reply::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_are_known_before_the_answer_is_complete() {
        let mut m = Moves::default();
        let mut names = Vec::new();
        for c in r#"{"say":"Type [it] in","do":[["click",960,540],["type","a ] \" é"],["key","enter","send"]],"done":"There."}"#.chars() {
            names.extend(m.hear(&c.to_string()).into_iter().map(|c| (c.name, c.args)));
        }
        assert_eq!(names[0], ("click".into(), json!({"x": 500.0, "y": 500.0, "why": "Type [it] in"})));
        assert_eq!(names[1].1["text"], "a ] \" é");
        assert_eq!(names[2].1["effect"], "send");
        assert_eq!(names.len(), 3);
    }

    #[test]
    fn answers_are_read() {
        assert_eq!(read(r#"{"done":"It is 5."}"#).text, "It is 5.");
        assert_eq!(read("Sure.").text, "Sure.");
        assert_eq!(read("{broken"), Reply::default());
        let r = read(r#"```json {"say":"x","do":[["type","send"],["fly"]],"done":"ok"}```"#);
        assert_eq!((r.calls.len(), r.calls[0].args["text"].as_str(), r.done), (1, Some("send"), None));
        assert_eq!(read(r#"{"ask":"Which?","options":[1,"b"]}"#).calls[0].args, json!({"question": "Which?", "options": ["1", "b"]}));
        assert!(instructions("win32").contains("1920 wide and 1080 high") && !instructions("linux").contains("ms-settings"));
    }
}
