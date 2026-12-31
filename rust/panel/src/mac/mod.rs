//! What Glyphs does in its own way on a Mac. The names of the parts are the same on every system.
mod act;
pub mod ax;
pub mod cf;
pub mod clip;
pub mod files;
pub mod keys;
pub mod line;
pub mod over;
pub mod pc;
pub mod plain;
pub mod see;
pub mod settings_window;
pub mod sheet;
pub mod shell;
pub mod tools;
pub mod welcome;
pub mod window;

/// What moves the mouse and types, in a program of its own.
pub fn act() -> Result<(), String> {
    crate::act::run(Box::new(act::OnMac::open()));
    Ok(())
}
