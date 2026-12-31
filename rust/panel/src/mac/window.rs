//! The panel on a Mac: a window above all others that is written in while another app stays the one in front.
use super::{
    cf::{self, CGRect},
    clip,
    files::{self, Taken},
    keys::ALT,
    sheet::{self, Event, Hears, Kind, Sheet},
};
use crate::{
    gift::{Given, give},
    panel::{ROOM, Shown, WINDOW},
    stage::{self, Done, EAR, News, Stage, Then},
};
pub use crate::stage::{Ear, say};
use objc2_app_kit::NSEvent;
use objc2_quartz_core::CATransaction;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{io::BufRead, time::Duration};
use tiny_skia::Pixmap;

enum Wish {
    News(Box<News>),
    /// Files were chosen, or a picture was pasted.
    Given(Vec<Given>),
}

/// The panel within this program. It comes back once the panel is there, or could not be made.
pub fn open(ear: Ear) -> Result<(), String> {
    let _ = EAR.set(ear);
    if sheet::is_main() {
        return make();
    }
    let (tx, rx) = std::sync::mpsc::channel();
    dispatch2::DispatchQueue::main().exec_async(move || _ = tx.send(make()));
    rx.recv().unwrap_or_else(|_| Err("The panel did not start.".into()))
}

/// Tells the panel something, in the same words as a line of JSON would. It never happens at once.
pub fn news(what: &Value) {
    match News::deserialize(what) {
        Ok(n) => sheet::news(Wish::News(Box::new(n))),
        Err(e) => eprintln!("news: {e}"),
    }
}

/// The panel as a program of its own.
pub fn run() -> Result<(), String> {
    sheet::begin(None)?;
    make()?;
    std::thread::spawn(|| {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            match serde_json::from_str(&line) {
                Ok(n) => sheet::news(Wish::News(Box::new(n))),
                Err(e) => eprintln!("news: {e}"),
            }
        }
        // The app is gone, so the panel goes too.
        sheet::quit();
    });
    sheet::run();
    Ok(())
}

struct Here(Sheet);

fn edges(r: CGRect) -> [i32; 4] {
    [r.x, r.y, r.x + r.width, r.y + r.height].map(|v| v.round() as i32)
}

impl Stage for Here {
    fn unit(&self, _: f32) -> f32 {
        1.0
    }
    fn frame(&self) -> [i32; 4] {
        edges(self.0.at())
    }
    fn go(&mut self, x: i32, y: i32) -> Done {
        let at = self.0.at();
        self.0.go(CGRect { x: x.into(), y: y.into(), ..at });
        Ok(())
    }
    fn fit(&mut self, x: i32, y: i32, w: i32, h: i32) -> Done {
        self.0.go(CGRect { x: x.into(), y: y.into(), width: w.into(), height: h.into() });
        Ok(())
    }
    fn free(&self, x: i32, y: i32) -> Option<[i32; 4]> {
        sheet::free(x.into(), y.into()).map(edges)
    }
    fn mouse(&self) -> Option<(i32, i32)> {
        let p = cf::mouse();
        Some((p.x.round() as i32, p.y.round() as i32))
    }
    fn pressed(&self) -> bool {
        NSEvent::pressedMouseButtons() & 1 != 0
    }
    fn held(&self, key: i32) -> bool {
        sheet::held(key)
    }
    fn word(&self) -> bool {
        sheet::flags() & ALT != 0
    }
    /// It lies above everything else by itself.
    fn raise(&mut self) {}
    fn show(&mut self, on: bool) {
        self.0.show(on);
    }
    fn paint(&mut self, picture: &Pixmap, solid: f32) -> Done {
        self.0.lay(picture, solid);
        Ok(())
    }
    fn glass(&self) -> bool {
        true
    }
    fn shape(&mut self, s: &Shown, _: f32, strength: f32) -> Done {
        self.0.glass(s.rect, s.radius, strength);
        Ok(())
    }
    fn through(&mut self, on: bool) {
        self.0.through(on);
    }
    /// AppKit does that by itself.
    fn hold(&mut self, _: bool) {}
    fn beam(&mut self, on: bool) {
        self.0.beam(on);
    }
    fn copy(&mut self, text: &str) {
        clip::set_text(text);
    }
    fn protect(&mut self, on: bool) -> bool {
        self.0.protect(on);
        true
    }
    fn settle(&mut self) {
        CATransaction::flush();
        std::thread::sleep(Duration::from_millis(40));
    }
    fn back(&mut self) {
        self.0.let_go();
    }
    fn close(&mut self) -> bool {
        say("panel:hide", json!([]));
        true
    }
}

struct Panel(stage::App<Here>);

fn make() -> Result<(), String> {
    let main = cf::displays().into_iter().next().ok_or("There is no screen.")?;
    let area = sheet::free(main.at.x + main.at.width / 2.0, main.at.y + main.at.height / 2.0).unwrap_or(main.at);
    let (w, h) = (WINDOW.0.ceil() as f64, WINDOW.1.ceil() as f64);
    let at = CGRect { x: (area.x + (area.width - w) / 2.0).round(), y: (area.y + area.height - h + (ROOM - 46.0) as f64).round(), width: w, height: h };
    let sheet = Sheet::new(Kind::Panel, "Glyphs", at)?;
    // Until somebody says otherwise.
    sheet.protect(true);
    let k = sheet.k();
    sheet::listen(Panel(stage::App::new(Here(sheet), k)));
    say("ready", json!([true]));
    std::thread::spawn(|| super::tools::when_read_aloud(|| say("reader", json!([]))));
    Ok(())
}

impl Panel {
    /// What had to wait until everything else was done.
    fn follow(&mut self) {
        let a = &mut self.0;
        while let Some(t) = a.then.pop() {
            match t {
                Then::Front => a.sys.0.front(false),
                Then::Files => files::choose(|all| sheet::news(Wish::Given(all))),
                Then::Paste => match files::pasted() {
                    Taken::Text(t) => a.paste(&t),
                    Taken::Files(all) => give(all),
                    Taken::Nothing => {}
                },
            }
        }
        if a.visible && a.front {
            let ([x, y, high], [left, top, ..]) = (a.caret(), a.sys.frame());
            a.sys.0.caret(CGRect { x: (left + x).into(), y: (top + y).into(), width: 1.0, height: high.into() });
        }
    }
}

impl Hears for Panel {
    fn hear(&mut self, e: Event) -> bool {
        let a = &mut self.0;
        let mut used = true;
        match e {
            Event::Moved(p) => a.mouse_move(p),
            Event::Left => a.gone(),
            Event::Down(p, twice) => a.mouse_down(p, twice),
            Event::Up(p) => {
                if let Some(h) = a.mouse_up(p) {
                    a.act(h);
                }
            }
            Event::Wheel(by) => {
                a.panel.wheel(by);
                a.moving = true;
            }
            Event::Key(vk, _) => used = a.key(vk),
            Event::Text(t) => a.write(&t),
            Event::Focus(on) => a.focus(on),
            Event::Fit => a.check = true,
            Event::Close => say("panel:hide", json!([])),
            Event::Offered(on) => a.offered(on),
            Event::Given(all) => give(all),
            Event::News(n) => match n.downcast::<Wish>().map(|w| *w) {
                Ok(Wish::News(n)) => a.news(*n),
                Ok(Wish::Given(all)) => give(all),
                Err(_) => {}
            },
        }
        self.follow();
        used
    }

    fn tick(&mut self) -> Option<u64> {
        let a = &mut self.0;
        let moving = a.tick(a.sys.0.k());
        // The mouse is asked for its place again and again, because clicks beside what is drawn go to what is behind.
        if moving { Some(6) } else { a.visible.then_some(30) }
    }
}
