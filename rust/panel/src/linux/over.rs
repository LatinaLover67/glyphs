//! Shows on Linux what draw.rs paints: a small window for each picture, that clicks go through and the window manager
//! knows nothing about. Where no window can be see-through, each is cut to what is drawn on it.
use super::{
    see::hide,
    tiles,
    window::swallows,
    x::{Canvas, X, clear_visual, wayland},
};
use crate::{
    above::{self, Above},
    draw::Patch,
    wire::{Ask, asked, tell},
};
use serde_json::json;
use std::{
    rc::Rc,
    sync::mpsc::{RecvTimeoutError, channel},
    time::{Duration, Instant},
};
use tiny_skia::Pixmap;
use x11rb::{
    connection::Connection,
    protocol::xproto::{ColormapAlloc, ConfigureWindowAux, ConnectionExt as _, CreateWindowAux, Rectangle, StackMode, Visualid, WindowClass},
};

/// So many windows are kept for the next pictures. The trail needs new ones all the time.
const SPARE: usize = 16;

struct Pane {
    win: u32,
    canvas: Canvas,
}

struct Panes {
    x: Option<(X, Visualid, u32)>,
    /// Nothing can be see-through here.
    dull: bool,
    /// From the bottom to the top.
    shown: Vec<(Pane, Patch)>,
    spare: Vec<Pane>,
    private: bool,
    /// Hyprland forgets what it was told about a window that goes, so there they only become too small to be seen.
    stays: bool,
    last: Instant,
}

impl Panes {
    fn new() -> Panes {
        let x = X::open();
        let dull = !wayland() && x.as_ref().is_some_and(|x| !x.composited());
        // Where a window takes every click, one that points at a button would keep the user from pressing it.
        let x = x.filter(|x| !swallows(x)).and_then(|x| {
            let v = clear_visual(&x)?;
            let map = x.c.generate_id().ok()?;
            x.c.create_colormap(ColormapAlloc::NONE, map, x.root, v).ok()?;
            Some((x, v, map))
        });
        if x.is_none() {
            eprintln!("draw: nothing can be shown here");
        }
        let stays = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some();
        Panes { x, dull, shown: Vec::new(), spare: Vec::new(), private: true, stays, last: Instant::now() }
    }

    fn window(&mut self, p: &Patch) -> Result<Pane, String> {
        let Some((x, visual, map)) = &self.x else { return Err("there is no screen".into()) };
        let (w, h) = (p.image.width() as u16, p.image.height() as u16);
        if let Some(pane) = self.spare.pop() {
            return Ok(pane);
        }
        let wrong = |e: &dyn std::fmt::Display| e.to_string();
        let win = x.c.generate_id().map_err(|e| wrong(&e))?;
        let how = CreateWindowAux::new().background_pixel(0).border_pixel(0).colormap(*map).override_redirect(1);
        x.c.create_window(32, win, x.root, p.x as i16, p.y as i16, w, h, 0, WindowClass::INPUT_OUTPUT, *visual, &how).map_err(|e| wrong(&e))?;
        x.set_atoms(win, "_NET_WM_WINDOW_TYPE", &["_NET_WM_WINDOW_TYPE_NOTIFICATION"]);
        x.set(win, "_NET_WM_PID", "CARDINAL", &[std::process::id()]);
        x.takes(win, &[]);
        if self.private {
            hide(x, win, Some(&[]));
        }
        Ok(Pane { win, canvas: Canvas::default() })
    }

    /// Hyprland now and then never hears of a window when several come at once. So there they come one by one, before they
    /// are needed, and one that it does not know comes again.
    fn stock(&mut self, p: &Patch, n: usize) -> Result<(), String> {
        if !tiles::is_hypr() {
            return Ok(());
        }
        let mut fresh = Vec::new();
        for _ in self.spare.len()..n {
            let some = std::mem::take(&mut self.spare);
            let pane = self.window(p);
            self.spare = some;
            let mut pane = pane?;
            let Some((x, ..)) = &self.x else { break };
            let before = tiles::hypr_count();
            let known = (0..4).any(|_| {
                let _ = x.c.unmap_window(pane.win);
                let _ = x.c.configure_window(pane.win, &ConfigureWindowAux::new().x(0).y(0).width(8).height(8));
                let _ = x.c.map_window(pane.win);
                pane.canvas.forget();
                let _ = pane.canvas.put(x, pane.win, vec![0; 8 * 8 * 4], 8, 8);
                x.sync();
                tiles::hypr_knows(before + 1)
            });
            if !known {
                eprintln!("draw: Hyprland does not know one of the windows");
            }
            fresh.push(pane);
        }
        if !fresh.is_empty() {
            self.spare.append(&mut fresh);
            tiles::plain_in_hypr(true);
        }
        Ok(())
    }

    fn away(&mut self, mut pane: Pane) {
        let Some((x, ..)) = &self.x else { return };
        if self.spare.len() >= SPARE {
            let _ = x.c.destroy_window(pane.win);
            pane.canvas.drop(x);
            return;
        }
        if self.stays {
            let _ = x.c.configure_window(pane.win, &ConfigureWindowAux::new().x(0).y(0).width(1).height(1));
            let _ = pane.canvas.put(x, pane.win, vec![0; 4], 1, 1);
        } else {
            let _ = x.c.unmap_window(pane.win);
        }
        self.spare.push(pane);
    }

    fn lay(&mut self, patches: Vec<Patch>) -> Result<(), String> {
        if self.x.is_none() {
            return Ok(());
        }
        let mut old: Vec<Option<(Pane, Patch)>> = std::mem::take(&mut self.shown).into_iter().map(Some).collect();
        for o in &mut old {
            if o.as_ref().is_some_and(|o| !patches.iter().any(|p| p.key == o.1.key)) {
                let (pane, _) = o.take().expect("looked at above");
                self.away(pane);
            }
        }
        let mut fresh = false;
        if self.stays && let Some(p) = patches.first() {
            self.stock(p, patches.len().saturating_sub(old.iter().flatten().count()))?;
        }
        // From the bottom to the top. Behind the first new one, all of them are put on top once more.
        for p in patches {
            let known = old.iter_mut().find(|o| o.as_ref().is_some_and(|o| o.1.key == p.key)).and_then(Option::take);
            let (new, (mut pane, was)) = match known {
                Some((pane, was)) => (false, (pane, Some(was))),
                None => (true, (self.window(&p)?, None)),
            };
            fresh |= new;
            let Some((x, ..)) = &self.x else { break };
            let same = was.as_ref().is_some_and(|w| Rc::ptr_eq(&w.image, &p.image));
            let mut to = ConfigureWindowAux::new();
            if new || was.as_ref().is_some_and(|w| (w.x, w.y) != (p.x, p.y)) {
                to = to.x(p.x).y(p.y);
            }
            if !same {
                to = to.width(p.image.width()).height(p.image.height());
            }
            if fresh {
                to = to.stack_mode(StackMode::ABOVE);
            }
            let _ = x.c.configure_window(pane.win, &to);
            if new {
                // What it showed the last time is gone.
                pane.canvas.forget();
                let _ = x.c.map_window(pane.win);
            }
            if !same || was.is_some_and(|w| w.opacity != p.opacity) {
                if self.dull {
                    x.cut(pane.win, Some(&inked(&p.image, p.opacity)));
                }
                pane.canvas.lay(x, pane.win, &p.image, p.opacity, None)?;
            }
            self.shown.push((pane, p));
        }
        if let Some((x, ..)) = &self.x {
            x.flush();
        }
        Ok(())
    }
}

/// Where a picture is more there than not, row by row.
fn inked(p: &Pixmap, opacity: f32) -> Vec<Rectangle> {
    let mut out: Vec<Rectangle> = Vec::new();
    for (y, row) in p.pixels().chunks(p.width() as usize).enumerate() {
        let is = |x: usize| row[x].alpha() as f32 * opacity >= 110.0;
        let mut x = 0;
        while x < row.len() {
            let from = x;
            while x < row.len() && is(x) {
                x += 1;
            }
            if x > from {
                out.push(Rectangle { x: from as i16, y: y as i16, width: (x - from) as u16, height: 1 });
            }
            x += 1;
        }
    }
    out
}

impl above::Panes for Panes {
    /// Nothing is left out of a picture here. What looks at the screen for Glyphs puts back what is behind them.
    fn protect(&mut self, on: bool) -> Result<bool, String> {
        self.private = on;
        if let Some((x, ..)) = &self.x {
            for p in self.shown.iter().map(|p| &p.0).chain(&self.spare) {
                hide(x, p.win, on.then_some(&[]));
            }
            x.flush();
        }
        Ok(true)
    }
    fn show(&mut self, patches: Vec<Patch>) -> Result<(), String> {
        self.lay(patches)
    }
    fn settle(&mut self) {
        if let Some((x, ..)) = &self.x {
            x.sync();
        }
        std::thread::sleep(Duration::from_millis(15).saturating_sub(self.last.elapsed()));
        self.last = Instant::now();
    }
}

pub fn run() -> Result<(), String> {
    let ((to, news), (wake, woken)) = (channel::<Ask>(), channel());
    std::thread::spawn(move || asked(|a| to.send(a).is_ok() && wake.send(()).is_ok()));
    tell(&json!({ "t": "ready" }));
    let mut above = Above::new(Panes::new(), news);
    loop {
        let more = match above.tick() {
            Some(s) => woken.recv_timeout(Duration::from_secs_f64(s)),
            None => woken.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        // The app is gone.
        if more == Err(RecvTimeoutError::Disconnected) {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_is_cut_to_what_is_on_it() {
        let mut p = Pixmap::new(4, 2).unwrap();
        for i in [1, 2, 7] {
            p.pixels_mut()[i] = tiny_skia::PremultipliedColorU8::from_rgba(200, 0, 0, 200).unwrap();
        }
        let all: Vec<_> = inked(&p, 1.0).iter().map(|r| (r.x, r.y, r.width)).collect();
        assert_eq!((all, inked(&p, 0.3).len()), (vec![(1, 0, 2), (3, 1, 1)], 0));
    }
}
