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
    pub caption: String,
}

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
pub struct Model {
    pub id: String,
    pub name: String,
}

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
pub struct Claude {
    pub status: String,
    pub models: Vec<Model>,
    pub model: String,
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
    pub glass: bool,
    pub task: Option<Task>,
}

impl State {
    pub fn running(&self) -> bool {
        !matches!(self.phase.as_str(), "" | "idle")
    }
    pub fn ready(&self) -> bool {
        self.claude.status == "ready"
    }
}
