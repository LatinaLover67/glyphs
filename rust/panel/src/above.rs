//! When what draw.rs paints is shown over the screen. How a system shows it is in `over`.
//!
//! In: {"id":1,"t":"over","event":{…}} and {"id":2,"t":"protect","on":true}, which says whether that worked.
use crate::{
    draw::{Event, Over, Patch},
    wire::{Ask, answer},
};
use serde_json::{Value, json};
use std::{sync::mpsc::Receiver, time::Instant};

/// Small windows that clicks go through, one for each picture.
pub trait Panes {
    /// Pictures and recordings of the screen may not show them. False when that does not work.
    fn protect(&mut self, on: bool) -> Result<bool, String>;
    /// These and no others, from the bottom to the top.
    fn show(&mut self, patches: Vec<Patch>) -> Result<(), String>;
    /// Waits for the next picture of the screen.
    fn settle(&mut self);
}

pub struct Above<P> {
    pub panes: P,
    news: Receiver<Ask>,
    start: Instant,
    paint: Over,
    due: Option<f64>,
}

impl<P: Panes> Above<P> {
    pub fn new(panes: P, news: Receiver<Ask>) -> Self {
        Self { panes, news, start: Instant::now(), paint: Over::new(), due: None }
    }

    pub fn take(&mut self, a: Ask) {
        let now = self.start.elapsed().as_secs_f64();
        let done = match a.t.as_str() {
            "over" => a.as_a::<Event>("event").map(|e| {
                self.paint.take(e, now);
                self.due = Some(now);
                Value::Null
            }),
            "protect" => self.panes.protect(a.yes("on")).map(|ok| json!(ok)),
            t => Err(format!("{t} is not known here")),
        };
        answer(a.id, done);
    }

    /// Does what is due, and says after how many seconds there is something to do again.
    pub fn tick(&mut self) -> Option<f64> {
        while let Ok(a) = self.news.try_recv() {
            self.take(a);
        }
        let now = self.start.elapsed().as_secs_f64();
        if self.due.is_some_and(|d| now >= d) {
            let (patches, next) = self.paint.frame(now);
            if let Err(e) = self.panes.show(patches) {
                eprintln!("draw: {e}");
            }
            // On a fast screen some of its pictures are left out.
            self.due = next.map(|n| now + n.max(0.007));
            if next == Some(0.0) {
                self.panes.settle();
            }
        }
        self.due.map(|d| (d - self.start.elapsed().as_secs_f64()).max(0.0))
    }
}
