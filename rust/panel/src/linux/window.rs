//! The panel on Linux: one window that can be see-through, on the X server that nearly every desktop has.
//!
//! Where there is none, Wayland itself shows it. Then it cannot say where it wants to be, and the desktop drags it.
use super::{
    clip,
    files::{self, Taken},
    keys, see, shm, tiles,
    x::{Canvas, X, gnome, kde, rounded, wayland},
};
use crate::{
    gift::{Given, give},
    panel::{ROOM, Shown, WINDOW},
    stage::{self, Done, EAR, News, Stage, Then},
};
pub use crate::stage::{Ear, say};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    io::BufRead,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
use tiny_skia::Pixmap;
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    event::{ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    keyboard::ModifiersState,
    platform::{
        wayland::{EventLoopBuilderExtWayland, WindowAttributesExtWayland},
        x11::{EventLoopBuilderExtX11, WindowAttributesExtX11, WindowType},
    },
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::{CursorIcon, Window, WindowId, WindowLevel},
};

/// When it comes back, some window managers put a new frame around it that takes every click, or move it. So it is told again.
const AGAIN: [u64; 3] = [60, 300, 1000];
/// The corners of the panel.
const CORNER: f32 = 27.0;
const TWICE: Duration = Duration::from_millis(400);

pub enum Wish {
    News(Box<News>),
    /// Files were chosen, or a picture was pasted.
    Given(Vec<Given>),
    Quit,
}

static LINE: OnceLock<Mutex<EventLoopProxy<Wish>>> = OnceLock::new();

fn wish(w: Wish) {
    if let Some(l) = LINE.get() {
        let _ = l.lock().unwrap().send_event(w);
    }
}

/// The panel within this program. It comes back once the panel is there, or could not be made.
pub fn open(ear: Ear) -> Result<(), String> {
    let _ = EAR.set(ear);
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("panel".into())
        .spawn(move || {
            let there = tx.clone();
            if let Err(e) = work(Box::new(move || _ = there.send(Ok(())))) {
                let _ = tx.send(Err(e));
            }
        })
        .map_err(|e| e.to_string())?;
    rx.recv().unwrap_or_else(|_| Err("The panel did not start.".into()))
}

/// Tells the panel something, in the same words as a line of JSON would.
pub fn news(what: &Value) {
    match News::deserialize(what) {
        Ok(n) => wish(Wish::News(Box::new(n))),
        Err(e) => eprintln!("news: {e}"),
    }
}

/// The panel as a program of its own.
pub fn run() -> Result<(), String> {
    work(Box::new(|| {
        std::thread::spawn(|| {
            for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                match serde_json::from_str(&line) {
                    Ok(n) => wish(Wish::News(Box::new(n))),
                    Err(e) => eprintln!("news: {e}"),
                }
            }
            // The app is gone, so the panel goes too.
            wish(Wish::Quit);
        });
    }))
}

/// What tells an X server's keyboard is missing on some desktops. Then the ones that came with Glyphs are taken. They belong
/// together, so it is all three or none.
fn keyboards() {
    use libloading::os::unix::{Library, RTLD_GLOBAL, RTLD_NOW};
    // SAFETY: these libraries do nothing while they are loaded. They stay for as long as the program runs.
    let load = |name: &std::ffi::OsStr| unsafe { Library::open(Some(name), RTLD_NOW | RTLD_GLOBAL) }.map(std::mem::forget).is_ok();
    if load("libxkbcommon-x11.so.0".as_ref()) {
        return;
    }
    let Some(ours) = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("lib"))) else { return };
    for name in ["libxkbcommon.so.0", "libxcb-xkb.so.1", "libxkbcommon-x11.so.0"] {
        load(ours.join(name).as_ref());
    }
}

/// An event loop on any thread. The X server is preferred also where Wayland is at home, because only there a window may
/// say where it is and that it stays in front.
pub fn events<T: 'static>() -> Result<EventLoop<T>, String> {
    keyboards();
    let mut b = EventLoop::<T>::with_user_event();
    EventLoopBuilderExtX11::with_any_thread(&mut b, true);
    EventLoopBuilderExtWayland::with_any_thread(&mut b, true);
    if std::env::var_os("DISPLAY").is_some() {
        b.with_x11();
    }
    b.build().map_err(|e| e.to_string())
}

/// The number the X server knows a window by. None when Wayland shows it.
pub fn number(w: &Window) -> Option<u32> {
    match w.window_handle().ok()?.as_raw() {
        RawWindowHandle::Xlib(h) => Some(h.window as u32),
        RawWindowHandle::Xcb(h) => Some(h.window.get()),
        _ => None,
    }
}

struct Here {
    /// Wayland has no hidden windows. There it is only there while it is seen.
    win: Option<Window>,
    x: Option<(X, u32)>,
    canvas: Canvas,
    /// Without an X server.
    shm: Option<shm::Sheet>,
    at: (i32, i32),
    size: (i32, i32),
    /// Without an X server: whether there should be a window.
    wanted: bool,
    mods: ModifiersState,
    /// It says beforehand where it takes clicks, because a Wayland desktop tells nobody where the mouse is.
    by_shape: bool,
    boxes: Vec<[i32; 4]>,
    through: bool,
    /// Nothing can be see-through here.
    dull: bool,
    dark: bool,
    glass: bool,
    /// It is to be left out of pictures, and this is where something is on it.
    private: bool,
    drawn: Vec<[i32; 4]>,
    lifted: bool,
    again: Vec<Instant>,
    /// Every click on it counts, however empty it is there. So it moves out of the way for as long as nothing may land on it.
    swallows: bool,
    /// Hyprland does not care where a window is empty, so the mouse is asked for its place there. This is how it counts.
    hypr: Option<[f64; 3]>,
}

/// GNOME and KDE look themselves where a window lets clicks through. The others rely on Xwayland for it, which says so since
/// version 24.1. Before that, a window there takes every click, however empty it is.
pub fn swallows(x: &X) -> bool {
    wayland() && !gnome() && !kde() && x.version() < 12_401_000
}

impl Here {
    fn mark(&self) {
        if let Some((x, id)) = &self.x {
            see::hide(x, *id, self.private.then_some(if self.lifted { &[] } else { &self.drawn[..] }));
            x.flush();
        }
    }

    fn go_to(&self) {
        let away = if self.swallows && self.wanted && self.boxes.is_empty() { 20_000 } else { 0 };
        let (x, y) = (self.at.0, self.at.1 + away);
        if let Some(w) = &self.win {
            w.set_outer_position(PhysicalPosition::new(x, y));
        }
        if let (Some((_, id)), true) = (&self.x, tiles::is_sway()) {
            tiles::place(*id, x, y);
        }
    }

    /// Lets the window come and go where nothing else would hide it.
    fn renew(&mut self, events: &ActiveEventLoop) -> bool {
        if self.x.is_some() || self.wanted == self.win.is_some() {
            return false;
        }
        self.shm = None;
        self.win = if self.wanted { bare(events).inspect_err(|e| eprintln!("panel: {e}")).ok() } else { None };
        if let Some(w) = &self.win {
            self.shm = shm::Sheet::new(w).inspect_err(|e| eprintln!("panel: {e}")).ok();
            self.boxes = vec![[-1, -1, 0, 0]];
        }
        self.win.is_some()
    }

    fn k(&self) -> Option<f32> {
        if self.x.is_some() { None } else { self.win.as_ref().map(|w| w.scale_factor() as f32) }
    }

    /// Tells the desktop everything about the window once more.
    fn settled(&mut self) {
        let Some((x, id)) = &self.x else { return };
        if self.by_shape {
            x.takes(*id, &self.boxes);
        }
        x.frame_through(*id, self.through || self.by_shape);
        if tiles::is_hypr() {
            tiles::plain_in_hypr(self.through, 1);
            let [l, t, r, b] = self.frame();
            self.hypr = tiles::hypr_scale([l, t, r - l, b - t]).or(self.hypr);
        }
        if tiles::is_sway() || self.swallows || x.place(*id).is_some_and(|p| (p.x, p.y) != self.at) {
            self.go_to();
        }
    }
}

impl Stage for Here {
    fn frame(&self) -> [i32; 4] {
        [self.at.0, self.at.1, self.at.0 + self.size.0, self.at.1 + self.size.1]
    }
    fn go(&mut self, x: i32, y: i32) -> Done {
        if (x, y) == self.at {
            return Ok(());
        }
        self.at = (x, y);
        self.go_to();
        Ok(())
    }
    fn fit(&mut self, x: i32, y: i32, w: i32, h: i32) -> Done {
        self.size = (w, h);
        if let Some(win) = &self.win {
            let _ = win.request_inner_size(PhysicalSize::new(w, h));
        }
        self.go(x, y)
    }
    fn free(&self, x: i32, y: i32) -> Option<[i32; 4]> {
        self.x.as_ref().map(|(s, _)| s.free(x, y))
    }
    fn mouse(&self) -> Option<(i32, i32)> {
        let p = self.x.as_ref()?.0.pointer()?;
        // With a button down it is over the window that got the press, and the X server knows it better.
        if let (Some(h), 0) = (self.hypr, p.2 & 0x100) { tiles::hypr_mouse(h) } else { Some((p.0, p.1)) }
    }
    fn pressed(&self) -> bool {
        self.x.as_ref().and_then(|x| x.0.pointer()).is_some_and(|p| p.2 & 0x100 != 0)
    }
    fn held(&self, key: i32) -> bool {
        keys::held(self.mods, key)
    }
    fn raise(&mut self) {
        if let Some(w) = &self.win {
            w.set_window_level(WindowLevel::AlwaysOnTop);
        }
        if let Some((x, id)) = &self.x {
            x.raise(*id);
            x.flush();
        }
    }
    fn show(&mut self, on: bool) {
        if let (Some((x, id)), true) = (&self.x, on) {
            // A window manager forgets all of this when a window goes, and reads it when it comes.
            x.set_atoms(*id, "_NET_WM_STATE", &["_NET_WM_STATE_ABOVE", "_NET_WM_STATE_STICKY", "_NET_WM_STATE_SKIP_TASKBAR", "_NET_WM_STATE_SKIP_PAGER"]);
            x.set(*id, "_NET_WM_USER_TIME", "CARDINAL", &[0]);
            x.set(*id, "_NET_WM_DESKTOP", "CARDINAL", &[u32::MAX]);
            // Where it is was chosen by the user, so nobody finds a better place for it.
            let mut hints = x.numbers(*id, "WM_NORMAL_HINTS");
            hints.resize(18, 0);
            hints[0] |= 1 | 4;
            (hints[1], hints[2]) = (self.at.0 as u32, self.at.1 as u32);
            x.set(*id, "WM_NORMAL_HINTS", "WM_SIZE_HINTS", &hints);
            x.takes_keys(*id, false);
            x.sync();
            let now = Instant::now();
            self.again = AGAIN.iter().rev().map(|ms| now + Duration::from_millis(*ms)).collect();
        }
        self.wanted = on;
        if let (Some(w), true) = (&self.win, self.x.is_some()) {
            w.set_visible(on);
            if on {
                self.go_to();
            }
        }
    }
    fn paint(&mut self, picture: &Pixmap, solid: f32) -> Done {
        let on = self.dull.then_some(if self.dark { [24, 24, 28] } else { [244, 244, 248] });
        match (&self.x, &mut self.shm) {
            (Some((x, id)), _) => self.canvas.lay(x, *id, picture, solid, on),
            (_, Some(s)) => s.lay(picture, solid),
            _ => Ok(()),
        }
    }
    fn glass(&self) -> bool {
        self.glass
    }
    fn whole(&self) -> bool {
        self.swallows
    }
    fn shape(&mut self, s: &Shown, k: f32, strength: f32) -> Done {
        let Some((x, id)) = &self.x else { return Ok(()) };
        let part = |r: crate::paint::Rect| [(r.x * k).round() as i32, (r.y * k).round() as i32, (r.w * k).round() as i32, (r.h * k).round() as i32];
        let drawn: Vec<[i32; 4]> = [s.rect, s.menu].into_iter().filter(|r| r.h > 0.0).map(part).collect();
        if drawn != self.drawn {
            self.drawn = drawn;
            self.mark();
        }
        if self.dull {
            // Where nothing can be see-through, the window itself is cut to what is drawn on it.
            let mut all = rounded(part(s.rect), (CORNER * k) as i32);
            if s.menu.h > 0.0 {
                all.extend(rounded(part(s.menu), (18.0 * k) as i32));
            }
            x.cut(*id, Some(&all));
        } else if self.glass {
            // KDE blurs what is behind these.
            let all: Vec<u32> = if strength > 0.0 { rounded(part(s.rect), (s.radius * k) as i32).iter().flat_map(|r| [r.x as u32, r.y as u32, r.width as u32, r.height as u32]).collect() } else { vec![0, 0, 1, 1] };
            x.set(*id, "_KDE_NET_WM_BLUR_BEHIND_REGION", "CARDINAL", &all);
        }
        x.flush();
        Ok(())
    }
    fn boxes(&mut self, all: &[[i32; 4]]) -> bool {
        if self.by_shape && self.boxes != all {
            self.boxes = all.to_vec();
            if self.swallows && self.wanted {
                self.go_to();
            }
            if let Some((x, id)) = &self.x {
                x.takes(*id, all);
                x.flush();
            } else if let (Some(s), Some(k)) = (&self.shm, self.k()) {
                let all: Vec<[i32; 4]> = all.iter().map(|b| b.map(|v| (v as f32 / k).round() as i32)).collect();
                s.takes(&all);
            }
        }
        self.by_shape
    }
    fn through(&mut self, on: bool) {
        self.through = on;
        if let Some((x, id)) = &self.x {
            if on { x.takes(*id, &[]) } else { x.takes_all(*id) }
            x.frame_through(*id, on);
            x.flush();
        }
        if self.hypr.is_some() && self.wanted {
            tiles::through_in_hypr(on);
        }
    }
    /// The X server does that by itself.
    fn hold(&mut self, _: bool) {}
    fn beam(&mut self, on: bool) {
        if let Some(w) = &self.win {
            w.set_cursor(if on { CursorIcon::Text } else { CursorIcon::Default });
        }
    }
    fn drag(&mut self) -> bool {
        self.x.is_none() && self.win.as_ref().is_some_and(|w| w.drag_window().is_ok())
    }
    fn copy(&mut self, text: &str) {
        clip::set_text(text);
    }
    /// No Linux desktop can leave a window out. What looks at the screen for Glyphs puts back what is behind it.
    fn protect(&mut self, on: bool) -> bool {
        self.private = on;
        self.mark();
        true
    }
    fn settle(&mut self) {
        if let Some((x, _)) = &self.x {
            x.sync();
        }
        // On Wayland it takes a detour through Xwayland, and GNOME only looks again with its next picture.
        std::thread::sleep(Duration::from_millis(if !wayland() { 40 } else if gnome() { 250 } else { 90 }));
    }
    fn unseen(&mut self, on: bool) {
        self.lifted = on;
        self.mark();
    }
    fn close(&mut self) -> bool {
        say("panel:hide", json!([]));
        true
    }
}

type App = stage::App<Here>;

struct Loop {
    app: Option<App>,
    there: Option<Box<dyn FnOnce()>>,
    failed: Option<String>,
    mouse: (f32, f32),
    /// When and where the button went down last.
    clicked: Option<(Instant, (f32, f32))>,
    dropped: Vec<Given>,
}

fn work(there: Box<dyn FnOnce()>) -> Result<(), String> {
    let events = events::<Wish>()?;
    let _ = LINE.set(Mutex::new(events.create_proxy()));
    let mut l = Loop { app: None, there: Some(there), failed: None, mouse: (0.0, 0.0), clicked: None, dropped: Vec::new() };
    events.run_app(&mut l).map_err(|e| e.to_string())?;
    l.failed.map_or(Ok(()), Err)
}

/// The window where there is only Wayland.
fn bare(events: &ActiveEventLoop) -> Result<Window, String> {
    let how = Window::default_attributes().with_title("Glyphs").with_inner_size(LogicalSize::new(WINDOW.0, WINDOW.1)).with_resizable(false).with_decorations(false).with_transparent(true);
    events.create_window(WindowAttributesExtWayland::with_name(how, "glyphs", "glyphs")).map_err(|e| e.to_string())
}

fn window(events: &ActiveEventLoop) -> Result<(Here, f32), String> {
    let x = if std::env::var_os("DISPLAY").is_some() { X::open() } else { None };
    // Some small window managers draw see-through windows black.
    let dull = !wayland() && x.as_ref().is_some_and(|x| !x.composited());
    let k = x.as_ref().map_or(1.0, |x| x.scale() as f32);
    let (w, h) = ((WINDOW.0 * k).ceil() as i32, (WINDOW.1 * k).ceil() as i32);
    let area = x.as_ref().map(|x| {
        let s = x.screens()[0].at;
        x.free(s[0] + s[2] / 2, s[1] + s[3] / 2)
    });
    let at = area.map_or((0, 0), |a| ((a[0] + a[2] - w) / 2, a[3] - h + ((ROOM - 46.0) * k) as i32));
    let kind = if tiles::tiling() { WindowType::Toolbar } else { WindowType::Normal };
    let how = Window::default_attributes()
        .with_title("Glyphs")
        .with_inner_size(PhysicalSize::new(w, h))
        .with_position(PhysicalPosition::new(at.0, at.1))
        .with_resizable(false)
        .with_decorations(false)
        .with_transparent(true)
        .with_visible(false)
        .with_active(false)
        .with_window_level(WindowLevel::AlwaysOnTop)
        .with_x11_window_type(vec![kind]);
    let how = WindowAttributesExtX11::with_name(how, "Glyphs", "glyphs");
    let win = if x.is_some() { Some(events.create_window(how).map_err(|e| e.to_string())?) } else { None };
    let x = x.and_then(|x| Some((x, number(win.as_ref()?)?)));
    let mut here = Here {
        by_shape: x.is_none() || (wayland() && !tiles::is_hypr()),
        glass: x.as_ref().is_some_and(|(x, _)| !dull && x.property(x.root, "_KDE_NET_WM_BLUR_BEHIND_REGION").is_some()),
        win,
        x,
        canvas: Canvas::default(),
        shm: None,
        at,
        size: (w, h),
        wanted: false,
        mods: ModifiersState::default(),
        boxes: vec![[-1, -1, 0, 0]],
        through: true,
        dull,
        dark: false,
        private: true,
        drawn: Vec::new(),
        lifted: false,
        again: Vec::new(),
        swallows: false,
        hypr: tiles::is_hypr().then_some([1.0, 0.0, 0.0]),
    };
    if here.by_shape {
        here.boxes(&[]);
        here.swallows = here.x.as_ref().is_some_and(|x| swallows(&x.0));
    } else {
        here.through(true);
    }
    Ok((here, k))
}

impl Loop {
    /// What had to wait until everything else was done.
    fn follow(&mut self) {
        while let Some(t) = self.app.as_mut().and_then(|a| a.then.pop()) {
            let Some(a) = &mut self.app else { return };
            match t {
                Then::Front => {
                    if let Some((x, id)) = &a.sys.x {
                        x.takes_keys(*id, true);
                        x.front(*id);
                        if tiles::is_sway() {
                            tiles::sway(0, &format!("[id={id}] focus"));
                        }
                    }
                    if let Some(w) = &a.sys.win {
                        w.focus_window();
                        w.set_ime_allowed(true);
                    }
                }
                Then::Files => files::choose(a.sys.x.as_ref().map(|x| x.1), |all| wish(Wish::Given(all))),
                Then::Paste => match files::pasted() {
                    Taken::Text(t) => a.paste(&t),
                    Taken::Files(all) => give(all),
                    Taken::Nothing => {}
                },
            }
        }
    }

    fn key(&mut self, e: &winit::event::KeyEvent) {
        let Some(a) = &mut self.app else { return };
        let (vk, _) = keys::number(e);
        if a.key(vk) || a.sys.mods.alt_key() || a.sys.mods.control_key() {
            return;
        }
        if let Some(t) = &e.text {
            a.write(t);
        }
    }
}

impl ApplicationHandler<Wish> for Loop {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.app.is_some() {
            return;
        }
        match window(events) {
            Ok((here, k)) => {
                let a = self.app.insert(App::new(here, k));
                say("ready", json!([a.sys.glass()]));
                self.there.take().into_iter().for_each(|f| f());
                std::thread::spawn(|| super::tools::when_read_aloud(|| say("reader", json!([]))));
            }
            Err(e) => {
                self.failed = Some(e);
                events.exit();
            }
        }
    }

    fn user_event(&mut self, events: &ActiveEventLoop, w: Wish) {
        match w {
            Wish::News(n) => {
                if let Some(a) = &mut self.app {
                    a.news(*n);
                    a.sys.dark = a.panel.dark;
                }
            }
            Wish::Given(all) => give(all),
            Wish::Quit => events.exit(),
        }
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, e: WindowEvent) {
        let Some(a) = &mut self.app else { return };
        let k = a.k();
        match e {
            WindowEvent::CloseRequested => say("panel:hide", json!([])),
            WindowEvent::Moved(p) if a.sys.x.is_some() && !tiles::is_sway() && a.drag.is_none() && a.sys.again.is_empty() && !a.sys.swallows => a.sys.at = (p.x, p.y),
            // The size on the screen is ours to say there.
            WindowEvent::ScaleFactorChanged { mut inner_size_writer, .. } if a.sys.x.is_some() => _ = inner_size_writer.request_inner_size(PhysicalSize::new(a.sys.size.0 as u32, a.sys.size.1 as u32)),
            WindowEvent::RedrawRequested => {
                if let Some((x, id)) = &a.sys.x {
                    a.sys.canvas.again(x, *id);
                }
                a.moving = true;
            }
            WindowEvent::ModifiersChanged(m) => a.sys.mods = m.state(),
            WindowEvent::CursorMoved { position: p, .. } => {
                self.mouse = (p.x as f32 / k, p.y as f32 / k);
                a.mouse_move(self.mouse);
            }
            WindowEvent::CursorLeft { .. } => a.gone(),
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                let near = |(t, p): (Instant, (f32, f32))| t.elapsed() < TWICE && (p.0 - self.mouse.0).hypot(p.1 - self.mouse.1) < 5.0;
                let twice = self.clicked.is_some_and(near);
                self.clicked = (!twice).then_some((Instant::now(), self.mouse));
                a.mouse_down(self.mouse, twice);
            }
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => {
                if let Some(h) = a.mouse_up(self.mouse) {
                    a.act(h);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let by = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y * 56.0,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / k,
                };
                a.panel.wheel(by);
                a.moving = true;
            }
            WindowEvent::Focused(on) => {
                a.focus(on);
                if let (Some((x, id)), false) = (&a.sys.x, on) {
                    // From here on a click on it leaves the keyboard where it is.
                    x.takes_keys(*id, false);
                }
            }
            WindowEvent::Ime(Ime::Commit(t)) => a.write(&t),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => self.key(&event),
            WindowEvent::HoveredFile(_) => a.offered(true),
            WindowEvent::HoveredFileCancelled => a.offered(false),
            WindowEvent::DroppedFile(p) => {
                a.offered(false);
                self.dropped.push(Given::Path(p));
            }
            _ => {}
        }
        self.follow();
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        self.follow();
        // They come one by one, and belong together.
        if !self.dropped.is_empty() {
            give(std::mem::take(&mut self.dropped));
        }
        let Some(a) = &mut self.app else { return };
        if a.sys.renew(events) {
            a.moving = true;
        }
        let k = a.sys.k().unwrap_or(a.k());
        let moving = a.tick(k);
        if a.sys.again.last().is_some_and(|t| Instant::now() >= *t) {
            a.sys.again.pop();
            if a.visible {
                a.sys.settled();
            } else {
                a.sys.again.clear();
            }
        }
        if a.visible && a.front {
            let [x, y, below] = a.caret();
            if let Some(w) = &a.sys.win {
                w.set_ime_cursor_area(PhysicalPosition::new(x, y + below), PhysicalSize::new(1, below));
            }
        }
        events.set_control_flow(if moving {
            ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(6))
        } else if a.visible {
            // On X11 the mouse is asked for its place again and again. Elsewhere only the caret needs this.
            ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(if a.sys.by_shape || a.sys.hypr.is_some() { 90 } else { 30 }))
        } else {
            ControlFlow::Wait
        });
    }
}
