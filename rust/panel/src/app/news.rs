//! What happens to Glyphs from outside, and what tells one Glyphs from another. The same on every system.
use std::path::Path;

#[derive(Debug, PartialEq)]
pub enum News {
    Show,
    Settings,
    Stop,
    Quit,
    /// The shortcut was pressed.
    Shortcut,
    /// The computer has slept.
    Awake,
    Unlocked,
    /// Light or dark, still or not: something about how things look has changed.
    Looks,
    /// It was started once more, with this.
    Again(Vec<String>),
}

/// The menu of the icon.
pub const MENU: [(&str, usize); 5] = [("Show Glyphs", 1), ("Settings", 2), ("", 0), ("Stop the current task", 3), ("Quit", 4)];
pub fn chosen(id: usize) -> Option<News> {
    Some(match id {
        1 => News::Show,
        2 => News::Settings,
        3 => News::Stop,
        4 => News::Quit,
        _ => return None,
    })
}

/// One for each place that keeps settings, so that a test never talks to the Glyphs of the user.
pub fn name_of(dir: &Path) -> String {
    let dir = dir.to_string_lossy();
    // Only Windows takes large and small letters for the same.
    let dir = if cfg!(windows) { dir.to_lowercase() } else { dir.into_owned() };
    format!("Glyphs {:016x}", dir.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3)))
}
