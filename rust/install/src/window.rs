//! The window, on Wayland and on X11.
use crate::{
    get::Source,
    put,
    system::{Kind, System, dark, me},
    view::{H, Page, Part, View, W},
};
use softbuffer::{Context, Surface};
use std::{
    num::NonZeroU32,
    path::PathBuf,
    rc::Rc,
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::{ElementState, MouseButton, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{Key, NamedKey},
    window::{CursorIcon, Window, WindowId},
};

enum News {
    Newest(String, u64),
    Step(put::Step),
    Done(PathBuf),
    Failed(String),
}

struct Shown {
    window: Rc<Window>,
    surface: Surface<Rc<Window>, Rc<Window>>,
}

struct App {
    system: System,
    from: Source,
    view: View,
    shown: Option<Shown>,
    start: Instant,
    next: Instant,
    mouse: (f64, f64),
    hear: Receiver<News>,
    /// When something was heard of the download last.
    heard: Instant,
    /// What starts Glyphs, once it is there, and since when.
    program: Option<(PathBuf, Instant)>,
    failed: Option<String>,
}

pub fn run(system: System, from: Source) -> Result<(), String> {
    let events = EventLoop::new().map_err(|e| e.to_string())?;
    let (tell, hear) = channel();
    let (size, key, find) = (tell, system.key(), from.clone());
    std::thread::spawn(move || {
        if let Ok(p) = find.find(&key) {
            size.send(News::Newest(p.version, p.size)).ok();
        }
    });
    let mut view = View::new(1.0, dark(), &system.name, 0.0);
    view.show(Page::Ready { newest: None, password: asks(&system) }, 0.0);
    let now = Instant::now();
    let mut app = App { system, from, view, shown: None, start: now, next: now, mouse: (0.0, 0.0), hear, heard: now, program: None, failed: None };
    events.run_app(&mut app).map_err(|e| e.to_string())?;
    app.failed.map_or(Ok(()), Err)
}

fn asks(system: &System) -> bool {
    system.kind != Kind::Folder && me() != 0
}

impl App {
    fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }

    fn open(&mut self, events: &ActiveEventLoop) -> Result<(), String> {
        let size = LogicalSize::new(W as f64, H as f64);
        let how = Window::default_attributes().with_title("Install Glyphs").with_inner_size(size).with_resizable(false).with_decorations(false);
        // Both kinds of desktops take the name from here, and find the icon of Glyphs with it.
        let how = winit::platform::x11::WindowAttributesExtX11::with_name(how, "glyphs-install", "glyphs-install");
        let window = Rc::new(events.create_window(how).map_err(|e| e.to_string())?);
        self.view.scale(window.scale_factor() as f32);
        if let Some(m) = window.current_monitor() {
            let (m, at, s) = (m.size(), m.position(), window.inner_size());
            window.set_outer_position(winit::dpi::PhysicalPosition::new(at.x + (m.width as i32 - s.width as i32) / 2, at.y + (m.height as i32 - s.height as i32) / 2));
        }
        let context = Context::new(window.clone()).map_err(|e| e.to_string())?;
        let surface = Surface::new(&context, window.clone()).map_err(|e| e.to_string())?;
        self.shown = Some(Shown { window, surface });
        Ok(())
    }

    fn draw(&mut self) -> Result<(), String> {
        let now = self.now();
        let Some(s) = &mut self.shown else { return Ok(()) };
        let size = s.window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else { return Ok(()) };
        s.surface.resize(w, h).map_err(|e| e.to_string())?;
        let base = self.view.base();
        let around = u32::from_be_bytes([0, (base.0 * 255.0) as u8, (base.1 * 255.0) as u8, (base.2 * 255.0) as u8]);
        let picture = self.view.frame(now);
        let (pw, ph) = (picture.width() as i32, picture.height() as i32);
        // Some desktops decide the size themselves. Then it is in the middle.
        let (ox, oy) = ((size.width as i32 - pw) / 2, (size.height as i32 - ph) / 2);
        let mut to = s.surface.buffer_mut().map_err(|e| e.to_string())?;
        let from = picture.data().as_chunks::<4>().0;
        for (y, row) in to.chunks_exact_mut(size.width as usize).enumerate() {
            let y = y as i32 - oy;
            for (x, px) in row.iter_mut().enumerate() {
                let x = x as i32 - ox;
                let inside = (0..pw).contains(&x) && (0..ph).contains(&y);
                *px = if inside { let c = from[(y * pw + x) as usize]; u32::from_be_bytes([0, c[0], c[1], c[2]]) } else { around };
            }
        }
        s.window.pre_present_notify();
        to.present().map_err(|e| e.to_string())
    }

    fn part(&self) -> Option<Part> {
        let s = self.shown.as_ref()?;
        let (k, size, p) = (s.window.scale_factor(), s.window.inner_size(), self.view.picture());
        let at = |v: f64, whole: u32, own: u32| ((v - (whole as f64 - own as f64) / 2.0) / k) as f32;
        self.view.at(at(self.mouse.0, size.width, p.width()), at(self.mouse.1, size.height, p.height()))
    }

    fn go(&mut self) {
        // Whatever an attempt that was given up still says goes nowhere.
        let (tell, hear) = channel();
        self.hear = hear;
        self.heard = Instant::now();
        self.view.show(Page::Getting { done: 0, total: 0 }, self.now());
        let (system, from) = (self.system.clone(), self.from.clone());
        std::thread::spawn(move || {
            let (mut last, steps) = (Instant::now(), tell.clone());
            let done = put::install(&system, &from, false, &mut |step| {
                let often = matches!(step, put::Step::Getting { done, total } if done < total && last.elapsed() < Duration::from_millis(30));
                if often {
                    return true;
                }
                last = Instant::now();
                // Nobody listens any more once this attempt was given up. Then it must not install anything.
                steps.send(News::Step(step)).is_ok()
            });
            tell.send(done.map_or_else(News::Failed, News::Done)).ok();
        });
    }

    fn press(&mut self, part: Part, events: &ActiveEventLoop) {
        if !self.view.can(part) {
            return;
        }
        match part {
            Part::Close => events.exit(),
            Part::Least => {
                if let Some(s) = &self.shown {
                    s.window.set_minimized(true);
                }
            }
            Part::Main if matches!(self.view.page(), Page::Done { .. }) => self.leave(events),
            Part::Main => self.go(),
        }
    }

    fn leave(&mut self, events: &ActiveEventLoop) {
        if let (Some((program, _)), true) = (self.program.take(), me() != 0) {
            put::open(&program);
        }
        events.exit();
    }

    fn listen(&mut self) {
        while let Ok(news) = self.hear.try_recv() {
            self.heard = Instant::now();
            let now = self.now();
            let page = match news {
                News::Newest(v, n) if matches!(self.view.page(), Page::Ready { .. }) => Page::Ready { newest: Some((v, n)), password: asks(&self.system) },
                News::Newest(..) => continue,
                News::Step(put::Step::Getting { done, total }) => Page::Getting { done, total },
                News::Step(put::Step::Putting) => Page::Putting { password: asks(&self.system) },
                News::Failed(why) => Page::Failed(why),
                News::Done(program) => {
                    self.program = Some((program, Instant::now()));
                    Page::Done { opens: me() != 0 }
                }
            };
            self.view.show(page, now);
        }
        if matches!(self.view.page(), Page::Getting { .. }) && self.heard.elapsed() > Duration::from_secs(60) {
            // From here on nobody listens to this attempt, which ends it.
            self.hear = channel().1;
            let now = self.now();
            self.view.show(Page::Failed("The download stands still. Look at your connection and try again.".into()), now);
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.shown.is_none()
            && let Err(e) = self.open(events)
        {
            self.failed = Some(e);
            events.exit();
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested if self.view.can(Part::Close) => events.exit(),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => self.view.scale(scale_factor as f32),
            WindowEvent::RedrawRequested => {
                if let Err(e) = self.draw() {
                    self.failed = Some(e);
                    events.exit();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.mouse = (position.x, position.y);
                self.view.mouse = self.part();
                if let Some(s) = &self.shown {
                    s.window.set_cursor(if self.view.mouse.is_some() { CursorIcon::Pointer } else { CursorIcon::Default });
                }
            }
            WindowEvent::CursorLeft { .. } => self.view.mouse = None,
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                self.view.pressed = self.part();
                if let (None, Some(s)) = (self.view.pressed, &self.shown) {
                    s.window.drag_window().ok();
                }
            }
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => {
                if let (Some(a), Some(b)) = (self.view.pressed.take(), self.part())
                    && a == b
                {
                    self.press(a, events);
                }
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed && !event.repeat => match event.logical_key {
                Key::Named(NamedKey::Enter | NamedKey::Space) => self.press(Part::Main, events),
                Key::Named(NamedKey::Escape) => self.press(Part::Close, events),
                _ => {}
            },
            _ => {}
        }
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        let now = Instant::now();
        if now >= self.next {
            self.next = now + Duration::from_millis(16);
            self.listen();
            // Long enough to read that it worked.
            if self.program.as_ref().is_some_and(|(_, at)| me() != 0 && at.elapsed() > Duration::from_millis(2600)) {
                self.leave(events);
                return;
            }
            if let Some(s) = &self.shown {
                s.window.request_redraw();
            }
        }
        events.set_control_flow(ControlFlow::WaitUntil(self.next));
    }
}
