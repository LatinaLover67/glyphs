//! Pictures of the screen on Linux.
//!
//! No Linux desktop can keep a window out of a picture. So what lies behind the windows of Glyphs is looked up and put in
//! their place: a desktop with effects keeps the whole contents of every window, also of the parts that are covered.
use super::{
    see_wayland as other,
    x::{Place, X, wayland},
};
use crate::{
    still::Box2,
    watch::{Seen, Source, Way},
};
use std::{ffi::c_void, os::fd::FromRawFd, ptr};
use x11rb::{
    NONE,
    connection::Connection,
    protocol::{
        composite::{ConnectionExt as _, Redirect},
        shm::ConnectionExt as _,
        xproto::{AtomEnum, ConnectionExt as _, ImageFormat, MapState, Window, WindowClass},
    },
};

pub use super::see_wayland::given;
pub const WAYS: &[Way] = &[("through the desktop", other::open), ("through the X server", |a| Ok(Box::new(Root::open(a)?)))];

// ---- Which windows are not to be seen ----------------------------------------------------------------------

const HIDDEN: &str = "_GLYPHS_HIDDEN";

/// Says that a window is to be left out of the pictures, and where there is something on it. None: it may be seen.
pub fn hide(x: &X, win: Window, boxes: Option<&[[i32; 4]]>) {
    match boxes {
        Some(b) => {
            let all: Vec<u32> = [1].into_iter().chain(b.iter().flatten().map(|v| *v as u32)).collect();
            x.set(win, HIDDEN, "CARDINAL", &all);
        }
        None => _ = x.c.delete_property(win, x.atom(HIDDEN)),
    }
}

/// Those that are open now, and where there is something on them.
pub fn hidden(x: &X) -> Vec<(Window, Vec<[i32; 4]>)> {
    let mut all = x.tree(x.root).1;
    all.extend(x.numbers(x.root, "_NET_CLIENT_LIST"));
    all.sort_unstable();
    all.dedup();
    let name = x.atom(HIDDEN);
    // All of them are asked at once, and then all answers are read.
    let asked: Vec<_> = all.iter().filter_map(|w| Some((*w, x.c.get_property(false, *w, name, AtomEnum::ANY, 0, 1024).ok()?))).collect();
    asked
        .into_iter()
        .filter_map(|(w, a)| {
            let v: Vec<i32> = a.reply().ok().filter(|r| r.type_ != NONE)?.value32()?.map(|v| v as i32).collect();
            Some((w, v.get(1..)?.as_chunks::<4>().0.to_vec()))
        })
        .collect()
}

// ---- Pictures in memory -----------------------------------------------------------------------------------------

/// Blue, green, red and how solid it is, line by line.
#[derive(Clone, Default)]
pub struct Layer {
    pub at: Box2,
    pub data: Vec<u8>,
}

pub fn overlap(a: Box2, b: Box2) -> Option<Box2> {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    let r = Box2 { x, y, w: (a.x + a.w).min(b.x + b.w) - x, h: (a.y + a.h).min(b.y + b.h) - y };
    (r.w > 0 && r.h > 0).then_some(r)
}

impl Layer {
    pub fn empty(at: Box2) -> Layer {
        Layer { at, data: vec![0; at.w.max(0) as usize * at.h.max(0) as usize * 4] }
    }
    fn row(&self, x: i32, y: i32, w: i32) -> std::ops::Range<usize> {
        let from = ((y - self.at.y) as usize * self.at.w as usize + (x - self.at.x) as usize) * 4;
        from..from + w as usize * 4
    }

    /// Lays `over` on top. Its colours have been multiplied by how solid it is, as X has it.
    fn blend(&mut self, over: &Layer, solid: bool) {
        let Some(b) = overlap(self.at, over.at) else { return };
        for y in b.y..b.y + b.h {
            let (to, from) = (self.row(b.x, y, b.w), over.row(b.x, y, b.w));
            let (to, from) = (&mut self.data[to], &over.data[from]);
            if solid {
                to.copy_from_slice(from);
                continue;
            }
            for (t, f) in to.as_chunks_mut::<4>().0.iter_mut().zip(from.as_chunks::<4>().0) {
                match f[3] {
                    0 => {}
                    255 => *t = *f,
                    a => (0..3).for_each(|c| t[c] = (f[c] as u32 + (t[c] as u32 * (255 - a as u32) + 127) / 255).min(255) as u8),
                }
            }
        }
    }

    /// Puts back what was there before `over` was drawn on it.
    fn uncover(&mut self, over: &Layer, under: &Layer) {
        let Some(b) = overlap(self.at, under.at).and_then(|b| overlap(b, over.at)) else { return };
        for y in b.y..b.y + b.h {
            let (to, o, u) = (self.row(b.x, y, b.w), over.row(b.x, y, b.w), under.row(b.x, y, b.w));
            let all = self.data[to].as_chunks_mut::<4>().0.iter_mut().zip(over.data[o].as_chunks::<4>().0).zip(under.data[u].as_chunks::<4>().0);
            for ((t, o), u) in all {
                if o[3] > 0 {
                    *t = *u;
                }
            }
        }
    }

    /// The part where something is drawn.
    fn inked(&self) -> Option<Box2> {
        let w = self.at.w as usize;
        let (mut left, mut right, mut rows) = (w, 0, None);
        for (y, row) in self.data.chunks_exact(w * 4).enumerate() {
            let there = |c: &[u8; 4]| c[3] > 0;
            let cells = row.as_chunks::<4>().0;
            let Some(first) = cells.iter().position(there) else { continue };
            left = left.min(first);
            right = right.max(cells.iter().rposition(there).unwrap_or(first));
            rows = Some((rows.map_or(y, |r: (usize, usize)| r.0), y));
        }
        rows.map(|(top, bottom)| Box2 { x: self.at.x + left as i32, y: self.at.y + top as i32, w: (right - left + 1) as i32, h: (bottom - top + 1) as i32 })
    }

    /// A piece of it.
    pub fn cut(&self, part: Box2) -> Vec<u8> {
        let mut out = Layer::empty(part);
        out.blend(self, true);
        out.data
    }

    /// Much smaller, but enough to compare.
    pub fn small(&self) -> (Vec<u8>, usize, usize) {
        let (w, h) = (self.at.w as usize, self.at.h as usize);
        let (sw, sh) = (w.min(crate::still::COLS * 4), h.min(crate::still::ROWS * 4));
        let mut out = Vec::with_capacity(sw * sh * 4);
        for y in 0..sh {
            let row = y * h / sh * w;
            for x in 0..sw {
                let at = (row + x * w / sw) * 4;
                out.extend_from_slice(&self.data[at..at + 4]);
            }
        }
        (out, sw, sh)
    }
}

// ---- The X server ------------------------------------------------------------------------------------------------

/// Memory that the X server writes into directly.
struct Shared {
    at: *mut c_void,
    len: usize,
    seg: u32,
}

impl Shared {
    fn new(x: &X, len: usize) -> Option<Shared> {
        x.c.shm_query_version().ok()?.reply().ok().filter(|v| (v.major_version, v.minor_version) >= (1, 2))?;
        // SAFETY: the file is new and ours, and as large as what is mapped.
        let (at, file) = unsafe {
            let fd = libc::memfd_create(c"glyphs".as_ptr(), libc::MFD_CLOEXEC);
            if fd < 0 {
                return None;
            }
            let file = std::os::fd::OwnedFd::from_raw_fd(fd);
            if libc::ftruncate(fd, len as i64) != 0 {
                return None;
            }
            let at = libc::mmap(ptr::null_mut(), len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, fd, 0);
            (at, file)
        };
        if at == libc::MAP_FAILED {
            return None;
        }
        let seg = x.c.generate_id().ok()?;
        let me = Shared { at, len, seg };
        // A server on another computer cannot do this.
        x.c.shm_attach_fd(seg, file, false).ok()?.check().ok()?;
        Some(me)
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        // SAFETY: it was mapped with that length, and nobody has it anymore.
        unsafe { libc::munmap(self.at, self.len) };
    }
}

struct Root {
    x: X,
    screen: Box2,
    shared: Option<Shared>,
    now: Layer,
    /// Our own windows have been taken out of it.
    clean: bool,
    kept: Vec<u8>,
}

impl Root {
    fn open(area: Box2) -> Seen<Root> {
        let x = X::open().ok_or("There is no X server.")?;
        let s = x.place(x.root).ok_or("The X server does not say how large the screen is.")?;
        let screen = Box2 { x: 0, y: 0, w: s.w, h: s.h };
        let area = overlap(area, screen).unwrap_or(screen);
        if !wayland() && !x.composited() && x.c.composite_query_version(0, 4).is_ok_and(|c| c.reply().is_ok()) {
            // Where nothing else keeps the contents of covered windows, the X server does it as long as this runs.
            let _ = x.c.composite_redirect_subwindows(x.root, Redirect::AUTOMATIC);
            x.sync();
        }
        let shared = Shared::new(&x, area.w as usize * area.h as usize * 4);
        Ok(Root { x, screen, shared, now: Layer::empty(area), clean: true, kept: Vec::new() })
    }

    fn pixels(&self, of: u32, r: Box2) -> Option<(Vec<u8>, u8)> {
        let bytes = r.w as usize * r.h as usize * 4;
        if let Some(s) = self.shared.as_ref().filter(|s| bytes <= s.len) {
            let got = self.x.c.shm_get_image(of, r.x as i16, r.y as i16, r.w as u16, r.h as u16, !0, ImageFormat::Z_PIXMAP.into(), s.seg, 0).ok()?.reply().ok()?;
            // SAFETY: the server has written all of it before it answered, and does not touch it until it is asked again.
            let data = unsafe { std::slice::from_raw_parts(s.at.cast::<u8>(), bytes) }.to_vec();
            return (got.size as usize == bytes).then_some((data, got.depth));
        }
        let got = self.x.c.get_image(ImageFormat::Z_PIXMAP, of, r.x as i16, r.y as i16, r.w as u16, r.h as u16, !0).ok()?.reply().ok()?;
        (got.data.len() == bytes).then_some((got.data, got.depth))
    }

    /// What of a window is in this box, and whether nothing shines through.
    fn part(&self, w: Window, within: Box2) -> Option<(Layer, bool)> {
        let a = self.x.c.get_window_attributes(w).ok()?;
        let Place { x, y, w: width, h: height, .. } = self.x.place(w)?;
        let a = a.reply().ok()?;
        if a.map_state != MapState::VIEWABLE || a.class == WindowClass::INPUT_ONLY {
            return None;
        }
        let at = overlap(Box2 { x, y, w: width, h: height }, overlap(within, self.screen)?)?;
        let (data, depth) = self.pixels(w, Box2 { x: at.x - x, y: at.y - y, ..at })?;
        Some((Layer { at, data }, depth != 32))
    }

    /// The outermost window around one of ours, which is the one that lies among the others.
    fn outermost(&self, mut w: Window) -> Window {
        for _ in 0..8 {
            let up = self.x.tree(w).0;
            if up == NONE || up == self.x.root {
                break;
            }
            w = up;
        }
        w
    }

    /// Everything in the box, from the wallpaper up, except our own windows.
    fn behind(&self, at: Box2, ours: &[Window]) -> Layer {
        let mut out = Layer::empty(at);
        if let Some(paper) = self.x.numbers(self.x.root, "_XROOTPMAP_ID").first()
            && let Some((data, _)) = self.pixels(*paper, at)
        {
            out.data = data;
        }
        let mut parts = Vec::new();
        for w in self.x.tree(self.x.root).1.into_iter().rev().filter(|w| !ours.contains(w)) {
            let Some((layer, solid)) = self.part(w, at) else { continue };
            let all = solid && layer.at == at;
            parts.push((layer, solid));
            // Nothing below this one can be seen.
            if all {
                break;
            }
        }
        parts.iter().rev().for_each(|(l, solid)| out.blend(l, *solid));
        out
    }

    fn clean(&mut self) {
        if std::mem::replace(&mut self.clean, true) {
            return;
        }
        let ours: Vec<(Window, Window)> = hidden(&self.x).into_iter().map(|(w, _)| (w, self.outermost(w))).collect();
        let tops: Vec<Window> = ours.iter().map(|o| o.1).collect();
        for (w, _) in &ours {
            let Some((mut layer, solid)) = self.part(*w, self.now.at) else { continue };
            if solid {
                // Without see-through windows, all of it is ours.
                layer.data.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
            }
            let Some(at) = layer.inked() else { continue };
            let under = self.behind(at, &tops);
            self.now.uncover(&layer, &under);
        }
    }
}

impl Source for Root {
    fn look(&mut self) -> Seen<bool> {
        let (data, _) = self.pixels(self.x.root, self.now.at).ok_or("The X server did not hand out a picture of the screen.")?;
        (self.now.data, self.clean) = (data, false);
        Ok(true)
    }
    fn size(&self) -> (i32, i32) {
        (self.now.at.w, self.now.at.h)
    }
    fn glance(&mut self) -> Seen<(Vec<u8>, usize, usize)> {
        self.clean();
        Ok(self.now.small())
    }
    fn read(&mut self, part: Box2, kept: bool) -> Seen<Vec<u8>> {
        self.clean();
        let part = Box2 { x: part.x + self.now.at.x, y: part.y + self.now.at.y, ..part };
        if !kept {
            return Ok(self.now.cut(part));
        }
        let kept = Layer { at: self.now.at, data: std::mem::take(&mut self.kept) };
        let out = kept.cut(part);
        self.kept = kept.data;
        Ok(out)
    }
    fn keep(&mut self) -> Seen<()> {
        self.clean();
        self.kept.clone_from(&self.now.data);
        Ok(())
    }
    /// An empty desktop without a wallpaper is black there, but on Wayland it is black because nobody may look.
    fn sure(&self) -> bool {
        !wayland()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(x: i32, y: i32, w: i32, h: i32, c: [u8; 4]) -> Layer {
        Layer { at: Box2 { x, y, w, h }, data: c.repeat((w * h) as usize) }
    }

    #[test]
    fn what_is_behind_comes_back() {
        // A dark page, a half see-through window on it, and nothing in the rest of that window.
        let page = of(0, 0, 6, 4, [10, 20, 30, 255]);
        let mut over = of(1, 1, 4, 2, [0; 4]);
        over.data[4..8].copy_from_slice(&[60, 60, 60, 128]);
        assert_eq!(over.inked(), Some(Box2 { x: 2, y: 1, w: 1, h: 1 }));
        let mut seen = page.clone();
        seen.blend(&over, false);
        assert_eq!(seen.cut(Box2 { x: 2, y: 1, w: 1, h: 1 }), [65, 70, 75, 255]);
        seen.uncover(&over, &page);
        assert_eq!(seen.data, page.data);
        assert!(of(0, 0, 2, 2, [1, 1, 1, 0]).inked().is_none());
    }

    #[test]
    fn beyond_the_edge_it_is_black() {
        let page = of(0, 0, 2, 1, [9, 9, 9, 255]);
        assert_eq!(page.cut(Box2 { x: 1, y: 0, w: 2, h: 1 }), [9, 9, 9, 255, 0, 0, 0, 0]);
        assert_eq!(page.small().1, 2);
    }
}
