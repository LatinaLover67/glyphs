//! The panel on Windows: a window whose glass is blurred by the system, and right above it a second one with our picture.
//!
//! It talks in lines of JSON. In: {"state":…}, {"look":{"dark":true,"ink":"#8b3dff"}}, {"shown":true}, {"level":0.4}.
//! Out: {"do":"agent:send","with":["Open YouTube"]}, the same names the app's own windows use.
use crate::{
    field::Step,
    paint::Rgba,
    panel::{Hit, Panel, ROOM, Shown, WINDOW},
    state::State,
};
use serde::Deserialize;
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
                DeleteObject, HBITMAP, HDC, SelectObject,
            },
        },
        System::{
            DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData},
            LibraryLoader::GetModuleHandleW,
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
            WinRT::{Composition::ICompositorDesktopInterop, CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions},
        },
        UI::{
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::{GetKeyState, ReleaseCapture, SetCapture, SetFocus},
            WindowsAndMessaging::*,
        },
    },
    core::{Interface, PCWSTR, Result, w},
};
use windows_numerics::{Vector2, Vector3};

const NEWS: u32 = WM_APP + 1;
const TEXT: u32 = 13; // CF_UNICODETEXT

#[derive(Deserialize, Default)]
#[serde(default)]
struct Look {
    dark: Option<bool>,
    ink: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct News {
    state: Option<State>,
    look: Option<Look>,
    shown: Option<bool>,
    level: Option<f32>,
}

fn say(what: &str, with: serde_json::Value) {
    let mut out = std::io::stdout().lock();
    // Without the app there is nobody to talk to, and that is fine.
    let _ = writeln!(out, "{}", serde_json::json!({ "do": what, "with": with }));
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

    fn shape(&self, s: &Shown, k: f32) -> Result<()> {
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
        self.visual.SetOpacity(s.opacity.clamp(0.0, 1.0))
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
    high: u16,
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
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        unsafe { UpdateLayeredWindow(self.picture, None, None, Some(&sheet.size), Some(sheet.dc), Some(&POINT::default()), COLORREF(0), Some(&blend), ULW_ALPHA)? };
        if s != self.shown {
            self.shown = s;
            if let Some(g) = &self.glass {
                g.shape(&s, self.k())?;
            }
        }
        Ok(())
    }

    fn show(&mut self, on: bool) {
        let now = self.now();
        if !on {
            return self.panel.leave(now);
        }
        self.panel.arrive(now);
        self.visible = true;
        self.moving = true;
        unsafe { _ = (ShowWindow(self.win, SW_SHOWNOACTIVATE), ShowWindow(self.picture, SW_SHOWNOACTIVATE)) };
    }

    fn news(&mut self, n: News) {
        let now = self.now();
        if let Some(l) = n.look {
            self.panel.dark = l.dark.unwrap_or(self.panel.dark);
            self.panel.ink = l.ink.and_then(|i| Rgba::parse(&i)).unwrap_or(self.panel.ink);
            self.panel.refresh();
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
        self.moving = true;
    }

    /// Both windows in one go, so that neither lags behind.
    fn go(&self, x: i32, y: i32) -> Result<()> {
        unsafe {
            let how = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
            let both = DeferWindowPos(BeginDeferWindowPos(2)?, self.win, None, x, y, 0, 0, how)?;
            EndDeferWindowPos(DeferWindowPos(both, self.picture, None, x, y, 0, 0, how)?)
        }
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
        let over = self.drag.is_some() || self.pick || self.shown.rect.holds(x, y);
        if over == self.through {
            self.through = !over;
            unsafe {
                let style = GetWindowLongPtrW(self.win, GWL_EXSTYLE);
                let bit = WS_EX_TRANSPARENT.0 as isize;
                SetWindowLongPtrW(self.win, GWL_EXSTYLE, if over { style & !bit } else { style | bit });
            }
        }
        if !over && self.panel.hover(None) {
            self.moving = true;
        }
    }

    fn act(&mut self, h: Hit) {
        let s = &self.panel.state;
        match h {
            Hit::Talk => say("voice:toggle", serde_json::json!([])),
            Hit::Files => say("files:choose", serde_json::json!([])),
            Hit::Send => self.send(),
            Hit::New => say("agent:new", serde_json::json!([])),
            Hit::Model => say("model:choose", serde_json::json!([])),
            Hit::Settings => say("settings:open", serde_json::json!([])),
            Hit::Close => say("panel:hide", serde_json::json!([])),
            Hit::Pause => say("agent:pause", serde_json::json!([])),
            Hit::Stop => say("agent:stop", serde_json::json!([])),
            Hit::Resume => say("agent:resume", serde_json::json!([])),
            Hit::Connect => say("claude:connect", serde_json::json!([])),
            Hit::Allow(yes) => say("agent:approve", serde_json::json!([s.approval.as_ref().map(|a| &a.id), yes])),
            Hit::Option(i) => say("agent:answer", serde_json::json!([s.question.as_ref().map(|q| &q.id), s.question.as_ref().and_then(|q| q.options.get(i))])),
            Hit::Remove(i) => say("files:remove", serde_json::json!([s.files.get(i).map(|f| &f.id)])),
            Hit::Fix(f) => say("fix", serde_json::json!([f])),
            Hit::Entry | Hit::Log => {}
        }
    }

    fn send(&mut self) {
        if self.panel.field.text.trim().is_empty() && self.panel.state.files.is_empty() {
            return;
        }
        let text = self.panel.send(self.now());
        match &self.panel.state.question {
            Some(q) if self.panel.state.files.is_empty() => say("agent:answer", serde_json::json!([q.id, text])),
            _ => say("agent:send", serde_json::json!([text])),
        }
        self.moving = true;
    }

    fn place(&self, l: LPARAM) -> (f32, f32) {
        ((l.0 & 0xffff) as i16 as f32 / self.k(), ((l.0 >> 16) & 0xffff) as i16 as f32 / self.k())
    }

    fn mouse_down(&mut self, l: LPARAM) -> bool {
        let (x, y) = self.place(l);
        let h = self.panel.hit(x, y);
        self.panel.press(h.clone());
        self.moving = true;
        unsafe { SetCapture(self.win) };
        if h == Some(Hit::Entry) && !self.panel.field.text.is_empty() {
            let at = self.panel.point(x, y);
            self.panel.field.place(at, held(0x10));
            self.pick = true;
        } else if h != Some(Hit::Log) {
            let (mut p, mut r) = (POINT::default(), RECT::default());
            unsafe {
                let _ = GetCursorPos(&mut p);
                let _ = GetWindowRect(self.win, &mut r);
            }
            self.drag = Some((p, r, false));
        }
        self.panel.typed();
        h == Some(Hit::Entry)
    }

    fn mouse_move(&mut self, l: LPARAM) {
        let (x, y) = self.place(l);
        if self.pick {
            let at = self.panel.point(x, y);
            self.panel.field.place(at, true);
            self.panel.typed();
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
            let typing = h == Some(Hit::Entry);
            unsafe { SetCursor(LoadCursorW(None, if typing { IDC_IBEAM } else { IDC_ARROW }).ok()) };
            self.panel.hover(h);
        }
        self.moving = true;
    }

    fn mouse_up(&mut self, l: LPARAM) -> Option<Hit> {
        let (x, y) = self.place(l);
        let moved = self.drag.take().is_some_and(|d| d.2);
        self.pick = false;
        self.moving = true;
        let down = self.panel.hit(x, y).filter(|h| !moved && self.panel.is_down(h));
        self.panel.press(None);
        let _ = unsafe { ReleaseCapture() };
        down
    }

    fn key(&mut self, vk: u16) -> bool {
        let (ctrl, shift) = (held(0x11), held(0x10));
        let by = if ctrl { Step::Word } else { Step::Letter };
        let f = &mut self.panel.field;
        match vk {
            0x25 => f.go(true, by, shift),
            0x27 => f.go(false, by, shift),
            0x24 => f.go(true, Step::All, shift),
            0x23 => f.go(false, Step::All, shift),
            0x08 => f.delete(true, by),
            0x2e => f.delete(false, by),
            0x0d if shift => f.insert("\n"),
            0x0d => self.send(),
            0x1b => say("panel:escape", serde_json::json!([])),
            0x41 if ctrl => f.all(),
            0x43 | 0x58 if ctrl => {
                copy(self.win, f.selected());
                if vk == 0x58 && !f.selected().is_empty() {
                    f.insert("");
                }
            }
            0x56 if ctrl => f.insert(&paste(self.win).replace('\r', "")),
            _ => return false,
        }
        self.panel.typed();
        self.moving = true;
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
            self.panel.field.insert(c.encode_utf8(&mut [0; 4]));
        }
        self.panel.typed();
        self.moving = true;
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

extern "system" fn heard(win: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        NEWS => {
            // Safety: only the reading thread sends this, and each box once.
            let n = unsafe { Box::from_raw(lp.0 as *mut News) };
            with(|a| a.news(*n));
        }
        WM_LBUTTONDOWN => {
            if with(|a| a.mouse_down(lp)) == Some(true) {
                unsafe {
                    let _ = SetForegroundWindow(win);
                    let _ = SetFocus(Some(win));
                }
            }
        }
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
        WM_SETFOCUS | WM_KILLFOCUS => {
            let on = msg == WM_SETFOCUS;
            with(|a| (a.panel.focused = on, a.panel.typed(), a.moving = true));
            say("panel:typing", serde_json::json!([on]));
        }
        WM_KEYDOWN if with(|a| a.key(wp.0 as u16)) == Some(true) => {}
        WM_CHAR => _ = with(|a| a.letter(wp.0 as u16)),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        // Windows would swap the blur for a flat colour when another window is in use, and that is what this panel is for.
        WM_NCACTIVATE => return unsafe { DefWindowProcW(win, msg, WPARAM(1), LPARAM(-1)) },
        WM_DPICHANGED => {
            // Safety: Windows passes the place it suggests.
            let r = unsafe { *(lp.0 as *const RECT) };
            let _ = unsafe { SetWindowPos(win, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE) };
            with(|a| (a.go(r.left, r.top).ok(), a.moving = true));
        }
        WM_CLOSE => say("panel:hide", serde_json::json!([])),
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => return unsafe { DefWindowProcW(win, msg, wp, lp) },
    }
    LRESULT(0)
}

extern "system" fn pictured(win: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(win, msg, wp, lp) }
}

pub fn run() -> Result<()> {
    unsafe {
        let me = GetModuleHandleW(None)?.into();
        for (name, f) in [(w!("GlyphsPanel"), heard as unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT), (w!("GlyphsPicture"), pictured)] {
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(f), hInstance: me, lpszClassName: name, ..Default::default() });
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
            win, picture, panel, glass, sheet: None, start: Instant::now(), shown: Shown::default(), visible: false, moving: false, drawn: 0.0, through: true, drag: None, pick: false, high: 0,
        }));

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
            }
            let (visible, due) = with(|a| {
                let since = a.now() - a.drawn;
                if a.visible {
                    let k = GetDpiForWindow(a.win) as f32 / 96.0;
                    if k > 0.0 && k != a.k() {
                        a.panel.scale(k);
                        a.moving = true;
                    }
                    a.aim();
                }
                let due = a.moving && since > 0.0150 || a.panel.blinks() && since > 0.26;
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
