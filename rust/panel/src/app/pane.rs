//! The panel, for the rest of the program: what it shows, where it is, and that it makes way for the agent.
use super::{desktop, voice::lane};
use crate::{
    app::desktop::Desktop,
    mind::{calls::Point, ui::Rect},
    window,
};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Condvar, Mutex, OnceLock},
    time::Duration,
};

/// So long it may take to step aside. After that a click would land on it.
const ASIDE: Duration = Duration::from_millis(600);

pub trait Around: Send + Sync {
    /// Something was pressed or typed in it.
    fn call(&self, what: &str, with: &[Value]);
    /// Where it is now, in pixels, and whether the keyboard writes into it.
    fn moved(&self, boxes: &[Rect], front: bool);
    /// It came or went.
    fn shown(&self, on: bool);
    fn glass(&self, on: bool);
    /// Somebody has the screen read to them.
    fn reader(&self);
}

#[derive(Default)]
struct Now {
    on: bool,
    front: bool,
    boxes: Vec<Rect>,
    /// Where it takes clicks although nothing of it is to be seen.
    clicks: Vec<Rect>,
    aside: u32,
    /// So often it has stepped aside.
    stepped: u64,
    told: Value,
}

/// What another window does in place of the panel.
pub enum Other {
    Show(bool),
    Hide,
}
type Instead = Box<dyn Fn(Other) + Send + Sync>;

#[derive(Default)]
pub struct Pane {
    other: OnceLock<Instead>,
    s: Mutex<Now>,
    woken: Condvar,
    a: OnceLock<Arc<dyn Around>>,
    answer: Mutex<Option<std::sync::mpsc::Sender<Value>>>,
}

fn touches(boxes: &[Rect], p: Point) -> bool {
    boxes.iter().any(|r| p.x >= r.x - 4.0 && p.y >= r.y - 4.0 && p.x <= r.x + r.width + 4.0 && p.y <= r.y + r.height + 4.0)
}

fn holds(r: &Rect, p: Point, by: f64) -> bool {
    p.x >= r.x - by && p.y >= r.y - by && p.x <= r.x + r.width + by && p.y <= r.y + r.height + by
}
fn beside(boxes: &[Rect], p: Point, screen: Rect) -> Option<Point> {
    let far = |q: &Point| (q.x - p.x).hypot(q.y - p.y);
    let all = boxes.iter().filter(|r| holds(r, p, 4.0)).flat_map(|r| [(r.x - 16.0, p.y), (r.x + r.width + 16.0, p.y), (p.x, r.y - 16.0), (p.x, r.y + r.height + 16.0)]);
    let free = all.map(|(x, y)| Point { x, y }).filter(|q| holds(&screen, *q, -8.0) && !boxes.iter().any(|r| holds(r, *q, 8.0)));
    free.min_by(|a, b| far(a).total_cmp(&far(b)))
}

impl Pane {
    pub fn open(self: &Arc<Self>, a: Arc<dyn Around>) -> Result<(), String> {
        let _ = self.a.set(a.clone());
        let me = self.clone();
        // What is pressed may take a while, and the panel has to go on meanwhile.
        let calls = Mutex::new(lane());
        window::open(Box::new(move |what, with| {
            let args = with.as_array().cloned().unwrap_or_default();
            match what {
                "ready" => a.glass(args.first() == Some(&json!(true))),
                "at" if me.other.get().is_none() => me.at(&args),
                "at" => {}
                "aside" => {
                    me.s.lock().unwrap().stepped += 1;
                    me.woken.notify_all();
                }
                // Whoever records the screen would see it, and the user was promised otherwise.
                "protect" if args == [json!(true), json!(false)] => eprintln!("panel: it could not be kept out of recordings"),
                "protect" | "pong" => {}
                "reader" => a.reader(),
                "test" => _ = me.answer.lock().unwrap().take().map(|to| to.send(args.into_iter().next().unwrap_or_default())),
                _ => {
                    let (a, what) = (a.clone(), what.to_owned());
                    let _ = calls.lock().unwrap().send(Box::new(move || a.call(&what, &args)));
                }
            }
        }))
    }

    fn at(&self, args: &[Value]) {
        let all = |i: usize| -> Vec<Rect> {
            let boxes: Vec<[f64; 4]> = args.get(i).and_then(|b| serde_json::from_value(b.clone()).ok()).unwrap_or_default();
            boxes.into_iter().map(|[x, y, width, height]| Rect { x, y, width, height }).collect()
        };
        let (boxes, front, clicks) = (all(0), args.get(1) == Some(&json!(true)), all(2));
        {
            let mut s = self.s.lock().unwrap();
            (s.front, s.boxes, s.clicks) = (front, boxes, clicks);
        }
        self.report();
    }

    /// Where the other window is.
    pub fn place(&self, boxes: Vec<Rect>, front: bool) {
        {
            let mut s = self.s.lock().unwrap();
            if s.front == front && s.boxes == boxes {
                return;
            }
            (s.front, s.boxes) = (front, boxes);
        }
        self.report();
    }
    /// Another window takes over from now on.
    pub fn give_way(&self, to: Instead) {
        window::news(&json!({ "shown": false }));
        let _ = self.other.set(to);
        if self.visible() {
            self.bring(true);
        }
    }
    fn bring(&self, focus: bool) {
        match self.other.get() {
            Some(o) => o(Other::Show(focus)),
            None => window::news(&json!({ "shown": true, "focus": focus })),
        }
    }
    fn put_away(&self) {
        match self.other.get() {
            Some(o) => o(Other::Hide),
            None => window::news(&json!({ "shown": false })),
        }
    }

    fn report(&self) {
        let (boxes, front) = {
            let s = self.s.lock().unwrap();
            (if s.on { s.boxes.clone() } else { Vec::new() }, s.on && s.front)
        };
        if let Some(a) = self.a.get() {
            a.moved(&boxes, front);
        }
    }

    pub fn visible(&self) -> bool {
        self.s.lock().unwrap().on
    }
    /// Never waits. That is for a moment when nothing can be relied on anymore.
    pub fn was_visible(&self) -> bool {
        self.s.try_lock().is_ok_and(|s| s.on)
    }
    pub fn focused(&self) -> bool {
        let s = self.s.lock().unwrap();
        s.on && s.front
    }
    /// Where it is, in pixels.
    pub fn boxes(&self) -> Vec<Rect> {
        let s = self.s.lock().unwrap();
        if s.on { s.boxes.clone() } else { Vec::new() }
    }

    /// Only what has changed is told.
    pub fn state(&self, state: Value) {
        let mut s = self.s.lock().unwrap();
        if s.told != state {
            window::news(&json!({ "state": state }));
            s.told = state;
        }
    }
    pub fn look(&self, look: &Value) {
        window::news(&json!({ "look": look }));
    }
    pub fn level(&self, v: f64) {
        if self.visible() {
            window::news(&json!({ "level": v }));
        }
    }
    pub fn protect(&self, on: bool) {
        window::news(&json!({ "protect": on }));
    }

    pub fn show(&self, focus: bool) {
        let came = !std::mem::replace(&mut self.s.lock().unwrap().on, true);
        self.bring(focus);
        if let (true, Some(a)) = (came, self.a.get()) {
            a.shown(true);
        }
    }
    pub fn hide(&self) {
        {
            let mut s = self.s.lock().unwrap();
            if !s.on {
                return;
            }
            (s.on, s.front) = (false, false);
        }
        self.put_away();
        self.report();
        if let Some(a) = self.a.get() {
            a.shown(false);
        }
    }

    pub fn let_go(&self) {
        window::news(&json!({ "back": true }));
    }

    /// Fades for one action of the agent, and lets it through. What comes back undoes it.
    pub fn step_aside(self: &Arc<Self>, points: &[Point], d: &Desktop) -> Box<dyn FnOnce() + Send> {
        let mut boxes = self.boxes();
        if !boxes.is_empty() {
            boxes.extend(self.s.lock().unwrap().clicks.iter().copied());
        }
        if !points.iter().any(|p| touches(&boxes, d.pixels(*p))) {
            return Box::new(|| {});
        }
        if self.other.get().is_some() {
            self.put_away();
            let me = self.clone();
            return Box::new(move || {
                super::later::after(220, move || {
                    if me.visible() {
                        me.bring(false);
                    }
                })
                .surely();
            });
        }
        let mut s = self.s.lock().unwrap();
        s.aside += 1;
        let before = s.stepped;
        window::news(&json!({ "aside": true }));
        let (_s, late) = self.woken.wait_timeout_while(s, ASIDE, |s| s.stepped == before).unwrap();
        if late.timed_out() {
            eprintln!("panel: it did not step aside in time");
        }
        let me = self.clone();
        Box::new(move || {
            super::later::after(220, move || {
                let mut s = me.s.lock().unwrap();
                s.aside -= 1;
                if s.aside == 0 {
                    window::news(&json!({ "aside": false }));
                }
            })
            .surely();
        })
    }

    /// Off the screen for the length of one picture. What comes back undoes it.
    pub fn lift(&self) -> Box<dyn FnOnce() + Send> {
        if self.other.get().is_some() {
            return Box::new(|| {});
        }
        let s = self.s.lock().unwrap();
        let before = s.stepped;
        window::news(&json!({ "lift": true }));
        let _s = self.woken.wait_timeout_while(s, ASIDE, |s| s.stepped == before).unwrap();
        Box::new(|| window::news(&json!({ "lift": false })))
    }
    /// The nearest place on the same screen that it does not cover, if it covers this one.
    pub fn beside(&self, p: Point, d: &Desktop) -> Option<Point> {
        let screen = d.at(p)?.pixels;
        beside(&self.boxes(), d.pixels(p), screen).map(|q| d.points(q))
    }

    /// For the app's own tests: where something is, what it says, or to press something.
    pub fn ask(&self, what: &[Value]) -> Value {
        let (tx, rx) = std::sync::mpsc::channel();
        *self.answer.lock().unwrap() = Some(tx);
        window::news(&json!({ "test": what }));
        rx.recv_timeout(Duration::from_secs(5)).unwrap_or_default()
    }

    /// In points.
    pub fn rects(&self) -> Vec<Rect> {
        let d = desktop::now();
        self.boxes().into_iter().map(|r| d.rect_to_points(r)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mouse_leaves_it_on_the_shortest_way() {
        let r = |x, y, width, height| Rect { x, y, width, height };
        let (panel, screen) = (r(100.0, 800.0, 400.0, 190.0), r(0.0, 0.0, 1920.0, 1000.0));
        assert_eq!(beside(&[panel], Point { x: 450.0, y: 950.0 }, screen), Some(Point { x: 516.0, y: 950.0 }));
        assert_eq!(beside(&[panel], Point { x: 300.0, y: 985.0 }, screen), Some(Point { x: 300.0, y: 784.0 }), "below there is no room");
        assert_eq!(beside(&[panel], Point { x: 600.0, y: 900.0 }, screen), None);
    }

    #[test]
    fn a_click_close_by_counts_as_well() {
        let r = [Rect { x: 10.0, y: 10.0, width: 20.0, height: 20.0 }];
        let at = |x, y| touches(&r, Point { x, y });
        assert!(at(7.0, 20.0) && at(34.0, 34.0) && !at(5.0, 20.0) && !at(20.0, 35.0));
    }
}
