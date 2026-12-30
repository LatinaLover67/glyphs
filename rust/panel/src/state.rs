//! What the panel shows. The same snapshot the app has always sent to its windows (src/shared/state.ts).
use serde::Deserialize;

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
pub struct Message {
    pub id: String,
    pub role: String,
    pub text: String,
    pub fix: Option<String>,
    pub files: Vec<File>,
}

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
pub struct File {
    pub id: String,
    pub name: String,
    /// A small JPEG as a data URL.
    pub thumb: Option<String>,
}

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
pub struct Step {
    pub title: String,
    pub status: String,
}

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
pub struct Approval {
    pub id: String,
    pub action: String,
    pub detail: Option<String>,
    pub reason: String,
}

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
pub struct Question {
    pub id: String,
    pub options: Vec<String>,
}

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
pub struct Voice {
    pub status: String,
    pub speaking: bool,
    pub caption: String,
}

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub older: bool,
}

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
pub struct Claude {
    pub status: String,
    /// Of the download, in bytes.
    pub done: f64,
    pub total: f64,
    pub error: String,
    /// Until when the plan is used up, the way one would say it. Empty when it is not.
    pub limit: String,
    pub models: Vec<Model>,
    pub model: String,
}

/// A new version of Glyphs.
#[derive(Deserialize, Clone, Default)]
#[serde(default)]
pub struct Update {
    pub status: String,
    pub next: String,
    pub done: f64,
    pub total: f64,
    pub error: String,
}

impl Update {
    pub fn there(&self) -> bool {
        matches!(self.status.as_str(), "found" | "loading" | "ready" | "installing")
    }
    /// How much of it is here, from 0 to 1.
    pub fn part(&self) -> f32 {
        if self.status == "loading" && self.total > 0.0 { (self.done / self.total).clamp(0.0, 1.0) as f32 } else { 0.0 }
    }
}

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
pub struct Task {
    pub steps: u32,
}

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
pub struct State {
    pub phase: String,
    pub status: String,
    pub messages: Vec<Message>,
    pub files: Vec<File>,
    pub plan: Vec<Step>,
    pub approval: Option<Approval>,
    pub question: Option<Question>,
    pub voice: Voice,
    pub claude: Claude,
    pub update: Update,
    pub glass: bool,
    pub task: Option<Task>,
}

impl State {
    pub fn running(&self) -> bool {
        !matches!(self.phase.as_str(), "" | "idle")
    }
    pub fn ready(&self) -> bool {
        matches!(self.claude.status.as_str(), "ready" | "checking")
    }
}
