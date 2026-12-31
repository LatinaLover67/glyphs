//! What was said and done in this conversation.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;

/// Something the user gave along with a request. Pictures are data URLs, one for Claude and one for the eye.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Given {
    Text { name: String, text: String },
    Image { name: String, image: String, thumb: String },
    Pdf { name: String, pdf: String },
}

impl Given {
    pub fn name(&self) -> &str {
        match self {
            Given::Text { name, .. } | Given::Image { name, .. } | Given::Pdf { name, .. } => name,
        }
    }
}

/// One thing Claude wants done, before anybody has looked at whether it can be.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Move {
    pub id: String,
    pub name: String,
    pub args: Value,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "role", rename_all = "lowercase", rename_all_fields = "camelCase")]
pub enum Turn {
    User {
        text: String,
        #[serde(default)]
        files: Vec<Given>,
    },
    Assistant {
        text: String,
        calls: Vec<Move>,
        /// What the moves were for, in its own words.
        #[serde(default)]
        did: String,
    },
    Tool { call_id: String, name: String, text: String },
    Observation { text: String, images: Vec<String> },
}

/// Only the newest picture is kept: Claude never sees an older one again.
#[derive(Default)]
pub struct Story {
    /// Each with a number of its own, by which Claude's side knows what it has told already.
    pub turns: Vec<(u64, Turn)>,
    last: u64,
}

impl Story {
    pub fn add(&mut self, turn: Turn) -> u64 {
        if let Turn::Observation { .. } = turn {
            for (_, t) in &mut self.turns {
                if let Turn::Observation { images, .. } = t {
                    images.clear();
                }
            }
        }
        self.last += 1;
        self.turns.push((self.last, turn));
        self.last
    }

    pub fn user(&mut self, text: impl Into<String>) -> u64 {
        self.add(Turn::User { text: text.into(), files: Vec::new() })
    }

    pub fn said(&mut self, text: impl Into<String>) -> u64 {
        self.add(Turn::Assistant { text: text.into(), calls: Vec::new(), did: String::new() })
    }

    /// Other words for what the user said, because a part of it is done already.
    pub fn reword(&mut self, n: u64, with: String) {
        if let Some((_, Turn::User { text, .. })) = self.turns.iter_mut().find(|t| t.0 == n) {
            *text = with;
        }
    }

    pub fn clear(&mut self) {
        self.turns.clear();
    }

    /// The last answer may hold moves that were never made. Claude has to hear that they were not.
    pub fn close(&mut self, why: &str) {
        let Some(at) = self.turns.iter().rposition(|t| matches!(t.1, Turn::Assistant { .. })) else { return };
        let Turn::Assistant { calls, .. } = &self.turns[at].1 else { return };
        let answered: HashSet<&str> = self.turns[at + 1..].iter().filter_map(|t| if let Turn::Tool { call_id, .. } = &t.1 { Some(call_id.as_str()) } else { None }).collect();
        let open: Vec<Turn> = calls
            .iter()
            .filter(|c| !answered.contains(c.id.as_str()))
            .map(|c| Turn::Tool { call_id: c.id.clone(), name: c.name.clone(), text: why.into() })
            .collect();
        // What came of a move stands right behind it, before anything else.
        let from = at + 1 + answered.len();
        for (i, t) in open.into_iter().enumerate() {
            self.last += 1;
            self.turns.insert(from + i, (self.last, t));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn moves_that_were_not_made_are_said_to_be() {
        let mut s = Story::default();
        s.add(Turn::Observation { text: "a".into(), images: vec!["x".into()] });
        let m = |id: &str| Move { id: id.into(), name: "wait".into(), args: json!({}) };
        s.add(Turn::Assistant { text: String::new(), calls: vec![m("1"), m("2")], did: String::new() });
        s.add(Turn::Tool { call_id: "1".into(), name: "wait".into(), text: "Waited.".into() });
        let n = s.user("stop");
        s.reword(n, "halt".into());
        s.close("Not run.");
        s.add(Turn::Observation { text: "b".into(), images: vec!["y".into()] });
        assert_eq!(s.turns[0].1, Turn::Observation { text: "a".into(), images: vec![] });
        assert_eq!(s.turns[3].1, Turn::Tool { call_id: "2".into(), name: "wait".into(), text: "Not run.".into() });
        assert_eq!(s.turns[4].1, Turn::User { text: "halt".into(), files: vec![] });
    }
}
