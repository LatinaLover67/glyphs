//! What is on the screen, as Windows tells it.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// One control.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Element {
    pub role: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// On, chosen or open, as far as it says so. Only known for a single control that was asked about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// The control this belongs to, when it is only a word or picture on one. Known under the same condition.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub within: Option<Box<Element>>,
    pub bounds: Rect,
    pub enabled: bool,
    pub focused: bool,
    /// A password field. Nothing is ever typed here.
    pub secret: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Window {
    pub id: String,
    pub title: String,
    /// The program, such as "notepad.exe".
    pub app: String,
    /// What people call it, such as "Google Chrome".
    pub name: String,
    pub pid: u32,
    pub bounds: Rect,
    pub focused: bool,
    pub minimized: bool,
    /// Windows refuses our input here. That is said, and never worked around.
    pub protected: bool,
    /// Nobody says where it is. The place is the one of all screens it could be on.
    pub loose: bool,
    /// It fills the screen, and lies above everything else.
    pub full: bool,
}

/// The controls of a screen under the names Claude is told, in their order.
pub type Elements = Vec<(String, Element)>;
