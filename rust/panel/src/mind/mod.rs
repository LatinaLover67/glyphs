//! What Glyphs knows without asking Claude: reading what was said, what needs a yes, what to remember. Nothing in here
//! touches the screen. The patterns are read the way JavaScript reads them, because that is where they come from.
#![allow(dead_code)]
pub mod bars;
pub mod calls;
pub mod clock;
pub mod js;
pub mod keys;
pub mod lessons;
pub mod lists;
pub mod pattern;
pub mod places;
pub mod prefs;
pub mod quick;
pub mod request;
pub mod risk;
pub mod routines;
pub mod same;
pub mod sums;
pub mod timers;
pub mod ui;
pub mod undo;
pub mod when;
