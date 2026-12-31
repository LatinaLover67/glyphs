//! Pictures of the screen from a Wayland desktop: from the desktop itself, one at a time, as Sway and its relatives give
//! them, or through the consent of the user, whenever something changes.
//!
//! What lies behind our own panel is not known here. It is painted over.
use super::{
    pipewire::Stream,
    see::hidden,
    socket,
    wl::{A, Scale, Screen, Wl, clock, holds},
    x::X,
};
use crate::{
    app::desktop::Display,
    mind::{calls::Point, ui::Rect},
    still::{Box2, COLS, ROWS},
    watch::{Seen, Source},
};
use serde::Deserialize;
use serde_json::Value;
use std::{
    fs::File,
    os::{
        fd::{AsRawFd, OwnedFd},
        unix::net::UnixStream,
    },
    path::PathBuf,
    sync::Mutex,
    time::Duration,
};

const PATIENCE: f64 = 4000.0;
const FRESH: f64 = 250.0;
/// So long it takes until every desktop shows that Glyphs has made itself invisible: it goes through Xwayland first.
const LIFTED: f64 = 120.0;
const COPIES: &str = "zwlr_screencopy_manager_v1";
const NONE: &str = "The desktop did not hand out a picture of the screen.";

#[derive(Clone, Deserialize)]
struct Shared {
    node: u32,
    #[serde(rename = "box")]
    at: Rect,
}
/// Where the pictures come from, as the part with the mouse says it.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Given {
    pipe: Option<PathBuf>,
    streams: Vec<Shared>,
}
static GIVEN: Mutex<Option<Given>> = Mutex::new(None);
pub fn given(v: Option<&Value>) {
    *GIVEN.lock().unwrap() = v.and_then(|v| serde_json::from_value(v.clone()).ok());
}

/// A picture that lies in memory: blue, green, red and a fourth byte.
#[derive(Clone, Copy)]
struct Frame<'a> {
    data: &'a [u8],
    stride: usize,
    /// The last line comes first.
    upside: bool,
}
impl Frame<'_> {
    fn size(&self) -> (usize, usize) {
        (self.stride / 4, self.data.len() / self.stride.max(1))
    }
    fn row(&self, y: usize) -> &[u8] {
        let y = if self.upside { self.size().1 - 1 - y } else { y };
        &self.data[y * self.stride..][..self.stride]
    }
}

// ---- From the desktop itself ------------------------------------------------------------------------------------------------------

/// Memory that the desktop writes into.
struct Memory {
    file: File,
    at: *mut libc::c_void,
    len: usize,
}
impl Memory {
    fn new(len: usize) -> std::io::Result<Memory> {
        let file = socket::memory(len)?;
        // SAFETY: the file is new and ours, and as large as what is mapped.
        let at = unsafe { libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ, libc::MAP_SHARED, file.as_raw_fd(), 0) };
        if at == libc::MAP_FAILED { Err(std::io::Error::last_os_error()) } else { Ok(Memory { file, at, len }) }
    }
}
impl Drop for Memory {
    fn drop(&mut self) {
        // SAFETY: it was mapped with that length, and nobody has it anymore.
        unsafe { libc::munmap(self.at, self.len) };
    }
}

struct Copies {
    wl: Wl,
    output: u32,
    manager: u32,
    shm: u32,
    /// The kind of picture, its size, and what it is written into.
    room: Option<([u32; 4], u32, Memory)>,
    upside: bool,
}
impl Copies {
    fn take(&mut self) -> Result<(), String> {
        let frame = self.wl.ask(self.manager, "capture_output", &[A::New("zwlr_screencopy_frame_v1"), A::I(0), A::U(self.output)]);
        let (mut want, mut sent, end) = (None::<[u32; 4]>, false, clock() + PATIENCE);
        let old = self.wl.version(COPIES) < 3;
        let mut done = None;
        while done.is_none() && self.wl.gone.is_empty() && clock() < end {
            self.wl.pump(50);
            for e in self.wl.take() {
                if e.id != frame {
                    continue;
                }
                let n = |i: usize| e.n(i) as u32;
                match e.what {
                    // The first two kinds are what everything here expects.
                    "buffer" if want.is_none() || n(0) < 2 => want = Some([n(0), n(1), n(2), n(3)]),
                    "flags" => self.upside = n(0) & 1 != 0,
                    "ready" => done = Some(true),
                    "failed" => done = Some(false),
                    _ => {}
                }
                if !sent && (e.what == "buffer_done" || old && e.what == "buffer") {
                    match want.filter(|w| w[0] < 2).and_then(|w| self.make(w)) {
                        Some(buffer) => _ = self.wl.ask(frame, "copy", &[A::U(buffer)]),
                        None => done = Some(false),
                    }
                    sent = true;
                }
            }
        }
        self.wl.ask(frame, "destroy", &[]);
        if done == Some(true) { Ok(()) } else { Err(NONE.into()) }
    }
    fn make(&mut self, w: [u32; 4]) -> Option<u32> {
        if let Some((_, buffer, _)) = self.room.as_ref().filter(|r| r.0 == w) {
            return Some(*buffer);
        }
        if let Some((_, buffer, _)) = self.room.take() {
            self.wl.ask(buffer, "destroy", &[]);
        }
        let [kind, width, height, stride] = w;
        let m = Memory::new(stride as usize * height as usize).ok()?;
        let pool = self.wl.ask(self.shm, "create_pool", &[A::New("wl_shm_pool"), A::H(m.file.as_raw_fd()), A::I(m.len as i32)]);
        let buffer = self.wl.ask(pool, "create_buffer", &[A::New("wl_buffer"), A::I(0), A::I(width as i32), A::I(height as i32), A::I(stride as i32), A::U(kind)]);
        self.wl.ask(pool, "destroy", &[]);
        self.room = Some((w, buffer, m));
        Some(buffer)
    }
}

// ---- Through the consent of the user ------------------------------------------------------------------------------------------------

struct Consent {
    stream: Stream,
    node: u32,
    /// On it goes back where the pointer is.
    line: UnixStream,
    told: String,
    /// When the last picture came.
    at: f64,
}
impl Consent {
    fn open(pipe: &PathBuf, node: u32) -> Result<Consent, String> {
        let line = UnixStream::connect(pipe).map_err(|_| "The line to the picture of the screen is gone.")?;
        let _ = line.set_read_timeout(Some(Duration::from_millis(PATIENCE as u64)));
        let mut files: Vec<OwnedFd> = Vec::new();
        let _ = socket::receive(&line, &mut [0; 64], &mut files);
        let file = files.pop().ok_or("The system did not hand out a picture of the screen.")?;
        let _ = line.set_nonblocking(true);
        let mut c = Consent { stream: Stream::open(file, node)?, node, line, told: String::new(), at: 0.0 };
        let end = clock() + PATIENCE;
        while c.stream.frame().is_none() {
            if clock() > end {
                return Err("No picture of the screen has come.".into());
            }
            c.pump()?;
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(c)
    }
    fn pump(&mut self) -> Result<bool, String> {
        let fresh = self.stream.pump()?;
        if fresh {
            self.at = clock();
        }
        if let Some((x, y)) = self.stream.cursor {
            let now = format!("{} {x:.6} {y:.6}\n", self.node);
            if now != self.told {
                let _ = std::io::Write::write_all(&mut &self.line, now.as_bytes());
                self.told = now;
            }
        }
        Ok(fresh)
    }
}

// ---- One screen ---------------------------------------------------------------------------------------------------------------------

enum Way {
    Copies(Copies),
    Consent(Consent),
}
struct Desktop {
    way: Way,
    x: Option<X>,
    /// In the numbers of X11, as our own windows are.
    area: Box2,
    covers: Vec<Box2>,
    kept: Option<Vec<u8>>,
    /// An app fills the screen, and our own windows are below it.
    under: bool,
    /// The last picture did not come.
    lost: bool,
}

/// Everything black in there that lies in one of these.
fn black(data: &mut [u8], at: Box2, covers: &[Box2]) {
    for c in covers {
        let Some(b) = super::see::overlap(at, *c) else { continue };
        for y in b.y - at.y..b.y - at.y + b.h {
            let from = (y as usize * at.w as usize + (b.x - at.x) as usize) * 4;
            data[from..from + b.w as usize * 4].fill(0);
        }
    }
}

impl Desktop {
    fn frame(&self) -> Result<Frame<'_>, String> {
        // SAFETY: the desktop has said that it is done with it, and nothing new is asked for while this is borrowed.
        match &self.way {
            Way::Copies(c) => {
                let (w, _, m) = c.room.as_ref().ok_or(NONE)?;
                Ok(Frame { data: unsafe { std::slice::from_raw_parts(m.at.cast(), m.len) }, stride: w[3] as usize, upside: c.upside })
            }
            Way::Consent(c) => {
                let f = c.stream.frame().ok_or(NONE)?;
                Ok(Frame { data: unsafe { std::slice::from_raw_parts(f.at, f.size / f.stride * f.stride) }, stride: f.stride, upside: false })
            }
        }
    }

    /// Where our own windows are in the picture.
    fn ours(&self) -> Vec<Box2> {
        let (Some(x), Ok(f), false) = (&self.x, self.frame(), self.under) else { return Vec::new() };
        let (w, h) = f.size();
        let (kx, ky) = (w as f64 / self.area.w.max(1) as f64, h as f64 / self.area.h.max(1) as f64);
        let mut out = Vec::new();
        for (win, boxes) in hidden(x) {
            let Some(p) = x.place(win).filter(|_| !boxes.is_empty() && x.viewable(win)) else { continue };
            out.extend(boxes.iter().map(|b| {
                let (l, t) = ((p.x + b[0] - self.area.x) as f64 * kx, (p.y + b[1] - self.area.y) as f64 * ky);
                let (r, b) = (l + b[2] as f64 * kx, t + b[3] as f64 * ky);
                Box2 { x: l.floor() as i32, y: t.floor() as i32, w: r.ceil() as i32 - l.floor() as i32, h: b.ceil() as i32 - t.floor() as i32 }
            }));
        }
        out
    }

    fn copy(&mut self) {
        let Way::Copies(c) = &mut self.way else { return };
        self.lost = c.take().is_err();
        if self.lost && !c.wl.gone.is_empty() {
            over(&c.wl.gone);
        }
    }

    fn cut(&self, part: Box2) -> Result<Vec<u8>, String> {
        if self.lost {
            return Err(NONE.into());
        }
        let f = self.frame()?;
        let mut out = Vec::with_capacity(part.w as usize * part.h as usize * 4);
        for y in part.y..part.y + part.h {
            out.extend_from_slice(&f.row(y as usize)[part.x as usize * 4..][..part.w as usize * 4]);
        }
        black(&mut out, part, &self.covers);
        Ok(out)
    }
}

impl Source for Desktop {
    fn look(&mut self) -> Seen<bool> {
        let covers = self.ours();
        // Where Glyphs was a moment ago, an older picture would still show it.
        let bared = !self.covers.is_empty() && covers.is_empty();
        if self.covers.len() != covers.len() && super::bus::tracing() {
            eprintln!("wayland: covers {} instead of {}", covers.len(), self.covers.len());
        }
        let before = std::mem::replace(&mut self.covers, covers);
        // The middle of it, away from its border, which moves.
        let heart = before.iter().max_by_key(|b| b.w * b.h).filter(|_| bared).map(|b| Box2 { x: b.x + b.w / 4, y: b.y + b.h / 4, w: b.w / 2, h: b.h / 2 });
        let since = clock() + LIFTED;
        if let Way::Copies(_) = self.way {
            let was = heart.and_then(|b| self.read(b, false).ok());
            if bared {
                std::thread::sleep(Duration::from_millis(LIFTED as u64));
            }
            self.copy();
            // A slow desktop still shows it.
            while let (Some(b), Some(w)) = (heart, &was) && clock() < since + 2.0 * FRESH && self.read(b, false).is_ok_and(|now| now == *w) {
                std::thread::sleep(Duration::from_millis(30));
                self.copy();
            }
            if bared && super::bus::tracing() {
                let is = |v: &Vec<u8>| v.iter().map(|b| *b as u64).sum::<u64>() / v.len().max(1) as u64;
                let now = heart.and_then(|b| self.read(b, false).ok());
                eprintln!("wayland: behind the panel after {:.0} ms, {:?} was {:?}", clock() - since + LIFTED, now.as_ref().map(is), was.as_ref().map(is));
            }
            return Ok(!self.lost);
        }
        match &mut self.way {
            Way::Copies(_) => Ok(false),
            Way::Consent(c) => {
                let mut fresh = c.pump().unwrap_or_else(|e| over(&e));
                while bared && c.at < since && clock() < since + FRESH {
                    std::thread::sleep(Duration::from_millis(5));
                    fresh |= c.pump().unwrap_or_else(|e| over(&e));
                }
                Ok(fresh || bared)
            }
        }
    }
    fn size(&self) -> (i32, i32) {
        self.frame().map(|f| f.size()).map_or((0, 0), |s| (s.0 as i32, s.1 as i32))
    }
    fn glance(&mut self) -> Seen<(Vec<u8>, usize, usize)> {
        let f = self.frame()?;
        let (w, h) = f.size();
        let (sw, sh) = (w.min(COLS * 4), h.min(ROWS * 4));
        let mut out = Vec::with_capacity(sw * sh * 4);
        for y in 0..sh {
            let row = f.row(y * h / sh);
            for x in 0..sw {
                out.extend_from_slice(&row[x * w / sw * 4..][..4]);
            }
        }
        let small = |v: i32, to: usize, of: usize| (v as i64 * to as i64 / of.max(1) as i64) as i32;
        let covers: Vec<Box2> = self.covers.iter().map(|b| Box2 { x: small(b.x, sw, w), y: small(b.y, sh, h), w: small(b.w, sw, w) + 2, h: small(b.h, sh, h) + 2 }).collect();
        black(&mut out, Box2 { x: 0, y: 0, w: sw as i32, h: sh as i32 }, &covers);
        Ok((out, sw, sh))
    }
    fn read(&mut self, part: Box2, kept: bool) -> Seen<Vec<u8>> {
        let (w, h) = self.size();
        let part = part.within(w, h);
        if let (true, Some(k)) = (kept, &self.kept) {
            let mut out = Vec::with_capacity(part.w as usize * part.h as usize * 4);
            for y in part.y..part.y + part.h {
                out.extend_from_slice(k.get((y as usize * w as usize + part.x as usize) * 4..).and_then(|r| r.get(..part.w as usize * 4)).ok_or(NONE)?);
            }
            // What is behind the panel by now has not changed only because it can no longer be seen.
            black(&mut out, part, &self.covers);
            return Ok(out);
        }
        Ok(self.cut(part)?)
    }
    fn keep(&mut self) -> Seen<()> {
        let (w, h) = self.size();
        self.kept = Some(self.cut(Box2 { x: 0, y: 0, w, h })?);
        Ok(())
    }
    /// It never gives something empty.
    fn sure(&self) -> bool {
        true
    }
    /// The one also tells where the pointer is, and the other has to be asked for every picture.
    fn every(&self) -> u64 {
        if matches!(self.way, Way::Consent(_)) { 12 } else { 150 }
    }
    fn under(&mut self, on: bool) {
        if on {
            self.covers.clear();
        }
        self.under = on;
    }
}

/// The desktop or the user has ended it. This process with it: the next look then begins from the start.
fn over(why: &str) -> ! {
    eprintln!("see: {why}");
    std::process::exit(1)
}

pub fn open(area: Box2) -> Seen<Box<dyn Source>> {
    let x = X::open();
    let mut wl = Wl::open().ok_or("The desktop does not answer.")?;
    let screens = wl.screens();
    let k = Scale::of(&screens, x.as_ref().and_then(|x| x.place(x.root)).map(|p| p.w.into()));
    // The screen that lies in the middle of the area.
    let middle = k.inside(Point { x: area.x as f64 + area.w as f64 / 2.0, y: area.y as f64 + area.h as f64 / 2.0 });
    let given = GIVEN.lock().unwrap().clone().unwrap_or_default();
    let way = if let Some(pipe) = &given.pipe {
        let s = given.streams.iter().find(|s| holds(s.at, middle));
        let s = s.ok_or("This screen was not shared with Glyphs. Allow it again in Settings, under Permissions, and choose all screens.")?;
        Way::Consent(Consent::open(pipe, s.node)?)
    } else {
        let s: &Screen = screens.iter().find(|s| holds(s.at, middle)).or(screens.first()).ok_or("There is no screen.")?;
        let (Some(manager), Some(shm)) = (wl.bind(COPIES, 3), wl.bind("wl_shm", 1)) else { return Err("This desktop does not hand out pictures of the screen.".into()) };
        let mut c = Copies { wl, output: s.output, manager, shm, room: None, upside: false };
        c.take()?;
        Way::Copies(c)
    };
    Ok(Box::new(Desktop { way, x, area, covers: Vec::new(), kept: None, under: false, lost: false }))
}

/// The screens, where there is no X server that could tell.
pub fn screens() -> Vec<Display> {
    let all = Wl::open().map(|w| w.screens()).unwrap_or_default();
    all.into_iter().enumerate().map(|(i, s)| Display { id: if s.name.is_empty() { i.to_string() } else { s.name }, primary: i == 0, pixels: s.at, scale: 1.0 }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_that_stands_on_its_head_is_turned() {
        let data: Vec<u8> = (0..24).collect();
        let f = Frame { data: &data, stride: 8, upside: true };
        assert_eq!((f.size(), f.row(0)[0], f.row(2)[0]), ((2, 3), 16, 0));
    }

    #[test]
    fn our_own_windows_are_painted_over() {
        let mut d = vec![9; 4 * 4 * 4];
        black(&mut d, Box2 { x: 10, y: 10, w: 4, h: 4 }, &[Box2 { x: 12, y: 0, w: 50, h: 11 }]);
        assert_eq!((d[..8].iter().sum::<u8>(), d[8..16].iter().sum::<u8>(), d[16], d.iter().filter(|b| **b == 0).count()), (72, 0, 9, 8));
    }
}
