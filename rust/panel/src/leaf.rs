//! How the window with the settings behaves, whatever system it is on. The window itself is a [Frame].
//!
//! In, each with an id: {"t":"set","settings":…,"state":…,"lists":…}, {"t":"look","dark":true,"solid":false,"still":false},
//! {"t":"go","section":"voice"}, {"t":"front"}. Out: {"t":"do","what":"settings:set","with":[…]} with the names the app's own
//! windows use, {"t":"focus"} and {"t":"closed"}.
use crate::{
    field::Step,
    settings::{Key, Settings},
    wire::{Ask, tell},
};
use serde_json::{Value, json};
use std::time::Instant;
use tiny_skia::Pixmap;

/// The names that shortcuts have in the settings. None for a key with a sign on it.
pub fn name_of(vk: u16, beyond: bool) -> Option<String> {
    let known = match vk {
        0x10 => "Shift",
        0x11 if beyond => "ControlRight",
        0x11 => "ControlLeft",
        0x12 if beyond => "AltRight",
        0x12 => "AltLeft",
        0x5b | 0x5c => "Meta",
        0x08 => "Backspace",
        0x09 => "Tab",
        0x0d => "Enter",
        0x13 => "Pause",
        0x1b => "Escape",
        0x20 => "Space",
        0x21 => "PageUp",
        0x22 => "PageDown",
        0x23 => "End",
        0x24 => "Home",
        0x25 => "Left",
        0x26 => "Up",
        0x27 => "Right",
        0x28 => "Down",
        0x2d => "Insert",
        0x2e => "Delete",
        0x91 => "ScrollLock",
        0x70..=0x87 => return Some(format!("F{}", vk - 0x6f)),
        _ => return None,
    };
    Some(known.into())
}

/// The window that a system has for the settings. Keys have the numbers of Windows.
pub trait Frame {
    /// How sharp the screen is. 1 is 100%.
    fn k(&self) -> f32;
    /// So many units of the screen are one point of the page. A Mac counts in points, however sharp the screen is.
    fn unit(&self) -> f32 {
        self.k()
    }
    /// It fills the screen.
    fn large(&self) -> bool;
    /// Light or dark. True when the system blurs what is behind it.
    fn look(&mut self, dark: bool) -> bool;
    fn lay(&mut self, picture: &Pixmap) -> Result<(), String>;
    /// Where the inside of the window begins on the screen.
    fn corner(&self) -> (i32, i32);
    fn copy(&mut self, text: &str);
    fn held(&self, key: i32) -> bool;
    /// A step goes over a whole word.
    fn word(&self) -> bool {
        self.held(0x11)
    }
}

/// What a system may only be asked after everything else, because it answers right away.
pub enum Then {
    Front,
    Paste,
    /// One of the buttons of the window.
    Button(usize),
}

pub struct App<F> {
    pub sys: F,
    pub page: Settings,
    start: Instant,
    pub moving: bool,
    drawn: f64,
    pub visible: bool,
    front: bool,
    pub held: Option<usize>,
    /// The first half of a sign that comes in two.
    high: u16,
    pub then: Vec<Then>,
}

impl<F: Frame> App<F> {
    pub fn new(sys: F) -> Self {
        let page = Settings::new(sys.k());
        Self { sys, page, start: Instant::now(), moving: true, drawn: 0.0, visible: false, front: false, held: None, high: 0, then: Vec::new() }
    }

    pub fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }

    pub fn draw(&mut self) {
        self.drawn = self.now();
        self.moving = self.page.frame(self.drawn);
        if let Err(e) = self.sys.lay(self.page.picture()) {
            eprintln!("draw: {e}");
        }
    }

    /// What was done on the page goes to the app.
    pub fn flush(&mut self) {
        for (what, with) in self.page.out.drain(..) {
            tell(&json!({ "t": "do", "what": what, "with": with }));
        }
    }

    /// Its inside has this size in pixels.
    pub fn fit(&mut self, width: u32, height: u32) {
        if width > 0 && height > 0 {
            let k = self.sys.k();
            self.page.large = self.sys.large();
            self.page.resize(width as f32 / k, height as f32 / k, k);
            self.draw();
        }
    }

    fn look(&mut self, a: &Ask) {
        let dark = a.yes("dark");
        let glass = self.sys.look(dark);
        self.page.look(dark, a.yes("solid") || !glass, a.yes("still"));
    }

    pub fn take(&mut self, a: &Ask) -> std::result::Result<Value, String> {
        self.moving = true;
        match a.t.as_str() {
            "set" => {
                if let Some(v) = a.with.get("state") {
                    self.page.facts.state = v.clone();
                }
                if let Some(Value::Object(new)) = a.with.get("lists") {
                    if !self.page.facts.lists.is_object() {
                        self.page.facts.lists = json!({});
                    }
                    for (key, v) in new {
                        self.page.facts.lists[key] = v.clone();
                    }
                }
                match a.with.get("settings") {
                    Some(v) => self.page.settings(v.clone()),
                    None => self.page.changed(),
                }
            }
            "look" => self.look(a),
            "go" => self.page.go(&a.text("section"), self.now()),
            "front" => self.then.push(Then::Front),
            "test" => return self.test(a),
            t => return Err(format!("{t} is not known here")),
        }
        Ok(Value::Null)
    }

    /// For the app's own tests only.
    fn test(&mut self, a: &Ask) -> std::result::Result<Value, String> {
        let what = a.text("what");
        Ok(match a.text("do").as_str() {
            "names" => json!(self.page.names()),
            "section" => json!(self.page.current()),
            "use" => json!(self.page.use_named(&what)),
            "type" => {
                self.page.write(&what);
                Value::Null
            }
            "enter" => {
                self.page.key(Key::Enter, self.now());
                Value::Null
            }
            "say" => {
                self.page.out.push((what, vec![]));
                Value::Null
            }
            "close" => {
                self.then.push(Then::Button(2));
                Value::Null
            }
            "picture" => {
                self.draw();
                self.page.picture().save_png(what).map_err(|e| e.to_string())?;
                Value::Null
            }
            // Where something is on the screen.
            "at" => {
                let (k, (x, y)) = (self.sys.unit(), self.sys.corner());
                self.page.spot_of(&what).map_or(Value::Null, |r| json!([x + (r.x * k) as i32, y + (r.y * k) as i32, (r.w * k) as i32, (r.h * k) as i32]))
            }
            t => return Err(format!("no test is called {t}")),
        })
    }

    /// `name` is what the key is called in the settings, for a shortcut.
    pub fn key(&mut self, vk: u16, name: &str) -> bool {
        let (ctrl, shift, alt, now) = (self.sys.held(0x11), self.sys.held(0x10), self.sys.held(0x12), self.now());
        self.moving = true;
        if self.page.records() {
            self.page.record(name, ctrl, alt, shift);
            return true;
        }
        if alt && !self.sys.word() {
            return false;
        }
        if self.page.writes() {
            let by = if self.sys.word() { Step::Word } else { Step::Letter };
            match vk {
                0x25 | 0x27 => self.page.edit(vk == 0x25, by, false, shift),
                0x24 | 0x23 => self.page.edit(vk == 0x24, Step::All, false, shift),
                0x08 | 0x2e => self.page.edit(vk == 0x08, by, true, false),
                0x41 | 0x43 | 0x58 | 0x59 | 0x5a if ctrl => {
                    let Some(f) = self.page.field_mut() else { return true };
                    match vk {
                        0x41 => f.all(),
                        0x59 => f.undo(true),
                        0x5a => f.undo(shift),
                        _ => {
                            self.sys.copy(f.selected());
                            if vk == 0x58 && !f.selected().is_empty() {
                                f.insert("");
                            }
                        }
                    }
                }
                0x56 if ctrl => self.then.push(Then::Paste),
                0x09 => self.page.key(Key::Tab(shift), now),
                0x0d => self.page.key(Key::Enter, now),
                0x1b => self.page.key(Key::Escape, now),
                _ => return false,
            }
            return true;
        }
        let key = match vk {
            0x09 => Key::Tab(shift),
            0x0d => Key::Enter,
            0x20 => Key::Space,
            0x1b => Key::Escape,
            0x21 => Key::PageUp,
            0x22 => Key::PageDown,
            0x23 => Key::End,
            0x24 => Key::Home,
            0x25 => Key::Left,
            0x26 => Key::Up,
            0x27 => Key::Right,
            0x28 => Key::Down,
            _ => return false,
        };
        self.page.key(key, now);
        true
    }

    /// A sign from the keyboard, in the halves that Windows sends.
    pub fn unit(&mut self, unit: u16) {
        // What lies beyond the first 65,536 signs comes in two halves.
        if (0xd800..0xdc00).contains(&unit) {
            self.high = unit;
            return;
        }
        let pair = [self.high, unit];
        let units = if (0xdc00..0xe000).contains(&unit) { &pair[..] } else { &pair[1..] };
        let text: String = char::decode_utf16(units.iter().copied()).flatten().collect();
        self.write(&text);
    }

    pub fn write(&mut self, text: &str) {
        for c in text.chars().filter(|c| !c.is_control()) {
            if self.page.writes() {
                self.page.write(c.encode_utf8(&mut [0; 4]));
            } else {
                self.page.letter(c);
            }
        }
        self.moving = true;
    }

    pub fn paste(&mut self, text: &str) {
        self.page.write(text.replace(['\r', '\n'], " ").trim_end());
        self.moving = true;
    }

    pub fn press(&mut self, (x, y): (f32, f32), twice: bool) {
        self.page.press(x, y, twice, self.now());
        self.moving = true;
    }

    pub fn release(&mut self, (x, y): (f32, f32)) {
        self.page.release(x, y, self.now());
        self.moving = true;
    }

    /// The keyboard writes into it now, or no longer.
    pub fn focus(&mut self, on: bool) {
        self.page.front(on);
        (self.front, self.moving) = (on, true);
        if on {
            // Some of it may have changed meanwhile, for example in the settings of the system.
            tell(&json!({ "t": "focus" }));
        }
    }

    /// Where the caret is, and how high it is, for what an input method shows there.
    pub fn caret(&mut self) -> [i32; 3] {
        let ((x, y), k) = (self.page.caret_at(), self.sys.unit());
        [(x * k) as i32, (y * k) as i32, (24.0 * k) as i32]
    }

    /// The user closes it. It is only put away, and the app lets go of it then, which ends it.
    pub fn close(&mut self) {
        self.page.front(false);
        self.visible = false;
        self.flush();
    }

    /// What there is to do again and again. True while something moves, and after how many milliseconds it is due once more.
    pub fn tick(&mut self) -> (bool, Option<u32>) {
        if !self.visible {
            return (false, None);
        }
        let (since, blinks) = (self.now() - self.drawn, self.front && self.page.writes());
        // On a fast screen some of its pictures are left out.
        if self.moving && since > 0.007 || blinks && since > 0.26 {
            self.draw();
        }
        (self.moving, if self.moving { Some(1) } else { blinks.then_some(270) })
    }
}
