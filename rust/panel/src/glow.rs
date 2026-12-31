//! The light around a window of glass, and its shadow.
use crate::paint::{Layer, Rect, Rgba, blur, cover};

/// Which pixel, where on the turning wheel, and how much.
type Dot = (u32, u8, u8);
/// The pixels at the edge of a card of this size.
#[derive(Default)]
pub struct Ring(Option<((u32, u32), Vec<Dot>)>);

impl Ring {
    /// The light that runs around the edge while Glyphs works: a sharp line and a soft bloom from one turning wheel of colour.
    pub fn glow(&mut self, card: &mut Layer, radius: f32, ink: Rgba, now: f64, opacity: f32) {
        let (k, size) = (card.k, (card.px.width(), card.px.height()));
        if self.0.as_ref().is_none_or(|r| r.0 != size) {
            let (w, h) = size;
            let all = Rect::new(0.0, 0.0, w as f32 / k, h as f32 / k);
            let full = cover(w, h, all, radius, k);
            let hollow = |by: f32| {
                let inner = cover(w, h, all.inset(by), radius - by, k);
                full.iter().zip(inner).map(|(a, b)| a.saturating_sub(b)).collect::<Vec<u8>>()
            };
            let (sharp, mut bloom) = (hollow(1.5), hollow(7.0));
            blur(&mut bloom, w as usize, h as usize, 1, 7.0 * k);
            let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
            let mut dots = Vec::new();
            for i in 0..sharp.len() {
                let a = 1.0 - (1.0 - sharp[i] as f32 / 255.0) * (1.0 - bloom[i] as f32 / 255.0 * 0.9);
                let a = a * full[i] as f32 / 255.0;
                if a > 0.01 {
                    let (x, y) = ((i as u32 % w) as f32 - cx, (i as u32 / w) as f32 - cy);
                    let turn = x.atan2(-y) / std::f32::consts::TAU; // from the top, clockwise
                    dots.push((i as u32, (turn.rem_euclid(1.0) * 256.0) as u8, (a * 255.0) as u8));
                }
            }
            self.0 = Some((size, dots));
        }
        let (a, c, d) = (ink.turn(-48.0, 1.0, 0.0), ink.turn(42.0, 1.0, 0.08), ink.turn(-80.0, 0.7, 0.0).fade(0.6));
        let stops = [(0.0, a.fade(0.0)), (0.08, a.fade(0.0)), (0.2, a), (0.3, ink), (0.39, c), (0.52, c.fade(0.0)), (0.7, d.fade(0.0)), (0.82, d), (0.94, d.fade(0.0)), (1.0, d.fade(0.0))];
        let wheel: Vec<Rgba> = (0..256)
            .map(|i| {
                let t = i as f32 / 256.0;
                let n = stops.iter().rposition(|s| s.0 <= t).unwrap_or(0).min(stops.len() - 2);
                stops[n].1.mix(stops[n + 1].1, (t - stops[n].0) / (stops[n + 1].0 - stops[n].0))
            })
            .collect();
        let turned = ((now / 3.8).fract() * 256.0) as f32;
        let (whole, part) = (turned as i32, turned.fract());
        let data = card.px.data_mut();
        for &(i, turn, cover) in &self.0.as_ref().expect("made above").1 {
            // Between two steps of the wheel, so that it turns smoothly.
            let at = (turn as i32 - whole).rem_euclid(256) as usize;
            let c = wheel[at].mix(wheel[(at + 255) % 256], part);
            let a = c.3 * cover as f32 / 255.0 * opacity;
            let p = &mut data[i as usize * 4..i as usize * 4 + 4];
            for (n, v) in [c.0, c.1, c.2, 1.0].into_iter().enumerate() {
                p[n] = (v * 255.0 * a + p[n] as f32 * (1.0 - a) + 0.5) as u8;
            }
        }
    }
}

/// Soft shadows around a box, but not under it. Each one: how much larger than the box, how much lower, how soft, how dark.
pub fn shadow(on: &Layer, r: Rect, radius: f32, each: &[(f32, f32, f32, f32)]) -> Vec<u8> {
    let (w, h, k) = (on.px.width(), on.px.height(), on.k);
    let all: Vec<(Vec<u8>, f32)> = each
        .iter()
        .map(|&(grow, down, soft, dark)| {
            let mut c = cover(w, h, r.inset(-grow).moved(0.0, down), radius + grow, k);
            if soft > 0.0 {
                blur(&mut c, w as usize, h as usize, 1, soft * k);
            }
            (c, dark)
        })
        .collect();
    let inside = cover(w, h, r, radius, k);
    let mut ready = vec![0u8; inside.len() * 4];
    for (i, p) in ready.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let left: f32 = all.iter().map(|(c, dark)| 1.0 - c[i] as f32 / 255.0 * dark).product();
        let a = (1.0 - left) * (255 - inside[i]) as f32;
        *p = [(a * 0.031) as u8, (a * 0.055) as u8, (a * 0.086) as u8, (a + 0.5) as u8];
    }
    ready
}
