//! Movement, with the same curves as in CSS.
use std::cell::Cell;

pub type Curve = [f64; 4];
pub const OUT: Curve = [0.22, 1.0, 0.36, 1.0];
pub const AWAY: Curve = [0.5, 0.0, 0.9, 0.5];
pub const SETTLE: Curve = [0.3, 1.36, 0.5, 1.0];

thread_local! {
    /// The user wants nothing to move.
    static STILL: Cell<bool> = const { Cell::new(false) };
}
pub fn still() -> bool {
    STILL.get()
}
pub fn set_still(on: bool) {
    STILL.set(on);
}

pub fn ease([x1, y1, x2, y2]: Curve, x: f64) -> f32 {
    // Without movement it is there from the first moment.
    if x < 0.0 || (x == 0.0 && !still()) {
        return 0.0;
    }
    if x >= 1.0 || still() {
        return 1.0;
    }
    let at = |a: f64, b: f64, t: f64| 3.0 * a * t * (1.0 - t).powi(2) + 3.0 * b * t * t * (1.0 - t) + t.powi(3);
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..24 {
        let mid = (low + high) / 2.0;
        if at(x1, x2, mid) < x { low = mid } else { high = mid }
    }
    at(y1, y2, (low + high) / 2.0) as f32
}

/// Says no: a shake that dies out.
pub fn shaken(t: f64) -> f32 {
    const AT: [f32; 7] = [0.0, -7.0, 6.0, -4.0, 3.0, -1.0, 0.0];
    if still() || !(0.0..0.38).contains(&t) {
        return 0.0;
    }
    let p = ease([0.0, 0.0, 0.58, 1.0], t / 0.38) * 6.0;
    let i = (p as usize).min(5);
    AT[i] + (AT[i + 1] - AT[i]) * (p - i as f32)
}

/// Goes from one value to another.
#[derive(Clone, Copy)]
pub struct Way {
    pub from: f32,
    pub to: f32,
    pub at: f64,
    pub time: f64,
    pub curve: Curve,
}

impl Way {
    pub fn new(v: f32, time: f64, curve: Curve) -> Self {
        Self { from: v, to: v, at: -99.0, time, curve }
    }
    pub fn now(&self, now: f64) -> f32 {
        self.from + (self.to - self.from) * ease(self.curve, (now - self.at) / self.time)
    }
    pub fn aim(&mut self, to: f32, now: f64) {
        if to != self.to {
            (self.from, self.to, self.at) = (self.now(now), to, now);
        }
    }
    pub fn moving(&self, now: f64) -> bool {
        !still() && self.from != self.to && now - self.at < self.time
    }
}
