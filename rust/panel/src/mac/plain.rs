//! Glyphs for whoever has the screen read to them. What the panel draws says nothing to a screen reader, so this window is
//! made of the usual fields and buttons of the Mac, which VoiceOver knows.
use super::{sheet::from_appkit, shell::first};
use crate::{
    app::{
        pane::Other,
        said::{BUTTONS, Said},
        whole::App,
    },
    mind::ui::Rect,
};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject, Sel},
    sel,
};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityAnnouncementKey, NSAccessibilityAnnouncementRequestedNotification, NSAccessibilityPostNotificationWithUserInfo, NSApplication, NSAutoresizingMaskOptions as Mask, NSBackingStoreType,
    NSBorderType, NSButton, NSMenu, NSMenuItem, NSScrollView, NSTextField, NSTextView, NSView, NSWindow, NSWindowDelegate, NSWindowSharingType, NSWindowStyleMask,
};
use objc2_foundation::{NSDictionary, NSPoint, NSRange, NSRect, NSSize, NSString, NSTimer};
use std::{
    cell::RefCell,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

struct Here {
    s: Said,
    win: Retained<NSWindow>,
    status: Retained<NSTextField>,
    said: Retained<NSTextView>,
    text: Retained<NSTextField>,
    buttons: Vec<Retained<NSButton>>,
    told: String,
    /// It listens for as long as there is a window.
    _ears: Retained<Ears>,
}
thread_local! {
    static HERE: RefCell<Option<Here>> = const { RefCell::new(None) };
}
static ON: AtomicBool = AtomicBool::new(false);

fn with(f: impl FnOnce(&mut Here)) {
    HERE.with(|h| {
        if let Ok(mut h) = h.try_borrow_mut()
            && let Some(h) = &mut *h
        {
            f(h);
        }
    });
}

define_class!(
    // SAFETY: nothing special is asked of those who inherit from it.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    struct Ears;

    unsafe impl NSObjectProtocol for Ears {}

    impl Ears {
        #[unsafe(method(pressed:))]
        fn pressed(&self, b: &NSButton) {
            with(|h| h.press(b.tag() as usize));
        }
        #[unsafe(method(entered:))]
        fn entered(&self, _: &NSTextField) {
            with(|h| h.press(0));
        }
        #[unsafe(method(often:))]
        fn often(&self, _: &NSTimer) {
            with(Here::follow);
        }
    }

    // SAFETY: it looks the way the system describes it.
    unsafe impl NSWindowDelegate for Ears {
        #[unsafe(method(windowShouldClose:))]
        fn close(&self, _: &NSWindow) -> bool {
            with(|h| h.s.ask("panel:hide", Vec::new()));
            false
        }
    }
);

fn ns(s: &str) -> Retained<NSString> {
    NSString::from_str(s)
}

impl Here {
    fn press(&mut self, n: usize) {
        let text = self.text.stringValue().to_string();
        if self.s.press(n, &text) {
            self.text.setStringValue(&NSString::new());
        }
    }

    fn show(&mut self, how: &Other, mtm: MainThreadMarker) {
        self.win.setSharingType(if self.s.app.settings.get().privacy.visible_in_recordings { NSWindowSharingType::ReadOnly } else { NSWindowSharingType::None });
        match how {
            Other::Hide => self.win.orderOut(None),
            Other::Show(false) => self.win.orderFrontRegardless(),
            Other::Show(true) => {
                #[allow(deprecated)] // what takes its place needs a newer system
                NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
                self.win.makeKeyAndOrderFront(None);
                self.win.makeFirstResponder(Some(&self.text));
            }
        }
        self.place();
    }

    /// Several times a second.
    fn follow(&mut self) {
        let change = self.s.changes();
        if let Some(said) = change.said {
            // What is only longer now keeps its place for whoever reads in it.
            if let Some(more) = said.strip_prefix(&self.told).filter(|_| !self.told.is_empty()) {
                let end = NSRange::new(self.told.encode_utf16().count(), 0);
                self.said.replaceCharactersInRange_withString(end, &ns(more));
            } else {
                self.said.setString(&ns(&said));
            }
            self.told = said;
        }
        if let Some(now) = change.status {
            self.status.setStringValue(&ns(&now));
            let what: Retained<AnyObject> = ns(&now).into_super().into_super();
            // SAFETY: names that the system has, with what belongs to them.
            unsafe {
                let with = NSDictionary::from_retained_objects(&[NSAccessibilityAnnouncementKey], &[what]);
                NSAccessibilityPostNotificationWithUserInfo(&self.win, NSAccessibilityAnnouncementRequestedNotification, Some(&with));
            }
        }
        for (i, on) in change.may {
            self.buttons[i].setEnabled(on);
        }
        self.place();
    }

    fn place(&self) {
        let r = from_appkit(self.win.frame());
        let there = self.win.isVisible();
        let boxes = if there { vec![Rect { x: r.x, y: r.y, width: r.width, height: r.height }] } else { Vec::new() };
        self.s.app.pane.place(boxes, there && self.win.isKeyWindow());
    }
}

/// Copying and pasting go through a menu on this system, even when nobody sees it.
fn menu(mtm: MainThreadMarker) {
    let item = |name: &str, does: Option<Sel>, key: &str| {
        // SAFETY: whoever has the keyboard knows these.
        unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &ns(name), does, &ns(key)) }
    };
    let (bar, edit, top) = (NSMenu::new(mtm), NSMenu::new(mtm), item("Edit", None, ""));
    for (name, does, key) in [("Undo", sel!(undo:), "z"), ("Cut", sel!(cut:), "x"), ("Copy", sel!(copy:), "c"), ("Paste", sel!(paste:), "v"), ("Select All", sel!(selectAll:), "a"), ("Close", sel!(performClose:), "w")] {
        edit.addItem(&item(name, Some(does), key));
    }
    top.setSubmenu(Some(&edit));
    bar.addItem(&top);
    NSApplication::sharedApplication(mtm).setMainMenu(Some(&bar));
}

fn build(app: Arc<App>, mtm: MainThreadMarker) {
    const SIZE: (f64, f64) = (760.0, 560.0);
    const EDGE: f64 = 16.0;
    let rect = |x: f64, y: f64, w: f64, h: f64| NSRect::new(NSPoint::new(x, y), NSSize::new(w, h));
    let wide = SIZE.0 - 2.0 * EDGE;
    let style = NSWindowStyleMask::Titled | NSWindowStyleMask::Closable | NSWindowStyleMask::Miniaturizable | NSWindowStyleMask::Resizable;
    // SAFETY: the usual way to make them. The window does not end when it is closed, and who listens stays as long as it does.
    unsafe {
        let ears: Retained<Ears> = msg_send![super(Ears::alloc(mtm).set_ivars(())), init];
        let win = NSWindow::initWithContentRect_styleMask_backing_defer(NSWindow::alloc(mtm), rect(0.0, 0.0, SIZE.0, SIZE.1), style, NSBackingStoreType::Buffered, false);
        win.setReleasedWhenClosed(false);
        win.setTitle(&ns("Glyphs"));
        win.center();
        win.setDelegate(Some(ProtocolObject::from_ref(&*ears)));
        let all = NSView::initWithFrame(NSView::alloc(mtm), rect(0.0, 0.0, SIZE.0, SIZE.1));
        win.setContentView(Some(&all));
        let put = |v: &NSView, r: NSRect, how: Mask| {
            v.setFrame(r);
            v.setAutoresizingMask(how);
            all.addSubview(v);
        };

        let status = NSTextField::wrappingLabelWithString(&NSString::new(), mtm);
        put(&status, rect(EDGE, SIZE.1 - 60.0, wide, 44.0), Mask::ViewWidthSizable | Mask::ViewMinYMargin);
        let of = rect(EDGE, 168.0, wide, SIZE.1 - 236.0);
        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), of);
        scroll.setHasVerticalScroller(true);
        scroll.setBorderType(NSBorderType::BezelBorder);
        let said = NSTextView::initWithFrame(NSTextView::alloc(mtm), rect(0.0, 0.0, wide - 4.0, of.size.height - 4.0));
        said.setEditable(false);
        said.setAutoresizingMask(Mask::ViewWidthSizable);
        said.setAccessibilityLabel(Some(&ns("Conversation")));
        scroll.setDocumentView(Some(&said));
        put(&scroll, of, Mask::ViewWidthSizable | Mask::ViewHeightSizable);
        let label = NSTextField::labelWithString(&ns("Tell Glyphs what to do"), mtm);
        put(&label, rect(EDGE, 136.0, wide, 20.0), Mask::ViewWidthSizable | Mask::ViewMaxYMargin);
        let text = NSTextField::initWithFrame(NSTextField::alloc(mtm), rect(0.0, 0.0, wide, 24.0));
        text.setAccessibilityLabel(Some(&ns("Tell Glyphs what to do")));
        text.setTarget(Some(&ears));
        text.setAction(Some(sel!(entered:)));
        put(&text, rect(EDGE, 108.0, wide, 24.0), Mask::ViewWidthSizable | Mask::ViewMaxYMargin);
        let mut buttons = Vec::new();
        for (i, (name, _)) in BUTTONS.iter().enumerate() {
            let b = NSButton::buttonWithTitle_target_action(&ns(&name.replace('&', "")), Some(&ears), Some(sel!(pressed:)), mtm);
            b.setTag(i as isize);
            let (col, row, w) = ((i % 5) as f64, (i / 5) as f64, wide / 5.0);
            put(&b, rect(EDGE + col * w, 60.0 - row * 40.0, w - 6.0, 32.0), Mask::ViewMaxXMargin | Mask::ViewMaxYMargin);
            buttons.push(b);
        }
        let timer = NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(0.15, &ears, sel!(often:), None, true);
        std::mem::forget(timer);
        menu(mtm);
        HERE.set(Some(Here { s: Said::new(app), win, status, said, text, buttons, told: String::new(), _ears: ears }));
    }
}

/// Takes the place of the panel, from now on.
pub fn open(app: &Arc<App>) {
    if ON.swap(true, Ordering::SeqCst) {
        return;
    }
    let (app, pane) = (app.clone(), app.pane.clone());
    std::thread::spawn(move || {
        if first(move |m| build(app, m)).is_some() {
            pane.give_way(Box::new(|how| _ = first(move |m| with(|h| h.show(&how, m)))));
        }
    });
}
