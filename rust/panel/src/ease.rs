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
    if x <= 0.0 {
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
