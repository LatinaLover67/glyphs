//! What more than one window on Linux needs.
use super::bus::Bus;

/// A window ends with this number when somebody has the screen read to them.
pub const READER: i32 = 3;

/// A drawn window says nothing to a screen reader. The app shows its other panel then.
pub fn read_aloud() -> bool {
    Bus::shared().and_then(|b| b.property("org.a11y.Bus", "/org/a11y/bus", "org.a11y.Status", "ScreenReaderEnabled", 1500)).is_some_and(|v| v.yes())
}
