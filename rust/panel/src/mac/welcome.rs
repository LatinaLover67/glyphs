//! The first steps on a Mac: the same pages that the installer has on Windows, in a window without a frame. What is chosen
//! goes to the app that has opened it, see app/setup.rs.
use super::{
    cf::{self, CGRect},
    sheet::{self, Event, Hears, Kind, Sheet},
};
use crate::install::{Flow, H, ROOM, Todo, W, first};
use std::{
    io::{BufRead, Write},
    time::Instant,
};

enum Wish {
    Line(String),
    /// The app has gone.
    Lost,
}

struct Pages {
    flow: Flow,
    sheet: Sheet,
    start: Instant,
    /// It is on its way out.
    ending: bool,
    drawn: f64,
    moving: bool,
}

impl Pages {
    fn draw(&mut self) {
        self.drawn = self.start.elapsed().as_secs_f64();
        self.moving = self.flow.frame(self.drawn);
        self.sheet.lay(self.flow.view.picture(), 1.0);
    }

    /// Does what the pages have asked for.
    fn act(&mut self) {
        for t in std::mem::take(&mut self.flow.todo) {
            match t {
                Todo::Say(what) => {
                    let mut out = std::io::stdout().lock();
                    let _ = writeln!(out, "{what}").and_then(|()| out.flush());
                }
                Todo::Start => _ = std::env::current_exe().and_then(|exe| std::process::Command::new(exe).arg("app").spawn()),
                Todo::Web => _ = super::pc::open("https://getglyphs.vercel.app/privacy"),
                Todo::Raise => self.sheet.front(true),
                Todo::Shrink => self.sheet.win.miniaturize(None),
                Todo::End if !self.ending => {
                    self.flow.view.appear(false, 0.97);
                    (self.ending, self.moving) = (true, true);
                }
                _ => {}
            }
        }
        if self.ending && self.flow.view.gone() {
            sheet::quit();
        }
    }
}

impl Hears for Pages {
    fn hear(&mut self, e: Event) -> bool {
        self.moving = true;
        let on = |(x, y): sheet::P| (x - ROOM, y - ROOM);
        match e {
            Event::Moved(p) => {
                let (x, y) = on(p);
                self.flow.view.moved(x, y);
            }
            Event::Left => self.flow.view.left(),
            Event::Down(p, _) => {
                let (x, y) = on(p);
                if !self.flow.view.press(x, y) {
                    self.sheet.drag();
                }
            }
            Event::Up(p) => {
                let (x, y) = on(p);
                if let Some(h) = self.flow.view.release(x, y) {
                    self.flow.hit(h);
                }
            }
            Event::Wheel(by) => self.flow.view.wheel(-by),
            Event::Key(vk, name) => self.flow.key(vk, &name, sheet::held(0x10)),
            Event::Fit => {
                let k = self.sheet.k();
                if k != self.flow.view.letters.k {
                    self.flow.view.scale(k);
                }
            }
            Event::Close => self.flow.close(),
            Event::News(w) => match w.downcast::<Wish>().map(|w| *w) {
                Ok(Wish::Line(l)) => self.flow.heard(&l),
                Ok(Wish::Lost) if !self.ending => self.flow.lost(),
                _ => {}
            },
            _ => {}
        }
        true
    }

    fn tick(&mut self) -> Option<u64> {
        self.act();
        if self.moving && self.start.elapsed().as_secs_f64() - self.drawn > 0.007 {
            self.draw();
            self.act();
        }
        self.moving.then_some(8)
    }
}

pub fn run(dir: &std::path::Path, dark: bool) -> Result<(), String> {
    sheet::begin(None)?;
    let p = cf::mouse();
    let a = sheet::free(p.x, p.y).ok_or("There is no screen.")?;
    let (w, h) = ((W + 2.0 * ROOM).ceil() as f64, (H + 2.0 * ROOM).ceil() as f64);
    let at = CGRect { x: (a.x + (a.width - w) / 2.0).round(), y: (a.y + (a.height - h) / 2.0).round(), width: w, height: h };
    let sheet = Sheet::new(Kind::Card, "Glyphs", at)?;
    let mut flow = first(dir, sheet.k(), dark);
    flow.view.appear(true, 0.94);
    let mut pages = Pages { flow, sheet, start: Instant::now(), ending: false, drawn: -1.0, moving: true };
    pages.draw();
    pages.sheet.front(true);
    sheet::listen(pages);
    std::thread::spawn(|| {
        for l in std::io::stdin().lock().lines().map_while(Result::ok) {
            sheet::news(Wish::Line(l));
        }
        sheet::news(Wish::Lost);
    });
    sheet::run();
    Ok(())
}
