//! A window on a Mac: AppKit has it, and what is in it is painted by us. Everything that happens to it, and everything that
//! others want of it, goes one after the other to whoever listens, always on the main thread.
//!
//! Places are in points, counted from the upper left corner, as everywhere in Glyphs. AppKit counts from below.
use super::{
    cf::{self, CGRect, Own, Ref, Timer},
    files,
    keys::{self, ALT, CMD, CTRL},
};
use crate::{gift::Given, paint::Rect};
use dispatch2::DispatchQueue;
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject, Sel},
};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate, NSApplicationTerminateReply, NSBackingStoreType, NSColor, NSCursor, NSDragOperation, NSDraggingInfo, NSEvent, NSEventModifierFlags,
    NSEventType, NSImage, NSImageResizingMode, NSPanel, NSResponder, NSScreen, NSTextInputClient, NSTrackingArea, NSTrackingAreaOptions, NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState,
    NSVisualEffectView, NSWindow, NSWindowAnimationBehavior, NSWindowCollectionBehavior, NSWindowDelegate, NSWindowSharingType, NSWindowStyleMask, NSWindowTitleVisibility,
};
use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventManager, NSArray, NSAttributedString, NSEdgeInsets, NSNotFound, NSNotification, NSPoint, NSRange, NSRangePointer, NSRect, NSSize, NSString, NSUInteger};
use objc2_quartz_core::{CALayer, CATransaction};
use std::{
    any::Any,
    cell::{Cell, RefCell},
    collections::VecDeque,
    ffi::c_void,
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Transform};

pub type P = (f32, f32);

pub enum Event {
    Moved(P),
    Left,
    Down(P, bool),
    Up(P),
    /// Upwards, in points.
    Wheel(f32),
    /// The number that Windows has for it, and its name in the settings.
    Key(u16, String),
    Text(String),
    /// The keyboard writes into it, or no longer.
    Focus(bool),
    /// Another size, or another sharpness.
    Fit,
    /// The user wants to close it.
    Close,
    /// Something is being dragged over it, or no longer.
    Offered(bool),
    Given(Vec<Given>),
    /// From another thread.
    News(Box<dyn Any + Send>),
}

pub trait Hears {
    /// For a key: whether it has been used. Otherwise it may still write something.
    fn hear(&mut self, e: Event) -> bool;
    /// When there is nothing more to hear. It says after how many milliseconds it wants to be asked again.
    fn tick(&mut self) -> Option<u64>;
}

// ---- One after the other ---------------------------------------------------------------------------------------------

struct Here {
    ears: RefCell<Option<Box<dyn Hears>>>,
    line: RefCell<VecDeque<Event>>,
    timer: Timer,
    flags: Cell<usize>,
    /// Where text is written, on the screen, for the windows that help to write some languages.
    caret: Cell<NSRect>,
}
thread_local! {
    static HERE: Here = Here { ears: RefCell::default(), line: RefCell::default(), timer: Timer::new(due), flags: Cell::new(0), caret: Cell::default() };
}

unsafe extern "C" fn due(_: Ref, _: *mut c_void) {
    HERE.with(work);
}

/// Goes through all that has come in. What comes while something is being done waits for its turn.
fn work(h: &Here) -> bool {
    let Ok(mut ears) = h.ears.try_borrow_mut() else { return true };
    let Some(ears) = &mut *ears else { return true };
    let mut done = true;
    autoreleasepool(|_| {
        loop {
            loop {
                let Some(e) = h.line.borrow_mut().pop_front() else { break };
                done = ears.hear(e);
            }
            let ms = ears.tick();
            if h.line.borrow().is_empty() {
                h.timer.after(ms);
                break;
            }
        }
    });
    done
}

fn tell(e: Event) -> bool {
    HERE.with(|h| {
        h.line.borrow_mut().push_back(e);
        work(h)
    })
}

/// From any thread, never at once.
pub fn news<T: Any + Send>(n: T) {
    DispatchQueue::main().exec_async(move || _ = tell(Event::News(Box::new(n))));
}
/// Whoever listens from now on.
pub fn listen(ears: impl Hears + 'static) {
    HERE.with(|h| {
        *h.ears.borrow_mut() = Some(Box::new(ears));
        work(h);
    });
}
/// Whether a key is held, by the number of Windows. Cmd is what Ctrl is there.
pub fn held(vk: i32) -> bool {
    keys::held(flags(), vk)
}
pub fn flags() -> usize {
    HERE.with(|h| h.flags.get())
}
pub fn is_main() -> bool {
    MainThreadMarker::new().is_some()
}

// ---- The program ----------------------------------------------------------------------------------------------------

/// What happens to the program as a whole.
pub enum Sign {
    /// The user has opened it once more.
    Again,
    /// The computer is being shut down, or somebody else wants it to end. It ends as soon as this has been dealt with.
    Ending,
}
static SIGNS: OnceLock<fn(Sign)> = OnceLock::new();
static AT_LOGIN: AtomicBool = AtomicBool::new(false);
/// Whether the system has started it by itself, because the user has logged in.
pub fn at_login() -> bool {
    AT_LOGIN.load(Ordering::SeqCst)
}

define_class!(
    // SAFETY: nothing special is asked of those who inherit from it.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    struct Boss;

    unsafe impl NSObjectProtocol for Boss {}

    // SAFETY: they look the way the system describes them.
    unsafe impl NSApplicationDelegate for Boss {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn launched(&self, _: &NSNotification) {
            let four = |s: &[u8; 4]| u32::from_be_bytes(*s);
            let id = |e: &NSAppleEventDescriptor| -> u32 {
                // SAFETY: a plain question.
                unsafe { msg_send![e, eventID] }
            };
            let how = NSAppleEventManager::sharedAppleEventManager().currentAppleEvent().filter(|e| id(e) == four(b"oapp")).and_then(|e| -> Option<Retained<NSAppleEventDescriptor>> {
                // SAFETY: a plain question.
                unsafe { msg_send![&*e, paramDescriptorForKeyword: four(b"prdt")] }
            });
            AT_LOGIN.store(how.is_some_and(|h| h.enumCodeValue() == four(b"lgit")), Ordering::SeqCst);
            stop();
        }
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn again(&self, _: &NSApplication, _: bool) -> bool {
            match SIGNS.get() {
                Some(s) => s(Sign::Again),
                // The user means the app, and not this part of it.
                None => _ = std::env::current_exe().and_then(|e| std::process::Command::new(e).arg("app").spawn()),
            }
            false
        }
        #[unsafe(method(applicationShouldTerminate:))]
        fn ending(&self, _: &NSApplication) -> NSApplicationTerminateReply {
            if let Some(s) = SIGNS.get() {
                s(Sign::Ending);
            }
            NSApplicationTerminateReply::TerminateNow
        }
    }

    // SAFETY: as above.
    unsafe impl NSWindowDelegate for Boss {
        #[unsafe(method(windowDidResize:))]
        fn resized(&self, _: &NSNotification) {
            tell(Event::Fit);
        }
        #[unsafe(method(windowDidChangeBackingProperties:))]
        fn sharpened(&self, _: &NSNotification) {
            tell(Event::Fit);
        }
        #[unsafe(method(windowDidBecomeKey:))]
        fn front(&self, _: &NSNotification) {
            tell(Event::Focus(true));
        }
        #[unsafe(method(windowDidResignKey:))]
        fn back(&self, _: &NSNotification) {
            tell(Event::Focus(false));
        }
        #[unsafe(method(windowShouldClose:))]
        fn close(&self, _: &NSWindow) -> bool {
            tell(Event::Close);
            false
        }
    }
);

fn boss(mtm: MainThreadMarker) -> Retained<Boss> {
    thread_local! { static ONE: RefCell<Option<Retained<Boss>>> = const { RefCell::new(None) }; }
    // SAFETY: it only makes one.
    ONE.with(|o| o.borrow_mut().get_or_insert_with(|| unsafe { msg_send![super(Boss::alloc(mtm).set_ivars(())), init] }).clone())
}

/// Tells the system about this program. It has no icon in the Dock.
pub fn begin(signs: Option<fn(Sign)>) -> Result<MainThreadMarker, String> {
    let mtm = MainThreadMarker::new().ok_or("Windows belong to the first thread.")?;
    if let Some(s) = signs {
        let _ = SIGNS.set(s);
    }
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    app.setDelegate(Some(ProtocolObject::from_ref(&*boss(mtm))));
    // It comes back as soon as the system knows it.
    app.run();
    Ok(mtm)
}
/// Until `quit`.
pub fn run() {
    if let Some(mtm) = MainThreadMarker::new() {
        NSApplication::sharedApplication(mtm).run();
    }
}
fn stop() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(mtm);
    app.stop(None);
    // It only looks whether it should after the next event.
    let e = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(NSEventType::ApplicationDefined, NSPoint::ZERO, NSEventModifierFlags(0), 0.0, 0, None, 0, 0, 0);
    if let Some(e) = e {
        app.postEvent_atStart(&e, true);
    }
}
/// From any thread.
pub fn quit() {
    DispatchQueue::main().exec_async(stop);
}

// ---- What is in a window ----------------------------------------------------------------------------------------------

#[derive(Default)]
struct Writing {
    /// What some languages are written with before it becomes a word.
    marked: RefCell<Option<String>>,
}

define_class!(
    // SAFETY: a view may be inherited from.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Writing]
    struct View;

    unsafe impl NSObjectProtocol for View {}

    impl View {
        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool {
            true
        }
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts(&self) -> bool {
            true
        }
        /// The first click on it counts.
        #[unsafe(method(acceptsFirstMouse:))]
        fn first(&self, _: Option<&NSEvent>) -> bool {
            true
        }
        #[unsafe(method(mouseDownCanMoveWindow))]
        fn moves(&self) -> bool {
            false
        }
        /// What lies on it is only to be seen.
        #[unsafe(method(hitTest:))]
        fn hit(&self, p: NSPoint) -> *const NSView {
            let (me, r): (&NSView, NSRect) = (self, self.frame());
            let on = p.x >= r.origin.x && p.y >= r.origin.y && p.x < r.origin.x + r.size.width && p.y < r.origin.y + r.size.height;
            if on { me } else { std::ptr::null() }
        }
        #[unsafe(method(mouseMoved:))]
        fn moved(&self, e: &NSEvent) {
            tell(Event::Moved(self.place(e)));
        }
        #[unsafe(method(mouseDragged:))]
        fn dragged(&self, e: &NSEvent) {
            tell(Event::Moved(self.place(e)));
        }
        #[unsafe(method(mouseEntered:))]
        fn entered(&self, e: &NSEvent) {
            tell(Event::Moved(self.place(e)));
        }
        #[unsafe(method(mouseExited:))]
        fn exited(&self, _: &NSEvent) {
            tell(Event::Left);
        }
        #[unsafe(method(mouseDown:))]
        fn down(&self, e: &NSEvent) {
            self.flags(e);
            tell(Event::Down(self.place(e), e.clickCount() % 2 == 0));
        }
        #[unsafe(method(mouseUp:))]
        fn up(&self, e: &NSEvent) {
            tell(Event::Up(self.place(e)));
        }
        #[unsafe(method(scrollWheel:))]
        fn wheel(&self, e: &NSEvent) {
            // A wheel counts lines, and a touchpad points.
            let by = e.scrollingDeltaY() as f32 * if e.hasPreciseScrollingDeltas() { 1.0 } else { 18.0 };
            if by != 0.0 {
                tell(Event::Wheel(by));
            }
        }
        #[unsafe(method(keyDown:))]
        fn key_down(&self, e: &NSEvent) {
            let flags = self.flags(e);
            let one = NSArray::from_slice(&[e]);
            if self.ivars().marked.borrow().is_some() {
                return self.interpretKeyEvents(&one);
            }
            let sign = e.charactersIgnoringModifiers().map(|s| s.to_string()).unwrap_or_default();
            let (vk, name) = keys::number(e.keyCode(), &sign);
            if !tell(Event::Key(keys::jump(vk, flags), name)) && flags & (CMD | CTRL) == 0 {
                self.interpretKeyEvents(&one);
            }
        }
        /// With Cmd they would be looked for in a menu, and there is none.
        #[unsafe(method(performKeyEquivalent:))]
        fn equivalent(&self, e: &NSEvent) -> bool {
            let ours = e.modifierFlags().0 & CMD != 0;
            if ours {
                // SAFETY: that is our own.
                let () = unsafe { msg_send![self, keyDown: e] };
            }
            ours
        }
        /// Shift and the like.
        #[unsafe(method(flagsChanged:))]
        fn flags_changed(&self, e: &NSEvent) {
            let (was, flags) = (HERE.with(|h| h.flags.get()), self.flags(e));
            if flags & !was & (keys::SHIFT | CTRL | ALT | CMD) != 0 {
                let (vk, name) = keys::number(e.keyCode(), "");
                tell(Event::Key(vk, name));
            }
        }

        #[unsafe(method(draggingEntered:))]
        fn offered(&self, _: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            tell(Event::Offered(true));
            NSDragOperation::Copy
        }
        #[unsafe(method(draggingExited:))]
        fn withdrawn(&self, _: Option<&ProtocolObject<dyn NSDraggingInfo>>) {
            tell(Event::Offered(false));
        }
        #[unsafe(method(performDragOperation:))]
        fn dropped(&self, what: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            tell(Event::Offered(false));
            let all = files::on(&what.draggingPasteboard());
            let some = !all.is_empty();
            tell(Event::Given(all));
            some
        }
    }

    // SAFETY: they look the way the system describes them.
    unsafe impl NSTextInputClient for View {
        #[unsafe(method(insertText:replacementRange:))]
        fn insert(&self, what: &AnyObject, _: NSRange) {
            self.ivars().marked.take();
            let text = words_of(what);
            // Keys without a sign have one in a corner of Unicode that belongs to Apple.
            if !text.is_empty() && !text.chars().any(|c| c.is_control() || ('\u{f700}'..='\u{f8ff}').contains(&c)) {
                tell(Event::Text(text));
            }
        }
        /// What a key would do that nobody has used. Without this it would beep.
        #[unsafe(method(doCommandBySelector:))]
        fn command(&self, _: Sel) {}
        #[unsafe(method(setMarkedText:selectedRange:replacementRange:))]
        fn mark(&self, what: &AnyObject, _: NSRange, _: NSRange) {
            let text = words_of(what);
            *self.ivars().marked.borrow_mut() = (!text.is_empty()).then_some(text);
        }
        #[unsafe(method(unmarkText))]
        fn unmark(&self) {
            self.ivars().marked.take();
        }
        #[unsafe(method(selectedRange))]
        fn selected(&self) -> NSRange {
            NSRange::new(0, 0)
        }
        #[unsafe(method(markedRange))]
        fn marked(&self) -> NSRange {
            match &*self.ivars().marked.borrow() {
                Some(t) => NSRange::new(0, t.encode_utf16().count()),
                None => NSRange::new(NSNotFound as NSUInteger, 0),
            }
        }
        #[unsafe(method(hasMarkedText))]
        fn has_marked(&self) -> bool {
            self.ivars().marked.borrow().is_some()
        }
        #[unsafe(method_id(attributedSubstringForProposedRange:actualRange:))]
        fn part(&self, _: NSRange, _: NSRangePointer) -> Option<Retained<NSAttributedString>> {
            None
        }
        #[unsafe(method_id(validAttributesForMarkedText))]
        fn attributes(&self) -> Retained<NSArray<NSString>> {
            NSArray::new()
        }
        #[unsafe(method(firstRectForCharacterRange:actualRange:))]
        fn rect_of(&self, _: NSRange, _: NSRangePointer) -> NSRect {
            HERE.with(|h| h.caret.get())
        }
        #[unsafe(method(characterIndexForPoint:))]
        fn index_at(&self, _: NSPoint) -> NSUInteger {
            0
        }
    }
);

fn words_of(what: &AnyObject) -> String {
    if let Some(s) = what.downcast_ref::<NSString>() {
        return s.to_string();
    }
    what.downcast_ref::<NSAttributedString>().map(|a| a.string().to_string()).unwrap_or_default()
}

impl View {
    fn place(&self, e: &NSEvent) -> P {
        let p = self.convertPoint_fromView(e.locationInWindow(), None);
        (p.x as f32, p.y as f32)
    }
    fn flags(&self, e: &NSEvent) -> usize {
        let f = e.modifierFlags().0;
        HERE.with(|h| h.flags.set(f));
        f
    }
}

define_class!(
    // SAFETY: a panel may be inherited from.
    #[unsafe(super(NSPanel, NSWindow, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    struct Bare;

    unsafe impl NSObjectProtocol for Bare {}

    impl Bare {
        /// Without a frame a window would not be given the keyboard.
        #[unsafe(method(canBecomeKeyWindow))]
        fn may(&self) -> bool {
            true
        }
        /// It may lie partly beside the screen, because what is seen of it is smaller than it is.
        #[unsafe(method(constrainFrameRect:toScreen:))]
        fn anywhere(&self, r: NSRect, _: Option<&NSScreen>) -> NSRect {
            r
        }
    }
);

/// Which kind of window.
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// Above all others, and the app in front stays the one in front while somebody writes in it.
    Panel,
    /// Only to be seen, above all others but the panel.
    Over,
    /// Without a frame.
    Card,
    /// With the three buttons and a size that can be changed.
    Usual,
}

pub struct Sheet {
    pub win: Retained<NSWindow>,
    view: Retained<View>,
    glass: Option<Retained<NSVisualEffectView>>,
    paper: Retained<CALayer>,
    round: u32,
    text: bool,
}

/// How high the main screen is. AppKit counts from its lower edge.
fn high() -> f64 {
    cf::displays().first().map_or(0.0, |d| d.at.height)
}
pub fn to_appkit(r: CGRect) -> NSRect {
    NSRect::new(NSPoint::new(r.x, high() - r.y - r.height), NSSize::new(r.width, r.height))
}
pub fn from_appkit(r: NSRect) -> CGRect {
    CGRect { x: r.origin.x, y: high() - r.origin.y - r.size.height, width: r.size.width, height: r.size.height }
}
/// The part of the screen around this point that windows may use.
pub fn free(x: f64, y: f64) -> Option<CGRect> {
    let all = NSScreen::screens(MainThreadMarker::new()?);
    let on = |s: &NSScreen| {
        let r = from_appkit(s.frame());
        x >= r.x && y >= r.y && x < r.x + r.width && y < r.y + r.height
    };
    all.iter().find(|s| on(s)).or_else(|| all.iter().next()).map(|s| from_appkit(s.visibleFrame()))
}

/// What is done in here happens at once and not little by little.
pub fn at_once(f: impl FnOnce()) {
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    f();
    CATransaction::commit();
}

/// Shows a picture of ours.
pub fn put(on: &CALayer, p: &Pixmap) {
    if let Some(i) = cf::picture(p) {
        // SAFETY: a layer takes these pictures, and holds on to it.
        unsafe { on.setContents(Some(&*i.of().cast::<AnyObject>())) };
    }
}

impl Sheet {
    pub fn new(kind: Kind, title: &str, at: CGRect) -> Result<Sheet, String> {
        use NSWindowStyleMask as S;
        let mtm = MainThreadMarker::new().ok_or("Windows belong to the first thread.")?;
        let style = match kind {
            Kind::Panel | Kind::Over => S::Borderless | S::NonactivatingPanel,
            Kind::Card => S::Borderless | S::Miniaturizable,
            Kind::Usual => S::Titled | S::Closable | S::Miniaturizable | S::Resizable | S::FullSizeContentView,
        };
        let frame = to_appkit(at);
        // SAFETY: the usual way to make them. They do not end when they are closed.
        let win: Retained<NSWindow> = unsafe {
            let w: Retained<NSWindow> = if kind == Kind::Usual {
                NSWindow::initWithContentRect_styleMask_backing_defer(NSWindow::alloc(mtm), frame, style, NSBackingStoreType::Buffered, false)
            } else {
                let b: Retained<Bare> = msg_send![super(Bare::alloc(mtm).set_ivars(())), initWithContentRect: frame, styleMask: style, backing: NSBackingStoreType::Buffered, defer: false];
                b.setHidesOnDeactivate(false);
                b.into_super().into_super()
            };
            w.setReleasedWhenClosed(false);
            w
        };
        win.setTitle(&NSString::from_str(title));
        win.setAnimationBehavior(NSWindowAnimationBehavior::None);
        win.setAcceptsMouseMovedEvents(true);
        if kind == Kind::Usual {
            win.setTitlebarAppearsTransparent(true);
            win.setTitleVisibility(NSWindowTitleVisibility::Hidden);
        } else {
            win.setOpaque(false);
            win.setBackgroundColor(Some(&NSColor::clearColor()));
            win.setHasShadow(false);
        }
        if matches!(kind, Kind::Panel | Kind::Over) {
            // Above the menu bar and apps that fill the screen, on every desktop.
            win.setLevel(if kind == Kind::Panel { 1002 } else { 1001 });
            win.setCollectionBehavior(NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::FullScreenAuxiliary | NSWindowCollectionBehavior::Stationary | NSWindowCollectionBehavior::IgnoresCycle);
            win.setIgnoresMouseEvents(true);
        }
        let size = NSRect::new(NSPoint::ZERO, frame.size);
        // SAFETY: the view is new, and this is how it is made.
        let view: Retained<View> = unsafe { msg_send![super(View::alloc(mtm).set_ivars(Writing::default())), initWithFrame: size] };
        win.setContentView(Some(&view));
        let glass = matches!(kind, Kind::Panel | Kind::Usual).then(|| {
            let g = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), size);
            // The one of floating panels, also while another app is in front.
            g.setMaterial(if kind == Kind::Panel { NSVisualEffectMaterial::HUDWindow } else { NSVisualEffectMaterial::UnderWindowBackground });
            g.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
            g.setState(NSVisualEffectState::Active);
            if kind == Kind::Usual {
                g.setAutoresizingMask(objc2_app_kit::NSAutoresizingMaskOptions::ViewWidthSizable | objc2_app_kit::NSAutoresizingMaskOptions::ViewHeightSizable);
            }
            view.addSubview(&g);
            g
        });
        let paper = CALayer::new();
        let on = NSView::initWithFrame(NSView::alloc(mtm), size);
        on.setLayer(Some(&paper));
        on.setWantsLayer(true);
        on.setAutoresizingMask(objc2_app_kit::NSAutoresizingMaskOptions::ViewWidthSizable | objc2_app_kit::NSAutoresizingMaskOptions::ViewHeightSizable);
        view.addSubview(&on);
        if kind != Kind::Over {
            use NSTrackingAreaOptions as T;
            // SAFETY: the view gets what happens there, and outlives it.
            let area = unsafe {
                NSTrackingArea::initWithRect_options_owner_userInfo(NSTrackingArea::alloc(), NSRect::ZERO, T::MouseEnteredAndExited | T::MouseMoved | T::ActiveAlways | T::InVisibleRect, Some(&view), None)
            };
            view.addTrackingArea(&area);
            win.setDelegate(Some(ProtocolObject::from_ref(&*boss(mtm))));
            win.makeFirstResponder(Some(&view));
        }
        if kind == Kind::Panel {
            view.registerForDraggedTypes(&files::kinds());
        }
        Ok(Sheet { win, view, glass, paper, round: 0, text: false })
    }

    pub fn layer(&self) -> &CALayer {
        &self.paper
    }
    pub fn k(&self) -> f32 {
        self.win.backingScaleFactor() as f32
    }
    /// How large its inside is, in points.
    pub fn size(&self) -> (f64, f64) {
        let s = self.view.frame().size;
        (s.width, s.height)
    }
    pub fn at(&self) -> CGRect {
        from_appkit(self.win.frame())
    }
    pub fn go(&self, to: CGRect) {
        self.win.setFrame_display(to_appkit(to), true);
    }
    pub fn lay(&self, p: &Pixmap, solid: f32) {
        at_once(|| {
            put(&self.paper, p);
            self.paper.setOpacity(solid);
        });
    }
    pub fn show(&self, on: bool) {
        if on { self.win.orderFrontRegardless() } else { self.win.orderOut(None) }
    }
    /// It gets the keyboard. `app`: this program becomes the one in front.
    pub fn front(&self, app: bool) {
        if app && let Some(mtm) = MainThreadMarker::new() {
            #[allow(deprecated)] // what takes its place needs a newer system
            NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
        }
        if self.win.isMiniaturized() {
            self.win.deminiaturize(None);
        }
        self.win.makeKeyAndOrderFront(None);
        self.win.orderFrontRegardless();
        self.win.makeFirstResponder(Some(&self.view));
    }
    /// The keyboard goes back to the app in front.
    pub fn let_go(&self) {
        if self.win.isKeyWindow() {
            self.win.orderOut(None);
            self.win.orderFrontRegardless();
        }
    }
    pub fn through(&self, on: bool) {
        self.win.setIgnoresMouseEvents(on);
    }
    /// The user drags it from here on, until the button is up.
    pub fn drag(&self) {
        if let Some(e) = MainThreadMarker::new().and_then(|m| NSApplication::sharedApplication(m).currentEvent()) {
            self.win.performWindowDragWithEvent(&e);
        }
    }
    pub fn protect(&self, on: bool) {
        self.win.setSharingType(if on { NSWindowSharingType::None } else { NSWindowSharingType::ReadOnly });
    }
    pub fn beam(&mut self, on: bool) {
        if self.text != on {
            self.text = on;
            if on { NSCursor::IBeamCursor() } else { NSCursor::arrowCursor() }.set();
        }
    }
    /// Where the next letter comes, on the screen.
    pub fn caret(&self, r: CGRect) {
        let r = to_appkit(r);
        HERE.with(|h| h.caret.set(r));
    }
    /// The system blurs what is behind this part of it.
    pub fn glass(&mut self, r: Rect, radius: f32, strength: f32) {
        let Some(g) = &self.glass else { return };
        let round = radius.min(r.w / 2.0).min(r.h / 2.0).round().max(1.0) as u32;
        g.setFrame(NSRect::new(NSPoint::new(r.x.into(), r.y.into()), NSSize::new(r.w.max(1.0).into(), r.h.max(1.0).into())));
        g.setAlphaValue(strength.into());
        if round != self.round {
            self.round = round;
            g.setMaskImage(mask(round).as_deref());
        }
    }
}

/// Round corners, stretched in the middle to whatever size it has.
fn mask(radius: u32) -> Option<Retained<NSImage>> {
    const S: f32 = 2.0;
    let (side, r) = ((radius * 2 + 1) as f32, radius as f32);
    let mut p = Pixmap::new((side * S) as u32, (side * S) as u32)?;
    let mut paint = Paint { anti_alias: true, ..Paint::default() };
    paint.set_color(Color::BLACK);
    let mut b = PathBuilder::new();
    b.push_circle(r, r, r);
    b.push_circle(side - r, r, r);
    b.push_circle(r, side - r, r);
    b.push_circle(side - r, side - r, r);
    b.push_rect(tiny_skia::Rect::from_xywh(r, 0.0, side - 2.0 * r, side)?);
    b.push_rect(tiny_skia::Rect::from_xywh(0.0, r, side, side - 2.0 * r)?);
    p.fill_path(&b.finish()?, &paint, FillRule::Winding, Transform::from_scale(S, S), None);
    let i = image(&p, side as f64)?;
    let r = r as f64;
    i.setCapInsets(NSEdgeInsets { top: r, left: r, bottom: r, right: r });
    i.setResizingMode(NSImageResizingMode::Stretch);
    Some(i)
}

/// A picture of ours that is so many points wide.
pub fn image(p: &Pixmap, wide: f64) -> Option<Retained<NSImage>> {
    let i: Own = cf::picture(p)?;
    let size = NSSize::new(wide, wide * p.height() as f64 / p.width() as f64);
    // SAFETY: it is such a picture, and is held on to.
    Some(unsafe { msg_send![NSImage::alloc(), initWithCGImage: i.of().cast::<objc2_core_graphics::CGImage>(), size: size] })
}
