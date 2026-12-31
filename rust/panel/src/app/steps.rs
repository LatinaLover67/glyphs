//! How a task does what Claude wants done: every click, every key and every word goes through here, and is looked at
//! before it happens.
use super::{
    engine::{Ahead, Outcome, Run, Typed, both},
    live::Phase,
    ports::{Drawing, Off, Op, Over, Why},
};
use crate::mind::{
    calls::{self, Button, Call, Keys, Kind, Point, Shape, Way},
    clock::now,
    js::{first, len, re},
    keys::{self, Combo, MODIFIERS},
    named::{called, names_of, same_name},
    prefs::Rule,
    risk::{Act, Category, Input, Verdict, assess, follow, is_files, wipes},
    routines::{Touched, count, hit, scene_at},
    story::Move,
    ui::{Element, Rect, Window},
    undo::deed_of,
    view::{Settling, Sight, is_hidden},
};
use std::time::{Duration, Instant};

const NOT_THERE: &str =
    "Refused: undo in a file manager also reaches what the user did elsewhere. Take your steps back by hand: give files their old names and move them back.";
// Three things pictures seldom show. Without a word about them Claude does the same thing again and again.
const AT_END: &str = "That worked: the text cursor is at the end now, even if the picture does not show it. Go on with the next part.";
const SAVED: &str = "Saved, unless a window now asks for a name or shows an error. Do not save again or check it.";
const PASTED: &str = "Pasted. A file manager may take a second to show it. It worked unless a window asks something, so do not refresh or paste again.";
const CLOSED: &str = "That is closed now, unless it asks about something. Do not open it again to check.";
/// Their name says what they do, whatever they look like. A file or a field with the same name can be another one.
const SAYS: [&str; 6] = ["button", "splitbutton", "checkbox", "radio", "switch", "tab"];
/// So long a control may take to come up that is clicked by its name.
const CALLED_MS: u64 = 4000;
/// A window that has shown no control at all by then is not going to.
const NAMELESS_MS: u64 = 1200;

/// After this much calm a screen looks finished.
const CALM_MS: i64 = 150;
/// On a page that is never finished, thinking ahead is only a waste of the plan.
const VAIN: u32 = 2;

/// What came of the moves of one reply so far.
#[derive(Default)]
pub struct Batch {
    pub ran: Vec<(Move, String)>,
    look: bool,
    halted: bool,
    /// Nothing on the screen has changed after the last of them.
    still: bool,
}

/// What is typed into, and where that is.
struct Around {
    front: Option<Window>,
    focused: Option<Element>,
}

impl Around {
    fn app(&self) -> &str {
        self.front.as_ref().map_or("", |f| &f.app)
    }
    fn name(&self) -> &str {
        self.front.as_ref().map(|f| f.name.as_str()).filter(|n| !n.is_empty()).unwrap_or("the active app")
    }
    fn input(&self, effect: &str, selected: bool, act: Act) -> Input {
        Input { app: self.app().into(), title: self.front.as_ref().map_or("", |f| &f.title).into(), declared: Some(effect.into()), selected, act }
    }
}

fn middle(r: Rect) -> Point {
    Point { x: r.x + r.width / 2.0, y: r.y + r.height / 2.0 }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 2.0
}

/// Smallest listed control that contains the point.
fn listed_at(p: Point, o: Option<&Sight>) -> Option<&Element> {
    let holds = |b: Rect| p.x >= b.x && p.y >= b.y && p.x <= b.x + b.width && p.y <= b.y + b.height;
    let size = |b: Rect| b.width * b.height;
    let mut best: Option<&Element> = None;
    for (_, e) in o.map_or(&[][..], |o| &o.elements) {
        if holds(e.bounds) && best.is_none_or(|b| size(e.bounds) < size(b.bounds)) {
            best = Some(e);
        }
    }
    best
}

/// Something to click, the way Claude gave it.
#[derive(Clone, Debug, Default)]
pub struct Click {
    element: Option<String>,
    x: Option<f64>,
    y: Option<f64>,
    button: Button,
    count: f64,
    modifiers: Vec<String>,
    why: String,
    effect: String,
}

fn moves_the_mouse(calls: &[Move]) -> bool {
    calls.iter().any(|c| c.name == "click" || c.name == "drag")
}

impl Run<'_> {
    /// Does what of a reply is not done yet, and waits for the screen to follow. Gives back whether a new look is needed.
    pub fn act(&mut self, calls: &[Move], last: bool) -> Result<bool, Off> {
        let made = std::mem::take(&mut self.batch.ran);
        for (call, text) in &made {
            self.result(call, text);
        }
        let rest = &calls[made.len().min(calls.len())..];
        if let Some(twice) = self.types_again(rest, false) {
            self.batch.halted = true;
            for (i, c) in rest.iter().enumerate() {
                self.result(c, if i == 0 { &twice } else { "Not run: see above." });
            }
            return Ok(true);
        }
        for (i, call) in rest.iter().enumerate() {
            let r = self.go(call, i + made.len() > 0);
            if let Some((call, text)) = self.batch.ran.pop() {
                self.result(&call, &text);
            }
            r?;
        }
        if last {
            self.wait_out()?;
        }
        // After the last moves nobody looks again, so it only matters whether a click did anything.
        if last && !self.opening && !self.batch.halted && !moves_the_mouse(calls) {
            return Ok(true);
        }
        if self.batch.look && self.acted {
            self.batch.still = self.ahead.is_none() && !self.settle(last)?;
        }
        Ok(self.batch.look || self.batch.halted)
    }

    pub fn step(&mut self, call: &Move) -> Result<(), Off> {
        self.go(call, !self.batch.ran.is_empty())
    }

    /// `along`: it is not the first of the reply.
    fn go(&mut self, call: &Move, along: bool) -> Result<(), Off> {
        if self.batch.halted {
            self.batch.ran.push((call.clone(), "Not run: an earlier step in this batch did not go as expected.".into()));
            return Ok(());
        }
        self.wait_out()?;
        self.check()?;
        if self.is_held() {
            self.gate(true)?;
        }
        let read = match calls::read(&call.name, call.args.clone()) {
            Ok(c) => c,
            Err(why) => {
                self.batch.halted = true;
                self.batch.ran.push((call.clone(), format!("Error: {why}")));
                return Ok(());
            }
        };
        self.ready();
        if self.glance {
            self.peek()?;
        }
        // What was just opened has to be there before anything is typed into it.
        if self.opening && !matches!(read, Call::OpenApp { .. } | Call::Wait { .. } | Call::SetPlan { .. }) {
            self.settle(false)?;
        }
        let o = self.execute(&read)?;
        if !o.halt && let Some(t) = &mut self.trace {
            t.add(&read, self.touch.as_ref(), along);
        }
        self.batch.ran.push((call.clone(), o.text));
        self.batch.look |= o.look;
        self.batch.halted = o.halt;
        self.check()
    }

    /// Whether the last moves can be believed without another picture. A click that changed nothing may have missed.
    pub fn went_well(&self, calls: &[Move]) -> bool {
        !self.batch.halted && (!self.batch.still || !moves_the_mouse(calls))
    }

    /// Claude sometimes does a whole step again, and the word would stand there twice. It is told once, then it may.
    pub fn types_again(&mut self, calls: &[Move], only_ask: bool) -> Option<String> {
        let front = self.seen.as_ref().and_then(|s| s.front.as_ref()).map_or("", |f| &f.id);
        let text = &self.typed.text;
        if self.told_twice || len(text.trim()) < 3 || self.typed.window != front || !calls.iter().any(|c| c.name == "type_text" && c.args["text"].as_str() == Some(text)) {
            return None;
        }
        self.told_twice = !only_ask;
        Some(format!("Not done: \"{}\" was typed here already. If the picture shows it, go on with the next part. If it belongs there twice, do this again.", first(text, 60)))
    }

    // ---- Where -------------------------------------------------------------------------------------------------

    pub fn place(&self, element: Option<&str>, x: Option<f64>, y: Option<f64>) -> Result<Point, String> {
        let o = self.seen.as_ref();
        if let Some(id) = element {
            let e = o.and_then(|o| o.elements.iter().find(|e| e.0 == id));
            return e.map(|e| middle(e.1.bounds)).ok_or_else(|| format!("Control \"{id}\" is not in the latest list. Use an id from the newest screenshot, or coordinates."));
        }
        let (Some(x), Some(y)) = (x, y) else { return Err("Give either an element id or both x and y.".into()) };
        // From a position in the picture, 0 to 1000 each way, to the desktop.
        let at = o.and_then(|o| {
            let (v, b) = (o.view, o.screen.bounds);
            let (px, py) = (v.x + x / 1000.0 * v.width, v.y + y / 1000.0 * v.height);
            // Stay a hair inside the edge: the far edge belongs to the next screen.
            (px >= b.x && py >= b.y && px <= b.x + b.width && py <= b.y + b.height).then(|| Point { x: px.min(b.x + b.width - 1.0), y: py.min(b.y + b.height - 1.0) })
        });
        at.ok_or_else(|| format!("Point {x},{y} is outside the screen."))
    }

    fn centre(&self) -> Point {
        let o = self.seen.as_ref();
        middle(o.and_then(|o| o.front.as_ref()).map(|f| f.bounds).or(o.map(|o| o.screen.bounds)).unwrap_or_default())
    }

    // ---- One thing ---------------------------------------------------------------------------------------------

    pub fn execute(&mut self, call: &Call) -> Result<Outcome, Off> {
        self.weight = None;
        self.touch = None;
        let o = match self.carry(call) {
            Ok(o) => o,
            Err(Off::Said(why)) => {
                self.check()?;
                Outcome::not(format!("Error: {why}"))
            }
            Err(e) => return Err(e),
        };
        if !o.halt {
            self.deeds.extend(deed_of(call, self.touch.as_ref(), self.weight));
        }
        Ok(o)
    }

    fn carry(&mut self, call: &Call) -> Result<Outcome, Off> {
        let or = |why: &str, other: &str| if why.is_empty() { other.to_string() } else { why.to_string() };
        match call {
            Call::Click { element, x, y, called, button, count, modifiers, why, effect } => {
                let a = Click { element: element.clone(), x: *x, y: *y, button: *button, count: *count, modifiers: modifiers.clone(), why: why.clone(), effect: effect.clone() };
                match called.as_deref().filter(|n| !n.is_empty()) {
                    Some(name) => self.click_called(name, a),
                    None => self.click(&a),
                }
            }
            Call::Move { element, x, y, why } => {
                let at = self.place(element.as_deref(), *x, *y)?;
                self.perform(&Op::Move { at }, &or(why, "Hover"), "Moved the pointer.")
            }
            Call::Drag { from, to, why, effect } => self.drag(*from, *to, why, effect),
            Call::Scroll { element, x, y, direction, amount, why } => {
                let at = if element.is_some() || x.is_some() { self.place(element.as_deref(), *x, *y)? } else { self.centre() };
                let (dx, dy, way) = match direction {
                    Way::Up => (0.0, -amount, "up"),
                    Way::Down => (0.0, *amount, "down"),
                    Way::Left => (-amount, 0.0, "left"),
                    Way::Right => (*amount, 0.0, "right"),
                };
                self.perform(&Op::Scroll { at, dx, dy }, &or(why, &format!("Scroll {way}")), &format!("Scrolled {way} {amount}."))
            }
            Call::TypeText { text, submit, why, effect } => self.type_text(text, *submit, why, effect),
            Call::PressKeys { keys, why, effect } => self.keys(keys, why, effect),
            Call::OpenApp { name, why } => self.open(name, why),
            Call::FocusWindow { window, why } => {
                let Some(w) = self.seen.as_ref().and_then(|o| o.windows.iter().find(|w| w.0 == *window)).map(|w| w.1.clone()) else {
                    return Ok(Outcome::not(format!("Error: no window \"{window}\" in the latest list.")));
                };
                self.phase(Phase::Acting, &or(why, &format!("Switch to {}", w.name)));
                self.acted_at = now();
                let ok = self.w.focus_window(&w.id);
                (self.acted, self.selected) = (true, false);
                self.log("action", &format!("Switched to {}", w.name), if ok { "done" } else { "failed" });
                Ok(if ok { Outcome::went("Window is in front.") } else { Outcome::not("The system did not allow switching to that window.") })
            }
            Call::Look { screen } => {
                self.screen = *screen;
                (self.behind, self.glance) = (true, true);
                Ok(Outcome::went("A new image follows."))
            }
            Call::Wait { seconds, why } => {
                self.phase(Phase::Acting, &or(why, "Waiting"));
                self.wait_for(*seconds)?;
                Ok(Outcome::went("Waited."))
            }
            Call::Draw { shapes, keep } => self.draw(shapes, *keep),
            Call::SetPlan { steps } => {
                self.e.live.change(|s| s.plan.clone_from(steps));
                Ok(Outcome { text: "Shown to the user.".into(), ..Outcome::default() })
            }
            Call::AskUser { question, options } => Ok(Outcome::went(format!("The user answered: {}", self.ask(question, options)?))),
        }
    }

    /// A wait is over once something large has changed on the screen and is at rest. A very long one is meant for a
    /// download and the like.
    fn wait_for(&mut self, seconds: f64) -> Result<(), Off> {
        let most = (seconds * 1000.0) as u64;
        if seconds > 10.0 {
            return self.wait(most);
        }
        // A page is blank for a moment before it is there, and a button that lights up is not yet what it does. Looking
        // too early costs a whole answer.
        let (long, begun) = (seconds > 1.0, Instant::now());
        let since = if self.acted { self.acted_at } else { self.looked_at };
        let rest = Ahead { how: Settling { since, quiet: if long { 600 } else { 150 }, big: long, ..Settling::default() }, until: begun + Duration::from_millis(most) };
        // A drawing of Glyphs shows in the picture on some desktops, and is no reaction to anything.
        if long && self.acted && !self.opening && !self.by_heart && self.in_vain < VAIN {
            // As soon as it looks finished, Claude may think about it, should nothing else be left to do.
            while rest.left() > 0 {
                if self.w.settle(Settling { since, quiet: CALM_MS, most: rest.left(), strict: true, ..Settling::default() }, &self.cut)? {
                    self.ahead = Some(rest);
                    return Ok(());
                }
                self.wait(30)?;
            }
            return Ok(());
        }
        self.sit_out(&rest)
    }

    fn sit_out(&mut self, a: &Ahead) -> Result<(), Off> {
        loop {
            let left = a.left();
            if left == 0 || self.w.settle(Settling { most: left, ..a.how }, &self.cut)? {
                return Ok(());
            }
            self.wait(30)?;
        }
    }

    /// Something comes after the wait, so it has to be over.
    pub fn wait_out(&mut self) -> Result<(), Off> {
        self.ahead.take().map_or(Ok(()), |a| self.sit_out(&a))
    }

    // ---- Clicking ----------------------------------------------------------------------------------------------

    /// A one-line field that has the cursor. In a window that asks for a file name the old name is selected, ready to be
    /// replaced. A click would undo that, and the new name would end up behind the old one.
    fn has_cursor(&self, target: Option<&Element>) -> Result<bool, Off> {
        let Some(t) = target.filter(|t| t.role == "textbox" && t.bounds.height <= 60.0) else { return Ok(false) };
        let f = self.w.focused();
        self.check()?;
        let same = |a: f64, b: f64| (a - b).abs() < 2.0;
        Ok(f.is_some_and(|f| f.role == "textbox" && same(f.bounds.x, t.bounds.x) && same(f.bounds.y, t.bounds.y) && same(f.bounds.width, t.bounds.width)))
    }

    /// What is there now, if the same window is still in front as in the picture.
    fn live_at(&self, at: Point) -> Result<Option<Element>, Off> {
        let (live, front) = both(|| self.w.control_at(at), || self.w.front());
        self.check()?;
        let then = self.pictured.as_ref().and_then(|p| p.front.as_ref()).map(|f| &f.id);
        Ok(hit(live.as_ref()).filter(|_| front.as_ref().map(|f| &f.id) == then).cloned())
    }

    /// The next key of a keypad: the control is there as before, and just like the one that was clicked last. Such a
    /// click changes nothing about the others.
    fn on_same_pad(&self, at: Point) -> Result<bool, Off> {
        let (Some(last), Some(listed)) = (&self.clicked_on, listed_at(at, self.pictured.as_ref())) else { return Ok(false) };
        if listed.name.is_empty() || listed.role != "button" || last.role != "button" {
            return Ok(false);
        }
        Ok(self.live_at(at)?.is_some_and(|l| {
            let (l_, last, there) = (l.bounds, last.bounds, listed.bounds);
            l.name == listed.name && l.role == listed.role && near(l_.width, last.width) && near(l_.height, last.height) && near(l_.x, there.x) && near(l_.y, there.y)
        }))
    }

    /// Whether the control that Claude saw there is still the same one. It may look different by now, such as a button
    /// that can be pressed at last.
    fn still_there(&self, at: Point) -> Result<bool, Off> {
        let Some(p) = listed_at(at, self.pictured.as_ref()).filter(|e| !e.name.is_empty() && SAYS.contains(&e.role.as_str())) else { return Ok(false) };
        let same = |a: &Option<String>, b: &Option<String>| a.as_deref().unwrap_or("") == b.as_deref().unwrap_or("");
        Ok(self.live_at(at)?.is_some_and(|q| {
            let (a, b) = (p.bounds, q.bounds);
            q.name == p.name && q.role == p.role && q.enabled && same(&q.state, &p.state) && same(&q.value, &p.value) && near(a.x, b.x) && near(a.y, b.y) && near(a.width, b.width) && near(a.height, b.height)
        }))
    }

    /// Clicks what has this name as soon as it is there, stands still and is not covered. So Claude can plan past what it
    /// has not seen yet.
    fn click_called(&mut self, name: &str, a: Click) -> Result<Outcome, Off> {
        let round = |b: Rect| [b.x, b.y, b.width, b.height].map(|v| v.round() as i64);
        let mut seen = self.seen.as_ref().and_then(|o| if let [one] = called(&o.elements, name).as_slice() { Some(round(one.1.bounds)) } else { None });
        let mut last = Vec::new();
        self.phase(Phase::Acting, &if a.why.is_empty() { format!("Click {name}") } else { a.why.clone() });
        let begun = Instant::now();
        for waited in (0..CALLED_MS).step_by(40) {
            if begun.elapsed().as_millis() as u64 >= CALLED_MS {
                break;
            }
            let new = self.w.controls(&self.cut)?;
            self.check()?;
            let found = called(&new.elements, name);
            if found.len() > 1 {
                return Ok(Outcome::not(format!("Not clicked: there are {} things called \"{name}\" here. Give the position of the right one.", found.len())));
            }
            let place = found.first().map(|f| round(f.1.bounds));
            if let Some((id, e)) = found.first().copied().filter(|_| place == seen) {
                let live = self.w.control_at(middle(e.bounds));
                self.check()?;
                if hit(live.as_ref()).is_none_or(|l| same_name(&l.name, name)) {
                    let id = id.clone();
                    // The positions Claude gives still belong to its picture.
                    self.seen = Some(match self.seen.take() {
                        Some(o) => Sight { elements: new.elements, front: new.front, windows: new.windows, ..o },
                        None => new,
                    });
                    (self.acted, self.clicked) = (true, true);
                    return self.click(&Click { element: Some(id), ..a });
                }
            }
            seen = place;
            last = new.elements;
            if last.is_empty() && waited > NAMELESS_MS {
                break;
            }
            self.wait(40)?;
        }
        let names = names_of(&last);
        let more = if names.is_empty() { " No names are known in this window, so give positions.".into() } else { format!(" These can: {}.", names.join(", ")) };
        Ok(Outcome::not(format!("Not clicked: nothing called \"{name}\" can be clicked here.{more}")))
    }

    fn click(&mut self, a: &Click) -> Result<Outcome, Off> {
        let at = self.place(a.element.as_deref(), a.x, a.y)?;
        if a.element.is_none() {
            // The first click may change everything, such as close the window. The next one is only good if its place still
            // looks the same.
            if self.clicked && !self.on_same_pad(at)? {
                self.w.settle(Settling { since: self.acted_at, quiet: 60, most: 600, ..Settling::default() }, &self.cut)?;
                self.check()?;
                if self.w.drift(at) > 0.2 && !self.still_there(at)? {
                    return Ok(Outcome::not("Not clicked yet: look at the new screenshot first."));
                }
            }
            self.clicked = true;
        }
        let mut modifiers = Vec::new();
        for m in &a.modifiers {
            modifiers.extend(keys::sequence(m)?.into_iter().next().map(|c| c.key).filter(|k| MODIFIERS.contains(&k.as_str())));
        }
        // The picture may be old by the time Claude answers. It never clicks on something it did not see.
        if !self.acted && self.drift_skips < 2 && self.w.drift(at) > 0.4 {
            self.drift_skips += 1;
            return Ok(Outcome::not("Not clicked: the screen changed at that spot after your screenshot. Look at the new one."));
        }
        self.drift_skips = 0;

        let listed = match &a.element {
            Some(id) => self.seen.as_ref().and_then(|o| o.elements.iter().find(|e| e.0 == *id)).map(|e| &e.1),
            None => listed_at(at, self.seen.as_ref()),
        }
        .cloned();
        let live = self.w.control_at(at);
        self.check()?;
        let front = self.seen.as_ref().and_then(|s| s.front.clone());
        let named = |e: &Option<Element>| e.clone().filter(|e| !e.name.is_empty());
        let target = named(&live).or_else(|| listed.clone()).or_else(|| live.clone());
        let name = target.as_ref().map(|t| t.name.as_str()).unwrap_or("");
        let verb = if a.count == 2.0 { "Double-click" } else if a.button == Button::Right { "Right-click" } else { "Click" };
        let said = if name.is_empty() { a.why.as_str() } else { name };
        let said = if said.is_empty() { String::new() } else { format!(" “{}”", first(said, 60)) };
        let action = format!("{verb}{said}{}", front.as_ref().map_or(String::new(), |f| format!(" in {}", f.name)));

        let (app, title) = front.as_ref().map_or_else(Default::default, |f| (f.app.clone(), f.title.clone()));
        let judge = |target: Element| assess(&Input { app: app.clone(), title: title.clone(), declared: Some(a.effect.clone()), selected: false, act: Act::Click { target: Some(target) } });
        let mut verdicts: Vec<Verdict> = [named(&listed), named(&live)].into_iter().flatten().map(&judge).collect();
        if verdicts.is_empty() {
            // With no name to check, Claude's own words for the click are the best evidence left.
            verdicts.push(judge(Element { role: "button".into(), name: a.why.clone(), ..Element::default() }));
        }
        let rect = target.as_ref().map_or(Rect { x: at.x - 18.0, y: at.y - 18.0, width: 36.0, height: 36.0 }, |t| t.bounds);
        if let Some(no) = self.guard(&verdicts, &action, None, Some(rect))? {
            return Ok(no);
        }
        if a.count == 1.0 && a.button == Button::Left && modifiers.is_empty() && self.has_cursor(target.as_ref())? {
            return Ok(Outcome::went("Not needed: this field has the cursor already. Type now."));
        }
        let on = if self.trace.is_some() && self.acted { self.w.front() } else { front };
        self.touches(on, hit(live.as_ref()).cloned(), Some(at));
        self.clicked_on = hit(live.as_ref()).cloned();
        self.selected = re!(r"^select all\b", "i").is(name);
        let left = a.button == Button::Left;
        let done = if left && re!(r"^save\b(?! as)", "i").is(name) {
            SAVED.into()
        } else if left && re!("^close( window)?$", "i").is(name) {
            CLOSED.into()
        } else if name.is_empty() {
            "Clicked.".into()
        } else {
            format!("Clicked \"{name}\" ({}).", target.as_ref().map_or("", |t| &t.role))
        };
        self.perform(&Op::Click { at, button: a.button, count: a.count as u32, modifiers }, if a.why.is_empty() { &action } else { &a.why }, &done)
    }

    fn drag(&mut self, from: Point, to: Point, why: &str, effect: &str) -> Result<Outcome, Off> {
        let (from, to) = (self.place(None, Some(from.x), Some(from.y))?, self.place(None, Some(to.x), Some(to.y))?);
        let target = self.w.control_at(to).or_else(|| listed_at(to, self.seen.as_ref()).cloned());
        let (app, title) = self.seen.as_ref().and_then(|s| s.front.as_ref()).map_or_else(Default::default, |f| (f.app.clone(), f.title.clone()));
        let rect = target.as_ref().map(|t| t.bounds);
        let v = assess(&Input { app, title, declared: Some(effect.into()), selected: false, act: Act::Drag { target } });
        let why = if why.is_empty() { "Drag" } else { why };
        match self.guard(&[v], why, None, rect)? {
            Some(no) => Ok(no),
            None => self.perform(&Op::Drag { from, to }, why, "Dragged."),
        }
    }

    // ---- Typing ------------------------------------------------------------------------------------------------

    fn around(&self) -> Result<Around, Off> {
        let (front, focused) = both(|| self.w.front(), || self.w.focused());
        self.check()?;
        Ok(Around { front, focused })
    }

    /// Claude often selects everything where it means to add a line, which would wipe the text. It is told once. After
    /// that the user is asked.
    fn would_wipe(&mut self, inputs: &[Input]) -> Option<Outcome> {
        if self.told_to_add || !inputs.iter().any(wipes) {
            return None;
        }
        self.told_to_add = true;
        Some(Outcome::not("Not done: everything is selected, so this would replace the whole text. To add to it, press ctrl+end first, then enter, then type only what is new."))
    }

    pub fn type_text(&mut self, text: &str, submit: bool, why: &str, effect: &str) -> Result<Outcome, Off> {
        let on = self.around()?;
        let enter = || vec![Combo { modifiers: Vec::new(), key: "enter".into() }];
        let mut inputs = vec![on.input(effect, self.selected, Act::Type { text: text.into(), focused: on.focused.clone() })];
        if submit {
            inputs.push(on.input(effect, false, Act::Keys { combos: enter(), focused: on.focused.clone() }));
        }
        if let Some(no) = self.would_wipe(&inputs) {
            return Ok(no);
        }
        let verdicts: Vec<Verdict> = inputs.iter().map(assess).collect();
        let action = format!("Type{} in {}", if submit { " and press Enter" } else { "" }, on.name());
        if let Some(no) = self.guard(&verdicts, &action, Some(text.into()), on.focused.as_ref().map(|f| f.bounds))? {
            return Ok(no);
        }
        self.touches(on.front, on.focused, None);
        self.selected = false;
        self.w.over(Over::Typing { text: first(&re!(r"\s+", "g").put_all(text, " "), 60).into() });
        let typed = self.perform(&Op::Type { text: text.into() }, if why.is_empty() { "Type" } else { why }, &format!("Typed {} characters.", len(text)));
        self.w.over(Over::Typing { text: String::new() });
        let typed = typed?;
        if !typed.halt {
            self.typed = Typed { text: text.into(), window: self.seen.as_ref().and_then(|s| s.front.as_ref()).map_or(String::new(), |f| f.id.clone()) };
        }
        if typed.halt || !submit {
            return Ok(typed);
        }
        let sent = self.perform(&Op::Keys { combos: enter() }, if why.is_empty() { "Press Enter" } else { why }, "Pressed Enter.")?;
        Ok(Outcome { text: format!("{} {}", typed.text, sent.text), ..sent })
    }

    /// For keys that Glyphs presses by itself.
    pub fn press(&mut self, keys: &[&str], why: &str) -> Result<Outcome, Off> {
        self.keys(&Keys::Row(keys.iter().map(|k| (*k).into()).collect()), why, "none")
    }

    pub fn keys(&mut self, keys: &Keys, why: &str, effect: &str) -> Result<Outcome, Off> {
        let combos = match keys {
            Keys::One(s) => keys::sequence(s)?,
            Keys::Row(all) => keys::row(all)?,
        };
        let label = combos.iter().map(|c| keys::name(c, self.e.platform)).collect::<Vec<_>>().join(" ");
        let on = self.around()?;
        // Nothing but the key that stands for commands on this system.
        let command = |c: &Combo| matches!(c.modifiers.as_slice(), [m] if m == "ctrl" || m == "meta");
        let files = is_files(on.app());
        if self.undoing.is_some() && files && combos.iter().any(|c| (c.key == "z" || c.key == "y") && command(c)) {
            return Ok(Outcome::not(NOT_THERE));
        }
        let input = on.input(effect, self.selected, Act::Keys { combos: combos.clone(), focused: on.focused.clone() });
        if let Some(no) = self.would_wipe(std::slice::from_ref(&input)) {
            return Ok(no);
        }
        let verdict = assess(&input);
        // Deleting is said with a name. More than that one may be marked, which only the screen shows.
        let what = on
            .focused
            .as_ref()
            .filter(|f| matches!(verdict, Verdict::Ask { category: Category::Delete, .. }) && !f.name.is_empty() && !f.secret && f.role != "textbox" && f.role != "document")
            .map(|f| format!("“{}”, and whatever else is marked with it", f.name));
        if let Some(no) = self.guard(&[verdict], &format!("Press {label} in {}", on.name()), what, on.focused.as_ref().map(|f| f.bounds))? {
            return Ok(no);
        }
        let writes = on.focused.as_ref().is_some_and(|f| f.role == "textbox" || f.role == "document");
        self.touches(on.front, on.focused, None);
        self.selected = follow(&combos, self.selected).selected;
        let Some(last) = combos.last().cloned() else { return Ok(Outcome::not("Error: keys: from 1 to 40 of them")) };
        let pastes = last.key == "v" && command(&last) && files;
        let done = if last.key == "end" && !last.has("shift") && writes {
            AT_END.into()
        } else if last.key == "s" && command(&last) {
            SAVED.into()
        } else if last.key == "f4" && last.modifiers == ["alt"] {
            CLOSED.into()
        } else if pastes {
            PASTED.into()
        } else {
            format!("Pressed {label}.")
        };
        let r = self.perform(&Op::Keys { combos }, &if why.is_empty() { format!("Press {label}") } else { why.into() }, &done)?;
        self.opening |= pastes && !r.halt;
        Ok(r)
    }

    // ---- The rest ----------------------------------------------------------------------------------------------

    /// Finds what is not an app, such as the settings page "sound", the way a person would, and at a pace the menu can
    /// follow.
    fn search_start(&mut self, name: &str, why: &str) -> Result<Outcome, Off> {
        let why = if why.is_empty() { format!("Look for {name}") } else { why.into() };
        let mut r = self.press(&["win"], &why)?;
        if !r.halt {
            self.wait(700)?;
            r = self.type_text(name, false, &why, "none")?;
        }
        if !r.halt {
            self.wait(1200)?;
            r = self.press(&["enter"], &why)?;
        }
        if r.halt {
            return Ok(r);
        }
        self.wait(700)?;
        Ok(Outcome::went(format!("No app is called \"{name}\". Searched the Start menu for it and pressed Enter.")))
    }

    fn open(&mut self, name: &str, why: &str) -> Result<Outcome, Off> {
        if let Some(no) = self.guard(&[opens(name)], &format!("Open {name}"), None, None)? {
            return Ok(no);
        }
        self.phase(Phase::Acting, &if why.is_empty() { format!("Open {name}") } else { why.into() });
        self.acted_at = now();
        self.opening = true;
        let r = self.w.open(name);
        (self.acted, self.selected) = (true, false);
        self.log("action", &format!("Open {}", r.name), if r.ok { "done" } else { &r.message });
        // It asked for the Start menu in the first place, and gets it when the quick way finds nothing.
        if !r.ok && self.e.platform == "win32" {
            return self.search_start(name, why);
        }
        self.touch = Some(Touched::default());
        self.touched_at = None;
        Ok(Outcome { text: r.message, look: true, halt: !r.ok })
    }

    fn draw(&mut self, all: &[Shape], keep: bool) -> Result<Outcome, Off> {
        let only = |text: &str| Ok(Outcome { text: text.into(), ..Outcome::default() });
        if !self.w.can_draw() {
            return only("This desktop cannot show drawings. Tell the user in words where it is.");
        }
        let mut shapes = Vec::new();
        for s in all {
            let p = self.place(s.element.as_deref(), s.x, s.y)?;
            let e = s.element.as_ref().and_then(|id| self.seen.as_ref()?.elements.iter().find(|e| e.0 == *id)).map(|e| e.1.bounds);
            let q = if s.x2.is_some() && s.y2.is_some() { Some(self.place(None, s.x2, s.y2)?) } else { None };
            let label = s.label.clone();
            shapes.push(match s.kind {
                Kind::Text => Drawing::Text { x: p.x, y: p.y, text: label.unwrap_or_default() },
                Kind::Arrow => {
                    let (from, tip) = q.map_or((Point { x: p.x - 90.0, y: p.y - 70.0 }, p), |q| (p, q));
                    Drawing::Arrow { x1: from.x, y1: from.y, x2: tip.x, y2: tip.y, label }
                }
                Kind::Box => {
                    let r = e.unwrap_or_else(|| match q {
                        Some(q) => Rect { x: p.x.min(q.x), y: p.y.min(q.y), width: (q.x - p.x).abs(), height: (q.y - p.y).abs() },
                        None => Rect { x: p.x - 40.0, y: p.y - 20.0, width: 80.0, height: 40.0 },
                    });
                    Drawing::Box { x: r.x, y: r.y, width: r.width, height: r.height, label }
                }
                Kind::Circle => {
                    // Around a control, an oval that clears its corners without swallowing the neighbours.
                    let r = q.map_or(34.0, |q| (q.x - p.x).hypot(q.y - p.y).max(16.0));
                    let (rx, ry) = e.map_or((r, r), |b| (b.width * 0.56 + 10.0, b.height * 0.7 + 8.0));
                    Drawing::Circle { x: p.x, y: p.y, rx, ry, label }
                }
            });
        }
        let some = !shapes.is_empty();
        self.w.over(Over::Draw { shapes, replace: !keep });
        only(if some { "Drawn on the user’s screen." } else { "Cleared." })
    }

    pub fn perform(&mut self, op: &Op, label: &str, done: &str) -> Result<Outcome, Off> {
        self.check()?;
        self.phase(Phase::Acting, label);
        self.w.over(Over::Mode { mode: "working" });
        self.acted_at = now();
        let r = self.w.perform(op, label, &self.cut);
        self.acted = true;
        self.log("action", label, r.as_ref().map_or_else(|e| e.why.word(), |()| "done"));
        let Err(e) = r else {
            // What comes next may depend on what this moved the keyboard to.
            self.wait(if matches!(op, Op::Click { .. } | Op::Keys { .. }) { 40 } else { 8 })?;
            return Ok(Outcome::went(done));
        };
        self.check()?;
        let partly = if e.typed > 0 { format!(" {} characters had already been typed.", e.typed) } else { String::new() };
        Ok(Outcome::not(if e.why == Why::User {
            format!("Interrupted: the user moved the mouse, so this step may not have finished.{partly} Check the screen.")
        } else {
            format!("Error: {}{partly}", e.message)
        }))
    }

    /// Notes what a step is about to be done to.
    fn touches(&mut self, mut front: Option<Window>, mut control: Option<Element>, at: Option<Point>) {
        // What stands in a private app is neither remembered nor told to Claude later.
        if let Some(f) = &mut front
            && is_hidden(f, &self.w.prefs().privacy.hidden_apps).is_some()
        {
            (f.title, control) = ("Private".into(), None);
        }
        let o = self.seen.as_ref();
        self.touch = Some(Touched {
            among: Some(o.map_or(0, |o| count(&o.elements, control.as_ref()))),
            scene: o.map(|o| scene_at(o.front.as_ref(), &o.elements, control.as_ref()).scene),
            front,
            control,
        });
        self.touched_at = at;
    }

    /// Something that says no when this must not happen, or None to go ahead.
    pub fn guard(&mut self, verdicts: &[Verdict], action: &str, detail: Option<String>, rect: Option<Rect>) -> Result<Option<Outcome>, Off> {
        if let Some(why) = verdicts.iter().find_map(|v| if let Verdict::Refuse { reason } = v { Some(reason) } else { None }) {
            self.log("approval", action, "refused");
            return Ok(Some(Outcome::not(format!("Refused: {why}"))));
        }
        let asks: Vec<(Category, &String)> = verdicts.iter().filter_map(|v| if let Verdict::Ask { category, reason } = v { Some((*category, reason)) } else { None }).collect();
        // What has consequences is looked at every time, also when the user allowed it for good.
        if !asks.is_empty() {
            if let Some(t) = &mut self.trace {
                t.cut();
            }
            // It was harmless when it was learnt. Now it is not, so somebody has to look first.
            if self.by_heart {
                return Ok(Some(Outcome::not(format!("Not done from memory, because it has consequences: {action}."))));
            }
        }
        let rules = self.w.prefs().approvals;
        let needs = |c: Category| {
            let rule = match c {
                Category::Send => rules.send,
                Category::Share => rules.share,
                Category::Delete => rules.delete,
                Category::System => rules.system,
                Category::Purchase | Category::Credentials => Rule::Ask,
            };
            self.timed || rule == Rule::Ask
        };
        let ask = asks.iter().find(|a| needs(a.0)).copied();
        self.weight = asks.first().map(|a| a.0).or(self.weight);
        let Some((category, reason)) = ask else { return Ok(None) };
        // Locked while the question is up, so it cannot click its own Approve button.
        self.w.disarm();
        self.w.over(Over::Mode { mode: "asking" });
        if rect.is_some() {
            self.w.over(Over::Target { rect });
        }
        let yes = self.approval(category, action, detail, reason)?;
        self.log("approval", action, if yes { "approved" } else { "declined" });
        self.check()?;
        self.w.arm()?;
        Ok((!yes).then(|| Outcome::not("The user declined this action. Do not try it another way. Ask what they would like instead, or carry on without it.")))
    }
}

pub fn opens(name: &str) -> Verdict {
    assess(&Input { app: String::new(), title: String::new(), declared: None, selected: false, act: Act::Open { name: name.into() } })
}
