//! The agent's cursor and what it draws, which `glyphs-panel draw` shows. After a while without any of that, there is
//! nothing of it left in memory.
use super::{
    desktop::{Desktop, Display, middle},
    later::{Later, after},
    part::{Kind, Part},
    ports::{Drawing, Over},
    voice::{Lane, lane},
};
use crate::mind::{calls::Point, ui::Rect};
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex, Weak,
    atomic::{AtomicBool, Ordering},
};

const LINGER_MS: u64 = 20_000;

/// How it should look, and whether pictures and recordings of the screen may show it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Looks {
    pub ink: String,
    pub still: bool,
    pub seen: bool,
}

pub trait Around: Send + Sync {
    fn looks(&self) -> Looks;
    fn desktop(&self) -> Desktop;
}

struct Now {
    mode: &'static str,
    drawn: bool,
    closing: Option<Later>,
}

pub struct Drawings {
    part: Arc<Part>,
    a: Arc<dyn Around>,
    s: Mutex<Now>,
    lane: Mutex<Lane>,
    /// Recordings would show them, and the user was promised otherwise. So there are none.
    off: AtomicBool,
    me: Weak<Drawings>,
}

/// On which screen something is, and where on that.
fn placed(e: &Over, desktop: &Desktop) -> (Value, Option<Value>) {
    let mut v = json!(e);
    let at = |p: Point| desktop.at(p);
    let screen = match e {
        Over::Cursor { x, y, .. } | Over::Press { x, y, .. } => at(Point { x: *x, y: *y }),
        Over::Target { rect } => rect.and_then(|r| at(middle(r))),
        Over::Draw { shapes, .. } => shapes.first().and_then(|s| {
            at(match *s {
                Drawing::Arrow { x1: x, y1: y, .. } | Drawing::Circle { x, y, .. } | Drawing::Box { x, y, .. } | Drawing::Text { x, y, .. } => Point { x, y },
            })
        }),
        Over::Typing { .. } | Over::Mode { .. } | Over::Clear => None,
    };
    if let Some(d) = screen {
        let from = d.bounds();
        let shift = |v: &mut Value| {
            for (key, by) in [("x", from.x), ("y", from.y), ("x1", from.x), ("y1", from.y), ("x2", from.x), ("y2", from.y)] {
                if let Some(n) = v[key].as_f64() {
                    v[key] = json!(n - by);
                }
            }
        };
        match e {
            Over::Target { .. } => shift(&mut v["rect"]),
            Over::Draw { .. } => v["shapes"].as_array_mut().into_iter().flatten().for_each(shift),
            _ => shift(&mut v),
        }
    }
    let on = screen.map(|d| place(d, desktop));
    (v, on)
}

fn place(d: &Display, all: &Desktop) -> Value {
    let Rect { x, y, width, height } = d.pixels;
    let n = all.0.iter().position(|o| o.id == d.id).unwrap_or(0);
    json!({ "id": n, "x": x as i64, "y": y as i64, "width": width as i64, "height": height as i64, "scale": d.scale })
}

impl Drawings {
    pub fn new(kind: Kind, a: Arc<dyn Around>) -> Arc<Drawings> {
        Arc::new_cyclic(|me| Drawings { part: Part::new(kind), a, s: Mutex::new(Now { mode: "off", drawn: false, closing: None }), lane: Mutex::new(lane()), off: AtomicBool::new(false), me: me.clone() })
    }

    /// One thing after the other, and nobody waits for it.
    fn then(&self, f: impl FnOnce(&Drawings) + Send + 'static) {
        let me = self.me.clone();
        let _ = self.lane.lock().unwrap().send(Box::new(move || {
            if let Some(d) = me.upgrade() {
                f(&d);
            }
        }));
    }

    pub fn send(&self, e: Over) {
        let e = match e {
            Over::Draw { shapes, .. } if shapes.is_empty() => Over::Clear,
            e => e,
        };
        {
            let mut s = self.s.lock().unwrap();
            match &e {
                Over::Mode { mode } => s.mode = mode,
                Over::Draw { .. } => s.drawn = true,
                Over::Clear => s.drawn = false,
                _ => {}
            }
            let me = self.me.clone();
            s.closing = Some(after(LINGER_MS, move || {
                let Some(d) = me.upgrade() else { return };
                let s = d.s.lock().unwrap();
                if s.mode == "off" && !s.drawn {
                    d.part.end();
                }
            }));
        }
        self.then(move |d| d.show(&e));
    }

    fn show(&self, e: &Over) {
        let (mut v, on) = placed(e, &self.a.desktop());
        if self.off.load(Ordering::SeqCst) {
            return;
        }
        if !self.part.runs() {
            // There is nothing to change as long as there is nothing to see.
            if on.is_none() {
                return;
            }
            self.guard();
            if self.off.load(Ordering::SeqCst) {
                return;
            }
            self.style();
            let mode = self.s.lock().unwrap().mode;
            if mode != "off" {
                self.tell(json!({ "t": "mode", "mode": mode }));
            }
        }
        if let Some(on) = on {
            v["on"] = on;
        }
        self.tell(v);
    }

    fn tell(&self, event: Value) {
        if let Err(e) = self.part.ask("over", json!({ "event": event })) {
            eprintln!("draw: {e}");
        }
    }

    fn style(&self) {
        let l = self.a.looks();
        self.tell(json!({ "t": "style", "ink": l.ink, "still": l.still }));
    }

    fn guard(&self) {
        let hide = !self.a.looks().seen;
        let done = self.part.ask("protect", json!({ "on": hide })) == Ok(json!(true));
        self.off.store(hide && !done, Ordering::SeqCst);
        if hide && !done {
            eprintln!("draw: it could not be kept out of recordings");
            self.part.kill();
        }
    }

    /// Something about how they look has changed.
    pub fn looks(&self) {
        self.off.store(false, Ordering::SeqCst);
        self.then(|d| {
            if d.part.runs() {
                d.guard();
                d.style();
            }
        });
    }

    pub fn end(&self) {
        self.part.end();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_is_put_on_its_screen() {
        let screen = |id: &str, x, width, scale| Display { id: id.into(), primary: x == 0.0, pixels: Rect { x, y: 0.0, width, height: 1000.0 }, scale };
        let d = Desktop(vec![screen("a", 0.0, 2000.0, 2.0), screen("b", 2000.0, 1500.0, 1.5)]);
        let (v, on) = placed(&Over::Cursor { x: 2100.0, y: 50.0, ms: 10.0, label: String::new() }, &d);
        assert_eq!((v["x"].as_f64(), v["y"].as_f64()), (Some(100.0), Some(50.0)));
        assert_eq!(on, Some(json!({ "id": 1, "x": 2000, "y": 0, "width": 1500, "height": 1000, "scale": 1.5 })));
        let arrow = Drawing::Arrow { x1: 2010.0, y1: 1.0, x2: 2020.0, y2: 2.0, label: None };
        let (v, _) = placed(&Over::Draw { shapes: vec![arrow], replace: true }, &d);
        assert_eq!((v["shapes"][0]["x1"].as_f64(), v["shapes"][0]["x2"].as_f64(), v["shapes"][0]["y2"].as_f64()), (Some(10.0), Some(20.0), Some(2.0)));
        let (v, on) = placed(&Over::Target { rect: Some(Rect { x: 2000.0, y: 10.0, width: 100.0, height: 20.0 }) }, &d);
        assert_eq!((v["rect"]["x"].as_f64(), on.is_some()), (Some(0.0), true));
        assert_eq!(placed(&Over::Mode { mode: "working" }, &d), (json!({ "t": "mode", "mode": "working" }), None));
        for e in [Over::Clear, Over::Target { rect: None }, Over::Typing { text: "a".into() }] {
            assert!(serde_json::from_value::<crate::draw::Event>(placed(&e, &d).0).is_ok());
        }
    }
}
