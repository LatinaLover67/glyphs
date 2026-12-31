//! Sound on a Mac: the microphones, the loudspeaker and the voice that the system has.
use super::cf::{self, Own, Ref, words};
use crate::{
    ear::Clean,
    mic::{Input, Sound, Want},
    say::RATE,
};
use std::{
    collections::VecDeque,
    ffi::c_void,
    process::{Child, Command, Stdio},
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    time::{Duration, Instant},
};

/// Nothing has to be set up here.
pub fn com() {}

const GONE: &str = "AbortError: The microphone is gone.";
const NONE: &str = "NotFoundError: There is no microphone.";

const fn four(s: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*s)
}

/// One property of a device: which, of which side, and of all its channels.
#[repr(C)]
struct Address(u32, u32, u32);
const ALL: u32 = four(b"glob");
/// The one that has all the others.
const SYSTEM: u32 = 1;

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    fn AudioObjectGetPropertyDataSize(of: u32, what: *const Address, n: u32, with: Ref, size: *mut u32) -> i32;
    fn AudioObjectGetPropertyData(of: u32, what: *const Address, n: u32, with: Ref, size: *mut u32, to: *mut c_void) -> i32;
    fn AudioObjectSetPropertyData(of: u32, what: *const Address, n: u32, with: Ref, size: u32, from: Ref) -> i32;
    fn AudioObjectAddPropertyListener(of: u32, what: *const Address, does: extern "C" fn(u32, u32, *const Address, *mut c_void) -> i32, with: *mut c_void) -> i32;
}

/// How the numbers follow each other.
#[repr(C)]
struct Form {
    rate: f64,
    kind: u32,
    flags: u32,
    packet: u32,
    frames: u32,
    frame: u32,
    channels: u32,
    bits: u32,
    none: u32,
}
impl Form {
    /// One channel of floats.
    fn floats(rate: f64) -> Form {
        // 1: floats, 8: with nothing in between.
        Form { rate, kind: four(b"lpcm"), flags: 1 | 8, packet: 4, frames: 1, frame: 4, channels: 1, bits: 32, none: 0 }
    }
}
#[repr(C)]
struct Buffer {
    room: u32,
    data: *mut f32,
    size: u32,
    user: *mut c_void,
    most: u32,
    packets: Ref,
    count: u32,
}
type Queue = *mut c_void;
type Given = unsafe extern "C" fn(*mut c_void, Queue, *mut Buffer, Ref, u32, Ref);
type Taken = unsafe extern "C" fn(*mut c_void, Queue, *mut Buffer);

#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {
    fn AudioQueueNewInput(form: *const Form, does: Given, with: *mut c_void, runs: Ref, mode: Ref, flags: u32, to: *mut Queue) -> i32;
    fn AudioQueueNewOutput(form: *const Form, does: Taken, with: *mut c_void, runs: Ref, mode: Ref, flags: u32, to: *mut Queue) -> i32;
    fn AudioQueueAllocateBuffer(q: Queue, size: u32, to: *mut *mut Buffer) -> i32;
    fn AudioQueueEnqueueBuffer(q: Queue, b: *mut Buffer, n: u32, packets: Ref) -> i32;
    fn AudioQueueSetProperty(q: Queue, what: u32, from: *const Ref, size: u32) -> i32;
    fn AudioQueueStart(q: Queue, at: Ref) -> i32;
    fn AudioQueueStop(q: Queue, now: u8) -> i32;
    fn AudioQueueDispose(q: Queue, now: u8) -> i32;
}

// ---- The microphones --------------------------------------------------------------------------------------------------

fn numbers(of: u32, what: u32, side: u32) -> Vec<u32> {
    let (a, mut size) = (Address(what, side, 0), 0);
    // SAFETY: there is room for as much as it says that there is.
    unsafe {
        if AudioObjectGetPropertyDataSize(of, &a, 0, null(), &mut size) != 0 {
            return Vec::new();
        }
        let mut to = vec![0u32; size as usize / 4];
        if AudioObjectGetPropertyData(of, &a, 0, null(), &mut size, to.as_mut_ptr().cast()) != 0 {
            return Vec::new();
        }
        to.truncate(size as usize / 4);
        to
    }
}
fn text(of: u32, what: u32) -> String {
    let (a, mut size, mut to): (_, _, Ref) = (Address(what, ALL, 0), size_of::<Ref>() as u32, null());
    // SAFETY: it gives one word, which is ours.
    let ok = unsafe { AudioObjectGetPropertyData(of, &a, 0, null(), &mut size, (&raw mut to).cast()) } == 0;
    Own::new(to).filter(|_| ok).map(|t| cf::text(t.of())).unwrap_or_default()
}

/// The usual one first.
pub fn inputs() -> Vec<Input> {
    let usual = usual();
    let mut all: Vec<Input> = numbers(SYSTEM, four(b"dev#"), ALL)
        .into_iter()
        // Those that something can be heard with.
        .filter(|d| !numbers(*d, four(b"stm#"), four(b"inpt")).is_empty())
        .map(|d| {
            let way = numbers(d, four(b"tran"), ALL).first().copied().unwrap_or(0);
            Input { id: text(d, four(b"uid ")), name: text(d, four(b"lnam")), bluetooth: way == four(b"blue") || way == four(b"blea") }
        })
        // One that some program has made for itself for a while is not for people.
        .filter(|i| !i.id.is_empty() && !i.name.starts_with("CADefaultDeviceAggregate"))
        .collect();
    all.sort_by_key(|i| i.id != usual);
    all
}
pub fn usual() -> String {
    numbers(SYSTEM, four(b"dIn "), ALL).first().filter(|d| **d != 0).map(|d| text(*d, four(b"uid "))).unwrap_or_default()
}

extern "C" fn changed(_: u32, _: u32, _: *const Address, with: *mut c_void) -> i32 {
    // SAFETY: it is what `watch` has left there for good.
    unsafe { (*with.cast::<Box<dyn Fn() + Send + Sync>>())() };
    0
}
/// Calls it whenever some device came, went, or became the usual one, for as long as the program runs.
pub fn watch(on: impl Fn() + Send + Sync + 'static) {
    let on: *mut Box<dyn Fn() + Send + Sync> = Box::into_raw(Box::new(Box::new(on)));
    // SAFETY: what is called stays there for good.
    unsafe {
        // It is told on a thread of the system, and needs no run loop of ours.
        let none: Ref = null();
        AudioObjectSetPropertyData(SYSTEM, &Address(four(b"rnlp"), ALL, 0), 0, null(), size_of::<Ref>() as u32, (&raw const none).cast());
        for what in [four(b"dev#"), four(b"dIn ")] {
            AudioObjectAddPropertyListener(SYSTEM, &Address(what, ALL, 0), changed, on.cast());
        }
    }
}

/// It ends when it is dropped, and gives back all that belongs to it.
struct Running(Queue);
impl Drop for Running {
    fn drop(&mut self) {
        // SAFETY: it was given to us, and nobody uses it after this. Both wait until nothing of it runs anymore.
        unsafe {
            AudioQueueStop(self.0, 1);
            AudioQueueDispose(self.0, 1);
        }
    }
}

unsafe extern "C" fn heard(with: *mut c_void, q: Queue, b: *mut Buffer, _: Ref, _: u32, _: Ref) {
    // SAFETY: the one who listens is there for as long as the queue is, and the buffer has so many numbers in it.
    unsafe {
        let to = &*with.cast::<Sender<Vec<f32>>>();
        let _ = to.send(std::slice::from_raw_parts((*b).data, (*b).size as usize / 4).to_vec());
        AudioQueueEnqueueBuffer(q, b, 0, null());
    }
}
/// The one with this name, as numbers 48 thousand times a second.
fn record(id: &str, to: &Sender<Vec<f32>>) -> Result<Running, String> {
    let wrong = |n: i32| format!("NotReadableError: macOS says {n}.");
    let mut q = null_mut();
    // SAFETY: all of it as the system describes it. What is told outlives the queue, see `hear`.
    unsafe {
        let n = AudioQueueNewInput(&Form::floats(48_000.0), heard, (&raw const *to).cast_mut().cast(), null(), null(), 0, &mut q);
        if n != 0 {
            return Err(wrong(n));
        }
        let r = Running(q);
        let id = words(id);
        let n = AudioQueueSetProperty(q, four(b"aqcd"), &id.of(), size_of::<Ref>() as u32);
        if n != 0 {
            return Err(wrong(n));
        }
        for _ in 0..6 {
            let mut b = null_mut();
            // Twenty milliseconds each.
            if AudioQueueAllocateBuffer(q, 960 * 4, &mut b) == 0 {
                AudioQueueEnqueueBuffer(q, b, 0, null());
            }
        }
        let n = AudioQueueStart(q, null());
        if n == 0 { Ok(r) } else { Err(wrong(n)) }
    }
}

pub fn hear(want: &Want, noise: bool, stop: &AtomicBool, to: &mut dyn FnMut(Sound) -> bool) -> Result<(), String> {
    if !super::pc::may_listen() {
        return Err("NotAllowedError: Permission denied".into());
    }
    let mut all = inputs();
    match want {
        Want::Chosen(id) => {
            // It stays the usual one when the chosen one is not there.
            let at = all.iter().position(|i| i.id == *id).unwrap_or(0);
            all = all.into_iter().skip(at).take(1).collect();
        }
        Want::Spare(besides) => all.retain(|i| !besides.contains(&i.id) && i.helps()),
    }
    let (sounds, from) = channel();
    let mut why = NONE.to_owned();
    // It ends before `sounds` does, because it comes after it.
    let (input, _running) = all.into_iter().find_map(|i| record(&i.id, &sounds).map_err(|e| why = e).ok().map(|r| (i, r))).ok_or(why)?;
    if !to(Sound::Opened { label: input.name, device: input.id.clone() }) {
        return Ok(());
    }
    let (mut clean, mut wanted, mut last) = (Clean::new(noise), true, Instant::now());
    while wanted && !stop.load(Ordering::Relaxed) {
        match from.recv_timeout(Duration::from_millis(200)) {
            Ok(part) => {
                last = Instant::now();
                clean.push(&part, |p| wanted &= to(Sound::Piece(p)));
            }
            // It does not say so when it goes.
            Err(_) if last.elapsed() > Duration::from_secs(1) => {
                if last.elapsed() > Duration::from_secs(5) || !inputs().iter().any(|i| i.id == input.id) {
                    return Err(GONE.into());
                }
            }
            Err(_) => {}
        }
    }
    Ok(())
}

// ---- What is heard of Glyphs ------------------------------------------------------------------------------------

/// So many numbers are in one piece, and so many pieces are with the system at most: a fifth of a second.
const PIECE: usize = RATE as usize / 50;
const PIECES: usize = 10;

struct Free(*mut Buffer);
// SAFETY: only one at a time has it: the system, or we.
unsafe impl Send for Free {}

unsafe extern "C" fn played(with: *mut c_void, _: Queue, b: *mut Buffer) {
    // SAFETY: it is there for as long as the queue is.
    let _ = unsafe { &*with.cast::<Sender<Free>>() }.send(Free(b));
}

/// The loudspeaker. It closes when it is dropped, and is silent at once.
pub struct Out {
    queue: Running,
    // After the queue, because that one still uses it while it ends.
    _to: Box<Sender<Free>>,
    from: Receiver<Free>,
    free: Vec<Free>,
    runs: bool,
    until: Instant,
}

impl Out {
    pub fn open() -> Option<Self> {
        let (to, from) = channel();
        let (to, mut q) = (Box::new(to), null_mut());
        // SAFETY: as the system describes it, and what is told outlives the queue.
        unsafe {
            if AudioQueueNewOutput(&Form::floats(RATE.into()), played, (&raw const *to).cast_mut().cast(), null(), null(), 0, &mut q) != 0 {
                return None;
            }
            let queue = Running(q);
            let mut free = Vec::new();
            for _ in 0..PIECES {
                let mut b = null_mut();
                if AudioQueueAllocateBuffer(q, PIECE as u32 * 4, &mut b) == 0 {
                    free.push(Free(b));
                }
            }
            (!free.is_empty()).then(|| Out { queue, _to: to, from, free, runs: false, until: Instant::now() })
        }
    }

    /// True while something of it can still be heard, and none when it was unplugged.
    pub fn fill(&mut self, from: &mut VecDeque<f32>) -> Option<bool> {
        self.free.extend(self.from.try_iter());
        while !from.is_empty()
            && let Some(Free(b)) = self.free.pop()
        {
            let part: Vec<f32> = from.drain(..PIECE.min(from.len())).collect();
            // SAFETY: the piece is ours, and has room for so many.
            let ok = unsafe {
                std::ptr::copy_nonoverlapping(part.as_ptr(), (*b).data, part.len());
                (*b).size = part.len() as u32 * 4;
                AudioQueueEnqueueBuffer(self.queue.0, b, 0, null()) == 0
            };
            if !ok {
                return None;
            }
            // It begins a little after it was handed over.
            let begins = self.until.max(Instant::now() + Duration::from_millis(60));
            self.until = begins + Duration::from_secs_f64(part.len() as f64 / RATE as f64);
        }
        if !self.runs && self.free.len() < PIECES {
            // SAFETY: it is open.
            if unsafe { AudioQueueStart(self.queue.0, null()) } != 0 {
                return None;
            }
            self.runs = true;
        }
        Some(!from.is_empty() || Instant::now() < self.until)
    }
}

/// Something the voice of the system says. It is silent as soon as this is dropped.
pub struct Voice(Child);

impl Voice {
    pub fn speak(text: &str, rate: f64) -> Option<Self> {
        let words = ((175.0 * rate).round() as i64).clamp(80, 450).to_string();
        Command::new("/usr/bin/say").args(["-r", &words, "--", text]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok().map(Voice)
    }
    pub fn done(&mut self) -> bool {
        !matches!(self.0.try_wait(), Ok(None))
    }
}

impl Drop for Voice {
    fn drop(&mut self) {
        if !self.done() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_can_be_asked_for() {
        // There may be none at all, but then there is no usual one either.
        assert_eq!(inputs().is_empty(), usual().is_empty());
        assert!(inputs().iter().all(|i| !i.name.is_empty()));
    }
}
