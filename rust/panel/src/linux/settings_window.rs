//! The settings on Linux: a window without the frame of the desktop, because the page has its own buttons.
use super::{
    clip, keys, shm,
    window::{events, number},
    x::{Canvas, X},
};
use crate::{
    leaf::{self, Frame, Then},
    settings::{LEAST, SIZE},
    wire::{Ask, answer, asked, tell},
};
use serde_json::json;
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;
use winit::{
    application::ApplicationHandler,
    dpi::{PhysicalPosition, PhysicalSize},
    event::{ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow},
    keyboard::ModifiersState,
    platform::{wayland::WindowAttributesExtWayland, x11::WindowAttributesExtX11},
    window::{CursorIcon, Icon, ResizeDirection, Window, WindowId},
};

/// How close to the edge the mouse changes the size, and how round the corners are.
const EDGE: f32 = 6.0;
const CORNER: f32 = 12.0;

enum Wish {
    Asked(Ask),
    Quit,
}

struct Here {
    shm: Option<shm::Sheet>,
    canvas: Canvas,
    x: Option<(X, u32)>,
    win: Window,
    /// Where nothing can be see-through, the corners stay as they are.
    round: bool,
    mods: ModifiersState,
}

/// Cuts the corners off, so softly that no steps are to be seen.
fn corners(p: &Pixmap, radius: f32) -> Pixmap {
    let mut out = p.clone();
    let (w, h, r) = (p.width() as usize, p.height() as usize, radius.ceil() as usize);
    if r * 2 > w.min(h) {
        return out;
    }
    let data = out.data_mut();
    for y in 0..r {
        for x in 0..r {
            let away = (radius - x as f32 - 0.5).hypot(radius - y as f32 - 0.5);
            let seen = (radius - away + 0.5).clamp(0.0, 1.0);
            if seen < 1.0 {
                for (x, y) in [(x, y), (w - 1 - x, y), (x, h - 1 - y), (w - 1 - x, h - 1 - y)] {
                    let at = (y * w + x) * 4;
                    data[at..at + 4].iter_mut().for_each(|v| *v = (*v as f32 * seen) as u8);
                }
            }
        }
    }
    out
}

impl Frame for Here {
    fn k(&self) -> f32 {
        self.x.as_ref().map_or(self.win.scale_factor(), |x| x.0.scale()) as f32
    }
    fn large(&self) -> bool {
        self.win.is_maximized() || self.win.fullscreen().is_some()
    }
    fn look(&mut self, _: bool) -> bool {
        false
    }
    fn lay(&mut self, picture: &Pixmap) -> Result<(), String> {
        let cut = (self.round && !self.large()).then(|| corners(picture, CORNER * self.k()));
        let picture = cut.as_ref().unwrap_or(picture);
        match (&self.x, &mut self.shm) {
            (Some((x, id)), _) => self.canvas.lay(x, *id, picture, 1.0, None),
            (_, Some(s)) => s.lay(picture, 1.0),
            _ => Ok(()),
        }
    }
    fn corner(&self) -> (i32, i32) {
        self.x.as_ref().and_then(|(x, id)| x.place(*id)).map_or((0, 0), |p| (p.x, p.y))
    }
    fn copy(&mut self, text: &str) {
        clip::set_text(text);
    }
    fn held(&self, key: i32) -> bool {
        keys::held(self.mods, key)
    }
}

type App = leaf::App<Here>;

struct Loop {
    app: Option<App>,
    failed: Option<String>,
    mouse: (f32, f32),
    clicked: Option<(Instant, (f32, f32))>,
}

pub fn icon() -> Option<Icon> {
    let p = Pixmap::decode_png(include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/icon.png"))).ok()?;
    let plain = p.pixels().iter().flat_map(|c| {
        let c = c.demultiply();
        [c.red(), c.green(), c.blue(), c.alpha()]
    });
    Icon::from_rgba(plain.collect(), p.width(), p.height()).ok()
}

fn window(events: &ActiveEventLoop) -> Result<Here, String> {
    let x = if std::env::var_os("DISPLAY").is_some() { X::open() } else { None };
    let round = x.as_ref().is_none_or(|x| super::x::wayland() || x.composited());
    let k = x.as_ref().map_or(1.0, |x| x.scale() as f32);
    let (mut w, mut h) = ((SIZE.0 * k) as i32, (SIZE.1 * k) as i32);
    let mut how = Window::default_attributes().with_title("Glyphs settings").with_decorations(false).with_transparent(round).with_visible(false).with_window_icon(icon());
    if let Some(x) = &x {
        // In the middle of the screen where the mouse is.
        let (px, py, ..) = x.pointer().unwrap_or_default();
        let a = x.free(px, py);
        (w, h) = (w.min(a[2] - a[0]), h.min(a[3] - a[1]));
        how = how.with_position(PhysicalPosition::new((a[0] + a[2] - w) / 2, (a[1] + a[3] - h) / 2));
    }
    how = how.with_inner_size(PhysicalSize::new(w, h)).with_min_inner_size(PhysicalSize::new((LEAST.0 * k) as i32, (LEAST.1 * k) as i32));
    how = WindowAttributesExtX11::with_name(how, "Glyphs", "glyphs");
    how = WindowAttributesExtWayland::with_name(how, "glyphs", "glyphs");
    let win = events.create_window(how).map_err(|e| e.to_string())?;
    let x = x.and_then(|x| Some((x, number(&win)?)));
    let shm = if x.is_none() { Some(shm::Sheet::new(&win)?) } else { None };
    Ok(Here { shm, canvas: Canvas::default(), x, win, round, mods: ModifiersState::default() })
}

impl Loop {
    fn follow(&mut self) {
        let Some(a) = &mut self.app else { return };
        while let Some(t) = a.then.pop() {
            match t {
                Then::Front => {
                    if !std::mem::replace(&mut a.visible, true) {
                        a.sys.win.set_visible(true);
                        a.draw();
                    }
                    a.sys.win.set_minimized(false);
                    if let Some((x, id)) = &a.sys.x {
                        x.sync();
                        x.front(*id);
                    }
                    a.sys.win.focus_window();
                    a.sys.win.set_ime_allowed(true);
                }
                Then::Paste => a.paste(&clip::text()),
                Then::Button(0) => a.sys.win.set_minimized(true),
                Then::Button(1) => a.sys.win.set_maximized(!a.sys.win.is_maximized()),
                Then::Button(_) => {
                    a.close();
                    a.sys.win.set_visible(false);
                    // The app lets go of it then, and that ends it.
                    tell(&json!({ "t": "closed" }));
                }
            }
        }
        a.flush();
    }

    /// The edge that the mouse is at.
    fn edge(&self) -> Option<ResizeDirection> {
        use ResizeDirection as D;
        let a = self.app.as_ref().filter(|a| !a.sys.large())?;
        let (size, k) = (a.sys.win.inner_size(), a.sys.k());
        let (w, h, (x, y)) = (size.width as f32 / k, size.height as f32 / k, self.mouse);
        // Near a corner it is easier to hit.
        let near = |v: f32, by: f32| v < by;
        let (left, right, top, bottom) = (near(x, EDGE), near(w - x, EDGE), near(y, EDGE), near(h - y, EDGE));
        let (l2, r2, t2, b2) = (near(x, 3.0 * EDGE), near(w - x, 3.0 * EDGE), near(y, 3.0 * EDGE), near(h - y, 3.0 * EDGE));
        Some(match () {
            () if (left && t2) || (top && l2) => D::NorthWest,
            () if (right && t2) || (top && r2) => D::NorthEast,
            () if (left && b2) || (bottom && l2) => D::SouthWest,
            () if (right && b2) || (bottom && r2) => D::SouthEast,
            () if left => D::West,
            () if right => D::East,
            () if top => D::North,
            () if bottom => D::South,
            () => return None,
        })
    }

    fn down(&mut self) {
        if let Some(d) = self.edge() {
            let _ = self.app.as_ref().map(|a| a.sys.win.drag_resize_window(d));
            return;
        }
        let near = |(t, p): (Instant, (f32, f32))| t.elapsed() < Duration::from_millis(400) && (p.0 - self.mouse.0).hypot(p.1 - self.mouse.1) < 5.0;
        let twice = self.clicked.is_some_and(near);
        self.clicked = (!twice).then_some((Instant::now(), self.mouse));
        let Some(a) = &mut self.app else { return };
        let (x, y) = self.mouse;
        if let Some(b) = a.page.caption(x, y) {
            a.page.close();
            (a.held, a.moving) = (Some(b), true);
        } else if a.page.grip(x, y) {
            a.page.close();
            a.moving = true;
            if twice {
                a.then.push(Then::Button(1));
            } else {
                let _ = a.sys.win.drag_window();
            }
        } else {
            a.press((x, y), twice);
        }
    }

    fn up(&mut self) {
        let Some(a) = &mut self.app else { return };
        match a.held.take() {
            Some(b) => {
                a.moving = true;
                if a.page.caption(self.mouse.0, self.mouse.1) == Some(b) {
                    a.then.push(Then::Button(b));
                }
            }
            None => a.release(self.mouse),
        }
    }

    fn cursor(&self) {
        let Some(a) = &self.app else { return };
        let which = match self.edge() {
            Some(d) => CursorIcon::from(d),
            None if a.page.over_text(self.mouse.0, self.mouse.1) => CursorIcon::Text,
            None => CursorIcon::Default,
        };
        a.sys.win.set_cursor(which);
    }
}

impl ApplicationHandler<Wish> for Loop {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.app.is_some() {
            return;
        }
        match window(events) {
            Ok(here) => {
                let size = here.win.inner_size();
                self.app.insert(App::new(here)).fit(size.width, size.height);
                tell(&json!({ "t": "ready" }));
            }
            Err(e) => {
                self.failed = Some(e);
                events.exit();
            }
        }
    }

    fn user_event(&mut self, events: &ActiveEventLoop, w: Wish) {
        match w {
            Wish::Asked(ask) => {
                if let Some(a) = &mut self.app {
                    let done = a.take(&ask);
                    answer(ask.id, done);
                }
                self.follow();
            }
            Wish::Quit => events.exit(),
        }
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, e: WindowEvent) {
        let Some(a) = &mut self.app else { return };
        let k = a.sys.k();
        match e {
            WindowEvent::CloseRequested => a.then.push(Then::Button(2)),
            WindowEvent::Resized(s) => a.fit(s.width, s.height),
            WindowEvent::ScaleFactorChanged { .. } if a.sys.x.is_none() => {
                let s = a.sys.win.inner_size();
                a.fit(s.width, s.height);
            }
            // The size on the screen is ours to say there.
            WindowEvent::ScaleFactorChanged { mut inner_size_writer, .. } => _ = inner_size_writer.request_inner_size(a.sys.win.inner_size()),
            WindowEvent::RedrawRequested => {
                if let Some((x, id)) = &a.sys.x {
                    a.sys.canvas.again(x, *id);
                }
                a.moving = true;
            }
            WindowEvent::ModifiersChanged(m) => a.sys.mods = m.state(),
            WindowEvent::CursorMoved { position: p, .. } => {
                self.mouse = (p.x as f32 / k, p.y as f32 / k);
                a.page.moved(self.mouse.0, self.mouse.1);
                a.moving = true;
                self.cursor();
            }
            WindowEvent::CursorLeft { .. } => {
                a.page.left();
                a.moving = true;
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => self.down(),
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => self.up(),
            WindowEvent::MouseWheel { delta, .. } => {
                let by = match delta {
                    MouseScrollDelta::LineDelta(_, y) => -y * 100.0,
                    MouseScrollDelta::PixelDelta(p) => -p.y as f32 / k,
                };
                a.page.wheel(by, a.now());
                a.moving = true;
            }
            // Closed, it may still get the keyboard for a moment.
            WindowEvent::Focused(on) if on <= a.visible => a.focus(on),
            WindowEvent::Ime(Ime::Commit(t)) => a.write(&t),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                let (vk, name) = keys::number(&event);
                if !a.key(vk, &name)
                    && !a.sys.mods.control_key()
                    && !a.sys.mods.alt_key()
                    && let Some(t) = &event.text
                {
                    a.write(t);
                }
            }
            _ => {}
        }
        self.follow();
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        self.follow();
        let Some(a) = &mut self.app else { return };
        let (moving, wait) = a.tick();
        if a.page.writes() {
            let [x, y, below] = a.caret();
            a.sys.win.set_ime_cursor_area(PhysicalPosition::new(x, y + below), PhysicalSize::new(1, below));
        }
        let ms = if moving { Some(8) } else { wait.map(u64::from) };
        events.set_control_flow(ms.map_or(ControlFlow::Wait, |ms| ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(ms))));
    }
}

pub fn run() -> Result<(), String> {
    let events = events::<Wish>()?;
    let line = events.create_proxy();
    std::thread::spawn(move || {
        asked(|a| line.send_event(Wish::Asked(a)).is_ok());
        // The app is gone, or has let go of it.
        let _ = line.send_event(Wish::Quit);
    });
    let mut l = Loop { app: None, failed: None, mouse: (-1.0, -1.0), clicked: None };
    events.run_app(&mut l).map_err(|e| e.to_string())?;
    l.failed.map_or(Ok(()), Err)
}
