//! What Glyphs does in its own way on Linux. The names of the parts are the same on every system.
pub mod access;
mod act_wayland;
pub mod act_x;
pub mod apps;
pub mod atspi;
pub mod bus;
pub mod clip;
mod ears;
pub mod extension;
pub mod files;
mod keymap;
pub mod keys;
pub mod line;
mod names;
pub mod over;
pub mod pc;
mod pipewire;
pub mod plain;
pub mod portal;
pub mod reveal;
pub mod see;
mod see_wayland;
pub mod settings_window;
mod shm;
mod socket;
pub mod shell;
mod shells;
pub mod tiles;
pub mod tools;
pub mod tray;
pub mod window;
pub mod welcome;
mod wl;
pub mod x;

/// What moves the mouse and types, in a program of its own.
pub fn act(dir: &std::path::Path) -> Result<(), String> {
    const NO: &str = "Glyphs cannot reach the screen. It needs a desktop session.";
    if x::wayland() {
        crate::act::run(Box::new(act_wayland::OnWayland::open(dir).ok_or(NO)?));
    } else {
        crate::act::run(Box::new(act_x::OnX::open().ok_or(NO)?));
    }
    Ok(())
}
