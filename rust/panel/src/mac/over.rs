//! Shows on a Mac what draw.rs paints: over each screen lies a window that clicks go through, and in it a layer for each
//! picture. The windows count in points, and the pictures are as sharp as the sharpest screen.
use super::{
    cf::{self, CGRect},
    sheet::{self, Event, Hears, Kind, Sheet, at_once, put},
};
use crate::{
    above::{self, Above},
    draw::Patch,
    wire::{Ask, asked, tell},
};
use objc2::rc::Retained;
use objc2_foundation::{NSPoint, NSRect, NSSize};
use objc2_quartz_core::{CALayer, CATransaction};
use serde_json::json;
use std::{
    rc::Rc,
    sync::{
        atomic::{AtomicU32, Ordering},
        mpsc::channel,
    },
    time::{Duration, Instant},
};

/// So many pixels of a picture are one point, as a float.
static SHARP: AtomicU32 = AtomicU32::new(0);

struct Panes {
    over: Vec<(CGRect, Sheet)>,
    shown: Vec<(Retained<CALayer>, Patch)>,
    private: bool,
    last: Instant,
}

impl Panes {
    /// One window for each screen, as they are now.
    fn fit(&mut self) -> Result<(), String> {
        let all: Vec<CGRect> = cf::displays().iter().map(|d| d.at).collect();
        if self.over.iter().map(|o| o.0).eq(all.iter().copied()) {
            return Ok(());
        }
        for (layer, _) in self.shown.drain(..) {
            layer.removeFromSuperlayer();
        }
        self.over.drain(..).for_each(|o| o.1.show(false));
        for at in all {
            let s = Sheet::new(Kind::Over, "Glyphs", at)?;
            s.protect(self.private);
            self.over.push((at, s));
        }
        Ok(())
    }
}

impl above::Panes for Panes {
    fn protect(&mut self, on: bool) -> Result<bool, String> {
        self.private = on;
        self.over.iter().for_each(|o| o.1.protect(on));
        Ok(true)
    }

    fn show(&mut self, patches: Vec<Patch>) -> Result<(), String> {
        if self.shown.is_empty() {
            if patches.is_empty() {
                return Ok(());
            }
            self.fit()?;
            self.over.iter().for_each(|o| o.1.show(true));
        }
        let k = f32::from_bits(SHARP.load(Ordering::SeqCst)).max(1.0) as f64;
        let mut old = std::mem::take(&mut self.shown);
        at_once(|| {
            for (i, p) in patches.into_iter().enumerate() {
                let Some((at, sheet)) = self.over.get(p.key.0 as usize) else { continue };
                let (layer, was) = match old.iter().position(|o| o.1.key == p.key) {
                    Some(n) => {
                        let (layer, was) = old.swap_remove(n);
                        (layer, Some(was))
                    }
                    None => {
                        let layer = CALayer::new();
                        sheet.layer().addSublayer(&layer);
                        (layer, None)
                    }
                };
                let (w, h) = (p.image.width() as f64 / k, p.image.height() as f64 / k);
                let same = was.as_ref().is_some_and(|w| Rc::ptr_eq(&w.image, &p.image));
                if !same {
                    put(&layer, &p.image);
                }
                if !same || was.is_some_and(|w| (w.x, w.y) != (p.x, p.y)) {
                    // Layers count from below.
                    let place = NSPoint::new(p.x as f64 / k - at.x, at.height - (p.y as f64 / k - at.y) - h);
                    layer.setFrame(NSRect::new(place, NSSize::new(w, h)));
                }
                layer.setOpacity(p.opacity);
                layer.setZPosition(i as f64);
                self.shown.push((layer, p));
            }
            old.iter().for_each(|o| o.0.removeFromSuperlayer());
        });
        if self.shown.is_empty() {
            self.over.iter().for_each(|o| o.1.show(false));
        }
        Ok(())
    }

    fn settle(&mut self) {
        CATransaction::flush();
        std::thread::sleep(Duration::from_millis(15).saturating_sub(self.last.elapsed()));
        self.last = Instant::now();
    }
}

struct Ears(Above<Panes>);

impl Hears for Ears {
    fn hear(&mut self, _: Event) -> bool {
        true
    }
    fn tick(&mut self) -> Option<u64> {
        self.0.tick().map(|s| (s * 1000.0) as u64)
    }
}

/// The app says where things are in points. The pictures are painted for the sharpest screen.
fn sharpened(mut a: Ask) -> Ask {
    let k = cf::sharpness();
    if let Some(on) = a.with.get_mut("event").and_then(|e| e.get_mut("on")).filter(|on| on.is_object()) {
        SHARP.store(k.to_bits(), Ordering::SeqCst);
        for side in ["x", "y", "width", "height"] {
            on[side] = json!((on[side].as_f64().unwrap_or(0.0) * k as f64).round() as i64);
        }
        on["scale"] = json!(k);
    }
    a
}

pub fn run() -> Result<(), String> {
    sheet::begin(None)?;
    let (to, news) = channel::<Ask>();
    sheet::listen(Ears(Above::new(Panes { over: Vec::new(), shown: Vec::new(), private: true, last: Instant::now() }, news)));
    std::thread::spawn(move || {
        asked(|a| {
            let there = to.send(sharpened(a)).is_ok();
            sheet::news(());
            there
        });
        // The app is gone.
        sheet::quit();
    });
    tell(&json!({ "t": "ready" }));
    sheet::run();
    Ok(())
}
