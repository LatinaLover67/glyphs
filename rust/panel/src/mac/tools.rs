//! What more than one window on a Mac needs.
use objc2_app_kit::NSWorkspace;
use std::time::Duration;

/// A window ends with this number when somebody has the screen read to them.
pub const READER: i32 = 3;

/// A drawn window says nothing to VoiceOver. The app shows its other panel then.
pub fn read_aloud() -> bool {
    NSWorkspace::sharedWorkspace().isVoiceOverEnabled()
}
/// Now, or once the user has started it.
pub fn when_read_aloud(then: impl Fn() + Send + Sync + 'static) {
    while !read_aloud() {
        std::thread::sleep(Duration::from_secs(4));
    }
    then();
}
