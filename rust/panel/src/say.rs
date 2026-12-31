//! What is heard of Glyphs: the natural voice, whose sound comes from the app, the voice of the system, and the ringing of a timer.
use crate::{
    line::{self, Out, Voice},
    paint::from_base64,
    wire::tell,
};
use serde_json::json;
use std::{
    collections::VecDeque,
    f32::consts::PI,
    sync::mpsc::{self, RecvTimeoutError, Sender},
    time::Duration,
};
/// So many numbers a second go to the loudspeaker.
pub const RATE: u32 = 24_000;

enum Do {
    Speak { text: String, rate: f64, rings: usize },
    Play { id: u64, pcm: String, last: bool, rings: usize },
    Hush,
}

pub struct Mouth(Sender<Do>);

impl Mouth {
    pub fn new() -> Self {
        let (to, from) = mpsc::channel();
        std::thread::spawn(move || {
            line::com();
            let mut now = Now::default();
            loop {
                let next = if now.busy() { from.recv_timeout(Duration::from_millis(15)) } else { from.recv().map_err(|_| RecvTimeoutError::Disconnected) };
                match next {
                    Ok(d) => now.does(d),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
                now.goes_on();
            }
        });
        Self(to)
    }
    pub fn speak(&self, text: String, rate: f64, rings: usize) {
        let _ = self.0.send(Do::Speak { text, rate, rings });
    }
    pub fn play(&self, id: u64, pcm: String, last: bool, rings: usize) {
        let _ = self.0.send(Do::Play { id, pcm, last, rings });
    }
    pub fn hush(&self) {
        let _ = self.0.send(Do::Hush);
    }
}

/// Two soft notes like glass, again and again.
fn ring(times: usize) -> Vec<f32> {
    let rate = RATE as f32;
    let mut out = vec![0f32; ((0.05 + times as f32 * 1.3) * rate) as usize];
    for i in 0..times {
        for (after, hz) in [(0.0, 1046.5), (0.16, 1568.0)] {
            let from = ((0.05 + i as f32 * 1.3 + after) * rate) as usize;
            for (part, loud) in [(1.0f32, 0.16f32), (2.76, 0.035)] {
                for (n, o) in out[from..].iter_mut().take((1.05 * rate) as usize).enumerate() {
                    let t = n as f32 / rate;
                    // Eight milliseconds to its loudest, then it fades away.
                    let level = if t < 0.008 { loud * t / 0.008 } else { loud * (1e-4 / loud).powf(((t - 0.008) / (1.0 / part - 0.008)).min(1.0)) };
                    *o += (2.0 * PI * hz * part * t).sin() * level;
                }
            }
        }
    }
    out
}

#[derive(Default)]
struct Now {
    /// The text of the natural voice that is being read. Parts of this one or of an older one are not wanted once it is over.
    id: u64,
    over: u64,
    sound: VecDeque<f32>,
    last: bool,
    out: Option<Out>,
    /// To be said by the voice of the system as soon as it has rung.
    then: Option<(String, f64)>,
    voice: Option<Voice>,
    says: bool,
}

impl Now {
    fn busy(&self) -> bool {
        self.out.is_some() || self.voice.is_some() || self.then.is_some() || !self.sound.is_empty() || self.last
    }

    fn told(&mut self, on: bool) {
        if self.says != on {
            self.says = on;
            tell(&json!({ "t": "speaking", "on": on }));
        }
    }

    /// Whatever was to be heard is not anymore.
    fn end(&mut self) {
        self.over = self.over.max(self.id);
        self.sound.clear();
        (self.out, self.then, self.last) = (None, None, false);
        self.voice = None;
    }

    fn does(&mut self, d: Do) {
        match d {
            Do::Hush => {
                self.end();
                self.says = true; // so that it is told in any case
                self.told(false);
            }
            Do::Speak { text, rate, rings } => {
                self.end();
                self.sound.extend(ring(rings));
                self.then = (!text.is_empty()).then_some((text, rate));
                self.last = true;
                self.told(true);
            }
            Do::Play { id, pcm, last, rings } => {
                if id <= self.over {
                    return;
                }
                if id != self.id {
                    self.end();
                    self.id = id;
                    self.sound.extend(ring(rings));
                }
                let pcm = from_base64(&pcm).unwrap_or_default();
                self.sound.extend(pcm.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b) as f32 / 32768.0));
                self.last |= last;
                if !self.sound.is_empty() {
                    self.told(true);
                }
            }
        }
    }

    fn goes_on(&mut self) {
        if self.out.is_none() && !self.sound.is_empty() {
            match Out::open() {
                Some(o) => self.out = Some(o),
                // Without a loudspeaker nobody hears anything, and the answer is on the screen as well.
                None => self.sound.clear(),
            }
        }
        let still = match &mut self.out {
            Some(o) => o.fill(&mut self.sound).unwrap_or_else(|| {
                // It was unplugged. The next round opens the one that is the usual one now.
                self.out = None;
                !self.sound.is_empty()
            }),
            None => false,
        };
        if still || !self.last {
            return;
        }
        self.out = None;
        if let Some((text, rate)) = self.then.take() {
            self.voice = Voice::speak(&text, rate);
        }
        if self.voice.as_mut().is_some_and(|v| !v.done()) {
            return;
        }
        self.voice = None;
        self.last = false;
        self.over = self.over.max(self.id);
        self.told(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_rings_softly() {
        let r = ring(2);
        assert!(r.len().abs_diff(63_600) < 2);
        let top = |a: &[f32]| a.iter().fold(0f32, |m, v| m.max(v.abs()));
        assert!(top(&r) > 0.12 && top(&r) < 0.3, "{}", top(&r));
        assert!(top(&r[..1000]) < 1e-6 && top(&r[30_000..32_000]) < 0.02, "it is quiet before, and nearly quiet in between");
    }
}
