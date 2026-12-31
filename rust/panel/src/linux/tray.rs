//! The icon in the tray. Most desktops ask programs over D-Bus for it, and draw it and its menu themselves. Older ones
//! give every program a small window of its own there, and then the menu is ours as well.
use super::{
    bus::{Bus, SOON, V, boxed, options},
    pc, shell,
    x::{Canvas, X, clear_visual, rounded, wayland},
};
use crate::{
    app::news::{MENU, News, chosen},
    look::{self, BODY},
    paint::{Layer, Rect},
    text::{Fit, Type},
};
use std::sync::{Arc, Mutex, OnceLock};
use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};
use x11rb::{
    CURRENT_TIME, NONE,
    connection::Connection,
    protocol::{Event, xproto::*},
    wrapper::ConnectionExt as _,
};

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const ITEM: &str = "org.kde.StatusNotifierItem";
const MENUS: &str = "com.canonical.dbusmenu";
const AT: &str = "/StatusNotifierItem";
const MENU_AT: &str = "/MenuBar";

static TIP: Mutex<String> = Mutex::new(String::new());
static NAME: OnceLock<String> = OnceLock::new();
/// The desktop has taken it over D-Bus, so there must not be another one.
static TAKEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
use std::sync::atomic::Ordering::SeqCst;

/// Our picture at that size. Halved again and again, because one step from large to small loses the thin lines.
pub fn picture(size: u32) -> Pixmap {
    let mut p = Pixmap::decode_png(include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/icon.png"))).expect("our own picture");
    while p.width() != size {
        let to = (p.width() / 2).max(size);
        let mut next = Pixmap::new(to, to).expect("a size above zero");
        let by = to as f32 / p.width() as f32;
        next.draw_pixmap(0, 0, p.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, Transform::from_scale(by, by), None);
        p = next;
    }
    p
}

// ---- Over D-Bus ---------------------------------------------------------------------------------------------------------

fn pictures() -> &'static V {
    static ALL: OnceLock<V> = OnceLock::new();
    ALL.get_or_init(|| {
        let one = |size: u32| {
            let p = picture(size);
            let bytes = p.pixels().iter().flat_map(|c| {
                let c = c.demultiply();
                [c.alpha(), c.red(), c.green(), c.blue()].map(V::Y)
            });
            V::R(vec![V::I(size as i32), V::I(size as i32), V::A("y".into(), bytes.collect())])
        };
        V::A("(iiay)".into(), [22, 32, 48].map(one).to_vec())
    })
}
fn none() -> V {
    V::A("(iiay)".into(), Vec::new())
}
fn hint() -> V {
    V::R(vec!["".into(), none(), TIP.lock().unwrap().as_str().into(), "".into()])
}

fn of_item() -> Vec<(&'static str, V)> {
    vec![
        ("Category", "ApplicationStatus".into()),
        ("Id", "glyphs".into()),
        ("Title", "Glyphs".into()),
        ("Status", "Active".into()),
        ("WindowId", V::I(0)),
        ("IconName", "".into()),
        ("IconPixmap", pictures().clone()),
        ("OverlayIconName", "".into()),
        ("OverlayIconPixmap", none()),
        ("AttentionIconName", "".into()),
        ("AttentionIconPixmap", none()),
        ("AttentionMovieName", "".into()),
        ("IconThemePath", "".into()),
        ("ToolTip", hint()),
        ("ItemIsMenu", false.into()),
        ("Menu", V::O(MENU_AT.into())),
    ]
}
fn of_menu() -> Vec<(&'static str, V)> {
    vec![("Version", V::U(3)), ("TextDirection", "ltr".into()), ("Status", "normal".into()), ("IconThemePath", V::A("s".into(), Vec::new()))]
}

fn asked(what: &str, with: &[V], all: Vec<(&'static str, V)>) -> Option<Vec<V>> {
    match what {
        "Get" => {
            let name = with.get(1)?.text();
            all.into_iter().find(|a| a.0 == name).map(|a| vec![boxed(a.1)])
        }
        "GetAll" => Some(vec![options(&all)]),
        _ => None,
    }
}

/// How one line of the menu is. The line at 0 is the menu itself.
fn line(id: i32) -> Option<V> {
    if id == 0 {
        return Some(options(&[("children-display", "submenu".into())]));
    }
    // Their places are their numbers, because the line between two of them needs one as well.
    let (text, _) = MENU.get(id as usize - 1)?;
    Some(if text.is_empty() { options(&[("type", "separator".into())]) } else { options(&[("label", (*text).into())]) })
}
fn all_lines() -> impl Iterator<Item = i32> {
    0..=MENU.len() as i32
}
fn node(id: i32, below: Vec<V>) -> Option<V> {
    Some(V::R(vec![V::I(id), line(id)?, V::A("v".into(), below)]))
}

fn pressed(id: &V, what: &V) {
    if what.text() == "clicked"
        && let Some(n) = MENU.get((id.number() as usize).wrapping_sub(1)).and_then(|m| chosen(m.1))
    {
        shell::tell(n);
    }
}

fn menu(what: &str, with: &[V]) -> Option<Vec<V>> {
    Some(match what {
        "GetLayout" => {
            let of = with.first()?.number() as i32;
            let below = if of == 0 && with.get(1)?.number() != 0.0 { (1..=MENU.len() as i32).filter_map(|i| node(i, Vec::new())).map(|n| V::V(Box::new(n))).collect() } else { Vec::new() };
            vec![V::U(1), node(of, below)?]
        }
        "GetGroupProperties" => {
            let ids: Vec<i32> = with.first()?.list().iter().map(|v| v.number() as i32).collect();
            let some = all_lines().filter(|i| ids.is_empty() || ids.contains(i)).filter_map(|i| Some(V::R(vec![V::I(i), line(i)?])));
            vec![V::A("(ia{sv})".into(), some.collect())]
        }
        "GetProperty" => vec![boxed(line(with.first()?.number() as i32)?.get(with.get(1)?.text())?.bare().clone())],
        "Event" => {
            pressed(with.first()?, with.get(1)?);
            Vec::new()
        }
        "EventGroup" => {
            with.first()?.list().iter().for_each(|e| pressed(e.at(0), e.at(1)));
            vec![V::A("i".into(), Vec::new())]
        }
        "AboutToShow" => vec![false.into()],
        "AboutToShowGroup" => vec![V::A("i".into(), Vec::new()), V::A("i".into(), Vec::new())],
        _ => return None,
    })
}

fn offer(bus: &Arc<Bus>) {
    bus.offer(AT, |m| match (m.iface.as_str(), m.member.as_str()) {
        (super::bus::PROPERTIES, what) => asked(what, &m.with, of_item()),
        (_, "Activate") => {
            shell::tell(News::Show);
            Some(Vec::new())
        }
        (_, "SecondaryActivate" | "ContextMenu" | "Scroll" | "ProvideXdgActivationToken") => Some(Vec::new()),
        _ => None,
    });
    bus.offer(MENU_AT, |m| if m.iface == super::bus::PROPERTIES { asked(&m.member, &m.with, of_menu()) } else { menu(&m.member, &m.with) });
}

/// Says that there is one. False when nobody is there who would show it.
fn register(bus: &Bus) -> bool {
    let there = bus.property(WATCHER, "/StatusNotifierWatcher", WATCHER, "IsStatusNotifierHostRegistered", SOON).is_some_and(|v| v.yes());
    let name = NAME.get().map_or("", String::as_str);
    let ok = bus.ask(WATCHER, "/StatusNotifierWatcher", WATCHER, "RegisterStatusNotifierItem", &[name.into()], SOON).is_some() && there;
    TAKEN.store(ok, SeqCst);
    ok
}

/// Shows it, wherever there is a place for it, now or as soon as there is one.
pub fn show() {
    *TIP.lock().unwrap() = "Glyphs".into();
    if let Some(bus) = Bus::shared() {
        let name = format!("{ITEM}-{}-1", std::process::id());
        let _ = NAME.set(if bus.own(&name) { name } else { bus.name().into() });
        offer(&bus);
        let me = Arc::downgrade(&bus);
        // The desktop may come after us, or start its bar anew.
        let again = move |new: bool| {
            let me = me.clone();
            std::thread::spawn(move || match me.upgrade() {
                Some(b) if new => _ = register(&b),
                _ => TAKEN.store(false, SeqCst),
            });
        };
        let other = again.clone();
        bus.hear(WATCHER, "StatusNotifierHostRegistered", move |_| other(true));
        bus.hear(super::bus::DBUS, "NameOwnerChanged", move |m| {
            if m.with.first().is_some_and(|v| v.text() == WATCHER) {
                again(m.with.get(2).is_some_and(|v| !v.text().is_empty()));
            }
        });
        register(&bus);
    }
    if !wayland() {
        std::thread::spawn(|| X::open().map(dock));
    }
}

/// What stands beside the icon when the mouse rests on it.
pub fn tip(text: &str) {
    let mut now = TIP.lock().unwrap();
    if *now == text {
        return;
    }
    *now = text.into();
    drop(now);
    if NAME.get().is_some()
        && let Some(bus) = Bus::shared()
    {
        bus.emit(AT, ITEM, "NewToolTip", &[]);
    }
}

pub fn hide() {
    // The desktop notices when the line is closed, and takes the icon away.
    if NAME.get().is_some()
        && let Some(bus) = Bus::shared()
    {
        bus.close();
    }
}

// ---- With a window ------------------------------------------------------------------------------------------------------

struct Dock {
    x: X,
    /// Our window in the bar, and what is drawn on it.
    icon: Option<(Window, Canvas)>,
    menu: Option<Popup>,
}

struct Popup {
    win: Window,
    canvas: Canvas,
    lines: Vec<(Rect, usize)>,
    /// Which one the mouse is on.
    on: Option<usize>,
    k: f32,
    clear: bool,
}

fn bar(x: &X) -> Window {
    let a = x.atom(&format!("_NET_SYSTEM_TRAY_S{}", x.screen));
    x.c.get_selection_owner(a).ok().and_then(|r| r.reply().ok()).map_or(NONE, |r| r.owner)
}

fn dock(x: X) {
    // A bar that comes later says so here.
    let _ = x.c.change_window_attributes(x.root, &ChangeWindowAttributesAux::new().event_mask(EventMask::STRUCTURE_NOTIFY));
    let come = x.atom("MANAGER");
    let mut d = Dock { x, icon: None, menu: None };
    d.enter();
    while let Ok(e) = d.x.c.wait_for_event() {
        match e {
            Event::ClientMessage(m) if m.type_ == come => d.enter(),
            Event::DestroyNotify(e) if d.icon.as_ref().is_some_and(|i| i.0 == e.window) => {
                d.icon = None;
                d.enter();
            }
            Event::Expose(e) if d.icon.as_ref().is_some_and(|i| i.0 == e.window) => d.draw(),
            Event::ConfigureNotify(e) if d.icon.as_ref().is_some_and(|i| i.0 == e.window) => d.draw(),
            Event::ButtonPress(e) if d.icon.as_ref().is_some_and(|i| i.0 == e.event) => match e.detail {
                1 => shell::tell(News::Show),
                3 => d.open(e.root_x as i32, e.root_y as i32),
                _ => {}
            },
            Event::Expose(e) if d.menu.as_ref().is_some_and(|m| m.win == e.window) => d.paint(),
            Event::MotionNotify(e) if d.menu.is_some() => d.point(e.event_x as f32, e.event_y as f32),
            Event::ButtonRelease(e) if d.menu.is_some() => d.pick(e.event_x as f32, e.event_y as f32, false),
            Event::ButtonPress(e) if d.menu.is_some() => d.pick(e.event_x as f32, e.event_y as f32, true),
            Event::KeyPress(_) if d.menu.is_some() => d.close(),
            _ => {}
        }
    }
}

impl Dock {
    fn enter(&mut self) {
        let x = &self.x;
        let bar = bar(x);
        if bar == NONE || self.icon.is_some() || TAKEN.load(SeqCst) {
            return;
        }
        let s = &x.c.setup().roots[x.screen];
        // Bars that can be see-through say which kind of colours they want.
        let wanted = x.numbers(bar, "_NET_SYSTEM_TRAY_VISUAL").first().copied();
        let clear = clear_visual(x).filter(|v| wanted == Some(*v));
        let (depth, visual) = clear.map_or((s.root_depth, s.root_visual), |v| (32, v));
        let (Ok(win), Ok(map)) = (x.c.generate_id(), x.c.generate_id()) else { return };
        let _ = x.c.create_colormap(ColormapAlloc::NONE, map, x.root, visual);
        let how = CreateWindowAux::new().border_pixel(0).colormap(map).event_mask(EventMask::EXPOSURE | EventMask::BUTTON_PRESS | EventMask::STRUCTURE_NOTIFY);
        // 1: what is behind it.
        let how = if clear.is_some() { how.background_pixel(0) } else { how.background_pixmap(1u32) };
        let _ = x.c.create_window(depth, win, x.root, 0, 0, 24, 24, 0, WindowClass::INPUT_OUTPUT, visual, &how);
        x.set(win, "_XEMBED_INFO", "_XEMBED_INFO", &[0, 1]);
        let _ = x.c.change_property8(PropMode::REPLACE, win, x.atom("_NET_WM_NAME"), x.atom("UTF8_STRING"), b"Glyphs");
        let _ = x.c.change_property8(PropMode::REPLACE, win, AtomEnum::WM_CLASS, AtomEnum::STRING, b"glyphs\0Glyphs\0");
        let hints = [1 << 4 | 1 << 8, 0, 0, 0, 0, 16, 16, 0, 0, 0, 0, 0, 0, 0, 0, 22, 22, 0];
        let _ = x.c.change_property32(PropMode::REPLACE, win, AtomEnum::WM_NORMAL_HINTS, AtomEnum::WM_SIZE_HINTS, &hints);
        // 0: it wants to be let in.
        let m = ClientMessageEvent::new(32, bar, x.atom("_NET_SYSTEM_TRAY_OPCODE"), [CURRENT_TIME, 0, win, 0, 0]);
        let _ = x.c.send_event(false, bar, EventMask::NO_EVENT, m);
        x.flush();
        self.icon = Some((win, Canvas::default()));
    }

    fn draw(&mut self) {
        let Some((win, canvas)) = &mut self.icon else { return };
        let Some(p) = self.x.place(*win) else { return };
        let (w, h) = (p.w.max(1) as u32, p.h.max(1) as u32);
        let size = w.min(h).min(48);
        let Some(mut all) = Pixmap::new(w, h) else { return };
        all.draw_pixmap(((w - size) / 2) as i32, ((h - size) / 2) as i32, picture(size).as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        let _ = self.x.c.clear_area(false, *win, 0, 0, 0, 0);
        // What the bar looks like there.
        let on = if p.depth == 32 {
            None
        } else {
            let seen = self.x.c.get_image(ImageFormat::Z_PIXMAP, *win, 0, 0, 1, 1, !0).ok().and_then(|r| r.reply().ok()).map(|r| r.data);
            Some(seen.filter(|d| d.len() >= 3).map_or([40, 40, 40], |d| [d[2], d[1], d[0]]))
        };
        canvas.forget();
        let _ = canvas.lay(&self.x, *win, &all, 1.0, on);
    }

    fn open(&mut self, at_x: i32, at_y: i32) {
        self.close();
        let x = &self.x;
        let k = x.scale() as f32;
        let mut ty = Type::new(k);
        let widest = MENU.iter().map(|(t, _)| ty.block(t, BODY, 400.0, Fit::End).w).fold(0.0, f32::max);
        let (mut lines, mut y) = (Vec::new(), PAD);
        for (t, id) in MENU {
            let h = if t.is_empty() { 9.0 } else { 32.0 };
            lines.push((Rect::new(PAD, y, widest + 28.0, h), id));
            y += h;
        }
        let (w, h) = ((widest + 28.0 + 2.0 * PAD) * k, (y + PAD) * k);
        let (w, h) = (w.ceil() as i32, h.ceil() as i32);
        let [left, top, right, bottom] = x.free(at_x, at_y);
        let left = at_x.min(right - w).max(left);
        let top = if at_y + h > bottom { at_y - h } else { at_y }.max(top);
        let s = &x.c.setup().roots[x.screen];
        let clear = clear_visual(x).filter(|_| x.composited());
        let (depth, visual) = clear.map_or((s.root_depth, s.root_visual), |v| (32, v));
        let (Ok(win), Ok(map)) = (x.c.generate_id(), x.c.generate_id()) else { return };
        let _ = x.c.create_colormap(ColormapAlloc::NONE, map, x.root, visual);
        let how = CreateWindowAux::new().background_pixel(0).border_pixel(0).colormap(map).override_redirect(1).event_mask(EventMask::EXPOSURE);
        let _ = x.c.create_window(depth, win, x.root, left as i16, top as i16, w as u16, h as u16, 0, WindowClass::INPUT_OUTPUT, visual, &how);
        x.set_atoms(win, "_NET_WM_WINDOW_TYPE", &["_NET_WM_WINDOW_TYPE_POPUP_MENU"]);
        if clear.is_none() {
            x.cut(win, Some(&rounded([0, 0, w, h], (RADIUS * k) as i32)));
        }
        let _ = x.c.map_window(win);
        // Every click goes here now, also one beside it, which closes it.
        let all = EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::POINTER_MOTION;
        let _ = x.c.grab_pointer(false, win, all, GrabMode::ASYNC, GrabMode::ASYNC, NONE, NONE, CURRENT_TIME);
        let _ = x.c.grab_keyboard(false, win, CURRENT_TIME, GrabMode::ASYNC, GrabMode::ASYNC);
        x.flush();
        self.menu = Some(Popup { win, canvas: Canvas::default(), lines, on: None, k, clear: clear.is_some() });
        self.paint();
    }

    fn paint(&mut self) {
        let Some(m) = &mut self.menu else { return };
        let (l, mut ty) = (look::look(pc::is_dark()), Type::new(m.k));
        let last = m.lines[m.lines.len() - 1].0;
        let r = Rect::new(0.0, 0.0, last.w + 2.0 * PAD, last.y + last.h + PAD);
        let mut on = Layer::new(r.w, r.h, m.k);
        on.round(r, if m.clear { RADIUS } else { 0.0 }, l.opaque);
        on.frame(r.inset(0.5), RADIUS, 1.0, l.fill);
        for (i, ((rect, id), (text, _))) in m.lines.iter().zip(MENU).enumerate() {
            if *id == 0 {
                on.round(Rect::new(rect.x + 10.0, rect.y + 4.0, rect.w - 20.0, 1.0), 0.0, l.strong);
                continue;
            }
            if m.on == Some(i) {
                on.round(*rect, RADIUS - PAD, l.strong);
            }
            let b = ty.block(text, BODY, rect.w, Fit::End);
            ty.draw(&mut on, &b, rect.x + 14.0, rect.y + (rect.h - b.h) / 2.0, l.text);
        }
        let _ = m.canvas.lay(&self.x, m.win, &on.px, 1.0, None);
    }

    fn at(&self, x: f32, y: f32) -> Option<usize> {
        let m = self.menu.as_ref()?;
        m.lines.iter().position(|l| l.1 != 0 && l.0.holds(x / m.k, y / m.k))
    }
    fn point(&mut self, x: f32, y: f32) {
        let on = self.at(x, y);
        if let Some(m) = &mut self.menu
            && m.on != on
        {
            m.on = on;
            self.paint();
        }
    }
    fn pick(&mut self, x: f32, y: f32, down: bool) {
        let on = self.at(x, y);
        let inside = self.menu.as_ref().is_some_and(|m| m.lines.iter().any(|l| l.0.inset(-PAD).holds(x / m.k, y / m.k)));
        if let (Some(i), false) = (on, down) {
            self.close();
            if let Some(n) = chosen(MENU[i].1) {
                shell::tell(n);
            }
        } else if down && !inside {
            self.close();
        }
    }
    fn close(&mut self) {
        let Some(m) = self.menu.take() else { return };
        let _ = self.x.c.ungrab_pointer(CURRENT_TIME);
        let _ = self.x.c.ungrab_keyboard(CURRENT_TIME);
        let _ = self.x.c.destroy_window(m.win);
        m.canvas.drop(&self.x);
        self.x.flush();
    }
}

const PAD: f32 = 6.0;
const RADIUS: f32 = 14.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_desktop_gets_what_it_asks_for() {
        let said = menu("GetLayout", &[V::I(0), V::I(-1), V::A("s".into(), vec![])]).unwrap();
        assert_eq!(said.iter().map(V::sig).collect::<String>(), "u(ia{sv}av)");
        assert_eq!(said[1].at(2).list().len(), 5);
        assert_eq!(said[1].at(2).list()[0].bare().at(1).get("label").unwrap().text(), "Show Glyphs");
        let all = menu("GetGroupProperties", &[V::A("i".into(), vec![]), V::A("s".into(), vec![])]).unwrap();
        assert_eq!((all[0].sig(), all[0].list().len()), ("a(ia{sv})".into(), 6));
        assert_eq!(menu("GetProperty", &[V::I(2), "label".into()]).unwrap()[0].bare().text(), "Settings");
        assert_eq!(asked("Get", &["".into(), "Id".into()], of_item()).unwrap()[0].bare().text(), "glyphs");
        assert!(asked("Get", &["".into(), "Nonsense".into()], of_item()).is_none());
        assert_eq!(asked("GetAll", &["".into()], of_item()).unwrap()[0].sig(), "a{sv}");
        assert_eq!(pictures().at(0).at(2).list().len(), 22 * 22 * 4);
    }
}
