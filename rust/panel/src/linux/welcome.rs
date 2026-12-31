//! The first steps on Linux: the same pages that the installer has on Windows, in a window without a frame. What is chosen
//! goes to the app that has opened it, see app/setup.rs.
use super::{
    keys, shm,
    settings_window::icon,
    window::{events, number},
    x::{Canvas, X, rounded, wayland},
};
use crate::install::{Flow, H, ROOM, ROUND, Todo, W, first};
use std::{
    io::{BufRead, Write},
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::{PhysicalPosition, PhysicalSize},
    event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow},
    keyboard::ModifiersState,
    platform::{wayland::WindowAttributesExtWayland, x11::WindowAttributesExtX11},
    window::{Window, WindowId},
};

enum Wish {
    Line(String),
    /// The app has gone.
    Lost,
}

struct App {
    flow: Flow,
    win: Window,
    x: Option<(X, u32)>,
    shm: Option<shm::Sheet>,
    canvas: Canvas,
    /// Nothing can be see-through here, so there is no room for a shadow.
    dull: bool,
    dark: bool,
    start: Instant,
    mouse: (f32, f32),
    mods: ModifiersState,
    /// What to do once it is out of sight.
    ending: Option<Todo>,
    drawn: f64,
    moving: bool,
}

impl App {
    fn new(events: &ActiveEventLoop, look: &Look) -> Result<App, String> {
        let x = if std::env::var_os("DISPLAY").is_some() { X::open() } else { None };
        let dull = !wayland() && x.as_ref().is_some_and(|x| !x.composited());
        let k = x.as_ref().map_or(1.0, |x| x.scale() as f32);
        let size = |k: f32| PhysicalSize::new(((W + 2.0 * ROOM) * k).ceil() as i32, ((H + 2.0 * ROOM) * k).ceil() as i32);
        let s = size(k);
        let mut how = Window::default_attributes().with_title("Glyphs").with_decorations(false).with_transparent(!dull).with_resizable(false).with_window_icon(icon()).with_inner_size(s);
        if let Some(x) = &x {
            let (px, py, ..) = x.pointer().unwrap_or_default();
            let a = x.free(px, py);
            how = how.with_position(PhysicalPosition::new((a[0] + a[2] - s.width) / 2, (a[1] + a[3] - s.height) / 2));
        }
        how = WindowAttributesExtX11::with_name(how, "Glyphs", "glyphs");
        how = WindowAttributesExtWayland::with_name(how, "glyphs", "glyphs");
        let win = events.create_window(how).map_err(|e| e.to_string())?;
        let x = x.and_then(|x| Some((x, number(&win)?)));
        let shm = if x.is_none() { Some(shm::Sheet::new(&win)?) } else { None };
        let k = if x.is_some() { k } else { win.scale_factor() as f32 };
        let mut flow = first(&look.dir, k, look.dark);
        flow.view.appear(true, 0.94);
        let me = App { flow, win, x, shm, canvas: Canvas::default(), dull, dark: look.dark, start: Instant::now(), mouse: (-1.0, -1.0), mods: ModifiersState::default(), ending: None, drawn: -1.0, moving: true };
        me.shape();
        Ok(me)
    }

    fn k(&self) -> f32 {
        self.flow.view.letters.k
    }

    /// Beside the card it lets the mouse through.
    fn shape(&self) {
        let px = |v: f32| (v * self.k()).round() as i32;
        let card = [px(ROOM), px(ROOM), px(W), px(H)];
        if let Some((x, id)) = &self.x {
            x.takes(*id, &[card]);
            if self.dull {
                x.cut(*id, Some(&rounded(card, px(ROUND))));
            }
            x.flush();
        } else if let Some(s) = &self.shm {
            s.takes(&[[ROOM as i32, ROOM as i32, W as i32, H as i32]]);
        }
    }

    fn draw(&mut self) {
        self.drawn = self.start.elapsed().as_secs_f64();
        self.moving = self.flow.frame(self.drawn);
        let picture = self.flow.view.picture();
        let on = self.dull.then_some(if self.dark { [24, 24, 28] } else { [244, 244, 248] });
        let done = match (&self.x, &mut self.shm) {
            (Some((x, id)), _) => self.canvas.lay(x, *id, picture, 1.0, on),
            (_, Some(s)) => s.lay(picture, 1.0),
            _ => Ok(()),
        };
        if let Err(e) = done {
            eprintln!("welcome: {e}");
        }
    }

    /// Does what the pages have asked for.
    fn act(&mut self, events: &ActiveEventLoop) {
        for t in std::mem::take(&mut self.flow.todo) {
            match t {
                Todo::Say(what) => {
                    let mut out = std::io::stdout().lock();
                    let _ = writeln!(out, "{what}").and_then(|()| out.flush());
                }
                Todo::Start => _ = std::env::current_exe().and_then(|exe| std::process::Command::new(exe).arg("app").spawn()),
                Todo::Web => _ = super::pc::open("https://getglyphs.vercel.app/privacy"),
                Todo::Raise => {
                    if let Some((x, id)) = &self.x {
                        x.raise(*id);
                        x.flush();
                    }
                    self.win.request_user_attention(Some(winit::window::UserAttentionType::Informational));
                }
                Todo::Shrink => self.win.set_minimized(true),
                Todo::End if self.ending.is_none() => {
                    self.flow.view.appear(false, 0.97);
                    (self.ending, self.moving) = (Some(Todo::End), true);
                }
                _ => {}
            }
        }
        if self.ending.is_some() && self.flow.view.gone() {
            events.exit();
        }
    }
}

struct Look {
    dir: std::path::PathBuf,
    dark: bool,
}
struct Loop {
    look: Look,
    app: Option<App>,
    failed: Option<String>,
}

impl ApplicationHandler<Wish> for Loop {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.app.is_none() {
            match App::new(events, &self.look) {
                Ok(a) => self.app = Some(a),
                Err(e) => {
                    self.failed = Some(e);
                    events.exit();
                }
            }
        }
    }

    fn user_event(&mut self, _: &ActiveEventLoop, w: Wish) {
        let Some(a) = &mut self.app else { return };
        match w {
            Wish::Line(l) => a.flow.heard(&l),
            Wish::Lost if a.ending.is_none() => a.flow.lost(),
            Wish::Lost => {}
        }
        a.moving = true;
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, e: WindowEvent) {
        let Some(a) = &mut self.app else { return };
        let (k, (x, y)) = (a.k(), a.mouse);
        a.moving = true;
        match e {
            WindowEvent::CloseRequested => a.flow.close(),
            WindowEvent::ScaleFactorChanged { .. } if a.x.is_none() => {
                a.flow.view.scale(a.win.scale_factor() as f32);
                a.shape();
            }
            WindowEvent::ScaleFactorChanged { mut inner_size_writer, .. } => _ = inner_size_writer.request_inner_size(a.win.inner_size()),
            WindowEvent::RedrawRequested => {
                if let Some((x, id)) = &a.x {
                    a.canvas.again(x, *id);
                }
            }
            WindowEvent::ModifiersChanged(m) => a.mods = m.state(),
            WindowEvent::CursorMoved { position: p, .. } => {
                a.mouse = (p.x as f32 / k - ROOM, p.y as f32 / k - ROOM);
                a.flow.view.moved(a.mouse.0, a.mouse.1);
            }
            WindowEvent::CursorLeft { .. } => a.flow.view.left(),
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                if !a.flow.view.press(x, y) {
                    let _ = a.win.drag_window();
                }
            }
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => {
                if let Some(h) = a.flow.view.release(x, y) {
                    a.flow.hit(h);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => a.flow.view.wheel(match delta {
                MouseScrollDelta::LineDelta(_, y) => -y * 96.0,
                MouseScrollDelta::PixelDelta(p) => -p.y as f32 / k,
            }),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed && !event.repeat => {
                let (vk, name) = keys::number(&event);
                a.flow.key(vk, &name, a.mods.shift_key());
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        let Some(a) = &mut self.app else { return };
        a.act(events);
        if a.moving && a.start.elapsed().as_secs_f64() - a.drawn > 0.007 {
            a.draw();
            a.act(events);
        }
        events.set_control_flow(if a.moving { ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(8)) } else { ControlFlow::Wait });
    }
}

pub fn run(dir: &std::path::Path, dark: bool) -> Result<(), String> {
    let events = events::<Wish>()?;
    let line = events.create_proxy();
    std::thread::spawn(move || {
        for l in std::io::stdin().lock().lines().map_while(Result::ok) {
            if line.send_event(Wish::Line(l)).is_err() {
                return;
            }
        }
        let _ = line.send_event(Wish::Lost);
    });
    let mut l = Loop { look: Look { dir: dir.into(), dark }, app: None, failed: None };
    events.run_app(&mut l).map_err(|e| e.to_string())?;
    l.failed.map_or(Ok(()), Err)
}
