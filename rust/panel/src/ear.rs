//! What is done with sound before anybody writes it down. The rules are those of src/renderer/voice/ear.ts, which other systems use.
use nnnoiseless::DenoiseState;
use std::{collections::VecDeque, f32::consts::PI, sync::Arc};

pub const RATE: usize = 16_000;
/// 32 ms.
pub const FRAME: usize = 512;
pub const PER_SECOND: f32 = RATE as f32 / FRAME as f32;
/// Kept from before the first loud sound, so that the "h" of "hey" is not cut off.
pub const BEFORE: usize = 10;
/// A real microphone is never as quiet as this, not even in an empty room.
pub const NOTHING: f32 = 1e-5;
const QUIET: usize = 19;
const SHORTEST: usize = 8;
const LONGEST: usize = (20.0 * PER_SECOND) as usize;
const STEADY: usize = 50;
const HUSH: f32 = 0.002;
/// So that quiet voices can be read as well as loud ones.
const LOUDNESS: f32 = 0.1;
const MOST_GAIN: f32 = 8.0;

/// One piece of sound, as it was.
#[derive(Clone)]
pub struct Piece {
    pub sound: Arc<[f32]>,
    /// How loud it is without the noise of the room, and how loud it was at the microphone.
    pub heard: f32,
    pub raw: f32,
    /// How much it is like a voice, from 0 to 1.
    pub voice: f32,
}

pub fn volume(f: &[f32]) -> f32 {
    (f.iter().map(|v| v * v).sum::<f32>() / f.len().max(1) as f32).sqrt()
}

#[derive(Debug, PartialEq)]
pub enum Heard {
    /// Somebody begins to speak, or it came to nothing after all.
    Stir(bool),
    Said,
}

/// Cuts what the waiting microphone hears into pieces: from where somebody begins to speak to where they pause.
pub struct Ear {
    floor: f32,
    before: VecDeque<Piece>,
    piece: Option<Vec<Piece>>,
    strikes: usize,
    loud: usize,
    quiet: usize,
    dip: f32,
    since: usize,
}

impl Ear {
    pub fn new() -> Self {
        Self { floor: 0.01, before: VecDeque::new(), piece: None, strikes: 0, loud: 0, quiet: 0, dip: f32::INFINITY, since: 0 }
    }

    /// With `Said` comes all that was said.
    pub fn hear(&mut self, p: &Piece) -> Option<(Heard, Vec<Piece>)> {
        let v = p.heard;
        self.floor = HUSH.max(if v < self.floor { self.floor * 0.8 + v * 0.2 } else { self.floor * 1.003 });
        let Some(piece) = &mut self.piece else {
            self.before.push_back(p.clone());
            if self.before.len() > BEFORE {
                self.before.pop_front();
            }
            self.strikes = if v > (self.floor * 2.5).max(0.006) { self.strikes + 1 } else { self.strikes.saturating_sub(1) };
            if self.strikes < 3 {
                return None;
            }
            self.piece = Some(self.before.drain(..).collect());
            (self.loud, self.strikes, self.quiet, self.since, self.dip) = (self.strikes, 0, 0, 0, f32::INFINITY);
            return Some((Heard::Stir(true), Vec::new()));
        };
        // One piece more than allowed says that it was too long. The rest does not have to be kept.
        if piece.len() <= LONGEST {
            piece.push(p.clone());
        }
        self.dip = self.dip.min(v);
        self.since += 1;
        if self.since >= STEADY {
            // It never let up, so this is what the room sounds like now.
            if self.dip > self.floor * 1.8 {
                self.floor = self.dip;
            }
            (self.dip, self.since) = (f32::INFINITY, 0);
        }
        if v > (self.floor * 1.8).max(0.005) {
            self.loud += 1;
            self.quiet = 0;
        } else {
            self.quiet += 1;
        }
        if self.quiet < QUIET {
            return None;
        }
        let mut piece = self.piece.take()?;
        if self.loud < SHORTEST || piece.len() > LONGEST {
            return Some((Heard::Stir(false), Vec::new()));
        }
        piece.truncate(piece.len().saturating_sub(QUIET - 6));
        Some((Heard::Said, piece))
    }
}

/// Tells when whoever holds the key has paused, so that what was said until then can be written down already.
pub struct Pause {
    top: f32,
    last: f32,
    quiet: usize,
    hush: f32,
    /// Nothing was heard since.
    pub over: bool,
}

impl Pause {
    pub fn new() -> Self {
        Self { top: 0.0, last: f32::INFINITY, quiet: 0, hush: 0.0, over: false }
    }

    /// True when a pause begins.
    pub fn hear(&mut self, v: f32) -> bool {
        self.top = v.max(self.top * 0.999);
        if self.over {
            // A word said very softly is still louder than the silence before it.
            if v > (self.hush * 1.6).max(0.0012) {
                (self.over, self.quiet) = (false, 0);
            }
            return false;
        }
        let silent = v < (self.top * 0.08).max(0.0015);
        self.last = if silent { v.max(if self.quiet > 0 { self.last } else { 0.0 }) } else { f32::INFINITY };
        self.quiet = if silent { self.quiet + 1 } else { 0 };
        // Nobody has said anything yet: there is nothing to write down.
        if self.quiet < 8 || self.top < 0.008 {
            return false;
        }
        (self.over, self.hush) = (true, self.last);
        true
    }
}

/// How loud the speaker is: the loudest fifth of a second, so that "stop" counts as much as a long sentence.
pub fn loudness(all: impl Iterator<Item = f32>) -> f32 {
    let mut v: Vec<f32> = all.collect();
    v.sort_by(|a, b| b.total_cmp(a));
    v.truncate(6);
    v.iter().sum::<f32>() / v.len().max(1) as f32
}

/// 16 kHz, mono, 16 bits, as loud as others speak.
pub fn wav(all: &[Piece]) -> Vec<u8> {
    let gain = (LOUDNESS / loudness(all.iter().map(|p| volume(&p.sound)))).clamp(1.0, MOST_GAIN);
    let n = (all.len() * FRAME * 2) as u32;
    let mut out = Vec::with_capacity(44 + n as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + n).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    for v in [1u16, 1] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for v in [RATE as u32, RATE as u32 * 2] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for v in [2u16, 16] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(b"data");
    out.extend_from_slice(&n.to_le_bytes());
    for v in all.iter().flat_map(|p| p.sound.iter()) {
        out.extend_from_slice(&(((v * gain).clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    out
}

/// What the microphone gives, 48 kHz, becomes pieces of 16 kHz, about as loud as others are. The noise of the room is taken
/// away only to tell whether somebody speaks: a filter needs a moment to get used to a fan, and that confuses the speech model.
pub struct Clean {
    noise: Option<Box<DenoiseState<'static>>>,
    /// Not enough yet for the next step.
    ten: Vec<f32>,
    /// What came before, because the filter answers ten milliseconds late.
    late: Vec<f32>,
    fir: Vec<f32>,
    plain: Way,
    quiet: Way,
    raw: f32,
    voice: f32,
}

/// Three of what comes in are one of what goes out.
const STEP: usize = 3;
const TAPS: usize = 48;
/// So much of the noise stays.
const LEFT: f32 = 0.25;

impl Clean {
    pub fn new(noise: bool) -> Self {
        // A windowed sinc: nothing above 7.4 kHz may get through, or it would come back as something lower.
        let cut = 7400.0 / 48_000.0;
        let mut fir: Vec<f32> = (0..TAPS)
            .map(|i| {
                let x = i as f32 - (TAPS as f32 - 1.0) / 2.0;
                let w = 0.42 - 0.5 * (2.0 * PI * i as f32 / (TAPS as f32 - 1.0)).cos() + 0.08 * (4.0 * PI * i as f32 / (TAPS as f32 - 1.0)).cos();
                (2.0 * PI * cut * x).sin() / (PI * x) * w
            })
            .collect();
        let sum: f32 = fir.iter().sum();
        fir.iter_mut().for_each(|v| *v /= sum);
        let late = vec![0.0; DenoiseState::FRAME_SIZE];
        Self { noise: noise.then(DenoiseState::new), ten: Vec::new(), late, fir, plain: Way::new(), quiet: Way::new(), raw: 0.0, voice: 0.0 }
    }

    pub fn push(&mut self, sound: &[f32], mut each: impl FnMut(Piece)) {
        self.ten.extend_from_slice(sound);
        let size = DenoiseState::FRAME_SIZE;
        let mut from = 0;
        while self.ten.len() - from >= size {
            let now = self.ten[from..from + size].to_vec();
            from += size;
            self.raw = self.raw.max(volume(&now));
            let plain = self.plain.add(&self.fir, &now);
            let heard = match &mut self.noise {
                None => {
                    self.voice = 1.0;
                    plain.as_deref().map(volume)
                }
                Some(filter) => {
                    // It wants the numbers a sound file has.
                    let loud: Vec<f32> = now.iter().map(|v| v * 32768.0).collect();
                    let mut out = vec![0.0; size];
                    self.voice = self.voice.max(filter.process_frame(&mut out, &loud));
                    for (o, l) in out.iter_mut().zip(&self.late) {
                        *o = *o / 32768.0 * (1.0 - LEFT) + l * LEFT;
                    }
                    self.late = now;
                    self.quiet.add(&self.fir, &out).as_deref().map(volume)
                }
            };
            // Both get the same amount, so they are full at the same time.
            if let (Some(plain), Some(heard)) = (plain, heard) {
                each(Piece { sound: plain.into(), heard, raw: std::mem::take(&mut self.raw), voice: std::mem::take(&mut self.voice) });
            }
        }
        self.ten.drain(..from);
    }
}

struct Way {
    tail: Vec<f32>,
    phase: usize,
    piece: Vec<f32>,
    gain: Gain,
}

impl Way {
    fn new() -> Self {
        Self { tail: vec![0.0; TAPS], phase: 0, piece: Vec::with_capacity(FRAME), gain: Gain::new() }
    }

    /// Ten milliseconds are less than a piece, so there is never more than one.
    fn add(&mut self, fir: &[f32], sound: &[f32]) -> Option<Vec<f32>> {
        self.tail.extend_from_slice(sound);
        let (mut at, mut full) = (TAPS + self.phase, None);
        while at <= self.tail.len() {
            self.piece.push(self.tail[at - TAPS..at].iter().zip(fir).map(|(a, b)| a * b).sum());
            at += STEP;
            if self.piece.len() == FRAME {
                let mut p = std::mem::replace(&mut self.piece, Vec::with_capacity(FRAME));
                self.gain.set(&mut p);
                full = Some(p);
            }
        }
        let keep = self.tail.len() - TAPS;
        self.phase = at - TAPS - keep;
        self.tail.drain(..keep);
        full
    }
}

/// Makes quiet microphones louder. It follows whoever speaks, and leaves the noise in between alone.
struct Gain {
    now: f32,
    floor: f32,
    voice: f32,
}

impl Gain {
    const WANTED: f32 = 0.08;
    fn new() -> Self {
        Self { now: 4.0, floor: 0.003, voice: 0.02 }
    }

    fn set(&mut self, f: &mut [f32]) {
        let (v, peak) = (volume(f), f.iter().fold(0.0f32, |m, v| m.max(v.abs())));
        self.floor = (if v < self.floor { self.floor * 0.8 + v * 0.2 } else { self.floor * 1.003 }).max(1e-4);
        if v > (self.floor * 3.0).max(4e-4) {
            // Louder at once, quieter only slowly: a voice sinks between two words.
            self.voice = if v > self.voice { self.voice * 0.5 + v * 0.5 } else { self.voice * 0.99 + v * 0.01 };
        }
        let wanted = (Self::WANTED / self.voice).clamp(1.0, 16.0);
        let mut next = if wanted < self.now { self.now * 0.7 + wanted * 0.3 } else { wanted.min(self.now * 1.02) };
        next = next.min(0.95 / peak.max(1e-6)).max(0.2);
        let (from, n) = (self.now, f.len() as f32);
        for (i, s) in f.iter_mut().enumerate() {
            *s = (*s * (from + (next - from) * i as f32 / n)).clamp(-1.0, 1.0);
        }
        self.now = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(v: f32) -> Piece {
        let sound: Arc<[f32]> = (0..FRAME).map(|n| (n as f32 / 5.0).sin() * v * 1.41).collect();
        Piece { heard: v, raw: v, voice: 1.0, sound }
    }
    fn pieces(parts: &[(f32, f32)]) -> Vec<usize> {
        let (mut ear, mut found) = (Ear::new(), Vec::new());
        for (seconds, v) in parts {
            for _ in 0..(seconds * 31.25).ceil() as usize {
                if let Some((Heard::Said, all)) = ear.hear(&tone(*v)) {
                    found.push(all.len());
                }
            }
        }
        found
    }

    #[test]
    fn only_speech_is_looked_at() {
        let call = pieces(&[(3.0, 0.001), (1.0, 0.05), (2.0, 0.001)]);
        assert!(call.len() == 1 && call[0] > 31 && call[0] < 55, "{call:?}");
        assert_eq!(pieces(&[(3.0, 0.001), (1.0, 0.01), (2.0, 0.001)]).len(), 1, "a quiet voice in a quiet room");
        assert_eq!(pieces(&[(3.0, 0.001), (1.0, 0.05), (0.3, 0.001), (1.0, 0.05), (2.0, 0.001)]).len(), 1, "a short pause does not cut a sentence");
        assert_eq!(pieces(&[(3.0, 0.001), (0.1, 0.3), (2.0, 0.001)]).len(), 0, "a click");
        assert_eq!(pieces(&[(60.0, 0.004)]).len(), 0, "a fan");
        let mut music = vec![(3.0, 0.001)];
        music.extend((0..60).map(|i| (0.4, if i % 2 == 1 { 0.05 } else { 0.004 })));
        music.push((2.0, 0.001));
        assert_eq!(pieces(&music).len(), 0, "music that goes on and on");
        let hum = pieces(&[(3.0, 0.0), (40.0, 0.03)]).len();
        assert!(hum <= 1);
        assert_eq!(pieces(&[(600.0, 0.0), (4.0, 0.015), (1.0, 0.1), (2.0, 0.015)]).len(), hum + 1, "a call is heard after hours of silence");
    }

    #[test]
    fn a_pause_is_noticed() {
        let run = |parts: &[(f32, f32)]| {
            let (mut p, mut n) = (Pause::new(), 0);
            for (seconds, v) in parts {
                for _ in 0..(seconds * 31.25).ceil() as usize {
                    n += usize::from(p.hear(*v));
                }
            }
            (n, p.over)
        };
        assert_eq!(run(&[(1.0, 0.0005)]), (0, false), "nothing has been said yet");
        assert_eq!(run(&[(1.0, 0.05), (0.1, 0.0005)]), (0, false), "too short");
        assert_eq!(run(&[(1.0, 0.05), (2.0, 0.0005)]), (1, true));
        assert_eq!(run(&[(1.0, 0.05), (0.5, 0.0005), (0.04, 0.0015)]), (1, false), "a whisper");
        assert_eq!(run(&[(1.0, 0.05), (0.5, 0.0005), (1.0, 0.05), (0.5, 0.0005)]), (2, true));
    }

    /// `hz` as loud as `v`, as a microphone gives it, in uneven parts.
    fn cleaned(noise: bool, seconds: f32, sound: impl Fn(usize) -> f32) -> Vec<f32> {
        let all: Vec<f32> = (0..(seconds * 48_000.0) as usize).map(sound).collect();
        let (mut c, mut out) = (Clean::new(noise), Vec::new());
        for part in all.chunks(441) {
            c.push(part, |p| out.extend_from_slice(&p.sound));
        }
        out
    }
    fn hum(hz: f32, v: f32) -> impl Fn(usize) -> f32 {
        move |i| (i as f32 * hz * 2.0 * PI / 48_000.0).sin() * v
    }

    #[test]
    fn it_keeps_the_time_and_what_can_be_heard() {
        let low = cleaned(false, 2.0, hum(440.0, 0.1));
        assert!((low.len() as f32 - 32_000.0).abs() < 1600.0, "{}", low.len());
        let crossings = low[8000..24_000].windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
        assert!((438..=442).contains(&crossings), "{crossings}");
        let high = cleaned(false, 1.0, hum(12_000.0, 0.1));
        assert!(volume(&high[4000..]) < 0.01, "what is too high does not come back as something else: {}", volume(&high[4000..]));
    }

    #[test]
    fn quiet_voices_get_louder_and_noise_softer() {
        let quiet = cleaned(false, 6.0, |i| if i / 24_000 % 2 == 0 { hum(300.0, 0.006)(i) } else { 0.0 });
        assert!(quiet[64_000..].iter().fold(0.0f32, |m, v| m.max(*v)) > 0.04);
        let mut seed = 1u32;
        let hiss: Vec<f32> = (0..48_000 * 5)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 16) as f32 / 65_536.0 * 0.04 - 0.02
            })
            .collect();
        let left = |noise: bool| {
            let (mut c, mut all) = (Clean::new(noise), Vec::new());
            c.push(&hiss, |p| all.push(p.heard));
            // As if it had not been made louder.
            all[120..].iter().sum::<f32>() / if noise { c.quiet.gain.now } else { c.plain.gain.now }
        };
        assert!(left(true) < left(false) * 0.7, "{} {}", left(false), left(true));
        assert_eq!(volume(&cleaned(false, 1.0, |_| 0.0)), 0.0);
    }

    #[test]
    fn a_recording_has_its_head() {
        let w = wav(&[tone(0.05), tone(0.05)]);
        assert_eq!((w.len(), &w[..4], &w[36..40]), (44 + 2048, &b"RIFF"[..], &b"data"[..]));
        assert_eq!(u32::from_le_bytes([w[24], w[25], w[26], w[27]]), 16_000);
        let top = w[44..].chunks(2).map(|b| i16::from_le_bytes([b[0], b[1]])).max().unwrap();
        assert!((4300..5000).contains(&top), "twice as loud: {top}");
    }
}
