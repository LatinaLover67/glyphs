//! Which part of the screen goes into a picture, what is left out of it, and when it is at rest.
use super::{
    js::re,
    ui::{Elements, Rect, Window},
};

/// The size of the pictures, and so of the positions Claude answers with.
pub const FRAME: (f64, f64) = (1920.0, 1080.0);
/// Where it cannot be left out of a picture it is painted over.
pub const OWN: &str = "your own panel";
/// So many of the small squares of the screen are a menu, a page or a window. Fewer are a loading circle or a moving
/// picture, which may go on for ever.
pub const BIG: u32 = 40;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Screen {
    pub id: String,
    /// Counted from one.
    pub index: usize,
    pub count: usize,
    pub label: String,
    pub bounds: Rect,
}

/// The screen at one moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sight {
    pub screen: Screen,
    /// What the picture shows. Usually the whole screen; it may reach past its edge.
    pub view: Rect,
    /// The size of the picture.
    pub image: (f64, f64),
    pub images: Vec<String>,
    pub elements: Elements,
    pub windows: Vec<(String, Window)>,
    pub front: Option<Window>,
    /// Private apps that were blacked out.
    pub hidden: Vec<String>,
}

/// The part of the screen around `focus`, usually the window in use. It is never enlarged: a small screen leaves a
/// black edge at the right and the bottom. A window larger than the picture is shrunk to fit.
pub fn view_of(screen: Rect, focus: Option<Rect>, frame: (f64, f64)) -> Rect {
    let f = focus.unwrap_or(screen);
    let (left, top) = (f.x.max(screen.x), f.y.max(screen.y));
    let (right, bottom) = ((f.x + f.width).min(screen.x + screen.width), (f.y + f.height).min(screen.y + screen.height));
    // A window that is not on this screen at all says nothing about where to look.
    if right <= left || bottom <= top {
        return if focus.is_some() { view_of(screen, None, frame) } else { screen };
    }
    let scale = 1f64.max((right - left) / frame.0).max((bottom - top) / frame.1);
    let (width, height) = (round(frame.0 * scale), round(frame.1 * scale));
    let place = |middle: f64, size: f64, from: f64, room: f64| if size >= room { from } else { round(from.max((from + room - size).min(middle - size / 2.0))) };
    Rect { x: place((left + right) / 2.0, width, screen.x, screen.width), y: place((top + bottom) / 2.0, height, screen.y, screen.height), width, height }
}

/// Halves go up, also below zero.
fn round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// What to paint black to hide a private window. In a shrunk picture its edge is blended into what is beside it, so
/// this takes whole points, and two more on every side.
pub fn cover(r: Rect) -> Rect {
    let (x, y) = (r.x.floor() - 2.0, r.y.floor() - 2.0);
    Rect { x, y, width: (r.x + r.width).ceil() + 2.0 - x, height: (r.y + r.height).ceil() + 2.0 - y }
}

/// Whether the picture shows things noticeably smaller than they are.
pub fn is_coarse(view: Rect, image: (f64, f64)) -> bool {
    view.width > image.0 * 1.05
}

/// The private app this window belongs to, by the name the user gave it.
pub fn is_hidden<'a>(w: &Window, hidden: &'a [String]) -> Option<&'a str> {
    let clean = |s: &str| re!(r"\.(exe|app)$").put(&s.trim().to_lowercase(), "");
    let (known, title) = ([clean(&w.app), clean(&w.name)], w.title.to_lowercase());
    hidden.iter().map(String::as_str).find(|h| {
        let name = clean(h);
        super::js::len(&name) > 1 && (known.iter().any(|k| *k == name || k.starts_with(&format!("{name} "))) || title.contains(&name))
    })
}

/// Something that has not reacted by now is probably not going to.
const REACT_MS: i64 = 220;
/// After this long, only something big is still waited for.
const SMALL_MS: i64 = 350;
/// So long after something big, a loading circle still means that more is coming.
const LOADING_MS: i64 = 900;

/// `since` is a time of day. `big`: only a menu, a page or a window counts as a reaction, not a button that lights up.
#[derive(Clone, Copy, Debug, Default)]
pub struct Settling {
    pub since: i64,
    pub quiet: i64,
    pub most: i64,
    pub big: bool,
    /// Something small that goes on is no rest either.
    pub strict: bool,
    /// When a picture was taken that is only good if nothing changes until the end. Then the answer is whether it is.
    pub kept: Option<i64>,
}

/// Whether the wait is over that began at `begun`, and if so, whether the screen has reacted. `last` is when something
/// changed, and when something big did.
pub fn at_rest(s: Settling, begun: i64, now: i64, last: (i64, i64)) -> Option<bool> {
    let (change, big) = last;
    let (reacted, waited) = ((if s.big { big } else { change }) >= s.since, now - begun);
    let moved = if s.big {
        big.max(change.min(big + LOADING_MS))
    } else if now - s.since > SMALL_MS.max(2 * s.quiet) {
        big
    } else {
        change
    };
    let over = waited >= s.most || if reacted { now - moved >= s.quiet } else { waited >= REACT_MS.max(s.quiet) };
    over.then_some(reacted)
}
