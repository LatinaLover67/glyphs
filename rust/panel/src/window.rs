//! The panel on Windows: a window whose glass is blurred by the system, and right above it a second one with our picture.
//!
//! It talks in lines of JSON. In: {"state":…}, {"look":{"dark":true,"ink":"#8b3dff"}}, {"shown":true,"focus":true}, {"level":0.4},
//! {"aside":true}, {"protect":true}, {"ping":1}. Out: {"do":"agent:send","with":["Open YouTube"]}, the same names the app's own
//! windows use, and "ready", "at" (where it is), "aside", "pong", "protect", "files:raw" and "files:end" about itself.
use crate::{
    field::Step,
    files,
    paint::Rgba,
    panel::{Hit, Panel, ROOM, Shown, WINDOW},
    state::State,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    ffi::c_void,
    io::{BufRead, Write},
    time::Instant,
};
use windows::{
    System::DispatcherQueueController,
    UI::Composition::{Compositor, Desktop::DesktopWindowTarget, RectangleClip, SpriteVisual},
    Win32::{
        Foundation::{COLORREF, GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM},
        Graphics::{
            Dwm::{DWMWA_USE_HOSTBACKDROPBRUSH, DwmFlush, DwmSetWindowAttribute},
            Gdi::{
                AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
                DeleteObject, GetMonitorInfoW, HBITMAP, HDC, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, SelectObject,
            },
        },
        System::{
            DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData},
            LibraryLoader::GetModuleHandleW,
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
            Ole::{OleInitialize, RegisterDragDrop},
            Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE},
            WinRT::{Composition::ICompositorDesktopInterop, CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions},
        },
        UI::{
            HiDpi::GetDpiForWindow,
            Input::{
                Ime::{CANDIDATEFORM, CFS_CANDIDATEPOS, CFS_POINT, COMPOSITIONFORM, ImmGetContext, ImmReleaseContext, ImmSetCandidateWindow, ImmSetCompositionWindow},
                KeyboardAndMouse::{GetAsyncKeyState, GetKeyState, ReleaseCapture, SetCapture, SetFocus},
            },
            WindowsAndMessaging::*,
        },
    },
    core::{Interface, PCWSTR, Result, w},
};
use windows_numerics::{Vector2, Vector3};

const NEWS: u32 = WM_APP + 1;
const TEXT: u32 = 13; // CF_UNICODETEXT
/// It ends with this number when somebody has the screen read to them.
const READER: i32 = 3;

#[derive(Deserialize, Default)]
#[serde(default)]
struct Look {
    dark: Option<bool>,
    ink: Option<String>,
    /// The name of the key that can be held to talk.
    key: Option<String>,
    /// Nothing may move.
    still: Option<bool>,
    /// Nothing may be see-through.
    solid: Option<bool>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct News {
    state: Option<State>,
    look: Option<Look>,
    shown: Option<bool>,
    focus: bool,
    level: Option<f32>,
    /// For the length of one action it fades, and clicks go to what is behind.
    aside: Option<bool>,
    /// Pictures and recordings of the screen may not show it.
    protect: Option<bool>,
    ping: Option<f64>,
    /// Only the app's own tests ask for something here.
    test: Option<Vec<String>>,
}

/// What Windows may only be asked while nothing is borrowed, because it answers with messages right away.
enum Then {
    Front,
    Paste,
    Files,
}

pub fn say(what: &str, with: Value) {
    let mut out = std::io::stdout().lock();
    // Without the app there is nobody to talk to, and that is fine.
    let _ = writeln!(out, "{}", json!({ "do": what, "with": with }));
    let _ = out.flush();
}

/// The blur belongs to the system's compositor. No process, this one included, can read it.
struct Glass {
    _queue: DispatcherQueueController,
    _target: DesktopWindowTarget,
    visual: SpriteVisual,
    clip: RectangleClip,
}

impl Glass {
    fn new(win: HWND) -> Result<Self> {
        unsafe {
            let _queue = CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_NONE,
            })?;
            let compositor = Compositor::new()?;
            let on = 1i32;
            DwmSetWindowAttribute(win, DWMWA_USE_HOSTBACKDROPBRUSH, (&raw const on).cast(), 4)?;
            let _target = compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(win, false)?;
            let visual = compositor.CreateSpriteVisual()?;
            visual.SetBrush(&compositor.CreateHostBackdropBrush()?)?;
            let clip = compositor.CreateRectangleClip()?;
            visual.SetClip(&clip)?;
            visual.SetOpacity(0.0)?;
            _target.SetRoot(&visual)?;
            Ok(Self { _queue, _target, visual, clip })
        }
    }

    fn shape(&self, s: &Shown, k: f32, opacity: f32) -> Result<()> {
        let (r, radius) = (s.rect, Vector2 { x: s.radius * k, y: s.radius * k });
        let (w, h) = (r.w * k, r.h * k);
        self.visual.SetOffset(Vector3 { x: r.x * k, y: r.y * k, z: 0.0 })?;
        self.visual.SetSize(Vector2 { x: w, y: h })?;
        self.clip.SetRight(w)?;
        self.clip.SetBottom(h)?;
        self.clip.SetTopLeftRadius(radius)?;
        self.clip.SetTopRightRadius(radius)?;
        self.clip.SetBottomLeftRadius(radius)?;
        self.clip.SetBottomRightRadius(radius)?;
        self.visual.SetOpacity(opacity.clamp(0.0, 1.0))
    }
}

/// A picture that Windows can show.
struct Sheet {
    dc: HDC,
    map: HBITMAP,
    bits: *mut u8,
    size: SIZE,
}

impl Sheet {
    fn new(w: i32, h: i32) -> Result<Self> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let head = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let map = CreateDIBSection(None, &BITMAPINFO { bmiHeader: head, ..Default::default() }, DIB_RGB_COLORS, &mut bits, None, 0)?;
            SelectObject(dc, map.into());
            Ok(Self { dc, map, bits: bits.cast(), size: SIZE { cx: w, cy: h } })
        }
    }
}

impl Drop for Sheet {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.map.into());
        }
    }
}

struct App {
    win: HWND,
    /// Lies on top and only shows. Whatever happens on it reaches the one below.
    picture: HWND,
    panel: Panel,
    glass: Option<Glass>,
    sheet: Option<Sheet>,
    start: Instant,
    shown: Shown,
    visible: bool,
    moving: bool,
    drawn: f64,
    /// Clicks go to what is behind.
    through: bool,
    drag: Option<(POINT, RECT, bool)>,
    pick: bool,
    /// Text in the conversation is being marked.
    mark: bool,
    high: u16,
    /// It is meant to be seen. While it leaves, it is still visible.
    wanted: bool,
    /// The keyboard writes into this window, and into its field.
    front: bool,
    entry: bool,
    typing: bool,
    aside: bool,
    /// Where it is has to be looked at again.
    check: bool,
    told: Value,
    wrote: f64,
    then: Vec<Then>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

impl App {
    fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }
    fn k(&self) -> f32 {
        self.panel.letters.k
    }

    fn draw(&mut self) -> Result<()> {
        let now = self.now();
        self.drawn = now;
        if self.panel.left(now) && self.visible {
            self.visible = false;
            unsafe { _ = (ShowWindow(self.picture, SW_HIDE), ShowWindow(self.win, SW_HIDE)) };
        }
        if !self.visible {
            self.moving = false;
            return Ok(());
        }
        self.panel.state.glass = self.glass.is_some();
        let s = self.panel.frame(now);
        self.moving = s.moving;
        let from = self.panel.picture();
        let (w, h) = (from.width() as i32, from.height() as i32);
        if self.sheet.as_ref().is_none_or(|s| (s.size.cx, s.size.cy) != (w, h)) {
            self.sheet = Some(Sheet::new(w, h)?);
        }
        let sheet = self.sheet.as_ref().expect("made above");
        // Safety: the bitmap was made with exactly this many bytes, and only this thread uses it.
        let to = unsafe { std::slice::from_raw_parts_mut(sheet.bits, from.data().len()) };
        for (t, f) in to.as_chunks_mut::<4>().0.iter_mut().zip(from.data().as_chunks::<4>().0) {
            *t = [f[2], f[1], f[0], f[3]];
        }
        let solid = if self.aside { 0.25 } else { 1.0 };
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: (solid * 255.0) as u8, AlphaFormat: AC_SRC_ALPHA as u8 };
        unsafe { UpdateLayeredWindow(self.picture, None, None, Some(&sheet.size), Some(sheet.dc), Some(&POINT::default()), COLORREF(0), Some(&blend), ULW_ALPHA)? };
        if s != self.shown || self.check {
            if let Some(g) = &self.glass {
                g.shape(&s, self.k(), if self.panel.solid { 0.0 } else { s.opacity * solid })?;
            }
            let grown = s.rect.y != self.shown.rect.y;
            self.shown = s;
            // It grows upwards. Near the top of the screen it has to come down for that.
            if self.drag.is_none() && (self.check || grown) {
                let r = self.frame();
                self.go(r.left, r.top)?;
            }
            self.check = false;
        }
        self.tell();
        Ok(())
    }

    fn frame(&self) -> RECT {
        let mut r = RECT::default();
        let _ = unsafe { GetWindowRect(self.win, &mut r) };
        r
    }

    /// Where something in it is, in pixels of the screen.
    fn on_screen(&self, r: crate::paint::Rect) -> [i32; 4] {
        let (at, k) = (self.frame(), self.k());
        [at.left + (r.x * k).floor() as i32, at.top + (r.y * k).floor() as i32, (r.w * k).ceil() as i32, (r.h * k).ceil() as i32]
    }

    /// Tells the app where it is and whether the keyboard writes into it, when that changed.
    fn tell(&mut self) {
        let mut all = Vec::new();
        if self.wanted && self.visible {
            all.push(self.on_screen(self.shown.rect));
            if self.shown.menu.h > 0.0 {
                all.push(self.on_screen(self.shown.menu));
            }
        }
        let now = json!([all, self.front]);
        if now != self.told {
            say("at", now.clone());
            self.told = now;
        }
    }

    /// After anything that may have given the field the keyboard, or taken it away.
    fn attend(&mut self) {
        let on = self.front && self.entry;
        self.panel.focused = on;
        if on != self.typing {
            self.typing = on;
            say("panel:typing", json!([on]));
        }
        self.panel.typed();
        self.moving = true;
        self.tell();
    }

    fn show(&mut self, on: bool) {
        let now = self.now();
        if on {
            let how = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
            let _ = unsafe { SetWindowPos(self.win, Some(HWND_TOPMOST), 0, 0, 0, 0, how) };
        }
        if on == self.wanted {
            return;
        }
        self.wanted = on;
        if on {
            self.panel.arrive(now);
            (self.visible, self.check) = (true, true);
            unsafe { _ = (ShowWindow(self.win, SW_SHOWNOACTIVATE), ShowWindow(self.picture, SW_SHOWNOACTIVATE)) };
        } else {
            self.panel.leave(now);
            self.panel.close_menu(now);
            (self.drag, self.pick, self.mark) = (None, false, false);
            let _ = unsafe { ReleaseCapture() };
            // Windows says so while this is borrowed, so nobody would hear it.
            self.front = false;
            self.attend();
        }
        self.moving = true;
    }

    /// All of it again, for another sharpness. It stays on the spot it stands on.
    fn scale(&mut self, k: f32) -> Result<()> {
        let old = self.frame();
        self.panel.scale(k);
        let (w, h) = ((WINDOW.0 * k).ceil() as i32, (WINDOW.1 * k).ceil() as i32);
        let (x, y) = ((old.left + old.right - w) / 2, old.bottom - h);
        for win in [self.win, self.picture] {
            unsafe { SetWindowPos(win, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE)? };
        }
        if let Some((from, r, _)) = &mut self.drag {
            let _ = unsafe { GetCursorPos(from) };
            *r = RECT { left: x, top: y, right: x + w, bottom: y + h };
        }
        (self.moving, self.check) = (true, true);
        Ok(())
    }

    fn news(&mut self, n: News) {
        let now = self.now();
        if let Some(l) = n.look {
            self.panel.dark = l.dark.unwrap_or(self.panel.dark);
            self.panel.ink = l.ink.and_then(|i| Rgba::parse(&i)).unwrap_or(self.panel.ink);
            self.panel.key = l.key.unwrap_or(std::mem::take(&mut self.panel.key));
            self.panel.solid = l.solid.unwrap_or(self.panel.solid);
            if let Some(still) = l.still {
                self.panel.still(still);
            }
            self.panel.refresh();
            self.check = true;
        }
        if let Some(s) = n.state {
            self.panel.show(s, now);
        }
        if let Some(v) = n.level {
            self.panel.heard = self.panel.heard.max(v);
        }
        if let Some(on) = n.shown {
            self.show(on);
        }
        if n.focus {
            self.entry = true;
            self.panel.at_rest();
            self.then.push(Then::Front);
            self.attend();
        }
        if let Some(on) = n.protect {
            let how = if on { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
            let done = [self.win, self.picture].into_iter().all(|w| unsafe { SetWindowDisplayAffinity(w, how) }.inspect_err(|e| eprintln!("protect: {e}")).is_ok());
            say("protect", json!([on, done]));
        }
        if let Some(on) = n.aside {
            self.aside = on;
            self.check = true;
            if on {
                self.panel.close_menu(now);
                (self.drag, self.pick, self.mark) = (None, false, false);
                let _ = unsafe { ReleaseCapture() };
            }
            self.aim();
            if let Err(e) = self.draw() {
                eprintln!("aside: {e}");
            }
            if on {
                let _ = unsafe { DwmFlush() };
                say("aside", json!([]));
            }
        }
        if n.ping.is_some() {
            say("pong", json!([]));
        }
        if let Some(t) = n.test {
            let t: Vec<&str> = t.iter().map(String::as_str).collect();
            let answer = self.test(&t);
            say("test", json!([answer]));
        }
        self.moving = true;
    }

    fn test(&mut self, what: &[&str]) -> Value {
        match what {
            ["press", label] => match self.panel.find(label) {
                Some((_, h)) => {
                    self.act(h);
                    json!(true)
                }
                None => json!(false),
            },
            ["where", label] => json!(self.panel.find(label).map(|(r, _)| self.on_screen(r))),
            ["field"] => json!(self.panel.rect(&Hit::Entry).map(|r| self.on_screen(r))),
            ["type", text] => {
                self.panel.field.insert(text);
                self.written();
                json!(true)
            }
            ["close"] => json!(unsafe { PostMessageW(Some(self.win), WM_CLOSE, WPARAM(0), LPARAM(0)) }.is_ok()),
            ["say", what] => {
                say(what, json!([]));
                json!(true)
            }
            ["move", x, y] => {
                let (r, by) = (self.frame(), |v: &str| (v.parse::<f32>().unwrap_or(0.0) * self.k()).round() as i32);
                let (x, y) = (r.left + by(x), r.top + by(y));
                json!(self.go(x, y).is_ok())
            }
            ["send"] => {
                self.send();
                json!(true)
            }
            ["seen"] => json!({ "hint": self.panel.hint(), "typed": self.panel.field.text, "buttons": self.panel.labels(), "marked": self.panel.chosen_text(), "front": self.front, "typing": self.typing }),
            ["picture", to] => json!(self.panel.picture().save_png(to).is_ok()),
            _ => Value::Null,
        }
    }

    /// Both windows in one go, so that neither lags behind. The panel stays within the part of the screen that is free.
    fn go(&mut self, x: i32, y: i32) -> Result<()> {
        let (k, c) = (self.k(), self.shown.rect);
        let px = |v: f32| (v * k).round() as i32;
        let (mut x, mut y) = (x, y);
        if c.h > 0.0 {
            let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let foot = POINT { x: x + px(c.x + c.w / 2.0), y: y + px(c.y + c.h - 20.0) };
            if unsafe { GetMonitorInfoW(MonitorFromPoint(foot, MONITOR_DEFAULTTONEAREST), &mut m) }.as_bool() {
                let a = m.rcWork;
                x = x.min(a.right - px(c.x + c.w + 12.0)).max(a.left - px(c.x - 12.0));
                y = y.min(a.bottom - px(c.y + c.h + 4.0)).max(a.top - px(c.y - 8.0));
            }
        }
        let r = self.frame();
        if (r.left, r.top) != (x, y) {
            unsafe {
                let how = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
                let both = DeferWindowPos(BeginDeferWindowPos(2)?, self.win, None, x, y, 0, 0, how)?;
                EndDeferWindowPos(DeferWindowPos(both, self.picture, None, x, y, 0, 0, how)?)?;
            }
        }
        self.tell();
        Ok(())
    }

    /// Takes clicks where the panel is, and lets them through elsewhere.
    fn aim(&mut self) {
        let mut p = POINT::default();
        let mut r = RECT::default();
        unsafe {
            if GetCursorPos(&mut p).is_err() || GetWindowRect(self.win, &mut r).is_err() {
                return;
            }
        }
        let (x, y) = ((p.x - r.left) as f32 / self.k(), (p.y - r.top) as f32 / self.k());
        let on_it = self.shown.rect.holds(x, y) || self.shown.menu.holds(x, y);
        // A quick hand gets ahead of the panel while dragging it.
        let over = !self.aside && self.wanted && (self.drag.is_some() || self.pick || self.mark || on_it);
        // The list closes when something else is clicked, wherever that is.
        if self.panel.menu() && !on_it && unsafe { GetAsyncKeyState(1) } < 0 {
            self.panel.close_menu(self.now());
            self.moving = true;
        }
        if over == self.through {
            self.through = !over;
            unsafe {
                let style = GetWindowLongPtrW(self.win, GWL_EXSTYLE);
                let bit = WS_EX_TRANSPARENT.0 as isize;
                SetWindowLongPtrW(self.win, GWL_EXSTYLE, if over { style & !bit } else { style | bit });
            }
        }
        if !over && self.panel.hover(None, self.now()) {
            self.moving = true;
        }
    }

    fn act(&mut self, h: Hit) {
        let now = self.now();
        self.moving = true;
        let s = &self.panel.state;
        match h {
            Hit::Talk => say("voice:toggle", json!([])),
            Hit::Files => {
                self.then.push(Then::Files);
                self.then.push(Then::Front);
            }
            Hit::Send => self.send(),
            Hit::New => say("agent:new", json!([])),
            Hit::Model if self.panel.menu() => self.panel.close_menu(now),
            Hit::Model => {
                self.panel.open_menu(now);
                // So that the arrow keys work in it.
                self.then.push(Then::Front);
            }
            Hit::Choice(i) => {
                if let Some(id) = self.panel.choices().get(i).map(|m| m.id.clone()).filter(|id| *id != s.claude.model) {
                    say("settings:set", json!([{ "claude": { "model": id } }]));
                }
                self.panel.close_menu(now);
            }
            Hit::Settings => say("settings:open", json!([])),
            Hit::Update if !s.update.error.is_empty() => say("settings:open", json!(["updates"])),
            Hit::Update if s.update.status != "installing" => say("update:install", json!([])),
            Hit::Close => say("panel:hide", json!([])),
            Hit::Pause => say("agent:pause", json!([])),
            Hit::Stop => say("agent:stop", json!([])),
            Hit::Resume => say("agent:resume", json!([])),
            Hit::Connect => say("claude:connect", json!([])),
            Hit::Cancel => say("claude:cancel", json!([])),
            Hit::Allow(yes) => say("agent:approve", json!([s.approval.as_ref().map(|a| &a.id), yes])),
            Hit::Option(i) => say("agent:answer", json!([s.question.as_ref().map(|q| &q.id), s.question.as_ref().and_then(|q| q.options.get(i))])),
            Hit::Remove(i) => say("files:remove", json!([s.files.get(i).map(|f| &f.id)])),
            Hit::Fix(f) => match f.as_str() {
                "model" => say("claude:connect", json!([])),
                "undo" => say("agent:send", json!(["Undo what you just did"])),
                "quicker" => say("claude:quicker", json!([])),
                "hush" => say("voice:hush", json!([])),
                _ => say("settings:open", json!([f])),
            },
            Hit::Entry | Hit::Log | Hit::Detail | Hit::Pane | Hit::Update => {}
        }
    }

    fn send(&mut self) {
        if self.panel.field.text.trim().is_empty() && self.panel.state.files.is_empty() {
            return;
        }
        let now = self.now();
        if !self.panel.state.ready() {
            return self.panel.refuse(now);
        }
        let text = self.panel.send(now);
        match &self.panel.state.question {
            Some(q) if self.panel.state.files.is_empty() => say("agent:answer", json!([q.id, text])),
            _ => say("agent:send", json!([text])),
        }
        // What is typed from here on is meant for another window.
        self.entry = false;
        self.attend();
    }

    /// After every change to the text.
    fn written(&mut self) {
        self.panel.typed();
        self.moving = true;
        // Everything is made ready meanwhile, so that it can begin at once.
        if !self.panel.field.text.trim().is_empty() && self.now() - self.wrote > 5.0 {
            self.wrote = self.now();
            say("panel:writing", json!([]));
        }
    }

    /// First what is open closes, then the task stops, then what was written goes, and then the panel.
    fn escape(&mut self) {
        let s = &self.panel.state;
        if self.panel.menu() {
            self.panel.close_menu(self.now());
        } else if s.running() {
            say("agent:stop", json!([]));
        } else if !self.panel.field.text.is_empty() {
            self.panel.field.all();
            self.panel.field.insert("");
            self.panel.typed();
        } else if !s.files.is_empty() {
            for f in &s.files {
                say("files:remove", json!([f.id]));
            }
        } else {
            say("panel:hide", json!([]));
        }
    }

    fn place(&self, l: LPARAM) -> (f32, f32) {
        ((l.0 & 0xffff) as i16 as f32 / self.k(), ((l.0 >> 16) & 0xffff) as i16 as f32 / self.k())
    }

    fn mouse_down(&mut self, l: LPARAM, twice: bool) {
        let (x, y) = self.place(l);
        let now = self.now();
        let h = self.panel.hit(x, y);
        if self.panel.menu() && !matches!(h, Some(Hit::Choice(_) | Hit::Pane | Hit::Model)) {
            self.panel.close_menu(now);
        }
        self.panel.press(h.clone());
        self.moving = true;
        unsafe { SetCapture(self.win) };
        if h != Some(Hit::Log) {
            self.panel.choose(None, false);
        }
        match h {
            Some(Hit::Entry) => {
                self.entry = true;
                self.then.push(Then::Front);
                if !self.panel.state.ready() {
                    self.panel.refuse(now);
                }
                if self.panel.field.text.is_empty() {
                    self.take();
                } else {
                    let at = self.panel.point(x, y);
                    if twice { self.panel.field.word(at) } else { self.panel.field.place(at, held(0x10)) }
                    self.pick = !twice;
                }
            }
            Some(Hit::Log) => {
                let spot = self.panel.spot(x, y).filter(|_| self.panel.over_text(x, y));
                match spot {
                    Some(s) if twice => self.panel.choose_word(s),
                    _ => self.panel.choose(spot, held(0x10)),
                }
                self.mark = !twice && spot.is_some();
                // The keyboard belongs to the task while there is one.
                if spot.is_some() && !self.panel.state.running() {
                    self.then.push(Then::Front);
                }
            }
            Some(Hit::Detail | Hit::Pane | Hit::Choice(_)) => {}
            _ => self.take(),
        }
        self.attend();
    }

    /// Takes hold of the panel, to drag it.
    fn take(&mut self) {
        let mut p = POINT::default();
        let _ = unsafe { GetCursorPos(&mut p) };
        self.drag = Some((p, self.frame(), false));
    }

    fn mouse_move(&mut self, l: LPARAM) {
        let (x, y) = self.place(l);
        if self.pick {
            let at = self.panel.point(x, y);
            self.panel.field.place(at, true);
            self.panel.typed();
        } else if self.mark {
            let s = self.panel.spot(x, y);
            self.panel.choose(s, true);
        } else if let Some((from, r, moved)) = &mut self.drag {
            let mut p = POINT::default();
            let _ = unsafe { GetCursorPos(&mut p) };
            let (dx, dy) = (p.x - from.x, p.y - from.y);
            // A click is never perfectly still.
            *moved |= dx * dx + dy * dy >= 16;
            let (moved, x, y) = (*moved, r.left + dx, r.top + dy);
            if moved {
                let _ = self.go(x, y);
            }
        } else {
            let h = self.panel.hit(x, y);
            let writing = h == Some(Hit::Entry) || h == Some(Hit::Log) && self.panel.over_text(x, y);
            unsafe { SetCursor(LoadCursorW(None, if writing { IDC_IBEAM } else { IDC_ARROW }).ok()) };
            if !self.panel.hover(h, self.now()) {
                return;
            }
        }
        self.moving = true;
    }

    fn mouse_up(&mut self, l: LPARAM) -> Option<Hit> {
        let (x, y) = self.place(l);
        let moved = self.drag.take().is_some_and(|d| d.2);
        (self.pick, self.mark) = (false, false);
        self.moving = true;
        let down = self.panel.hit(x, y).filter(|h| !moved && self.panel.is_down(h));
        self.panel.press(None);
        let _ = unsafe { ReleaseCapture() };
        down
    }

    fn key(&mut self, vk: u16) -> bool {
        let (ctrl, shift, now) = (held(0x11), held(0x10), self.now());
        self.moving = true;
        if vk == 0x1b {
            self.escape();
            return true;
        }
        if self.panel.menu() {
            match vk {
                0x26 => self.panel.menu_go(|i, _| Some(i.saturating_sub(1))),
                0x28 => self.panel.menu_go(|i, _| Some(i + 1)),
                0x24 => self.panel.menu_go(|_, _| Some(0)),
                0x23 => self.panel.menu_go(|_, all| Some(all.len())),
                0x0d | 0x20 => _ = self.panel.menu_pick().map(|h| self.act(h)),
                0x09 => self.panel.close_menu(now),
                _ => return false,
            }
            return true;
        }
        if vk == 0x09 {
            self.entry = self.panel.tab(shift);
            self.attend();
            return true;
        }
        if ctrl && vk == 0x43 {
            let marked = self.panel.chosen_text();
            copy(self.win, if marked.is_empty() { self.panel.field.selected() } else { &marked });
            return true;
        }
        if ctrl && vk == 0x56 {
            self.then.push(Then::Paste);
            return true;
        }
        if !self.entry {
            if let Some(h) = self.panel.at_tab().filter(|_| matches!(vk, 0x0d | 0x20)) {
                self.act(h);
            }
            return true;
        }
        let by = if ctrl { Step::Word } else { Step::Letter };
        let f = &mut self.panel.field;
        match vk {
            0x25 => f.go(true, by, shift),
            0x27 => f.go(false, by, shift),
            0x24 => f.go(true, Step::All, shift),
            0x23 => f.go(false, Step::All, shift),
            0x26 | 0x28 => self.panel.line(vk == 0x26, shift),
            0x08 => f.delete(true, by),
            0x2e => f.delete(false, by),
            0x0d if shift => f.insert("\n"),
            0x0d => self.send(),
            0x41 if ctrl => f.all(),
            0x58 if ctrl => {
                copy(self.win, f.selected());
                if !f.selected().is_empty() {
                    f.insert("");
                }
            }
            0x5a if ctrl => f.undo(shift),
            0x59 if ctrl => f.undo(true),
            _ => return false,
        }
        self.written();
        true
    }

    fn letter(&mut self, unit: u16) {
        // What lies beyond the first 65,536 signs comes in two halves.
        if (0xd800..0xdc00).contains(&unit) {
            self.high = unit;
            return;
        }
        let pair = [self.high, unit];
        let units = if (0xdc00..0xe000).contains(&unit) { &pair[..] } else { &pair[1..] };
        for c in char::decode_utf16(units.iter().copied()).flatten().filter(|c| !c.is_control()) {
            if self.panel.menu() {
                // The next one that begins with this letter.
                self.panel.menu_go(|at, all| (1..=all.len()).map(|i| (at + i) % all.len()).find(|&i| all[i].starts_with(c.to_ascii_lowercase())));
                self.moving = true;
            } else if self.entry {
                self.panel.field.insert(c.encode_utf8(&mut [0; 4]));
                self.written();
            }
        }
    }

    /// Shows what an input method writes, and what it offers, next to the caret.
    fn compose(&mut self) {
        let (x, y) = self.panel.caret();
        let at = POINT { x: (x * self.k()) as i32, y: (y * self.k()) as i32 };
        unsafe {
            let c = ImmGetContext(self.win);
            let _ = ImmSetCompositionWindow(c, &COMPOSITIONFORM { dwStyle: CFS_POINT, ptCurrentPos: at, ..Default::default() });
            let below = POINT { y: at.y + (24.0 * self.k()) as i32, ..at };
            let _ = ImmSetCandidateWindow(c, &CANDIDATEFORM { dwStyle: CFS_CANDIDATEPOS, ptCurrentPos: below, ..Default::default() });
            let _ = ImmReleaseContext(self.win, c);
        }
    }
}

fn held(vk: i32) -> bool {
    unsafe { GetKeyState(vk) < 0 }
}

fn paste(win: HWND) -> String {
    unsafe {
        if OpenClipboard(Some(win)).is_err() {
            return String::new();
        }
        let mut text = String::new();
        if let Ok(h) = GetClipboardData(TEXT) {
            let h = HGLOBAL(h.0);
            let p = GlobalLock(h).cast::<u16>();
            if !p.is_null() {
                let all = std::slice::from_raw_parts(p, GlobalSize(h) / 2);
                text = String::from_utf16_lossy(&all[..all.iter().position(|&u| u == 0).unwrap_or(all.len())]);
                let _ = GlobalUnlock(h);
            }
        }
        let _ = CloseClipboard();
        text
    }
}

fn copy(win: HWND, text: &str) {
    if text.is_empty() {
        return;
    }
    let units: Vec<u16> = text.replace('\n', "\r\n").encode_utf16().chain([0]).collect();
    unsafe {
        if OpenClipboard(Some(win)).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        if let Ok(h) = GlobalAlloc(GMEM_MOVEABLE, units.len() * 2) {
            let p = GlobalLock(h).cast::<u16>();
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(units.as_ptr(), p, units.len());
                let _ = GlobalUnlock(h);
            }
            // From here on it belongs to the clipboard, unless that did not work.
            if SetClipboardData(TEXT, Some(HANDLE(h.0))).is_err() {
                let _ = GlobalFree(Some(h));
            }
        }
        let _ = CloseClipboard();
    }
}

/// Some calls make Windows send another message right away, so nothing may be borrowed during those.
fn with<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}

/// Something is being dragged over it, or no longer.
pub fn offered(on: bool) {
    with(|a| {
        a.panel.offered = on;
        a.panel.typed();
        a.moving = true;
    });
}

/// What had to wait until nothing was borrowed.
fn follow(win: HWND) {
    while let Some(Some(t)) = with(|a| a.then.pop()) {
        match t {
            Then::Front => unsafe {
                // Windows refuses when the user is busy elsewhere, and that is right. A click on the panel is enough then.
                let _ = SetForegroundWindow(win);
                let _ = SetFocus(Some(win));
            },
            Then::Files => files::choose(win),
            Then::Paste => {
                let text = paste(win).replace('\r', "");
                // A copied table comes as text and as a picture of it. The text is worth more.
                if text.is_empty() {
                    files::give(files::pasted());
                } else {
                    with(|a| {
                        a.entry = true;
                        a.panel.field.insert(&text);
                        a.written();
                        a.attend();
                    });
                }
            }
        }
    }
}

/// A drawn window says nothing to a screen reader. The app shows its other panel then.
fn read_aloud() -> bool {
    let mut on = 0i32;
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETSCREENREADER, 0, Some((&raw mut on).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        on != 0 || OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, w!("NarratorRunning")).is_ok_and(|h| windows::Win32::Foundation::CloseHandle(h).is_ok())
    }
}

extern "system" fn heard(win: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        NEWS => {
            // Safety: only the reading thread sends this, and each box once.
            let n = unsafe { Box::from_raw(lp.0 as *mut News) };
            if n.shown == Some(true) && read_aloud() {
                std::process::exit(READER);
            }
            with(|a| a.news(*n));
        }
        WM_LBUTTONDOWN => _ = with(|a| a.mouse_down(lp, false)),
        WM_LBUTTONDBLCLK => _ = with(|a| a.mouse_down(lp, true)),
        WM_MOUSEMOVE => _ = with(|a| a.mouse_move(lp)),
        WM_LBUTTONUP => {
            if let Some(Some(h)) = with(|a| a.mouse_up(lp)) {
                with(|a| a.act(h));
            }
        }
        WM_MOUSEWHEEL => {
            let by = (wp.0 >> 16) as i16 as f32 / 120.0 * 56.0;
            with(|a| (a.panel.wheel(by), a.moving = true));
        }
        // Another window took the mouse away in the middle of something.
        WM_CAPTURECHANGED => _ = with(|a| (a.drag, a.pick, a.mark) = (None, false, false)),
        WM_SETFOCUS | WM_KILLFOCUS => {
            with(|a| {
                a.front = msg == WM_SETFOCUS && a.wanted;
                if !a.front {
                    a.panel.close_menu(a.now());
                    a.panel.at_rest();
                }
                a.attend();
            });
        }
        WM_IME_STARTCOMPOSITION => {
            with(|a| a.compose());
            return unsafe { DefWindowProcW(win, msg, wp, lp) };
        }
        WM_KEYDOWN if with(|a| a.key(wp.0 as u16)) == Some(true) => {}
        WM_CHAR => _ = with(|a| a.letter(wp.0 as u16)),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        // Windows would swap the blur for a flat colour when another window is in use, and that is what this panel is for.
        WM_NCACTIVATE => return unsafe { DefWindowProcW(win, msg, WPARAM(1), LPARAM(-1)) },
        // Both windows take their new size together, before the next picture.
        WM_DPICHANGED => {}
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
            if msg == WM_SETTINGCHANGE && read_aloud() {
                std::process::exit(READER);
            }
            with(|a| (a.check, a.moving) = (true, true));
        }
        WM_CLOSE => say("panel:hide", json!([])),
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => return unsafe { DefWindowProcW(win, msg, wp, lp) },
    }
    LRESULT(0)
}

extern "system" fn pictured(win: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(win, msg, wp, lp) }
}

pub fn run() -> Result<()> {
    if read_aloud() {
        std::process::exit(READER);
    }
    unsafe {
        OleInitialize(None)?;
        let me = GetModuleHandleW(None)?.into();
        for (name, f) in [(w!("GlyphsPanel"), heard as unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT), (w!("GlyphsPicture"), pictured)] {
            RegisterClassW(&WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(f), hInstance: me, lpszClassName: name, ..Default::default() });
        }
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let title = wide("Glyphs");
        let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT;
        let win = CreateWindowExW(ex | WS_EX_NOREDIRECTIONBITMAP, w!("GlyphsPanel"), PCWSTR(title.as_ptr()), WS_POPUP, 0, 0, 10, 10, None, None, Some(me), None)?;
        SetLayeredWindowAttributes(win, COLORREF(0), 255, LWA_ALPHA)?;
        let k = GetDpiForWindow(win) as f32 / 96.0;
        let mut area = RECT::default();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, Some((&raw mut area).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))?;
        let (width, height) = ((WINDOW.0 * k).ceil() as i32, (WINDOW.1 * k).ceil() as i32);
        let y = area.bottom - height + ((ROOM - 46.0) * k) as i32;
        let x = (area.left + area.right - width) / 2;
        SetWindowPos(win, Some(HWND_TOPMOST), x, y, width, height, SWP_NOACTIVATE)?;
        // Belongs to the first one, so it is always right above it.
        let picture = CreateWindowExW(ex, w!("GlyphsPicture"), PCWSTR::null(), WS_POPUP, x, y, width, height, Some(win), None, Some(me), None)?;
        let glass = Glass::new(win).inspect_err(|e| eprintln!("glass: {e}")).ok();
        let panel = Panel::new(k, false, Rgba::hex(0x8b3dff), 0.0);
        APP.set(Some(App {
            win,
            picture,
            panel,
            glass,
            sheet: None,
            start: Instant::now(),
            shown: Shown::default(),
            visible: false,
            moving: false,
            drawn: 0.0,
            through: true,
            drag: None,
            pick: false,
            mark: false,
            high: 0,
            wanted: false,
            front: false,
            entry: false,
            typing: false,
            aside: false,
            check: false,
            told: Value::Null,
            wrote: -9.0,
            then: Vec::new(),
        }));
        if let Err(e) = RegisterDragDrop(win, &files::Target::offer()) {
            eprintln!("drop: {e}");
        }
        say("ready", json!([with(|a| a.glass.is_some())]));

        let to = win.0 as isize;
        std::thread::spawn(move || {
            let tell = |n: News| {
                let n = Box::into_raw(Box::new(n));
                if PostMessageW(Some(HWND(to as *mut c_void)), NEWS, WPARAM(0), LPARAM(n as isize)).is_err() {
                    drop(Box::from_raw(n));
                }
            };
            for line in std::io::stdin().lock().lines().map_while(std::result::Result::ok) {
                match serde_json::from_str(&line) {
                    Ok(n) => tell(n),
                    Err(e) => eprintln!("news: {e}"),
                }
            }
            // The app is gone, so the panel goes too.
            let _ = PostMessageW(Some(HWND(to as *mut c_void)), WM_QUIT, WPARAM(0), LPARAM(0));
        });

        let mut msg = MSG::default();
        loop {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    return Ok(());
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
                follow(win);
            }
            let (visible, due) = with(|a| {
                let since = a.now() - a.drawn;
                if a.visible {
                    let k = GetDpiForWindow(a.win) as f32 / 96.0;
                    if k > 0.0 && k != a.k() && let Err(e) = a.scale(k) {
                        eprintln!("scale: {e}");
                    }
                    a.aim();
                }
                let due = a.moving && since > 0.0150 || a.panel.blinks() && since > 0.26 || a.visible && a.panel.due(a.now());
                if due && let Err(e) = a.draw() {
                    eprintln!("draw: {e}");
                }
                (a.visible, a.moving)
            })
            .unwrap_or_default();
            if due {
                // Waits for the next picture of the screen. On a fast screen some of them are left out.
                let _ = DwmFlush();
                MsgWaitForMultipleObjectsEx(None, 1, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            } else {
                MsgWaitForMultipleObjectsEx(None, if visible { 30 } else { u32::MAX }, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
        }
    }
}
