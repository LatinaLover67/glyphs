//! Pictures of the screen: smaller, painted over, compared. The same rules as in src/renderer/capture, which other systems use.
use serde::Deserialize;

#[derive(Deserialize, Clone, Copy, Debug, Default)]
pub struct Part {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// A piece of the screen in whole pixels.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Box2 {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Box2 {
    pub fn within(self, w: i32, h: i32) -> Self {
        let (x, y) = (self.x.clamp(0, w), self.y.clamp(0, h));
        Self { x, y, w: (self.x + self.w).clamp(x, w) - x, h: (self.y + self.h).clamp(y, h) - y }
    }
}

pub const COLS: usize = 96;
pub const ROWS: usize = 54;

pub fn grey(p: &[u8]) -> u32 {
    (p[0] as u32 * 29 + p[1] as u32 * 150 + p[2] as u32 * 77) >> 8
}

/// The screen as a few squares, enough to tell whether anything has changed.
pub fn squares(data: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(COLS * ROWS);
    // At most four by four dots of each. More would tell nothing new.
    let dots = |from: usize, to: usize| {
        let (to, step) = (to.max(from + 1), (to.saturating_sub(from) / 4).max(1));
        (from..to).step_by(step)
    };
    for r in 0..ROWS {
        for c in 0..COLS {
            let (mut sum, mut n) = (0, 0);
            for y in dots(r * h / ROWS, (r + 1) * h / ROWS) {
                for x in dots(c * w / COLS, (c + 1) * w / COLS) {
                    sum += grey(&data[(y * w + x) * 4..]);
                    n += 1;
                }
            }
            out.push((sum / n) as u8);
        }
    }
    out
}

/// A blinking caret or a digit of a clock stays below 4. A menu that opens does not.
pub fn changed(a: &[u8], b: &[u8]) -> usize {
    a.iter().zip(b).filter(|(a, b)| a.abs_diff(**b) > 8).count()
}
/// So many of the squares are a menu, a page or a window.
pub const BIG: usize = 40;

#[derive(Deserialize, Clone, Copy, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Settling {
    pub since: f64,
    pub quiet_ms: f64,
    pub max_ms: f64,
    #[serde(default)]
    pub big: bool,
    /// Something small that goes on is no rest either.
    #[serde(default)]
    pub strict: bool,
    /// When a picture was taken. The wait is over at once, and in vain, if anything changes after that.
    #[serde(default)]
    pub kept: Option<f64>,
}

/// See src/services/capture/rest.ts. `None`: not yet.
pub fn at_rest(o: &Settling, begun: f64, now: f64, change: f64, big: f64) -> Option<bool> {
    if let Some(taken) = o.kept {
        // Without a reaction it may still come, until the very end.
        let end = at_rest(&Settling { kept: None, ..*o }, begun, now, change, big).is_some_and(|reacted| reacted || now - begun >= o.max_ms);
        return if change > taken { Some(false) } else { end.then_some(true) };
    }
    let (reacted, waited) = ((if o.big { big } else { change }) >= o.since, now - begun);
    let moved = if o.big {
        big.max(change.min(big + 900.0))
    } else if !o.strict && now - o.since > (2.0 * o.quiet_ms).max(350.0) {
        big
    } else {
        change
    };
    (waited >= o.max_ms || if reacted { now - moved >= o.quiet_ms } else { waited >= o.quiet_ms.max(220.0) }).then_some(reacted)
}

/// Which pixels one pixel is made of, and how much of each.
struct Mix {
    from: usize,
    parts: Vec<f32>,
}

/// Catmull-Rom, as wide as the picture gets smaller, so that small print stays readable.
fn mixes(from: f64, size: f64, there: usize, to: usize) -> Vec<Mix> {
    let scale = size / to as f64;
    let wide = scale.max(1.0);
    let curve = |x: f64| {
        let x = x.abs();
        if x < 1.0 { (1.5 * x - 2.5) * x * x + 1.0 } else if x < 2.0 { ((-0.5 * x + 2.5) * x - 4.0) * x + 2.0 } else { 0.0 }
    };
    (0..to)
        .map(|i| {
            let mid = from + (i as f64 + 0.5) * scale - 0.5;
            let last = there as f64 - 1.0;
            let (a, b) = ((mid - 2.0 * wide).ceil().clamp(0.0, last) as usize, (mid + 2.0 * wide).floor().clamp(0.0, last) as usize);
            let mut parts: Vec<f32> = (a..=b).map(|p| curve((p as f64 - mid) / wide) as f32).collect();
            let sum: f32 = parts.iter().sum();
            if sum.abs() > 1e-6 {
                parts.iter_mut().for_each(|p| *p /= sum);
            }
            Mix { from: a, parts }
        })
        .collect()
}

/// `data` is what there is of the `region`, which lies at `at` in it and may reach beyond the screen. What is beyond stays black.
pub fn frame(data: &[u8], at: Box2, region: Box2, w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 4];
    if at.w == 0 || at.h == 0 {
        return out;
    }
    let (aw, ah) = (at.w as usize, at.h as usize);
    if region.w as usize == w && region.h as usize == h {
        for y in 0..ah {
            let to = ((y as i32 + at.y - region.y) as usize * w + (at.x - region.x) as usize) * 4;
            out[to..to + aw * 4].copy_from_slice(&data[y * aw * 4..][..aw * 4]);
        }
        return out;
    }
    let (sx, sy) = (region.w as f64 / w as f64, region.h as f64 / h as f64);
    // The part of the picture that has something of the screen in it.
    let place = |from: i32, size: i32, region: i32, scale: f64, most: usize| {
        let a = ((from - region) as f64 / scale).round().max(0.0) as usize;
        (a.min(most), (((from + size - region) as f64 / scale).round() as usize).clamp(a.min(most), most))
    };
    let ((x0, x1), (y0, y1)) = (place(at.x, at.w, region.x, sx, w), place(at.y, at.h, region.y, sy, h));
    let across = mixes(x0 as f64 * sx + (region.x - at.x) as f64, (x1 - x0) as f64 * sx, aw, x1 - x0);
    let down = mixes(y0 as f64 * sy + (region.y - at.y) as f64, (y1 - y0) as f64 * sy, ah, y1 - y0);
    let wide = x1 - x0;
    let mut half = vec![0f32; wide * ah * 4];
    let hands = std::thread::available_parallelism().map_or(1, |n| n.get().min(6));
    std::thread::scope(|s| {
        let rows = ah.div_ceil(hands);
        for (to, from) in half.chunks_mut(rows * wide.max(1) * 4).zip(data.chunks(rows * aw * 4)) {
            let across = &across;
            s.spawn(move || {
                for (to, from) in to.chunks_exact_mut(wide.max(1) * 4).zip(from.chunks_exact(aw * 4)) {
                    for (to, m) in to.as_chunks_mut::<4>().0.iter_mut().zip(across) {
                        let mut sum = [0f32; 4];
                        for (p, k) in from[m.from * 4..].as_chunks::<4>().0.iter().zip(&m.parts) {
                            for c in 0..4 {
                                sum[c] += p[c] as f32 * k;
                            }
                        }
                        *to = sum;
                    }
                }
            });
        }
    });
    let half = &half;
    std::thread::scope(|s| {
        let rows = (y1 - y0).div_ceil(hands).max(1);
        for (part, to) in out[y0 * w * 4..y1 * w * 4].chunks_mut(rows * w * 4).enumerate() {
            let down = &down;
            s.spawn(move || {
                let mut line = vec![0f32; wide * 4];
                for (i, to) in to.chunks_exact_mut(w * 4).enumerate() {
                    let m = &down[part * rows + i];
                    line.fill(0.0);
                    for (k, from) in m.parts.iter().zip(half[m.from * wide * 4..].chunks_exact((wide * 4).max(1))) {
                        for (l, f) in line.iter_mut().zip(from) {
                            *l += f * k;
                        }
                    }
                    for (t, l) in to[x0 * 4..x1 * 4].iter_mut().zip(&line) {
                        *t = (l + 0.5) as u8;
                    }
                }
            });
        }
    });
    out
}

/// Private windows are painted over before the picture leaves this process: whole pixels, and two more on every side,
/// because the edge of a window is blended into what lies beside it. `r` is a part of the screen, `sw` by `sh`.
pub fn paint_over(out: &mut [u8], w: usize, h: usize, region: Box2, r: Part, sw: i32, sh: i32) {
    let (kx, ky) = (w as f64 / region.w as f64, h as f64 / region.h as f64);
    let (x, y) = ((r.x * sw as f64 - region.x as f64) * kx, (r.y * sh as f64 - region.y as f64) * ky);
    let (right, bottom) = (x + r.width * sw as f64 * kx, y + r.height * sh as f64 * ky);
    let on = |v: f64, most: usize| v.clamp(0.0, most as f64) as usize;
    let (x0, x1, y0, y1) = (on(x.floor() - 2.0, w), on(right.ceil() + 2.0, w), on(y.floor() - 2.0, h), on(bottom.ceil() + 2.0, h));
    for row in y0..y1 {
        out[(row * w + x0) * 4..(row * w + x1.max(x0)) * 4].fill(0);
    }
}

pub fn jpeg(data: &[u8], w: usize, h: usize, quality: f64) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(w * h / 4);
    let mut e = jpeg_encoder::Encoder::new(&mut out, (quality * 100.0).round().clamp(1.0, 100.0) as u8);
    e.set_sampling_factor(jpeg_encoder::SamplingFactor::R_4_2_0);
    e.encode(data, w as u16, h as u16, jpeg_encoder::ColorType::Bgra).map_err(|e| e.to_string())?;
    Ok(out)
}

/// How much of the small spot around a place has changed: 19 by 19 squares, each `size` pixels wide, in two pictures of it.
pub fn drift(a: &[u8], b: &[u8], w: usize, h: usize, size: usize) -> f64 {
    let (cols, rows) = (w.div_ceil(size), h.div_ceil(size));
    let square = |p: &[u8], c: usize, r: usize| {
        let (mut sum, mut n) = (0, 0);
        for y in r * size..((r + 1) * size).min(h) {
            for x in c * size..((c + 1) * size).min(w) {
                sum += grey(&p[(y * w + x) * 4..]);
                n += 1;
            }
        }
        sum / n.max(1)
    };
    let n = (0..rows).flat_map(|r| (0..cols).map(move |c| (c, r))).filter(|&(c, r)| square(a, c, r).abs_diff(square(b, c, r)) > 24).count();
    n as f64 / (cols * rows).max(1) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(w: usize, h: usize, colour: impl Fn(usize, usize) -> [u8; 4]) -> Vec<u8> {
        (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).flat_map(|(x, y)| colour(x, y)).collect()
    }
    fn at(p: &[u8], w: usize, x: usize, y: usize) -> [u8; 3] {
        let i = (y * w + x) * 4;
        [p[i], p[i + 1], p[i + 2]]
    }

    #[test]
    fn a_picture_keeps_its_place_and_its_size() {
        // The left half is blue, the right one red.
        let p = plain(200, 100, |x, _| if x < 100 { [255, 0, 0, 255] } else { [0, 0, 255, 255] });
        let all = Box2 { x: 0, y: 0, w: 200, h: 100 };
        let same = frame(&p, all, all, 200, 100);
        assert_eq!(same, p);
        let small = frame(&p, all, all, 80, 40);
        assert_eq!((at(&small, 80, 30, 20), at(&small, 80, 50, 20)), ([255, 0, 0], [0, 0, 255]));
        // A small screen leaves a black edge.
        let region = Box2 { x: 0, y: 0, w: 300, h: 200 };
        for (w, h) in [(300, 200), (150, 100)] {
            let f = frame(&p, region.within(200, 100), region, w, h);
            assert_eq!((at(&f, w, w / 6, h / 4), at(&f, w, w / 2, h / 4)), ([255, 0, 0], [0, 0, 255]), "{w}");
            assert_eq!((at(&f, w, w * 5 / 6, h / 4), at(&f, w, w / 6, h * 3 / 4)), ([0; 3], [0; 3]), "{w}");
        }
        // Part of the screen only.
        let region = Box2 { x: 90, y: 10, w: 20, h: 20 };
        let part = plain(20, 20, |x, _| if x < 10 { [255, 0, 0, 255] } else { [0, 0, 255, 255] });
        let f = frame(&part, region, region, 10, 10);
        assert_eq!((at(&f, 10, 2, 5), at(&f, 10, 7, 5)), ([255, 0, 0], [0, 0, 255]));
    }

    #[test]
    fn private_windows_are_black_to_their_edge() {
        let region = Box2 { x: 100, y: 0, w: 400, h: 200 };
        let mut f = vec![255u8; 200 * 100 * 4];
        paint_over(&mut f, 200, 100, region, Part { x: 0.2, y: 0.25, width: 0.2, height: 0.25 }, 1000, 200);
        // 200 to 400 on the screen are 50 to 150 in the picture, and 50 to 100 are 25 to 50.
        assert_eq!((at(&f, 200, 48, 23), at(&f, 200, 151, 51), at(&f, 200, 100, 40)), ([0; 3], [0; 3], [0; 3]));
        assert_eq!((at(&f, 200, 47, 40), at(&f, 200, 152, 40), at(&f, 200, 100, 22), at(&f, 200, 100, 52)), ([255; 3], [255; 3], [255; 3], [255; 3]));
        // One that is not in the picture at all.
        paint_over(&mut f, 200, 100, region, Part { x: 0.9, y: 0.0, width: 0.1, height: 1.0 }, 1000, 200);
        assert_eq!(at(&f, 200, 199, 99), [255; 3]);
    }

    #[test]
    fn changes_are_seen() {
        let grey = plain(384, 216, |_, _| [90, 90, 90, 255]);
        let menu = plain(384, 216, |x, y| if x < 60 && y < 80 { [240, 240, 240, 255] } else { [90, 90, 90, 255] });
        let caret = plain(384, 216, |x, y| if x == 100 && (40..52).contains(&y) { [0, 0, 0, 255] } else { [90, 90, 90, 255] });
        let s = |p: &[u8]| squares(p, 384, 216);
        assert_eq!(changed(&s(&grey), &s(&grey)), 0);
        assert!(changed(&s(&grey), &s(&menu)) > BIG);
        assert!(changed(&s(&grey), &s(&caret)) <= 3);
        assert_eq!(squares(&plain(20, 10, |_, _| [9, 9, 9, 255]), 20, 10).len(), COLS * ROWS, "however small");
        assert_eq!(drift(&grey[..57 * 57 * 4], &grey[..57 * 57 * 4], 57, 57, 3), 0.0);
        assert!(drift(&grey[..57 * 57 * 4], &vec![0; 57 * 57 * 4], 57, 57, 3) > 0.99);
    }

    #[test]
    fn it_waits_until_the_screen_is_at_rest() {
        let o = Settling { since: 1000.0, quiet_ms: 100.0, max_ms: 900.0, big: false, strict: false, kept: None };
        assert_eq!(at_rest(&o, 1000.0, 1100.0, 0.0, 0.0), None, "it may still react");
        assert_eq!(at_rest(&o, 1000.0, 1220.0, 0.0, 0.0), Some(false), "it did not");
        assert_eq!(at_rest(&o, 1000.0, 1100.0, 1050.0, 1050.0), None);
        assert_eq!(at_rest(&o, 1000.0, 1150.0, 1050.0, 1050.0), Some(true));
        assert_eq!(at_rest(&o, 1000.0, 1500.0, 1490.0, 1050.0), Some(true), "something small may go on for ever");
        assert_eq!(at_rest(&Settling { big: true, ..o }, 1000.0, 1220.0, 1210.0, 0.0), Some(false));
        assert_eq!(at_rest(&Settling { strict: true, ..o }, 1000.0, 1500.0, 1490.0, 1050.0), None);
        let taken = Settling { big: true, quiet_ms: 600.0, kept: Some(1300.0), ..o };
        assert_eq!(at_rest(&taken, 1000.0, 1400.0, 1350.0, 1100.0), Some(false), "the picture was too early");
        assert_eq!(at_rest(&taken, 1000.0, 1650.0, 1100.0, 1100.0), None);
        assert_eq!(at_rest(&taken, 1000.0, 1700.0, 1100.0, 1100.0), Some(true));
        assert_eq!(at_rest(&taken, 1000.0, 1700.0, 1100.0, 0.0), None, "nothing big came yet");
        assert_eq!(at_rest(&taken, 1000.0, 1900.0, 1100.0, 0.0), Some(true));
    }

    #[test]
    fn a_jpeg_is_made() {
        let p = plain(64, 48, |x, _| [x as u8 * 4, 100, 50, 255]);
        let j = jpeg(&p, 64, 48, 0.92).unwrap();
        assert_eq!((&j[..2], &j[j.len() - 2..]), (&[0xff, 0xd8][..], &[0xff, 0xd9][..]));
    }
}
