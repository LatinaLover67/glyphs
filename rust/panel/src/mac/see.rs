//! What a screen of a Mac shows, from ScreenCaptureKit. Everything of Glyphs is left out before the picture is made.
use super::cf::{self, Own, Ref};
use crate::{
    still::Box2,
    watch::{Seen, Source, Way},
};
use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::{
    AnyThread, DefinedClass, define_class, msg_send,
    rc::Retained,
    runtime::{NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_core_media::{CMSampleBuffer, CMTime};
use objc2_foundation::{NSArray, NSError};
use objc2_screen_capture_kit::{SCContentFilter, SCDisplay, SCRunningApplication, SCShareableContent, SCStream, SCStreamConfiguration, SCStreamDelegate, SCStreamOutput, SCStreamOutputType};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::c_void,
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};

pub const WAYS: &[Way] = &[("with ScreenCaptureKit", |a| Ok(Box::new(Shown::open(a)?)))];
const PATIENCE: Duration = Duration::from_secs(8);

#[link(name = "CoreVideo", kind = "framework")]
unsafe extern "C" {
    fn CVPixelBufferLockBaseAddress(p: Ref, how: u64) -> i32;
    fn CVPixelBufferUnlockBaseAddress(p: Ref, how: u64) -> i32;
    fn CVPixelBufferGetBaseAddress(p: Ref) -> *const c_void;
    fn CVPixelBufferGetBytesPerRow(p: Ref) -> usize;
    fn CVPixelBufferGetWidth(p: Ref) -> usize;
    fn CVPixelBufferGetHeight(p: Ref) -> usize;
}

/// One picture of the screen, in memory that the system shares with us.
struct Picture(Own);
// SAFETY: nobody writes into it anymore, and counting who holds it is safe from everywhere.
unsafe impl Send for Picture {}
// SAFETY: as above.
unsafe impl Sync for Picture {}

impl Picture {
    fn size(&self) -> (usize, usize) {
        // SAFETY: plain questions.
        unsafe { (CVPixelBufferGetWidth(self.0.of()), CVPixelBufferGetHeight(self.0.of())) }
    }
    /// Rows of it, each `every` points apart, and of each the same.
    fn cut(&self, part: Box2, every: usize) -> Vec<u8> {
        let p = self.0.of();
        let (x, y, w, h) = (part.x as usize, part.y as usize, part.w as usize, part.h as usize);
        let mut out = Vec::with_capacity(w.div_ceil(every) * h.div_ceil(every) * 4);
        // SAFETY: it stays where it is between the two, 1 means that it is only read, and `part` lies within it.
        unsafe {
            if CVPixelBufferLockBaseAddress(p, 1) != 0 {
                return vec![0; w.div_ceil(every) * h.div_ceil(every) * 4];
            }
            let (from, row) = (CVPixelBufferGetBaseAddress(p).cast::<u8>(), CVPixelBufferGetBytesPerRow(p));
            for line in (y..y + h).step_by(every) {
                let line = std::slice::from_raw_parts(from.add(line * row + x * 4), w * 4);
                if every == 1 {
                    out.extend_from_slice(line);
                } else {
                    out.extend(line.as_chunks::<4>().0.iter().step_by(every).flatten());
                }
            }
            CVPixelBufferUnlockBaseAddress(p, 1);
        }
        out
    }
}

#[derive(Default)]
struct Come {
    last: Option<Arc<Picture>>,
    /// Nobody has looked at it yet.
    new: bool,
    /// Since when nothing comes anymore, and why.
    over: Option<(Instant, String)>,
}
type Shared = Arc<Mutex<Come>>;

define_class!(
    // SAFETY: nothing special is asked of those who inherit from it.
    #[unsafe(super(NSObject))]
    #[ivars = Shared]
    struct Taker;

    unsafe impl NSObjectProtocol for Taker {}

    // SAFETY: it looks the way the system describes it.
    unsafe impl SCStreamOutput for Taker {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn given(&self, _: &SCStream, b: &CMSampleBuffer, _: SCStreamOutputType) {
            // SAFETY: a plain question. Without a picture, nothing has changed.
            let Some(p) = (unsafe { b.image_buffer() }) else { return };
            let p: *const _ = &*p;
            if let Some(p) = Own::shared(p.cast()) {
                let mut c = self.ivars().lock().unwrap();
                (c.last, c.new) = (Some(Arc::new(Picture(p))), true);
            }
        }
    }

    // SAFETY: as above.
    unsafe impl SCStreamDelegate for Taker {
        #[unsafe(method(stream:didStopWithError:))]
        fn stopped(&self, _: &SCStream, why: &NSError) {
            self.ivars().lock().unwrap().over = Some((Instant::now(), why.localizedDescription().to_string()));
        }
    }
);

struct Any<T>(T);
// SAFETY: what the system hands over there is meant to be used on another thread, and only one has it.
unsafe impl<T> Send for Any<T> {}

fn wrong(e: *mut NSError) -> Option<String> {
    // SAFETY: there is one, or nothing.
    unsafe { e.as_ref() }.map(|e| e.localizedDescription().to_string())
}

/// What there is to be seen: screens, and the programs on them.
fn content() -> Seen<Retained<SCShareableContent>> {
    let (to, from) = mpsc::channel();
    let then = RcBlock::new(move |c: *mut SCShareableContent, e: *mut NSError| {
        // SAFETY: it is there or not, and from here on held.
        let c = unsafe { Retained::retain(c) }.map(Any);
        let _ = to.send(c.ok_or_else(|| wrong(e).unwrap_or_default()));
    });
    // SAFETY: the system keeps the block for as long as it needs it.
    unsafe { SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(false, false, &then) };
    Ok(from.recv_timeout(PATIENCE).map_err(|_| "macOS did not say what is on the screen.")??.0)
}

/// Which programs with a window are Glyphs.
fn ours() -> BTreeSet<i32> {
    let all: BTreeSet<i32> = cf::windows().into_iter().map(|w| w.pid).collect();
    all.into_iter().filter(|p| cf::is_ours(*p)).collect()
}

fn filter(all: &SCShareableContent, screen: &SCDisplay) -> (Retained<SCContentFilter>, BTreeSet<i32>) {
    // SAFETY: all of it comes from the same answer.
    unsafe {
        let some: Vec<Retained<SCRunningApplication>> = all.applications().iter().filter(|a| cf::is_ours(a.processID())).collect();
        let pids = some.iter().map(|a| a.processID()).collect();
        (SCContentFilter::initWithDisplay_excludingApplications_exceptingWindows(SCContentFilter::alloc(), screen, &NSArray::from_retained_slice(&some), &NSArray::new()), pids)
    }
}

pub struct Shown {
    stream: Retained<SCStream>,
    _taker: Retained<Taker>,
    come: Shared,
    now: Option<Arc<Picture>>,
    kept: Option<Arc<Picture>>,
    id: u32,
    area: Box2,
    size: (i32, i32),
    /// Those that are left out, and when that was looked after.
    out: BTreeSet<i32>,
    looked: Instant,
    /// Those macOS does not name yet, and how often it was asked about them.
    unnamed: BTreeMap<i32, u32>,
}

impl Shown {
    fn open(area: Box2) -> Seen<Shown> {
        let all = cf::displays();
        let of = all.iter().find(|d| (d.at.x.round() as i32, d.at.y.round() as i32) == (area.x, area.y)).or(all.first()).ok_or("There is no screen.")?;
        let size = ((of.at.width * of.k as f64).round() as i32, (of.at.height * of.k as f64).round() as i32);
        let content = content()?;
        let come = Shared::default();
        // SAFETY: all of it as the system describes it.
        unsafe {
            let screen = content.displays().iter().find(|d| d.displayID() == of.id).ok_or("macOS does not show this screen.")?;
            let (filter, out) = filter(&content, &screen);
            let how = SCStreamConfiguration::new();
            how.setWidth(size.0 as usize);
            how.setHeight(size.1 as usize);
            how.setMinimumFrameInterval(CMTime::new(1, 30));
            how.setPixelFormat(u32::from_be_bytes(*b"BGRA"));
            how.setShowsCursor(false);
            // One is looked at, one is kept, and the system needs some to paint on.
            how.setQueueDepth(5);
            let taker: Retained<Taker> = msg_send![super(Taker::alloc().set_ivars(come.clone())), init];
            let stream = SCStream::initWithFilter_configuration_delegate(SCStream::alloc(), &filter, &how, Some(ProtocolObject::from_ref(&*taker)));
            let queue = DispatchQueue::new("app.glyphs.see", None);
            stream.addStreamOutput_type_sampleHandlerQueue_error(ProtocolObject::from_ref(&*taker), SCStreamOutputType::Screen, Some(&queue)).map_err(|e| e.localizedDescription().to_string())?;
            let (to, from) = mpsc::channel();
            let then = RcBlock::new(move |e: *mut NSError| _ = to.send(wrong(e)));
            stream.startCaptureWithCompletionHandler(Some(&then));
            if let Some(e) = from.recv_timeout(PATIENCE).map_err(|_| "macOS did not begin to show the screen.")? {
                return Err(e.into());
            }
            let me = Shown { stream, _taker: taker, come, now: None, kept: None, id: of.id, area, size, out, looked: Instant::now(), unnamed: BTreeMap::new() };
            let end = Instant::now() + PATIENCE;
            while me.come.lock().unwrap().last.is_none() {
                if Instant::now() > end {
                    return Err("macOS gave no picture.".into());
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Ok(me)
        }
    }

    /// A part of Glyphs that has opened since then is left out as well.
    fn leave_out(&mut self) {
        if self.looked.elapsed() < Duration::from_millis(300) {
            return;
        }
        self.looked = Instant::now();
        // Some have nothing that could be left out, so it stops asking about them.
        let open: BTreeSet<i32> = ours().into_iter().filter(|p| !self.out.contains(p) && self.unnamed.get(p).is_none_or(|n| *n < 20)).collect();
        if open.is_empty() {
            return;
        }
        let Ok(content) = content() else { return };
        // SAFETY: as above. It takes effect with one of the next pictures.
        unsafe {
            let Some(screen) = content.displays().iter().find(|d| d.displayID() == self.id) else { return };
            let (filter, out) = filter(&content, &screen);
            for p in open.difference(&out) {
                *self.unnamed.entry(*p).or_default() += 1;
            }
            if open.is_disjoint(&out) {
                return;
            }
            let (to, from) = mpsc::channel();
            let then = RcBlock::new(move |_: *mut NSError| _ = to.send(()));
            self.stream.updateContentFilter_completionHandler(&filter, Some(&then));
            let _ = from.recv_timeout(Duration::from_secs(1));
            self.out = out;
        }
        // The one that is there still shows them.
        self.come.lock().unwrap().new = false;
        let end = Instant::now() + Duration::from_millis(300);
        while !self.come.lock().unwrap().new && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
        // macOS 15 gives a new picture only when something moves. One that begins anew always has one.
        if !self.come.lock().unwrap().new
            && let Ok(mut next) = Shown::open(self.area)
        {
            (next.kept, next.unnamed) = (self.kept.take(), std::mem::take(&mut self.unnamed));
            *self = next;
        }
    }
}

impl Source for Shown {
    fn look(&mut self) -> Seen<bool> {
        self.leave_out();
        let mut c = self.come.lock().unwrap();
        if !std::mem::take(&mut c.new) {
            return Ok(false);
        }
        self.now.clone_from(&c.last);
        drop(c);
        if let Some((w, h)) = self.now.as_ref().map(|p| p.size()) {
            self.size = (w as i32, h as i32);
        }
        Ok(true)
    }
    fn size(&self) -> (i32, i32) {
        self.size
    }
    fn glance(&mut self) -> Seen<(Vec<u8>, usize, usize)> {
        let p = self.now.as_ref().ok_or("There is no picture yet.")?;
        let (w, h) = p.size();
        let every = (w / 960).max(1);
        Ok((p.cut(Box2 { x: 0, y: 0, w: w as i32, h: h as i32 }, every), w.div_ceil(every), h.div_ceil(every)))
    }
    fn read(&mut self, part: Box2, kept: bool) -> Seen<Vec<u8>> {
        let p = if kept { &self.kept } else { &self.now };
        Ok(p.as_ref().ok_or("There is no picture yet.")?.cut(part, 1))
    }
    fn keep(&mut self) -> Seen<()> {
        self.kept.clone_from(&self.now);
        Ok(())
    }
    fn blind(&self) -> Option<Instant> {
        self.come.lock().unwrap().over.as_ref().map(|o| o.0)
    }
    fn sure(&self) -> bool {
        true
    }
    /// Comes before every picture for Claude, which must not show a part that has only just opened.
    fn under(&mut self, _: bool) {
        self.looked -= Duration::from_secs(1);
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        // SAFETY: it was started by us.
        unsafe { self.stream.stopCaptureWithCompletionHandler(None) };
    }
}
