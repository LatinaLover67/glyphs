//! Pictures from PipeWire, which is how a Wayland desktop hands out its screen. The library is the one of the system.
//! Nobody is called back here: whoever wants a picture looks whether a new one has come.
use libloading::Library;
use std::{
    ffi::{CStr, c_char, c_int, c_void},
    os::fd::{IntoRawFd, OwnedFd},
    ptr::{null, null_mut},
};

type P = *mut c_void;

// ---- The notation that PipeWire uses for what somebody wants ------------------------------------------------------------------

fn words(all: &[u32]) -> Vec<u8> {
    all.iter().flat_map(|w| w.to_ne_bytes()).collect()
}
fn pod(kind: u32, body: &[u8]) -> Vec<u8> {
    let mut b = words(&[body.len() as u32, kind]);
    b.extend_from_slice(body);
    b.resize(b.len().next_multiple_of(8), 0);
    b
}
const ID: u32 = 3;
const INT: u32 = 4;
const RECTANGLE: u32 = 10;
const FRACTION: u32 = 11;
const RANGE: u32 = 1;
const LIST: u32 = 3;
const FLAGS: u32 = 4;

fn id(n: u32) -> Vec<u8> {
    pod(ID, &words(&[n]))
}
/// Several to choose from, the first one being the favourite.
fn choice(kind: u32, of: u32, size: u32, values: &[u32]) -> Vec<u8> {
    pod(19, &[words(&[kind, 0, size, of]), words(values)].concat())
}
fn object(kind: u32, name: u32, all: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut b = words(&[kind, name]);
    for (key, value) in all {
        b.extend(words(&[*key, 0]));
        b.extend(value);
    }
    pod(15, &b)
}

const BGRX: u32 = 8;
const BGRA: u32 = 12;
const CURSOR: u32 = 5;
const CURSOR_BYTES: u32 = 28;

/// Which pictures: raw ones, in the order of colours that everything here uses, in ordinary memory.
fn wishes() -> [Vec<u8>; 3] {
    let room = |side: u32| CURSOR_BYTES + 20 + side * side * 4;
    [
        object(
            0x40003,
            3,
            &[
                (1, id(2)), // video
                (2, id(1)), // raw
                (0x20001, choice(LIST, ID, 4, &[BGRX, BGRX, BGRA])),
                (0x20003, choice(RANGE, RECTANGLE, 8, &[1920, 1080, 1, 1, 16384, 16384])),
                (0x20004, choice(RANGE, FRACTION, 8, &[0, 1, 0, 1, 1000, 1])),
                (0x20005, choice(RANGE, FRACTION, 8, &[30, 1, 0, 1, 1000, 1])),
            ],
        ),
        object(0x40004, 5, &[(1, choice(RANGE, INT, 4, &[4, 2, 8])), (6, choice(FLAGS, INT, 4, &[(1 << 1) | (1 << 2)]))]),
        // And where the pointer is. The picture of it is not needed, but some desktops insist on the room for it.
        object(0x40005, 6, &[(1, id(CURSOR)), (2, choice(RANGE, INT, 4, &[room(64), CURSOR_BYTES, room(256)]))]),
    ]
}

// ---- What it hands over -----------------------------------------------------------------------------------------------------------

#[repr(C)]
struct Buffer {
    buffer: *const Spa,
}
#[repr(C)]
struct Spa {
    metas: u32,
    datas: u32,
    meta: *const Meta,
    data: *const Data,
}
#[repr(C)]
struct Meta {
    kind: u32,
    size: u32,
    data: *const i32,
}
#[repr(C)]
struct Data {
    kind: u32,
    flags: u32,
    fd: i64,
    offset: u32,
    max: u32,
    data: *const u8,
    chunk: *const Chunk,
}
#[repr(C)]
struct Chunk {
    offset: u32,
    size: u32,
    stride: i32,
    flags: i32,
}

/// The loop is worked off by hand. What does that stands in a table of functions.
#[repr(C)]
struct Loop {
    system: P,
    inner: P,
    control: *const Control,
}
#[repr(C)]
struct Control {
    kind: *const c_char,
    version: u32,
    table: *const Table,
    me: P,
}
#[repr(C)]
struct Table {
    version: u32,
    get_fd: P,
    add_hook: P,
    enter: unsafe extern "C" fn(P),
    leave: unsafe extern "C" fn(P),
    iterate: unsafe extern "C" fn(P, c_int) -> c_int,
}

struct Lib {
    loop_new: unsafe extern "C" fn(*const c_void) -> P,
    loop_of: unsafe extern "C" fn(P) -> *const Loop,
    loop_free: unsafe extern "C" fn(P),
    context_new: unsafe extern "C" fn(*const Loop, P, usize) -> P,
    context_free: unsafe extern "C" fn(P),
    connect: unsafe extern "C" fn(P, c_int, P, usize) -> P,
    disconnect: unsafe extern "C" fn(P) -> c_int,
    properties: unsafe extern "C" fn(*const c_char) -> P,
    stream_new: unsafe extern "C" fn(P, *const c_char, P) -> P,
    stream_connect: unsafe extern "C" fn(P, c_int, u32, c_int, *const *const u8, u32) -> c_int,
    state: unsafe extern "C" fn(P, *mut *const c_char) -> c_int,
    stream_free: unsafe extern "C" fn(P),
    take: unsafe extern "C" fn(P) -> *mut Buffer,
    give: unsafe extern "C" fn(P, *mut Buffer) -> c_int,
    /// Keeps the functions where they are.
    _of: Library,
}

impl Lib {
    fn load() -> Result<Lib, libloading::Error> {
        // SAFETY: the functions are described as the library has them.
        unsafe {
            let l = Library::new("libpipewire-0.3.so.0")?;
            l.get::<unsafe extern "C" fn(P, P)>(b"pw_init")?(null_mut(), null_mut());
            Ok(Lib {
                loop_new: *l.get(b"pw_main_loop_new")?,
                loop_of: *l.get(b"pw_main_loop_get_loop")?,
                loop_free: *l.get(b"pw_main_loop_destroy")?,
                context_new: *l.get(b"pw_context_new")?,
                context_free: *l.get(b"pw_context_destroy")?,
                connect: *l.get(b"pw_context_connect_fd")?,
                disconnect: *l.get(b"pw_core_disconnect")?,
                properties: *l.get(b"pw_properties_new_string")?,
                stream_new: *l.get(b"pw_stream_new")?,
                stream_connect: *l.get(b"pw_stream_connect")?,
                state: *l.get(b"pw_stream_get_state")?,
                stream_free: *l.get(b"pw_stream_destroy")?,
                take: *l.get(b"pw_stream_dequeue_buffer")?,
                give: *l.get(b"pw_stream_queue_buffer")?,
                _of: l,
            })
        }
    }
}

/// A picture, as it lies in the memory of the desktop.
#[derive(Clone, Copy)]
pub struct Frame {
    pub at: *const u8,
    pub size: usize,
    pub stride: usize,
}

/// One picture after the other of one screen.
pub struct Stream {
    pw: Lib,
    main: P,
    control: *const Control,
    context: P,
    core: P,
    stream: P,
    /// The newest one with a picture in it. It goes back when there is a newer one.
    held: Option<(*mut Buffer, Frame)>,
    /// In parts of the picture, 0 to 1.
    pub cursor: Option<(f64, f64)>,
    spot: Option<(i32, i32)>,
}

const BAD: &str = "The picture of the screen did not open.";

impl Stream {
    /// Over a line that the desktop opened for us.
    pub fn open(line: OwnedFd, node: u32) -> Result<Stream, String> {
        let pw = Lib::load().map_err(|e| e.to_string())?;
        // SAFETY: everything is made in the order that PipeWire wants, and each one is looked at before it is used. The
        // loop is entered by the thread that uses it, and stays on it.
        unsafe {
            let main = (pw.loop_new)(null());
            let inner = if main.is_null() { null() } else { (pw.loop_of)(main) };
            if inner.is_null() {
                return Err(BAD.into());
            }
            let control = (*inner).control;
            let context = (pw.context_new)(inner, null_mut(), 0);
            ((*(*control).table).enter)((*control).me);
            let mut s = Stream { pw, main, control, context, core: null_mut(), stream: null_mut(), held: None, cursor: None, spot: None };
            if s.context.is_null() {
                return Err(BAD.into());
            }
            // The line belongs to it from now on.
            s.core = (s.pw.connect)(context, line.into_raw_fd(), null_mut(), 0);
            if s.core.is_null() {
                return Err(BAD.into());
            }
            let about = (s.pw.properties)(c"media.type=Video media.category=Capture media.role=Screen".as_ptr());
            s.stream = (s.pw.stream_new)(s.core, c"Glyphs".as_ptr(), about);
            // Words of eight bytes, because it reads numbers of that size from there.
            let wishes = wishes().map(|w| w.as_chunks::<8>().0.iter().map(|b| u64::from_ne_bytes(*b)).collect::<Vec<u64>>());
            let all = wishes.each_ref().map(|w| w.as_ptr().cast::<u8>());
            // By itself, and into memory.
            if s.stream.is_null() || (s.pw.stream_connect)(s.stream, 0, node, 1 | 4, all.as_ptr(), all.len() as u32) < 0 {
                return Err(BAD.into());
            }
            Ok(s)
        }
    }

    /// Takes over what has come in. True when there is a new picture.
    pub fn pump(&mut self) -> Result<bool, String> {
        let mut fresh = false;
        // SAFETY: buffers belong to us from when they are taken until they are given back, and only that long they are read.
        unsafe {
            let (table, me) = (&*(*self.control).table, (*self.control).me);
            for _ in 0..64 {
                if (table.iterate)(me, 0) <= 0 {
                    break;
                }
            }
            let mut why = null();
            if (self.pw.state)(self.stream, &mut why) == -1 {
                let why = if why.is_null() { String::new() } else { format!(": {}", CStr::from_ptr(why).to_string_lossy()) };
                return Err(format!("The picture of the screen has ended{why}."));
            }
            loop {
                let b = (self.pw.take)(self.stream);
                if b.is_null() {
                    break;
                }
                match self.look(&*(*b).buffer) {
                    Some(f) => {
                        fresh = true;
                        if let Some((old, _)) = self.held.replace((b, f)) {
                            (self.pw.give)(self.stream, old);
                        }
                    }
                    None => _ = (self.pw.give)(self.stream, b),
                }
            }
        }
        if let (Some((x, y)), Some(f)) = (self.spot, self.frame()) {
            self.cursor = Some((x as f64 / (f.stride / 4) as f64, y as f64 / (f.size / f.stride) as f64));
        }
        Ok(fresh)
    }

    unsafe fn look(&mut self, b: &Spa) -> Option<Frame> {
        // SAFETY: PipeWire says how many there are, and what is in them is checked before it is used.
        unsafe {
            for i in 0..b.metas as usize {
                let m = &*b.meta.add(i);
                // Without a number it is somewhere else.
                if m.kind == CURSOR && m.size >= CURSOR_BYTES && *m.data != 0 {
                    self.spot = Some((*m.data.add(2), *m.data.add(3)));
                }
            }
            if b.datas == 0 {
                return None;
            }
            let d = &*b.data;
            let c = d.chunk.as_ref()?;
            // Only the pointer moved, when there is nothing in it.
            let good = !d.data.is_null() && c.stride > 0 && c.size as i64 >= c.stride as i64 && c.flags & 1 == 0 && c.offset as u64 + c.size as u64 <= d.max as u64;
            good.then(|| Frame { at: d.data.add(c.offset as usize), size: c.size as usize, stride: c.stride as usize })
        }
    }

    pub fn frame(&self) -> Option<Frame> {
        self.held.map(|h| h.1)
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: the other way round from how it was made. Nothing of it is used afterwards.
        unsafe {
            if !self.stream.is_null() {
                (self.pw.stream_free)(self.stream);
            }
            if !self.core.is_null() {
                (self.pw.disconnect)(self.core);
            }
            if !self.context.is_null() {
                (self.pw.context_free)(self.context);
            }
            ((*(*self.control).table).leave)((*self.control).me);
            (self.pw.loop_free)(self.main);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_wanted_is_written_as_pipewire_has_it() {
        let w = wishes();
        assert!(w.iter().all(|w| w.len() % 8 == 0));
        let n = |b: &[u8], i: usize| u32::from_ne_bytes(b[i..i + 4].try_into().unwrap());
        // An object with its length, and in it which kind it is and what it is about.
        assert_eq!((n(&w[0], 0) as usize, n(&w[0], 4), n(&w[0], 8), n(&w[0], 12), n(&w[0], 16)), (w[0].len() - 8, 15, 0x40003, 3, 1));
        assert_eq!(id(2), words(&[4, 3, 2, 0]));
        assert_eq!(size_of::<Data>(), 40);
    }
}
