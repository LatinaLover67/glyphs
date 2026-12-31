//! Everything the agent can do. What Claude says is put into these words, and nothing that is not in this list ever
//! happens.
use super::js::{first, len, number};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value, json};

/// What it leads to in the real world, if anything. What is no such word leads to nothing.
fn effect<'d, D: Deserializer<'d>>(d: D) -> Result<String, D::Error> {
    let v = Value::deserialize(d)?;
    Ok(v.as_str().filter(|s| *s == "none" || super::risk::Category::read(s).is_some()).unwrap_or("none").into())
}

fn none() -> String {
    "none".into()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Button {
    #[default]
    Left,
    Right,
    Middle,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Keys {
    Row(Vec<String>),
    One(String),
}

impl Keys {
    pub fn all(&self) -> Vec<String> {
        match self {
            Keys::Row(all) => all.clone(),
            Keys::One(one) => vec![one.clone()],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Way {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Circle,
    Box,
    Arrow,
    Text,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shape {
    pub kind: Kind,
    /// Around this control instead of at a place.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub element: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
    /// The other corner of a box, the tip of an arrow, or a point on the edge of a circle.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x2: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y2: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Todo,
    Doing,
    Done,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Task {
    pub title: String,
    pub status: Status,
}

fn one() -> f64 {
    1.0
}
fn five() -> f64 {
    5.0
}

/// `why` is shown to the user next to the cursor, in two to six words.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "name", content = "args", rename_all = "snake_case")]
pub enum Call {
    Click {
        #[serde(skip_serializing_if = "Option::is_none")]
        element: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        x: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        y: Option<f64>,
        /// The name of a control that may only come up now. It is waited for.
        #[serde(skip_serializing_if = "Option::is_none")]
        called: Option<String>,
        #[serde(default)]
        button: Button,
        #[serde(default = "one")]
        count: f64,
        #[serde(default)]
        modifiers: Vec<String>,
        #[serde(default)]
        why: String,
        #[serde(default = "none", deserialize_with = "effect")]
        effect: String,
    },
    Move {
        #[serde(skip_serializing_if = "Option::is_none")]
        element: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        x: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        y: Option<f64>,
        #[serde(default)]
        why: String,
    },
    Drag {
        from: Point,
        to: Point,
        #[serde(default)]
        why: String,
        #[serde(default = "none", deserialize_with = "effect")]
        effect: String,
    },
    Scroll {
        #[serde(skip_serializing_if = "Option::is_none")]
        element: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        x: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        y: Option<f64>,
        direction: Way,
        /// Notches of the wheel. Five are about half a page.
        #[serde(default = "five")]
        amount: f64,
        #[serde(default)]
        why: String,
    },
    TypeText {
        text: String,
        /// Enter afterwards.
        #[serde(default)]
        submit: bool,
        #[serde(default)]
        why: String,
        #[serde(default = "none", deserialize_with = "effect")]
        effect: String,
    },
    PressKeys {
        keys: Keys,
        #[serde(default)]
        why: String,
        #[serde(default = "none", deserialize_with = "effect")]
        effect: String,
    },
    OpenApp {
        name: String,
        #[serde(default)]
        why: String,
    },
    FocusWindow {
        window: String,
        #[serde(default)]
        why: String,
    },
    Look {
        #[serde(skip_serializing_if = "Option::is_none")]
        screen: Option<f64>,
    },
    Wait {
        #[serde(default = "one")]
        seconds: f64,
        #[serde(default)]
        why: String,
    },
    Draw {
        shapes: Vec<Shape>,
        /// Earlier drawings stay as well.
        #[serde(default)]
        keep: bool,
    },
    SetPlan { steps: Vec<Task> },
    AskUser {
        question: String,
        #[serde(default)]
        options: Vec<String>,
    },
}

impl Call {
    pub fn why(&self) -> &str {
        match self {
            Call::Click { why, .. }
            | Call::Move { why, .. }
            | Call::Drag { why, .. }
            | Call::Scroll { why, .. }
            | Call::TypeText { why, .. }
            | Call::PressKeys { why, .. }
            | Call::OpenApp { why, .. }
            | Call::FocusWindow { why, .. }
            | Call::Wait { why, .. } => why,
            _ => "",
        }
    }
    pub fn effect(&self) -> &str {
        match self {
            Call::Click { effect, .. } | Call::Drag { effect, .. } | Call::TypeText { effect, .. } | Call::PressKeys { effect, .. } => effect,
            _ => "none",
        }
    }

    /// What is too long, too much or no whole number.
    fn check(&self) -> Result<(), String> {
        let whole = |what: &str, n: f64, least: f64, most: f64| if n.fract() == 0.0 && (least..=most).contains(&n) { Ok(()) } else { Err(format!("{what} has to be a whole number from {least} to {most}")) };
        let short = |what: &str, s: &str, most: usize| if len(s) <= most { Ok(()) } else { Err(format!("{what} is too long: {most} letters at most")) };
        let few = |what: &str, n: usize, most: usize| if n <= most { Ok(()) } else { Err(format!("too many {what}: {most} at most")) };
        short("why", self.why(), 80)?;
        match self {
            Call::Click { count, called, .. } => {
                short("called", called.as_deref().unwrap_or(""), 200)?;
                whole("count", *count, 1.0, 3.0)
            }
            Call::Scroll { amount, .. } if !(1.0..=30.0).contains(amount) => Err("amount has to be from 1 to 30".into()),
            Call::TypeText { text, .. } => short("text", text, 8000),
            Call::PressKeys { keys: Keys::Row(all), .. } if all.is_empty() || all.len() > 40 => Err("keys: from 1 to 40 of them".into()),
            Call::OpenApp { name, .. } if name.is_empty() => Err("name: which one?".into()),
            Call::OpenApp { name, .. } => short("name", name, 100),
            Call::Look { screen: Some(n) } => whole("screen", *n, -1e9, 1e9),
            Call::Wait { seconds, .. } if !(0.2..=30.0).contains(seconds) => Err("seconds has to be from 0.2 to 30".into()),
            Call::Draw { shapes, .. } => {
                few("shapes", shapes.len(), 12)?;
                shapes.iter().try_for_each(|s| short("label", s.label.as_deref().unwrap_or(""), 140))
            }
            Call::SetPlan { steps } => {
                few("steps", steps.len(), 10)?;
                steps.iter().try_for_each(|s| short("title", &s.title, 80))
            }
            Call::AskUser { question, options } => {
                short("question", question, 300)?;
                few("options", options.len(), 4)?;
                options.iter().try_for_each(|o| short("option", o, 60))
            }
            _ => Ok(()),
        }
    }
}

fn as_number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str().and_then(number))
}

fn pair(v: Option<&Value>) -> Option<(f64, f64)> {
    match v?.as_array()?.as_slice() {
        [x, y] => Some((as_number(x)?, as_number(y)?)),
        _ => None,
    }
}

/// Mends the shapes that models commonly get wrong.
fn repair(name: &str, mut a: Map<String, Value>) -> Map<String, Value> {
    if let Some((x, y)) = ["coordinate", "coordinates", "point", "x"].iter().find_map(|k| pair(a.get(*k))) {
        a.insert("x".into(), json!(x));
        a.insert("y".into(), json!(y));
    }
    for k in ["x", "y", "x2", "y2", "amount", "seconds", "count", "screen"] {
        if let Some(n) = a.get(k).and_then(Value::as_str).and_then(number) {
            a.insert(k.into(), json!(n));
        }
    }
    for k in ["from", "to"] {
        if let Some((x, y)) = pair(a.get(k)) {
            a.insert(k.into(), json!({"x": x, "y": y}));
        }
    }
    if let Some(m) = a.get("modifiers").and_then(Value::as_str) {
        let all: Vec<&str> = if m.is_empty() { Vec::new() } else { m.split('+').collect() };
        a.insert("modifiers".into(), json!(all));
    }
    if name == "press_keys" && !a.contains_key("keys") && let Some(key) = a.get("key").cloned() {
        a.insert("keys".into(), key);
    }
    a.retain(|_, v| !v.is_null());
    if let Some(why) = a.get("why").and_then(Value::as_str).map(|w| first(w, 80).to_string()) {
        a.insert("why".into(), json!(why));
    }
    a
}

const NAMES: [&str; 13] = ["click", "move", "drag", "scroll", "type_text", "press_keys", "open_app", "focus_window", "look", "wait", "draw", "set_plan", "ask_user"];

pub fn read(name: &str, args: Value) -> Result<Call, String> {
    if !NAMES.contains(&name) {
        return Err(format!("There is no tool called \"{name}\"."));
    }
    let Value::Object(args) = args else { return Err("The arguments must be an object.".into()) };
    let call: Call = serde_json::from_value(json!({"name": name, "args": repair(name, args)})).map_err(|e| e.to_string())?;
    call.check()?;
    Ok(call)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_nearly_right_is_mended() {
        let click = read("click", json!({"coordinate": ["10", 20], "modifiers": "ctrl+shift", "effect": "boom", "element": null})).unwrap();
        assert!(matches!(&click, Call::Click { x: Some(10.0), y: Some(20.0), count: 1.0, modifiers, effect, element: None, .. } if modifiers.len() == 2 && effect == "none"));
        assert!(matches!(read("press_keys", json!({"key": "enter"})), Ok(Call::PressKeys { keys: Keys::One(_), .. })));
        for (name, args) in [("click", json!({"count": 9})), ("fly", json!({})), ("scroll", json!({})), ("open_app", json!({"name": ""})), ("wait", json!([]))] {
            assert!(read(name, args).is_err(), "{name}");
        }
    }
}
