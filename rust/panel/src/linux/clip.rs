//! The clipboard. Whoever puts something there has to hand it out until somebody else does, so a thread stays for that.
use super::{
    bus::{Bus, V},
    x::{X, kde},
};
use std::time::{Duration, Instant};
use x11rb::{
    CURRENT_TIME, NONE,
    connection::{Connection, RequestConnection},
    protocol::{
        Event,
        xproto::{AtomEnum, ConnectionExt as _, CreateWindowAux, EventMask, PropMode, Property, SELECTION_NOTIFY_EVENT, SelectionNotifyEvent, SelectionRequestEvent, WindowClass},
    },
    wrapper::ConnectionExt as _,
};

/// So long an app may take to hand over what it has put there.
const PATIENCE: Duration = Duration::from_millis(1200);
const TEXTS: [&str; 4] = ["UTF8_STRING", "text/plain;charset=utf-8", "text/plain", "STRING"];
/// What is worth keeping while something else is lent the clipboard. The rest only means something to the app it is from.
const KEPT: [&str; 4] = ["text/html", "text/rtf", "image/png", "text/uri-list"];

pub type Item = (String, Vec<u8>);

struct Asking {
    x: X,
    win: u32,
}

impl Asking {
    fn open() -> Option<Self> {
        let x = X::open()?;
        let win = x.c.generate_id().ok()?;
        x.c.create_window(0, win, x.root, 0, 0, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE)).ok()?;
        Some(Self { x, win })
    }

    fn next(&self, until: Instant) -> Option<Event> {
        loop {
            if let Ok(Some(e)) = self.x.c.poll_for_event() {
                return Some(e);
            }
            if Instant::now() >= until {
                return None;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn piece(&self, a: u32) -> Option<(u32, Vec<u8>)> {
        let r = self.x.c.get_property(true, self.win, a, AtomEnum::ANY, 0, 1 << 26).ok()?.reply().ok()?;
        Some((r.type_, r.value))
    }

    fn get(&self, kind: &str) -> Option<Vec<u8>> {
        let (x, to) = (&self.x, self.x.atom("GLYPHS"));
        x.c.convert_selection(self.win, x.atom("CLIPBOARD"), x.atom(kind), to, CURRENT_TIME).ok()?;
        x.c.flush().ok()?;
        let mut until = Instant::now() + PATIENCE;
        loop {
            match self.next(until)? {
                Event::SelectionNotify(e) if e.property == NONE => return None,
                Event::SelectionNotify(_) => break,
                _ => {}
            }
        }
        let (kind, first) = self.piece(to)?;
        if kind != x.atom("INCR") {
            return Some(first);
        }
        // A large one comes in pieces. Taking one away is what asks for the next.
        let mut all = Vec::new();
        loop {
            let _ = x.c.flush();
            match self.next(until)? {
                Event::PropertyNotify(e) if e.atom == to && e.state == Property::NEW_VALUE => {
                    let (_, more) = self.piece(to)?;
                    if more.is_empty() {
                        return Some(all);
                    }
                    all.extend(more);
                    until = Instant::now() + PATIENCE;
                }
                _ => {}
            }
        }
    }

    fn kinds(&self) -> Vec<String> {
        let all = self.get("TARGETS").unwrap_or_default();
        all.as_chunks::<4>().0.iter().map(|a| self.x.atom_name(u32::from_ne_bytes(*a))).collect()
    }

    fn text(&self, kinds: &[String]) -> Option<String> {
        let kind = TEXTS.iter().find(|t| kinds.iter().any(|k| k == *t))?;
        let all = self.get(kind)?;
        // The oldest kind is Latin-1.
        Some(if *kind == "STRING" { all.iter().map(|b| *b as char).collect() } else { String::from_utf8_lossy(&all).into_owned() })
    }
}

/// The text on it. Empty when there is none.
pub fn text() -> String {
    Asking::open().and_then(|a| a.text(&a.kinds())).unwrap_or_default().replace('\r', "")
}

/// The first of these kinds that is on it.
pub fn first(of: &[&str]) -> Option<Item> {
    let a = Asking::open()?;
    let kinds = a.kinds();
    of.iter().filter(|k| kinds.iter().any(|h| h == *k)).find_map(|k| Some((k.to_string(), a.get(k).filter(|d| !d.is_empty())?)))
}

/// Everything on it that is worth giving back.
pub fn all() -> Vec<Item> {
    let Some(a) = Asking::open() else { return Vec::new() };
    let kinds = a.kinds();
    let mut out: Vec<Item> = a.text(&kinds).map(|t| ("UTF8_STRING".into(), t.into_bytes())).into_iter().collect();
    out.extend(KEPT.iter().filter(|k| kinds.iter().any(|h| h == *k)).filter_map(|k| Some((k.to_string(), a.get(k)?))));
    out
}

pub fn set_text(text: &str) {
    if !text.is_empty() {
        set(vec![("UTF8_STRING".into(), text.as_bytes().to_vec())]);
    }
}

/// Puts this on it. It comes back once it is there.
pub fn set(what: Vec<Item>) {
    let (tell, there) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let Some(a) = Asking::open() else { return };
        let _ = a.x.c.set_selection_owner(a.win, a.x.atom("CLIPBOARD"), CURRENT_TIME);
        let _ = a.x.c.sync();
        let _ = tell.send(());
        while let Ok(e) = a.x.c.wait_for_event() {
            match e {
                Event::SelectionRequest(r) => a.hand_out(&r, &what),
                // Somebody else has put something there.
                Event::SelectionClear(_) => return,
                _ => {}
            }
        }
    });
    let _ = there.recv_timeout(PATIENCE);
}

/// Puts a text on it for a moment. What comes back returns what was there, in full, because it is gone otherwise.
pub fn lend(what: &str) -> Box<dyn FnOnce()> {
    // KDE only listens to X11 apps about it while one of their windows is in front. Its own list of what was copied takes it
    // from everybody.
    let of_kde = |method: &str, with: &[V]| if kde() { Bus::shared()?.ask("org.kde.klipper", "/klipper", "org.kde.klipper.klipper", method, with, 1000) } else { None };
    if let Some(before) = of_kde("getClipboardContents", &[]).and_then(|v| Some(v.first()?.text().to_owned()))
        && of_kde("setClipboardContents", &[what.into()]).is_some()
    {
        return Box::new(move || _ = Bus::shared().and_then(|b| b.ask("org.kde.klipper", "/klipper", "org.kde.klipper.klipper", "setClipboardContents", &[before.into()], 1000)));
    }
    let (before, what) = (all(), what.to_owned());
    set_text(&what);
    Box::new(move || {
        // Whatever the user has copied meanwhile stays.
        if text() != what {
            return;
        }
        if before.is_empty() { clear() } else { set(before) }
    })
}

/// Takes away whatever is on it.
pub fn clear() {
    if let Some(x) = X::open() {
        let _ = x.c.set_selection_owner(NONE, x.atom("CLIPBOARD"), CURRENT_TIME);
        x.sync();
    }
}

impl Asking {
    fn hand_out(&self, r: &SelectionRequestEvent, what: &[Item]) {
        let x = &self.x;
        // Very old apps leave this out.
        let to = if r.property == NONE { r.target } else { r.property };
        let kind = x.atom_name(r.target);
        let is_text = TEXTS.contains(&kind.as_str());
        let has = what.iter().find(|w| w.0 == kind || is_text && w.0 == "UTF8_STRING");
        let done = if kind == "TARGETS" {
            let mut all = vec![x.atom("TARGETS")];
            for (k, _) in what {
                all.extend(if k == "UTF8_STRING" { TEXTS.iter().map(|t| x.atom(t)).collect() } else { vec![x.atom(k)] });
            }
            x.c.change_property32(PropMode::REPLACE, r.requestor, to, AtomEnum::ATOM, &all).is_ok()
        } else {
            has.is_some_and(|(_, d)| d.len() + 64 < x.c.maximum_request_bytes() && x.c.change_property8(PropMode::REPLACE, r.requestor, to, r.target, d).is_ok())
        };
        let said = SelectionNotifyEvent { response_type: SELECTION_NOTIFY_EVENT, sequence: 0, time: r.time, requestor: r.requestor, selection: r.selection, target: r.target, property: if done { to } else { NONE } };
        let _ = x.c.send_event(false, r.requestor, EventMask::NO_EVENT, said);
        let _ = x.c.flush();
    }
}
