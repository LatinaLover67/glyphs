//! What Glyphs knows without asking Claude: reading what was said, what needs a yes, what to remember. Nothing in here
//! touches the screen. The patterns are read the way JavaScript reads them, because that is where they come from.
#![allow(dead_code)]
pub mod aloud;
pub mod bars;
pub mod calls;
pub mod clock;
pub mod heard;
pub mod js;
pub mod keys;
pub mod lessons;
pub mod lists;
pub mod models;
pub mod named;
pub mod pattern;
pub mod places;
pub mod prefs;
pub mod quick;
pub mod request;
pub mod risk;
pub mod routines;
#[cfg(test)]
mod same;
pub mod story;
pub mod sound;
pub mod sums;
pub mod talk;
pub mod timers;
pub mod ui;
pub mod undo;
pub mod view;
pub mod when;
