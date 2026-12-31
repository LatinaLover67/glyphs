//! The clipboard.
use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
use objc2_foundation::NSString;

pub fn text() -> String {
    // SAFETY: the name is there for as long as the system is.
    NSPasteboard::generalPasteboard().stringForType(unsafe { NSPasteboardTypeString }).map(|s| s.to_string().replace("\r\n", "\n").replace('\r', "\n")).unwrap_or_default()
}

pub fn set_text(text: &str) {
    if !text.is_empty() {
        let b = NSPasteboard::generalPasteboard();
        b.clearContents();
        // SAFETY: as above.
        b.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
    }
}
