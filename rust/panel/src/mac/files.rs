//! Files and pictures as macOS hands them over.
use super::clip;
use crate::gift::{COUNT, Given};
use block2::RcBlock;
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{NSApplication, NSModalResponse, NSModalResponseOK, NSOpenPanel, NSPasteboard, NSPasteboardType, NSPasteboardTypeFileURL, NSPasteboardTypePNG, NSPasteboardTypeTIFF};
use objc2_foundation::{NSArray, NSString, NSURL};
use std::cell::{Cell, RefCell};

pub enum Taken {
    Files(Vec<Given>),
    Text(String),
    Nothing,
}

/// What can be dropped on the panel.
pub fn kinds() -> Retained<NSArray<NSPasteboardType>> {
    // SAFETY: the names are there for as long as the system is.
    let all = unsafe { [NSPasteboardTypeFileURL, NSPasteboardTypePNG, NSPasteboardTypeTIFF] };
    NSArray::from_slice(&all)
}

fn path_of(url: &NSURL) -> Option<Given> {
    url.path().map(|p| Given::Path(p.to_string().into()))
}

/// Files first, then a picture such as one of the screen.
pub fn on(b: &NSPasteboard) -> Vec<Given> {
    // SAFETY: as above.
    let (file, png, tiff) = unsafe { (NSPasteboardTypeFileURL, NSPasteboardTypePNG, NSPasteboardTypeTIFF) };
    let items = b.pasteboardItems().map(|i| i.to_vec()).unwrap_or_default();
    // Some are only a number until they are asked for their path.
    let files: Vec<Given> = items.iter().filter_map(|i| path_of(&*NSURL::URLWithString(&*i.stringForType(file)?)?)).take(COUNT + 1).collect();
    if !files.is_empty() {
        return files;
    }
    let picture = b.dataForType(png).map(|d| ("Picture.png", d.to_vec())).or_else(|| Some(("Picture.png", as_png(&b.dataForType(tiff)?.to_vec())?)));
    picture.into_iter().map(|(name, d)| Given::Bytes(name.into(), d)).collect()
}

/// Apps of macOS hand pictures around in a kind that nobody else reads.
fn as_png(tiff: &[u8]) -> Option<Vec<u8>> {
    use objc2::{AnyThread, runtime::AnyObject};
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSBitmapImageRepPropertyKey};
    use objc2_foundation::{NSData, NSDictionary};
    let rep = NSBitmapImageRep::initWithData(NSBitmapImageRep::alloc(), &NSData::with_bytes(tiff))?;
    // SAFETY: nothing special is asked of it.
    unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::<NSBitmapImageRepPropertyKey, AnyObject>::new()) }.map(|d| d.to_vec())
}

pub fn pasted() -> Taken {
    let all = on(&NSPasteboard::generalPasteboard());
    if !all.is_empty() {
        return Taken::Files(all);
    }
    let t = clip::text();
    if t.is_empty() { Taken::Nothing } else { Taken::Text(t) }
}

thread_local! {
    /// The one that is open.
    static OPEN: RefCell<Option<Retained<NSOpenPanel>>> = const { RefCell::new(None) };
}

/// Lets the user choose files in the window that macOS has for it.
pub fn choose(done: impl FnOnce(Vec<Given>) + 'static) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    if OPEN.with(|o| o.borrow().is_some()) {
        return;
    }
    let p = NSOpenPanel::openPanel(mtm);
    p.setAllowsMultipleSelection(true);
    p.setCanChooseDirectories(false);
    p.setMessage(Some(&NSString::from_str("Give Glyphs files or pictures")));
    // The panel lies above everything, and this belongs to it.
    p.setLevel(1003);
    let (mine, done) = (p.clone(), Cell::new(Some(done)));
    let then = RcBlock::new(move |answer: NSModalResponse| {
        let all = if answer == NSModalResponseOK { mine.URLs().iter().filter_map(|u| path_of(&u)).take(COUNT + 1).collect() } else { Vec::new() };
        OPEN.with(|o| o.borrow_mut().take());
        if let Some(d) = done.take() {
            d(all);
        }
    });
    #[allow(deprecated)] // what takes its place needs a newer system
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
    p.beginWithCompletionHandler(&then);
    OPEN.with(|o| *o.borrow_mut() = Some(p));
}
