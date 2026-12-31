//! The X server, which Wayland desktops mostly have as well for older apps. Every part has a line of its own to it.
use std::{cell::RefCell, collections::HashMap};
use tiny_skia::Pixmap;
use x11rb::{
    CURRENT_TIME, NONE,
    connection::{Connection, RequestConnection},
    protocol::{
        randr::ConnectionExt as _,
        shape::{ConnectionExt as _, SK, SO},
        xproto::{self, AtomEnum, ClientMessageEvent, ClipOrdering, ConfigureWindowAux, ConnectionExt as _, CreateGCAux, EventMask, GetPropertyReply, ImageFormat, MapState, PropMode, Rectangle, StackMode, Window},
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

/// A kind of session that lets no program see or move anything outside its own windows.
pub fn wayland() -> bool {
    let is = |k: &str| std::env::var(k).unwrap_or_default();
    match is("XDG_SESSION_TYPE").as_str() {
        "wayland" => true,
        "x11" => false,
        _ => !is("WAYLAND_DISPLAY").is_empty(),
    }
}

/// What the desktop calls itself, in small letters.
pub fn desktop() -> String {
    std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_lowercase()
}
pub fn gnome() -> bool {
    desktop().contains("gnome")
}
pub fn kde() -> bool {
    desktop().contains("kde")
}

#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub name: String,
    pub primary: bool,
    /// Its left and upper edge, its width and height.
    pub at: [i32; 4],
}

pub struct X {
    pub c: RustConnection,
    pub root: Window,
    pub screen: usize,
    atoms: RefCell<HashMap<String, u32>>,
}

/// Where a window is, without what the window manager puts around it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub depth: u8,
}

impl X {
    pub fn open() -> Option<X> {
        let (c, screen) = x11rb::connect(None).ok()?;
        let root = c.setup().roots.get(screen)?.root;
        Some(X { c, root, screen, atoms: RefCell::default() })
    }

    /// Such as 12401002 for Xwayland 24.1.2.
    pub fn version(&self) -> u32 {
        self.c.setup().release_number
    }

    pub fn atom(&self, name: &str) -> u32 {
        if let Some(a) = self.atoms.borrow().get(name) {
            return *a;
        }
        let a = self.c.intern_atom(false, name.as_bytes()).ok().and_then(|r| r.reply().ok()).map_or(NONE, |r| r.atom);
        self.atoms.borrow_mut().insert(name.into(), a);
        a
    }
    pub fn atom_name(&self, a: u32) -> String {
        self.c.get_atom_name(a).ok().and_then(|r| r.reply().ok()).map(|r| String::from_utf8_lossy(&r.name).into_owned()).unwrap_or_default()
    }

    /// What a window says about itself.
    pub fn property(&self, w: Window, name: &str) -> Option<GetPropertyReply> {
        self.c.get_property(false, w, self.atom(name), AtomEnum::ANY, 0, 1 << 18).ok()?.reply().ok().filter(|r| r.type_ != NONE)
    }
    pub fn numbers(&self, w: Window, name: &str) -> Vec<u32> {
        self.property(w, name).and_then(|p| p.value32().map(|v| v.collect())).unwrap_or_default()
    }
    pub fn text(&self, w: Window, name: &str) -> String {
        self.property(w, name).map(|p| String::from_utf8_lossy(&p.value).trim_end_matches('\0').to_owned()).unwrap_or_default()
    }
    pub fn set(&self, w: Window, name: &str, kind: &str, to: &[u32]) {
        let _ = self.c.change_property32(PropMode::REPLACE, w, self.atom(name), self.atom(kind), to);
    }
    pub fn set_atoms(&self, w: Window, name: &str, to: &[&str]) {
        let to: Vec<u32> = to.iter().map(|a| self.atom(a)).collect();
        self.set(w, name, "ATOM", &to);
    }

    pub fn flush(&self) {
        let _ = self.c.flush();
        // Nobody listens on this line, and what went wrong with a window that is gone is of no interest.
        while let Ok(Some(_)) = self.c.poll_for_event() {}
    }
    /// Everything that was asked has been done.
    pub fn sync(&self) {
        let _ = self.c.sync();
        self.flush();
    }

    /// Tells the window manager something about a window.
    pub fn tell(&self, w: Window, name: &str, with: [u32; 5]) {
        let e = ClientMessageEvent::new(32, w, self.atom(name), with);
        let _ = self.c.send_event(false, self.root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, e);
        self.flush();
    }

    pub fn place(&self, w: Window) -> Option<Place> {
        let (g, t) = (self.c.get_geometry(w).ok()?, self.c.translate_coordinates(w, self.root, 0, 0).ok()?);
        let (g, t) = (g.reply().ok()?, t.reply().ok()?);
        Some(Place { x: t.dst_x as i32, y: t.dst_y as i32, w: g.width as i32, h: g.height as i32, depth: g.depth })
    }
    /// It is on the screen, unless another one lies over it.
    pub fn viewable(&self, w: Window) -> bool {
        self.c.get_window_attributes(w).ok().and_then(|r| r.reply().ok()).is_some_and(|a| a.map_state == MapState::VIEWABLE)
    }
    pub fn tree(&self, w: Window) -> (Window, Vec<Window>) {
        self.c.query_tree(w).ok().and_then(|r| r.reply().ok()).map(|r| (r.parent, r.children)).unwrap_or_default()
    }
    /// The windows people know, the lowest first. Not every window manager keeps the sorted list.
    pub fn clients(&self) -> Vec<Window> {
        ["_NET_CLIENT_LIST_STACKING", "_NET_CLIENT_LIST"].iter().map(|n| self.numbers(self.root, n)).find(|l| !l.is_empty()).unwrap_or_else(|| self.tree(self.root).1)
    }

    /// Where the mouse is, which buttons are down, and the window right under the root that it is over.
    pub fn pointer(&self) -> Option<(i32, i32, u16, Window)> {
        let p = self.c.query_pointer(self.root).ok()?.reply().ok()?;
        Some((p.root_x as i32, p.root_y as i32, u16::from(p.mask), p.child))
    }

    /// Which keys are down, one bit for each.
    pub fn keys(&self) -> [u8; 32] {
        self.c.query_keymap().ok().and_then(|r| r.reply().ok()).map(|r| r.keys).unwrap_or_default()
    }

    /// Without one, there are no see-through windows.
    pub fn composited(&self) -> bool {
        let a = self.atom(&format!("_NET_WM_CM_S{}", self.screen));
        self.c.get_selection_owner(a).ok().and_then(|r| r.reply().ok()).is_some_and(|r| r.owner != NONE)
    }

    /// Where a window takes clicks. Everywhere else they go to what is behind it.
    pub fn takes(&self, w: Window, boxes: &[[i32; 4]]) {
        // None at all would mean everywhere to some, so there is always one, outside of the window.
        let mut all: Vec<Rectangle> = boxes.iter().map(|b| Rectangle { x: b[0] as i16, y: b[1] as i16, width: b[2].max(0) as u16, height: b[3].max(0) as u16 }).collect();
        if all.is_empty() {
            all.push(Rectangle { x: -10, y: -10, width: 1, height: 1 });
        }
        let _ = self.c.shape_rectangles(SO::SET, SK::INPUT, ClipOrdering::UNSORTED, w, 0, 0, &all);
    }
    /// All of it takes clicks again.
    pub fn takes_all(&self, w: Window) {
        let _ = self.c.shape_mask(SO::SET, SK::INPUT, w, 0, 0, NONE);
    }
    /// What of a window can be seen at all. None is all of it.
    pub fn cut(&self, w: Window, to: Option<&[Rectangle]>) {
        let _ = match to {
            Some(r) => self.c.shape_rectangles(SO::SET, SK::BOUNDING, ClipOrdering::UNSORTED, w, 0, 0, r),
            None => self.c.shape_mask(SO::SET, SK::BOUNDING, w, 0, 0, NONE),
        };
    }

    /// Lets clicks through the frame that the window manager put around a window, or not. The window's own shape is not
    /// enough: when a window comes back, the manager of Xfce makes a new frame that takes every click, all over it.
    pub fn frame_through(&self, w: Window, through: bool) {
        let mut frame = w;
        for _ in 0..8 {
            let up = self.tree(frame).0;
            if up == NONE || up == self.root {
                break;
            }
            frame = up;
        }
        if frame != w {
            if through { self.takes(frame, &[[0, 0, 1, 1]]) } else { self.takes_all(frame) }
        }
        self.flush();
    }

    pub fn raise(&self, w: Window) {
        let _ = self.c.configure_window(w, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE));
    }

    /// The main one first, then from left to right.
    pub fn screens(&self) -> Vec<Screen> {
        let list = || self.c.randr_get_monitors(self.root, true).ok()?.reply().ok();
        let mut all: Vec<Screen> = list()
            .map(|r| r.monitors)
            .unwrap_or_default()
            .iter()
            .filter(|m| m.width > 0 && m.height > 0)
            .map(|m| Screen { name: self.atom_name(m.name), primary: m.primary, at: [m.x as i32, m.y as i32, m.width as i32, m.height as i32] })
            .collect();
        if all.is_empty() {
            let s = &self.c.setup().roots[self.screen];
            all.push(Screen { name: "screen".into(), primary: true, at: [0, 0, s.width_in_pixels as i32, s.height_in_pixels as i32] });
        }
        all.sort_by_key(|s| (!s.primary, s.at[0], s.at[1]));
        // Not every desktop says which one that is.
        all[0].primary = true;
        all
    }

    /// The part of the screen around a point that windows may use: its left, upper, right and lower edge.
    pub fn free(&self, x: i32, y: i32) -> [i32; 4] {
        let away = |s: &Screen| {
            let out = |v: i32, from: i32, size: i32| (from - v).max(v - (from + size - 1)).max(0) as i64;
            out(x, s.at[0], s.at[2]).pow(2) + out(y, s.at[1], s.at[3]).pow(2)
        };
        let all = self.screens();
        let s = all.iter().min_by_key(|s| away(s)).unwrap_or(&all[0]).at;
        let whole = [s[0], s[1], s[0] + s[2], s[1] + s[3]];
        let now = self.numbers(self.root, "_NET_CURRENT_DESKTOP").first().copied().unwrap_or(0) as usize;
        let areas = self.numbers(self.root, "_NET_WORKAREA");
        let areas = areas.as_chunks::<4>().0;
        let Some(a) = areas.get(now).or(areas.first()) else { return whole };
        let a: Vec<i32> = a.iter().map(|v| *v as i32).collect();
        // It is one area for all screens together, so with several of them only their common part counts.
        let r = [whole[0].max(a[0]), whole[1].max(a[1]), whole[2].min(a[0] + a[2]), whole[3].min(a[1] + a[3])];
        if r[2] - r[0] > 200 && r[3] - r[1] > 200 { r } else { whole }
    }

    /// How large everything is meant to be. 1 is 100%.
    pub fn scale(&self) -> f64 {
        let dpi = self.text(self.root, "RESOURCE_MANAGER").lines().find_map(|l| l.strip_prefix("Xft.dpi:")?.trim().parse::<f64>().ok());
        let told = || std::env::var("GDK_SCALE").ok()?.parse::<f64>().ok();
        dpi.map(|d| d / 96.0).or_else(told).filter(|s| (0.5..=6.0).contains(s)).unwrap_or(1.0)
    }

    /// Gives a window the keyboard. The window manager does it, so that it knows.
    pub fn front(&self, w: Window) {
        // 2: as if from the taskbar. What an app wants for itself is refused by many.
        self.tell(w, "_NET_ACTIVE_WINDOW", [2, CURRENT_TIME, 0, 0, 0]);
    }

    /// Whether the window manager gives the window the keyboard when it is clicked.
    pub fn takes_keys(&self, w: Window, on: bool) {
        self.set(w, "WM_HINTS", "WM_HINTS", &[1, on as u32, 1, 0, 0, 0, 0, 0, 0]);
        self.flush();
    }
}

/// What a window shows. It keeps the picture, for when the server has forgotten it, and only sends what is new.
#[derive(Default)]
pub struct Canvas {
    gc: u32,
    depth: u8,
    w: usize,
    h: usize,
    data: Vec<u8>,
}

/// As the server wants it. `solid` is how much of it can be seen, and `on` what lies behind it where nothing can be see-through.
pub fn turned(p: &Pixmap, solid: f32, on: Option<[u8; 3]>) -> Vec<u8> {
    let s = (solid.clamp(0.0, 1.0) * 256.0).round() as u32;
    let mut out = Vec::with_capacity(p.data().len());
    for c in p.data().as_chunks::<4>().0 {
        let [r, g, b, a] = c.map(|v| ((v as u32 * s) >> 8).min(255));
        let [r, g, b, a] = match on {
            Some(o) => {
                let under = |v: u32, i: usize| (v + (o[i] as u32 * (255 - a) + 127) / 255).min(255);
                [under(r, 0), under(g, 1), under(b, 2), 255]
            }
            None => [r, g, b, a],
        };
        out.extend_from_slice(&[b as u8, g as u8, r as u8, a as u8]);
    }
    out
}

impl Canvas {
    pub fn lay(&mut self, x: &X, win: Window, p: &Pixmap, solid: f32, on: Option<[u8; 3]>) -> Result<(), String> {
        self.put(x, win, turned(p, solid, on), p.width() as usize, p.height() as usize)
    }

    /// Blue, green, red and how solid it is, line by line.
    pub fn put(&mut self, x: &X, win: Window, data: Vec<u8>, w: usize, h: usize) -> Result<(), String> {
        if self.gc == 0 {
            self.gc = x.c.generate_id().map_err(|e| e.to_string())?;
            x.c.create_gc(self.gc, win, &CreateGCAux::new().graphics_exposures(0)).map_err(|e| e.to_string())?;
            self.depth = x.place(win).map_or(32, |p| p.depth);
        }
        let row = w * 4;
        let same = (self.w, self.h) == (w, h) && self.data.len() == data.len();
        let differs = |y: usize| !same || self.data[y * row..(y + 1) * row] != data[y * row..(y + 1) * row];
        let first = (0..h).find(|y| differs(*y));
        let rows = first.map(|f| f..(f..h).rev().find(|y| differs(*y)).unwrap_or(f) + 1);
        (self.w, self.h, self.data) = (w, h, data);
        rows.map_or(Ok(()), |r| self.send(x, win, r))
    }

    /// The server no longer has it.
    pub fn forget(&mut self) {
        self.data.clear();
    }

    /// All of it once more.
    pub fn again(&self, x: &X, win: Window) {
        let _ = self.send(x, win, 0..self.h);
    }

    fn send(&self, x: &X, win: Window, rows: std::ops::Range<usize>) -> Result<(), String> {
        let row = self.w * 4;
        if row == 0 || rows.is_empty() {
            return Ok(());
        }
        let most = (x.c.maximum_request_bytes().min(4 << 20) - 64) / row;
        for from in rows.clone().step_by(most.max(1)) {
            let to = (from + most.max(1)).min(rows.end);
            x.c.put_image(ImageFormat::Z_PIXMAP, win, self.gc, self.w as u16, (to - from) as u16, 0, from as i16, 0, self.depth, &self.data[from * row..to * row]).map_err(|e| e.to_string())?;
        }
        x.flush();
        Ok(())
    }

    pub fn drop(self, x: &X) {
        if self.gc != 0 {
            let _ = x.c.free_gc(self.gc);
        }
    }
}

/// A box with round corners, put together from rows, for windows that cannot be see-through.
pub fn rounded(b: [i32; 4], radius: i32) -> Vec<Rectangle> {
    let [x, y, w, h] = b;
    let round = radius.min(w / 2).min(h / 2).max(0);
    let mut out = Vec::new();
    let mut add = |x: i32, y: i32, w: i32, h: i32| {
        if w > 0 && h > 0 {
            out.push(Rectangle { x: x as i16, y: y as i16, width: w as u16, height: h as u16 });
        }
    };
    for i in 0..round {
        let up = round as f32 - i as f32 - 0.5;
        let off = (round as f32 - ((round * round) as f32 - up * up).max(0.0).sqrt()).ceil() as i32;
        add(x + off, y + i, w - 2 * off, 1);
        add(x + off, y + h - 1 - i, w - 2 * off, 1);
    }
    add(x, y + round, w, h - 2 * round);
    out
}

/// The kind of colours that can be see-through, if the server has it.
pub fn clear_visual(x: &X) -> Option<xproto::Visualid> {
    let s = &x.c.setup().roots[x.screen];
    s.allowed_depths.iter().filter(|d| d.depth == 32).flat_map(|d| &d.visuals).find(|v| v.class == xproto::VisualClass::TRUE_COLOR).map(|v| v.visual_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_are_round() {
        let r = rounded([10, 20, 100, 60], 12);
        assert_eq!(r.len(), 25);
        assert!(r[0].x > 14 && r[0].width < 92, "{:?}", r[0]);
        assert_eq!((r[24].x, r[24].y, r[24].width, r[24].height), (10, 32, 100, 36));
        assert!(rounded([0, 0, 4, 0], 5).is_empty());
    }

    #[test]
    fn a_picture_for_the_server() {
        let mut p = Pixmap::new(1, 1).unwrap();
        p.data_mut().copy_from_slice(&[100, 50, 20, 128]);
        assert_eq!(turned(&p, 1.0, None), [20, 50, 100, 128]);
        assert_eq!(turned(&p, 0.5, None), [10, 25, 50, 64]);
        assert_eq!(turned(&p, 1.0, Some([200, 100, 0])), [20, 100, 200, 255]);
    }
}
