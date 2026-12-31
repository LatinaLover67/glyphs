//! What a task can do before Claude is asked: small things at once, opening what was named, the search bar of a website,
//! taking the last task back, and what worked before.
use super::{
    engine::{Outcome, Replayed, Request, Run, both},
    live::{Fix, Phase, Role},
    ports::{Entry, Off, Op, Seek},
    steps::opens,
};
use crate::mind::{
    bars::{self, address_in, is_search_bar, landed},
    calls::{self, Button, Call, Point},
    clock::now,
    js::re,
    lessons,
    places::{is_browser, shows, site_in},
    quick::{self, Front, Quick, System},
    risk::{Act, Input, assess},
    routines::{Doing, Routine, Step, Trace, ask_of, find_again, fits, hit, look_of, looked_right, rules_of, speaks_for_itself},
    story::Turn,
    ui::{Element, Window},
    undo::{self, Back, Deed, Undo},
    view::Settling,
};
use std::time::{Duration, Instant};

/// What Claude hears when the user gives something and says nothing.
const WORDLESS: &str = "What is this? Say it in a sentence or two.";

fn own_bar(s: &Seek) -> String {
    format!("look for “{}” on {} with the search bar of the site itself", s.what, s.site)
}

fn names(all: &[String]) -> String {
    match all {
        [] => String::new(),
        [one] => one.clone(),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    }
}

fn no_letters(s: Option<&str>) -> bool {
    s.is_none_or(|s| s.trim().is_empty())
}

impl Run<'_> {
    /// What can be done with a message right away. Gives back whether anything is left for Claude. Only the `first`
    /// message of a task is handled this way; the others belong to what is going on.
    pub fn take(&mut self, r: Request, first: bool) -> Result<bool, Off> {
        let Request { text, files, timed } = r;
        if first {
            self.timed = timed;
        }
        let line: Vec<String> = std::iter::once(text.clone()).chain(files.iter().map(|f| format!("({})", f.name()))).filter(|s| !s.is_empty()).collect();
        self.w.write(Entry { kind: "task", text: &line.join(" "), ..Entry::default() });
        let lesson = if files.is_empty() { lessons::read(&text) } else { None };
        if let Some(l) = &lesson {
            self.w.teach(l);
            let said = lessons::say(l);
            if first {
                self.m.story.user(text);
                self.answered(&said, Some(Fix::Memory));
                return Ok(false);
            }
            self.e.live.say(Role::Agent, &said, Some(Fix::Memory), Vec::new());
            if !l.when.is_empty() {
                return Ok(true);
            }
        }
        let meant = lessons::apply(&text, &self.w.prefs().lessons);
        let old = std::mem::take(&mut self.taught);
        for t in meant.taught.into_iter().chain(old) {
            if !self.taught.contains(&t) {
                self.taught.push(t);
            }
        }
        let meant = meant.text;
        let with_files = !files.is_empty();
        let turn = self.m.story.add(Turn::User { text: if meant.is_empty() { WORDLESS.into() } else { meant.clone() }, files });
        // Right after something was done from memory.
        if re!(r"^(?:no\b|nope\b|wrong\b|not (?:that|what|right|like)\b|that(?:['’]?s| is| was) (?:wrong|not)\b|you did (?:it|the) wrong)", "i").is(text.trim()) {
            self.unlearn();
        }
        if !first {
            (self.trace, self.recall) = (None, None);
            return Ok(true);
        }
        self.recalled = None;
        self.asked.clone_from(&meant);
        if text.is_empty() {
            return Ok(true);
        }
        if !with_files && let Some(kind) = undo::read(&meant) {
            if let Some(done) = self.m.past.take(kind, now()) {
                return self.take_back(done, turn);
            }
            if kind == Undo::Task {
                self.answered("There is nothing of mine to undo. I only know what I did since this conversation began.", None);
                return Ok(false);
            }
        }
        let front = self.w.front();
        self.check()?;
        if !with_files {
            let f = front.as_ref().map(|f| Front { app: f.app.clone(), name: f.name.clone(), title: f.title.clone() });
            if let Some(q) = quick::read(&meant, f.as_ref(), self.e.platform, now()).filter(|q| q.system.is_none() || self.w.has_system()) {
                return self.quickly(&q, front);
            }
        }
        if !with_files && self.w.prefs().remember && let Some(ask) = ask_of(&meant) {
            self.trace = Some(Trace::new(&ask, &self.taught));
            let rules = rules_of(&self.taught);
            let mut found = None;
            self.w.routines(&mut |all| found = all.find(&ask, &rules, &meant));
            self.recall = found;
        }
        self.open_named(turn, &meant, with_files, front.as_ref())
    }

    /// Opens what the request names.
    fn open_named(&mut self, turn: u64, meant: &str, with_files: bool, front: Option<&Window>) -> Result<bool, Off> {
        let here = front.filter(|f| is_browser(&f.app)).and_then(|f| site_in(&f.title));
        let plan = self.w.plan(meant, here).unwrap_or_default();
        self.check()?;
        let (mut opened, mut sought, mut left) = (Vec::new(), Vec::new(), Vec::new());
        for thing in &plan.things {
            let there = thing.seek.as_ref().filter(|s| !s.anew && here == Some(&s.site));
            if there.is_none() {
                let action = format!("Open {}", thing.name);
                if self.guard(&[opens(&thing.name)], &action, None, None)?.is_some() {
                    self.answered(&format!("I did not open {}.", thing.name), None);
                    return Ok(false);
                }
                self.phase(Phase::Acting, &action);
                self.acted_at = now();
                let r = (thing.open)();
                self.log("action", &action, if r.ok { "done" } else { &r.message });
                self.check()?;
                // Claude may find another way.
                if !r.ok {
                    return Ok(true);
                }
                self.deeds.push(Deed { text: format!("Opened {}", r.name), back: None, gone: false });
                opened.push(r.name);
                self.opening = true;
            }
            if let Some(s) = &thing.seek {
                if self.seek(s, front.filter(|_| there.is_some()))? {
                    sought.push(format!("“{}” on {}", s.what, s.site));
                } else {
                    left.push(own_bar(s));
                }
            }
        }
        if !sought.is_empty() || !left.is_empty() {
            let rest = left.into_iter().chain(Some(plan.rest).filter(|r| !r.is_empty())).collect::<Vec<_>>().join(", then ");
            if rest.is_empty() && !with_files {
                self.answered(&format!("Looked up {}.", sought.join(" and ")), None);
                return Ok(false);
            }
            let mut news = Vec::new();
            if !opened.is_empty() {
                news.push(format!("{} just opened for this.", opened.join(", ")));
            }
            if !sought.is_empty() {
                news.push(format!("The results for {} are on the screen.", sought.join(" and ")));
            }
            let news = if news.is_empty() { String::new() } else { format!("\n({})", news.join(" ")) };
            self.m.story.reword(turn, format!("{}{news}", if rest.is_empty() { meant } else { &rest }));
            return Ok(true);
        }
        if opened.is_empty() {
            return Ok(true);
        }
        if plan.rest.is_empty() && !with_files {
            self.answered(&format!("Opened {}.", names(&opened)), None);
            return Ok(false);
        }
        let were = if opened.len() > 1 { "were" } else { "was" };
        self.m.story.reword(turn, format!("{}\n({} {were} just opened for this.)", if plan.rest.is_empty() { meant } else { &plan.rest }, names(&opened)));
        Ok(true)
    }

    // ---- The search bar of a website ---------------------------------------------------------------------------

    /// Looks something up on a website the way a person does: a click on its own search bar, the words, Enter. False when
    /// that is not certain to have worked, and then Claude has a look. `on` is the window when the page is there already.
    fn seek(&mut self, s: &Seek, on: Option<&Window>) -> Result<bool, Off> {
        if !self.w.prefs().capture.read_controls {
            return Ok(false);
        }
        let why = format!("Look for “{}” on {}", s.what, s.site);
        let end = Instant::now() + Duration::from_millis(if self.e.hasty { 300 } else if on.is_some() { 5000 } else { 9000 });
        self.phase(Phase::Acting, &why);
        self.w.arm()?;
        let (mut pressed, mut seen, mut since) = (false, None, Instant::now());
        while Instant::now() < end {
            let front = self.w.front();
            self.check()?;
            if let Some(f) = front.filter(|f| is_browser(&f.app) && on.map_or_else(|| shows(&f.title, &s.site), |on| on.id == f.id)) {
                let o = self.w.controls(&self.cut)?;
                self.check()?;
                let bar = bars::find(o.elements.iter().map(|e| &e.1), pressed);
                let place = bar.as_ref().map(|b| (b.on.role.clone(), b.at.0 as i64, b.at.1 as i64));
                if place != seen {
                    (seen, since) = (place, Instant::now());
                }
                // A page that is still loading shows its search bar before it can use it, and the button beside it even sooner.
                let rest = |button: bool| if self.e.hasty { 0 } else if button { 700 } else if on.is_some() { 0 } else { 400 };
                if let Some(bar) = bar.filter(|b| since.elapsed().as_millis() >= rest(b.button)) {
                    let v = assess(&Input { app: f.app, title: f.title, declared: None, selected: false, act: Act::Click { target: Some(bar.on.clone()) } });
                    let at = Point { x: bar.at.0, y: bar.at.1 };
                    if self.guard(&[v], &format!("Click {}", bar.on.name), None, Some(bar.on.bounds))?.is_some()
                        || self.perform(&Op::Click { at, button: Button::Left, count: 1, modifiers: Vec::new() }, &why, "Clicked.")?.halt
                    {
                        return Ok(false);
                    }
                    pressed |= bar.button;
                    if let Some(done) = self.fill_bar(&s.what, &why)? {
                        return Ok(done);
                    }
                }
            }
            self.wait(80)?;
        }
        Ok(false)
    }

    /// The search bar once it has the keyboard, and this is so.
    fn in_bar(&self, ok: impl Fn(&Element) -> bool, tries: u32) -> Result<Option<Element>, Off> {
        for _ in 0..tries {
            let f = self.w.focused();
            self.check()?;
            if let Some(f) = f.filter(|f| is_search_bar(f) && ok(f)) {
                return Ok(Some(f));
            }
            self.wait(50)?;
        }
        Ok(None)
    }

    /// None when the click did not bring the keyboard into a field, so that it can be tried again.
    fn fill_bar(&mut self, what: &str, why: &str) -> Result<Option<bool>, Off> {
        let Some(mut bar) = self.in_bar(|_| true, 14)? else { return Ok(None) };
        let all = if self.e.platform == "darwin" { "cmd+a" } else { "ctrl+a" };
        for again in [true, false] {
            // Words from the last time are replaced.
            if !no_letters(bar.value.as_deref()) && self.press(&[all], why)?.halt {
                return Ok(Some(false));
            }
            if self.type_text(what, false, why, "none")?.halt {
                return Ok(Some(false));
            }
            if self.in_bar(|e| e.value.as_ref().is_none_or(|v| v.trim().to_lowercase() == what.to_lowercase()), 12)?.is_some() {
                break;
            }
            // A page that has only just finished may have swallowed letters, or taken the keyboard away again. Once more,
            // and then somebody has to look.
            if !again {
                return Ok(Some(false));
            }
            match self.in_bar(|_| true, 6)? {
                Some(b) => bar = b,
                None => return Ok(None),
            }
        }
        if self.press(&["enter"], why)?.halt {
            return Ok(Some(false));
        }
        let end = Instant::now() + Duration::from_millis(if self.e.hasty { 300 } else { 5000 });
        while Instant::now() < end {
            let o = self.w.controls(&self.cut)?;
            self.check()?;
            if o.front.as_ref().is_some_and(|f| landed(what, &f.title, &address_in(o.elements.iter().map(|e| &e.1)))) {
                return Ok(Some(true));
            }
            self.wait(80)?;
        }
        Ok(Some(false))
    }

    // ---- Small things ------------------------------------------------------------------------------------------

    /// One of the small things that need neither a picture nor Claude. The same rules apply as to everything else.
    fn quickly(&mut self, q: &Quick, front: Option<Window>) -> Result<bool, Off> {
        if let Some(s) = &q.system {
            self.tell_system(s);
            return Ok(false);
        }
        if q.keys.is_none() && q.types.is_none() && q.scroll.is_none() {
            self.answered(&q.said, None);
            return Ok(false);
        }
        if let Some(name) = q.fill.as_ref().filter(|_| !q.idle)
            && self.is_there(name)?
        {
            self.answered(&format!("There is something called “{name}” here already."), None);
            return Ok(false);
        }
        self.check()?;
        self.w.arm()?;
        let (before, began) = (q.fill.as_ref().and_then(|_| self.w.focused()), now());
        let mut r = if let Some(notches) = q.scroll {
            let w = self.w.front().map(|f| f.bounds);
            self.check()?;
            let Some(w) = w else {
                self.answered("There is no window to scroll in.", None);
                return Ok(false);
            };
            self.perform(&Op::Scroll { at: Point { x: w.x + w.width / 2.0, y: w.y + w.height / 2.0 }, dx: 0.0, dy: notches as f64 }, &q.said, &q.said)?
        } else {
            let r = match (&q.types, &q.keys) {
                (Some(text), _) => self.type_text(text, false, "Type", "none"),
                (None, keys) => self.keys(&calls::Keys::Row(keys.clone().unwrap_or_default()), "", "none"),
            };
            said(r)?
        };
        if let Some(name) = q.fill.as_ref().filter(|_| !r.halt) {
            // Without the field, somebody has to look.
            if !self.field_after(before.as_ref())? {
                return Ok(true);
            }
            r = self.type_text(name, true, &q.said, "none")?;
        }
        if !r.halt && !q.idle && q.scroll.is_none() {
            let back = front.and_then(|f| match (&q.back, &q.fill) {
                (Some(keys), _) => Some(Back::Keys { keys: keys.clone(), window: f.id }),
                (None, Some(name)) if self.w.has_system() => Some(Back::System { system: System::UnfolderHere { window: f.id, name: name.clone(), since: began } }),
                _ => None,
            });
            self.deeds.push(Deed { text: q.said.clone(), back, gone: false });
        }
        self.answered(if r.halt { "That did not work. Say it once more, or in other words." } else { &q.said }, None);
        Ok(false)
    }

    /// Whether a text field got the keyboard that did not have it before.
    fn field_after(&self, before: Option<&Element>) -> Result<bool, Off> {
        let place = |e: &Element| (e.role.clone(), e.bounds.x, e.bounds.y);
        for _ in 0..25 {
            let f = self.w.focused();
            self.check()?;
            if f.is_some_and(|f| f.role == "textbox" && !f.secret && Some(place(&f)) != before.map(place)) {
                return Ok(true);
            }
            self.wait(60)?;
        }
        Ok(false)
    }

    fn is_there(&self, name: &str) -> Result<bool, Off> {
        let o = self.w.controls(&self.cut)?;
        let same = |v: &str| v.trim().to_lowercase() == name.to_lowercase();
        Ok(o.elements.iter().any(|(_, e)| same(&e.name) || e.value.as_deref().is_some_and(same)))
    }

    fn tell_system(&mut self, what: &System) {
        self.phase(Phase::Acting, "One moment");
        match self.w.system(what) {
            Ok((said, back)) => {
                self.log("action", &said, "done");
                if let Some(system) = back {
                    self.deeds.push(Deed { text: said.clone(), back: Some(Back::System { system }), gone: false });
                }
                self.answered(&said, self.undoable());
            }
            Err(why) => self.answered(&why, None),
        }
    }

    // ---- Taking it back ----------------------------------------------------------------------------------------

    /// Does the exact opposite of every step where there is one. Otherwise Claude gets the list.
    fn take_back(&mut self, done: undo::Done, turn: u64) -> Result<bool, Off> {
        self.undoing = Some(done.clone());
        let steps: Vec<&Deed> = done.deeds.iter().rev().filter(|d| !d.gone).collect();
        let stays = undo::stays(&done.deeds);
        if steps.is_empty() {
            self.answered(stays.trim(), None);
            return Ok(false);
        }
        let backs: Vec<&Back> = steps.iter().filter_map(|d| d.back.as_ref()).collect();
        if backs.len() == steps.len() {
            match self.go_back(&backs)? {
                None => self.answered(&format!("Undone: {}.{stays}", done.ask), None),
                Some(why) if why.is_empty() => {
                    self.m.story.reword(turn, undo::ask_back(&done));
                    return Ok(true);
                }
                Some(why) => self.answered(&why, None),
            }
            return Ok(false);
        }
        self.m.story.reword(turn, undo::ask_back(&done));
        Ok(true)
    }

    /// None when all went well, words for the user when it cannot be done, and empty when Claude should have a look.
    fn go_back(&mut self, backs: &[&Back]) -> Result<Option<String>, Off> {
        for (i, back) in backs.iter().enumerate() {
            self.phase(Phase::Acting, "Taking it back");
            match back {
                Back::Timer { timer } => self.w.no_timer(timer),
                Back::System { system } => {
                    if let Err(why) = self.w.system(system) {
                        return Ok(Some(why));
                    }
                }
                Back::Keys { keys, window } => {
                    self.w.arm()?;
                    if self.w.front().is_none_or(|f| f.id != *window) && !self.w.focus_window(window) {
                        return Ok(Some(if i > 0 { "I could only take back a part of it, because the window is gone." } else { "That window is gone, so there is nothing to take back." }.into()));
                    }
                    self.check()?;
                    if self.keys(&calls::Keys::Row(keys.clone()), "Taking it back", "none")?.halt {
                        return Ok(Some(if i > 0 { "I could only take back a part of it.".into() } else { String::new() }));
                    }
                }
            }
        }
        Ok(None)
    }

    // ---- From memory -------------------------------------------------------------------------------------------

    /// Does what worked last time, up to the first thing that is different now.
    pub fn replay(&mut self, r: Routine) -> Result<(Vec<String>, Replayed), Off> {
        self.recalled = Some(r.clone());
        let (mut did, mut same) = (Vec::new(), true);
        for (i, step) in r.steps.iter().enumerate() {
            self.phase(Phase::Acting, if step.why.is_empty() { "Doing it like last time" } else { &step.why });
            let Some(call) = self.again(step, i == 0)? else { return Ok((did, Replayed::Open)) };
            self.by_heart = true;
            let o = self.execute(&call);
            self.by_heart = false;
            let o = o?;
            self.check()?;
            if o.halt {
                return Ok((did, Replayed::Stuck(o.text)));
            }
            if let Some(t) = &mut self.trace {
                t.add(&call, self.touch.as_ref(), step.along);
            }
            if i + 1 == r.steps.len() {
                let look = look_of(self.touch.as_ref().and_then(|t| t.control.as_ref()));
                same = r.varied || r.proof.as_ref().is_some_and(|p| p.before == look);
            }
            did.push(o.text.strip_suffix('.').unwrap_or(&o.text).into());
        }
        self.settle(false)?;
        self.check()?;
        let done = speaks_for_itself(&r) && same && looked_right(&r, &self.scene()?);
        Ok((did, if done { Replayed::Done } else { Replayed::Open }))
    }

    /// Waits a moment for what the step was done to. None when it is not there, or not the way it was.
    fn again(&mut self, step: &Step, first: bool) -> Result<Option<Call>, Off> {
        let patient = self.opening;
        if patient || !(first || step.along) {
            self.settle(false)?;
        }
        let end = Instant::now() + Duration::from_millis(if self.e.hasty { 60 } else if patient { 4000 } else { 1200 });
        loop {
            self.check()?;
            let mut focused = None;
            if !matches!(step.does, Doing::Open { .. }) {
                let (o, f) = both(|| self.w.controls(&self.cut), || self.w.focused());
                (self.seen, focused) = (Some(o?), f);
            }
            // There is no picture yet that a click could be compared with. The control itself is.
            self.acted = true;
            let (front, none) = (self.seen.as_ref().and_then(|s| s.front.as_ref()), Vec::new());
            let found = find_again(step, front, self.seen.as_ref().map_or(&none, |s| &s.elements), focused.as_ref());
            if let Some((name, args)) = found {
                let call = calls::read(name, args)?;
                let Call::Click { element, x, y, .. } = &call else { return Ok(Some(call)) };
                let live = self.w.control_at(self.place(element.as_deref(), *x, *y)?);
                let live = hit(live.as_ref());
                if fits(step, live) {
                    return Ok(Some(call));
                }
                // The right thing in another state will not change by waiting.
                if let (Some(l), Doing::Click { on, .. }) = (live, &step.does)
                    && l.role == on.role
                    && l.state.as_deref().unwrap_or("") != on.state
                {
                    return Ok(None);
                }
            }
            if Instant::now() > end {
                return Ok(None);
            }
            self.wait(60)?;
        }
    }

    /// The user did not want what was just done from memory.
    pub fn unlearn(&mut self) {
        if let Some(r) = self.recalled.take() {
            self.w.routines(&mut |all| if r.varied { all.stiffen(&r.ask) } else { all.drop(&r.ask) });
        }
    }

    /// Keeps what was done, now that it worked. If that fails, it takes a little longer next time, and that is all.
    pub fn remember(&mut self, said: &str) {
        let Some(mut trace) = self.trace.take() else { return };
        if !trace.steps.is_empty() {
            let rest = self.w.settle(Settling { since: self.acted_at, quiet: 100, most: 600, ..Settling::default() }, &self.cut);
            let Ok(scene) = rest.and_then(|_| self.scene()) else { return };
            trace.settled(&scene);
        }
        let (r, old) = (trace.result(said, now()), self.recalled.as_ref());
        self.w.routines(&mut |all| match (&r, old) {
            // The same steps under other names teach nothing new.
            (Some(r), Some(old)) if old.ask != r.ask && r.whole && r.steps.len() == old.steps.len() => all.worked(&old.ask),
            (Some(r), _) => all.keep(r.clone()),
            (None, Some(old)) if !old.varied => all.drop(&old.ask),
            _ => {}
        });
    }
}

/// What does not work is said like everything else that did not.
fn said(r: Result<Outcome, Off>) -> Result<Outcome, Off> {
    match r {
        Err(Off::Said(why)) => Ok(Outcome::not(why)),
        r => r,
    }
}
