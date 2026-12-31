//! The settings on a Mac: a usual window with its three buttons, whose inside is drawn by us.
use super::{
    cf::{self, CGRect},
    clip,
    keys::ALT,
    sheet::{self, Event, Hears, Kind, Sheet},
};
use crate::{
    leaf::{self, Frame, Then},
    settings::{LEAST, SIZE},
    wire::{Ask, answer, asked, tell},
};
use objc2_app_kit::{NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSWindowStyleMask};
use objc2_foundation::NSSize;
use serde_json::json;
use tiny_skia::Pixmap;

struct Here(Sheet);

impl Frame for Here {
    fn k(&self) -> f32 {
        self.0.k()
    }
    fn unit(&self) -> f32 {
        1.0
    }
    fn large(&self) -> bool {
        self.0.win.isZoomed() || self.0.win.styleMask().contains(NSWindowStyleMask::FullScreen)
    }
    fn look(&mut self, dark: bool) -> bool {
        // SAFETY: both names are there for as long as the system is.
        let name = unsafe { if dark { NSAppearanceNameDarkAqua } else { NSAppearanceNameAqua } };
        self.0.win.setAppearance(NSAppearance::appearanceNamed(name).as_deref());
        true
    }
    fn lay(&mut self, picture: &Pixmap) -> Result<(), String> {
        self.0.lay(picture, 1.0);
        Ok(())
    }
    fn corner(&self) -> (i32, i32) {
        let r = self.0.at();
        (r.x.round() as i32, r.y.round() as i32)
    }
    fn copy(&mut self, text: &str) {
        clip::set_text(text);
    }
    fn held(&self, key: i32) -> bool {
        sheet::held(key)
    }
    fn word(&self) -> bool {
        sheet::flags() & ALT != 0
    }
}

struct Page(leaf::App<Here>);

impl Page {
    fn fit(&mut self) {
        let ((w, h), k) = (self.0.sys.0.size(), self.0.sys.k());
        self.0.fit((w as f32 * k).round() as u32, (h as f32 * k).round() as u32);
    }

    fn follow(&mut self) {
        let a = &mut self.0;
        while let Some(t) = a.then.pop() {
            match t {
                Then::Front => {
                    if !std::mem::replace(&mut a.visible, true) {
                        a.draw();
                    }
                    a.sys.0.front(true);
                }
                Then::Paste => a.paste(&clip::text()),
                Then::Button(0) => a.sys.0.win.miniaturize(None),
                Then::Button(1) => a.sys.0.win.zoom(None),
                Then::Button(_) => {
                    a.close();
                    a.sys.0.show(false);
                    // The app lets go of it then, and that ends it.
                    tell(&json!({ "t": "closed" }));
                }
            }
        }
        a.flush();
        if a.page.writes() {
            let ([x, y, high], (left, top)) = (a.caret(), a.sys.corner());
            a.sys.0.caret(CGRect { x: (left + x).into(), y: (top + y).into(), width: 1.0, height: high.into() });
        }
    }
}

impl Hears for Page {
    fn hear(&mut self, e: Event) -> bool {
        let a = &mut self.0;
        let mut used = true;
        match e {
            Event::Moved((x, y)) => {
                a.page.moved(x, y);
                a.moving = true;
                let text = a.page.over_text(x, y);
                a.sys.0.beam(text);
            }
            Event::Left => {
                a.page.left();
                a.moving = true;
            }
            Event::Down((x, y), twice) if a.page.grip(x, y) => {
                a.page.close();
                a.moving = true;
                if twice {
                    a.then.push(Then::Button(1));
                } else {
                    a.sys.0.drag();
                }
            }
            Event::Down(p, twice) => a.press(p, twice),
            Event::Up(p) => a.release(p),
            Event::Wheel(by) => {
                let now = a.now();
                a.page.wheel(-by, now);
                a.moving = true;
            }
            Event::Key(vk, name) => used = a.key(vk, &name),
            Event::Text(t) => a.write(&t),
            Event::Focus(on) => a.focus(on),
            Event::Fit => self.fit(),
            Event::Close => a.then.push(Then::Button(2)),
            Event::News(ask) => {
                if let Ok(ask) = ask.downcast::<Ask>() {
                    let done = a.take(&ask);
                    answer(ask.id, done);
                }
            }
            Event::Offered(_) | Event::Given(_) => {}
        }
        self.follow();
        used
    }

    fn tick(&mut self) -> Option<u64> {
        let (moving, wait) = self.0.tick();
        if moving { Some(8) } else { wait.map(u64::from) }
    }
}

pub fn run() -> Result<(), String> {
    sheet::begin(None)?;
    // In the middle of the screen where the mouse is.
    let p = cf::mouse();
    let a = sheet::free(p.x, p.y).ok_or("There is no screen.")?;
    let (w, h) = (a.width.min(SIZE.0.into()), a.height.min(SIZE.1.into()));
    let at = CGRect { x: (a.x + (a.width - w) / 2.0).round(), y: (a.y + (a.height - h) / 2.0).round(), width: w, height: h };
    let sheet = Sheet::new(Kind::Usual, "Glyphs settings", at)?;
    sheet.win.setContentMinSize(NSSize::new(LEAST.0.into(), LEAST.1.into()));
    let mut page = Page(leaf::App::new(Here(sheet)));
    page.fit();
    sheet::listen(page);
    tell(&json!({ "t": "ready" }));
    std::thread::spawn(|| {
        asked(|a| {
            sheet::news(a);
            true
        });
        // The app is gone, or has let go of it.
        sheet::quit();
    });
    sheet::run();
    Ok(())
}
