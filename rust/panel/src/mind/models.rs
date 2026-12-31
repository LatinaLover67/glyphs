//! Which Claude there is, and what the plan includes.
use super::{
    js::{len, re},
    prefs::Effort,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Claude Code, exactly as Anthropic publishes it. A new version is tried out before it gets here.
pub const VERSION: &str = "2.1.356";
pub const EFFORTS: [Effort; 5] = [Effort::Low, Effort::Medium, Effort::High, Effort::Xhigh, Effort::Max];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Model {
    pub id: String,
    /// "Opus 5.6"
    pub name: String,
    /// The exact one behind the name.
    pub is: String,
    pub older: bool,
    /// How long it can be told to think, from short to long. Empty when it cannot be told.
    pub efforts: Vec<Effort>,
}

/// Until Claude Code has said which ones there are, and when it does not say.
pub fn known() -> Vec<Model> {
    [("opus", "Opus 5.6", "claude-opus-5-6"), ("sonnet", "Sonnet 5.6", "claude-sonnet-5-6"), ("fable", "Fable 5.2", "claude-fable-5-2"), ("haiku", "Haiku 5.5", "claude-haiku-5-5")]
        .map(|(id, name, is)| Model { id: id.into(), name: name.into(), is: is.into(), older: false, efforts: EFFORTS.into() })
        .into()
}

/// "claude-opus-5-5" belongs to "opus". Limits go by this.
pub fn family(id: &str) -> &str {
    id.strip_prefix("claude-").map_or(id, |rest| rest.split('-').next().unwrap_or(rest))
}

/// Whether a model is part of the plan. Claude Code lists Fable on every plan, but on some it is paid for with usage
/// credits, and a program like this one is not asked before they are spent. So what is not known to be included is left
/// out.
pub fn included(id: &str, plan: &str) -> bool {
    ["haiku", "sonnet", "opus"].contains(&family(id)) || re!("^(max|ultra|enterprise)", "i").is(plan)
}

/// It can answer, and that is all: no tools, no settings, no saved chats.
pub const ONLY_WORDS: [&str; 12] = [
    "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--tools", "", "--strict-mcp-config", "--setting-sources", "", "--disable-slash-commands",
    "--no-session-persistence",
];

/// Silence for this long means that the line is dead. While it thinks it says nothing.
pub fn silence(effort: Effort) -> u64 {
    match effort {
        Effort::Low => 15_000,
        Effort::Medium => 20_000,
        Effort::High => 40_000,
        Effort::Xhigh => 60_000,
        Effort::Max => 120_000,
    }
}

pub fn is_model(id: &str) -> bool {
    re!(r"^(?!default$)[a-z][a-z0-9.-]{1,60}$").is(id)
}

/// From the program's own list to ours: each model once, the current ones first.
pub fn read(raw: &Value) -> Vec<Model> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Listed {
        value: String,
        display_name: String,
        resolved_model: Option<String>,
        /// Not among the first ones: a predecessor.
        overflow: Option<bool>,
        supported_effort_levels: Option<Vec<String>>,
    }
    let all: Vec<Listed> = Vec::deserialize(raw).unwrap_or_default();
    if all.iter().any(|m| len(&m.display_name) > 60 || m.resolved_model.as_ref().is_some_and(|r| !is_model(r))) {
        return Vec::new();
    }
    let all = all.into_iter().filter(|m| is_model(&m.value)).map(|m| {
        let has = |e: &Effort| serde_json::to_value(e).is_ok_and(|e| m.supported_effort_levels.iter().flatten().any(|l| e == l.as_str()));
        let efforts = EFFORTS.into_iter().filter(has).collect();
        Model { is: m.resolved_model.unwrap_or_else(|| m.value.clone()), id: m.value, name: m.display_name, older: m.overflow == Some(true), efforts }
    });
    let (mut current, older): (Vec<Model>, Vec<Model>) = all.partition(|m| !m.older);
    let news: Vec<Model> = older.into_iter().filter(|m| !current.iter().any(|c| c.is == m.is)).collect();
    current.extend(news);
    current
}

/// A file from npm, with its size and SHA-512.
pub fn package(platform: &str, arch: &str) -> Option<(String, String, u64, &'static str)> {
    let (size, sum) = match (platform, arch) {
        ("win32", "x64") => (168_599_753, "8zNgZhyt54ncy7yQpqnK7f5ZNBACpmLijnEohBpgChobrZbwhKlZDGkpU5P7Ymp35HmX23hrC1hP8rYJbaz+TA=="),
        ("win32", "arm64") => (169_702_244, "HOyjS1B+vn6XYKg4Yz3rPVGCKJNGIWRemw6R8JOBFR6TmJHVYq2gsU9IRntYECjn2QygB7I/getdlOSYXPEy9g=="),
        ("linux", "x64") => (165_709_174, "2W8x6NR8us99lXuCtbO4Uh78MgkbZF6HUWifwXgqMH/tpctJkHs0KTwYgF6cfM1V+AaYB41bNuLNuaSXu8ztIg=="),
        ("linux", "arm64") => (170_251_959, "bHduv7xyHNhylRbFt31xNdbvCVSKyE0CA05vvMjupdlDqO4lzwAS7EVnQ8v5s8rQnPy6SL2eYLa3ePFgaguN7w=="),
        ("darwin", "arm64") => (160_539_571, "kS34aCCJFh2h9BS38WR7iR7yItjjSBRinFx+yuk4kF9mRX7LNrGLFvtlCyWRfwuEDOys0VMdQgB0TLQRfrD6zg=="),
        ("darwin", "x64") => (159_631_727, "krWzv6JGUNKLEtmAIICGdgW+s5usY+8I8uMnvrJVu03PurB7oLAvMB5tVeXn1Ufp8GANGXnyRVmmRy+6X+olVQ=="),
        _ => return None,
    };
    let name = format!("claude-code-{platform}-{arch}-{VERSION}.tgz");
    Some((format!("https://registry.npmjs.org/@anthropic-ai/claude-code-{platform}-{arch}/-/{name}"), name, size, sum))
}
