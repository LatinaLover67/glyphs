//! What Glyphs does in its own way on Linux. The names of the parts are the same on every system.
pub mod access;
pub mod act_x;
pub mod apps;
pub mod bus;
pub mod clip;
mod extension;
pub mod files;
pub mod keys;
pub mod line;
mod names;
pub mod over;
pub mod pc;
pub mod plain;
pub mod portal;
pub mod see;
mod see_wayland;
pub mod settings_window;
mod shm;
pub mod shell;
pub mod tiles;
pub mod tools;
pub mod tray;
pub mod window;
pub mod x;

/// What moves the mouse and types, in a program of its own.
pub fn act(_: &std::path::Path) -> Result<(), String> {
    let d = act_x::OnX::open().ok_or("Glyphs cannot reach the screen. It needs a desktop session.")?;
    crate::act::run(Box::new(d));
    Ok(())
}
