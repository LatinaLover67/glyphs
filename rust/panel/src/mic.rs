//! Open microphones, each on a thread of its own. It tells when sound arrives, and when it does not anymore.
//! How a system gives sound is in `line`.
use crate::{
    ear::{Clean, Piece},
    line,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::Sender,
};

pub enum Sound {
    Opened { label: String, device: String },
    /// 16 kHz, and how loud it was at the microphone.
    Piece(Piece),
    /// It did not open, or it is gone.
    Over(String),
}

#[derive(Clone)]
pub enum Want {
    /// The one with this number, or the usual one when it is not there. Empty: the usual one.
    Chosen(String),
    /// Another one than these.
    Spare(Vec<String>),
}

pub struct Input {
    pub id: String,
    pub name: String,
    pub bluetooth: bool,
}

/// What the computer plays is not what somebody says, and opening a Bluetooth microphone would spoil the music in it.
const NO_SPARE: [&str; 14] = [
    "stereo mix", "stereomix", "what u hear", "wave out", "waveout", "loopback", "virtual", "vb-audio", "cable out", "cable in", "streaming microphone", "bluetooth", "hands-free", "handsfree",
];

impl Input {
    /// Whether it may help out without anybody having chosen it.
    pub fn helps(&self) -> bool {
        !self.bluetooth && !NO_SPARE.iter().any(|n| self.name.to_lowercase().contains(n))
    }
}

/// Changes when a microphone comes or goes, or another one becomes the usual one.
pub fn inputs_now() -> String {
    std::iter::once(line::usual()).chain(line::inputs().into_iter().map(|i| i.id)).collect::<Vec<_>>().join("\n")
}

/// A sound file as if it were a microphone, for the tests: 16 bits, one channel, 48 kHz. After it there is silence.
fn hear_file(path: &str, noise: bool, stop: &AtomicBool, to: &mut dyn FnMut(Sound) -> bool) -> Result<(), String> {
    let all = std::fs::read(path).map_err(|_| "NotFoundError: There is no microphone.".to_string())?;
    if !to(Sound::Opened { label: "A file".into(), device: "file".into() }) {
        return Ok(());
    }
    let (mut clean, begun, mut at, mut wanted) = (Clean::new(noise), std::time::Instant::now(), 0usize, true);
    let sound = all.get(44..).unwrap_or_default().as_chunks::<2>().0;
    while wanted && !stop.load(Ordering::Relaxed) {
        std::thread::sleep(std::time::Duration::from_millis(10));
        let until = (begun.elapsed().as_secs_f64() * 48_000.0) as usize;
        let part: Vec<f32> = (at..until).map(|i| sound.get(i).map_or(0.0, |b| i16::from_le_bytes(*b) as f32 / 32768.0)).collect();
        at = until;
        clean.push(&part, |p| wanted &= to(Sound::Piece(p)));
    }
    Ok(())
}

/// Closes with the last one who holds it.
pub struct Open(Arc<AtomicBool>);
impl Drop for Open {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

pub fn listen(want: Want, noise: bool, id: u64, to: Sender<(u64, Sound)>, file: Option<String>) -> Open {
    let stop = Arc::new(AtomicBool::new(false));
    let mine = stop.clone();
    std::thread::spawn(move || {
        let mut tell = |s| to.send((id, s)).is_ok();
        let done = match (&file, &want) {
            (Some(f), Want::Chosen(_)) => hear_file(f, noise, &mine, &mut tell),
            _ => line::hear(&want, noise, &mine, &mut tell),
        };
        let _ = to.send((id, Sound::Over(done.err().unwrap_or_default())));
    });
    Open(stop)
}
