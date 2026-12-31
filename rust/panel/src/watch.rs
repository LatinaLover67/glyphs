//! Looks at a screen, for as long as a task goes on. Only single pictures that somebody asks for leave this process.
//!
//! Where the pictures come from is up to the system, in `see`. What it is asked is the same everywhere.
use crate::{
    see::WAYS,
    still::{self, Box2, Part, Settling},
    wire::{self, Ask, answer, asked, base64},
};
use serde_json::{Value, json};
use std::{
    sync::mpsc::{self, RecvTimeoutError},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub type Seen<T> = Result<T, Box<dyn std::error::Error>>;
/// One way to look at the screen, and what is said about it.
pub type Way = (&'static str, fn(Box2) -> Seen<Box<dyn Source>>);

fn day() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

pub trait Source {
    /// True when there is a new picture.
    fn look(&mut self) -> Seen<bool>;
    fn size(&self) -> (i32, i32);
    /// The whole screen, much smaller or as it is: enough to compare.
    fn glance(&mut self) -> Seen<(Vec<u8>, usize, usize)>;
    /// A piece of the last picture, or of the one that was kept.
    fn read(&mut self, part: Box2, kept: bool) -> Seen<Vec<u8>>;
    fn keep(&mut self) -> Seen<()>;
    /// Since when it has not been able to look at all.
    fn blind(&self) -> Option<Instant> {
        None
    }
    /// What it gives is what is there, also when all of that is black.
    fn sure(&self) -> bool {
        false
    }
    /// So many milliseconds may pass until the next look while nobody waits for anything.
    fn every(&self) -> u64 {
        40
    }
    /// An app fills the screen, and our own windows are below it.
    fn under(&mut self, _: bool) {}
}

struct Eyes {
    area: Box2,
    from: Box<dyn Source>,
    squares: Vec<u8>,
    /// Times of day.
    change: f64,
    big: f64,
    remembers: bool,
    /// Which way it looks. The last one works everywhere, and every look costs something.
    way: usize,
}

impl Eyes {
    fn open(area: Box2) -> Result<Self, String> {
        let mut why = String::new();
        for (way, (name, open)) in WAYS.iter().enumerate() {
            // For the tests, where only one of them would ever be tried.
            if way + 1 < WAYS.len() && std::env::var("GLYPHS_EYES").is_ok_and(|e| e == "plain") {
                continue;
            }
            let mut eyes = match open(area) {
                Ok(from) => Self { area, from, squares: Vec::new(), change: 0.0, big: 0.0, remembers: false, way },
                Err(e) => {
                    why = format!("{why} {e}");
                    continue;
                }
            };
            // Some give an empty picture first. A screen on which there is truly nothing is rare enough to look twice.
            for _ in 0..40 {
                eyes.look();
                if eyes.squares.iter().any(|&s| s > 0) || !eyes.squares.is_empty() && eyes.from.sure() {
                    eprintln!("see: {name}");
                    return Ok(eyes);
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            why = format!("{why} It only gave black.");
        }
        Err(format!("No picture of the screen.{why}"))
    }
    fn slow(&self) -> bool {
        WAYS.len() > 1 && self.way + 1 == WAYS.len()
    }

    fn look(&mut self) {
        if !self.from.look().unwrap_or(false) {
            // An old picture must not be taken for the screen of now. The card may have let go of it for good.
            let gone = self.from.blind().is_some_and(|t| t.elapsed() > Duration::from_millis(1500));
            let (name, open) = WAYS[WAYS.len() - 1];
            let Some(mut other) = (gone && !self.slow()).then(|| open(self.area).ok()).flatten() else { return };
            if !other.look().unwrap_or(false) || !other.glance().is_ok_and(|(all, ..)| all.iter().any(|&b| b > 0)) {
                return;
            }
            eprintln!("see: from now on {name}");
            (self.from, self.way, self.remembers) = (other, WAYS.len() - 1, false);
        }
        let Ok((data, w, h)) = self.from.glance() else { return };
        let (next, now) = (still::squares(&data, w, h), day());
        let n = if self.squares.is_empty() { usize::MAX } else { still::changed(&self.squares, &next) };
        if n > 3 {
            self.change = now;
        }
        if n > still::BIG {
            self.big = now;
        }
        self.squares = next;
    }

    fn grab(&mut self, ask: &Ask) -> Result<Value, String> {
        let t = Instant::now();
        let (region, frame, hide): (Part, Part, Vec<Part>) = (ask.as_a("region")?, ask.as_a::<Size>("frame")?.into(), ask.as_a("hide")?);
        self.from.under(ask.yes("under"));
        self.look();
        let (sw, sh) = self.from.size();
        let on = |v: f64, all: i32| (v * all as f64).round() as i32;
        let r = Box2 { x: on(region.x, sw), y: on(region.y, sh), w: on(region.width, sw).max(8), h: on(region.height, sh).max(8) };
        let (w, h) = (frame.width as usize, frame.height as usize);
        if !(8..=8192).contains(&w) || !(8..=8192).contains(&h) {
            return Err("a picture of that size cannot be made".into());
        }
        let there = r.within(sw, sh);
        let data = self.from.read(there, false).map_err(|e| e.to_string())?;
        let mut out = still::frame(&data, there, r, w, h);
        for part in hide {
            still::paint_over(&mut out, w, h, r, part, sw, sh);
        }
        if !ask.yes("passing") {
            self.from.keep().map_err(|e| e.to_string())?;
            self.remembers = true;
        }
        let jpeg = still::jpeg(&out, w, h, ask.number("quality"))?;
        Ok(json!({ "jpeg": base64(&jpeg), "width": w, "height": h, "tookMs": t.elapsed().as_secs_f64() * 1000.0 }))
    }

    fn drift(&mut self, fx: f64, fy: f64) -> Result<f64, String> {
        if !self.remembers {
            return Ok(0.0);
        }
        self.look();
        let (w, h) = self.from.size();
        let size = (w / 640).max(1);
        let spot = Box2 { x: (fx * w as f64) as i32 - 9 * size, y: (fy * h as f64) as i32 - 9 * size, w: 19 * size, h: 19 * size }.within(w, h);
        let (then, now) = (self.from.read(spot, true).map_err(|e| e.to_string())?, self.from.read(spot, false).map_err(|e| e.to_string())?);
        Ok(still::drift(&then, &now, spot.w as usize, spot.h as usize, size as usize))
    }
}

#[derive(serde::Deserialize)]
struct Size {
    width: f64,
    height: f64,
}
impl From<Size> for Part {
    fn from(s: Size) -> Self {
        Self { x: 0.0, y: 0.0, width: s.width, height: s.height }
    }
}

pub fn run() {
    let (to, from) = mpsc::channel::<Ask>();
    std::thread::spawn(move || asked(|a| to.send(a).is_ok()));
    wire::tell(&json!({ "t": "ready" }));
    let mut eyes: Option<Eyes> = None;
    let mut waiting: Vec<(u64, Settling, f64)> = Vec::new();
    loop {
        let ask = match &eyes {
            None => from.recv().map_err(|_| RecvTimeoutError::Disconnected),
            // Without a graphics card every look costs something.
            Some(e) => {
                let every = if e.slow() { 150 } else { e.from.every() };
                from.recv_timeout(Duration::from_millis(if waiting.is_empty() {
                    every
                } else if every < 150 {
                    12
                } else {
                    30
                }))
            }
        };
        match ask {
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
            Ok(ask) => match (ask.t.as_str(), &mut eyes) {
                ("start", _) => {
                    eyes = None;
                    #[cfg(target_os = "linux")]
                    crate::see::given(ask.with.get("source"));
                    let done = ask.as_a::<Part>("area").and_then(|a| Eyes::open(Box2 { x: a.x.round() as i32, y: a.y.round() as i32, w: a.width.round() as i32, h: a.height.round() as i32 }));
                    answer(ask.id, done.map(|e| eyes = Some(e)).map(|()| Value::Null));
                }
                ("stop", _) => {
                    eyes = None;
                    answer(ask.id, Ok(Value::Null));
                }
                (_, None) => answer(ask.id, Err("Screen capture is not running.".into())),
                ("grab", Some(e)) => answer(ask.id, e.grab(&ask)),
                ("drift", Some(e)) => answer(ask.id, e.drift(ask.number("fx"), ask.number("fy")).map(Value::from)),
                ("settle", Some(_)) => match serde_json::from_value(Value::Object(ask.with)) {
                    Ok(o) => waiting.push((ask.id, o, day())),
                    Err(e) => answer(ask.id, Err(e.to_string())),
                },
                (t, _) => answer(ask.id, Err(format!("there is no {t}"))),
            },
        }
        let Some(e) = &mut eyes else {
            for (id, ..) in waiting.drain(..) {
                answer(id, Ok(Value::Bool(false)));
            }
            continue;
        };
        e.look();
        waiting.retain(|(id, o, begun)| match still::at_rest(o, *begun, day(), e.change, e.big) {
            Some(over) => {
                answer(*id, Ok(Value::Bool(over)));
                false
            }
            None => true,
        });
    }
}
