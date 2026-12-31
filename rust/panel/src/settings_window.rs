//! The settings on Windows: an ordinary window with the system's own glass behind it, and our picture on that.
//!
//! In, each with an id: {"t":"set","settings":…,"state":…,"lists":…}, {"t":"look","dark":true,"solid":false,"still":false},
//! {"t":"go","section":"voice"}, {"t":"front"}. Out: {"t":"do","what":"settings:set","with":[…]} with the names the app's own
//! windows use, "lesson" for something that was taught, {"t":"focus"} and {"t":"closed"}.
use crate::{
    field::Step,
    settings::{Key, LEAST, SIZE, Settings},
    sheet::Sheet,
    tools::{READER, compose, copy, held, paste, read_aloud},
    wire::{Ask, answer, asked, tell},
};
use serde_json::{Value, json};
use std::{cell::RefCell, ffi::c_void, sync::mpsc, time::Instant};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{
            Dwm::{DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmExtendFrameIntoClientArea, DwmFlush, DwmSetWindowAttribute},
            Gdi::{BeginPaint, ClientToScreen, EndPaint, GetDC, GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint, PAINTSTRUCT, ReleaseDC, ScreenToClient},
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Controls::MARGINS,
            HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow, GetSystemMetricsForDpi},
            Input::KeyboardAndMouse::{MAPVK_VK_TO_CHAR, MapVirtualKeyW, ReleaseCapture, SetCapture, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TrackMouseEvent},
            Shell::{ExtractIconExW, SetCurrentProcessExplicitAppUserModelID},
            WindowsAndMessaging::*,
        },
    },
    core::{PCWSTR, Result, w},
};

const NEWS: u32 = WM_APP + 1;
/// WM_MOUSELEAVE and WM_NCMOUSELEAVE.
const LEFT: [u32; 2] = [0x02a3, 0x02a2];
/// Without the menu of the system Windows would draw no buttons of its own, and ours are enough.
const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_OVERLAPPEDWINDOW.0 & !WS_SYSMENU.0);

/// What Windows may only be asked while nothing is borrowed, because it answers with messages right away.
enum Then {
    Front,
    Paste,
    /// One of the buttons of the window.
    Button(usize),
}

struct App {
    win: HWND,
    page: Settings,
    sheet: Option<Sheet>,
    news: mpsc::Receiver<Ask>,
    start: Instant,
    moving: bool,
    drawn: f64,
    /// Windows has its glass behind it.
    glass: bool,
    visible: bool,
    front: bool,
    held: Option<usize>,
    /// The first half of a sign that comes in two.
    high: u16,
    then: Vec<Then>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Some calls make Windows send another message right away, so nothing may be borrowed during those.
fn with<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}

fn dpi(win: HWND) -> u32 {
    unsafe { GetDpiForWindow(win) }.max(96)
}

/// How thick the edge is that changes the size.
fn edge(win: HWND) -> i32 {
    unsafe { GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi(win)) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi(win)) }
}

fn point(l: LPARAM) -> POINT {
    POINT { x: (l.0 & 0xffff) as i16 as i32, y: ((l.0 >> 16) & 0xffff) as i16 as i32 }
}

/// The names that shortcuts have in the settings.
fn name_of(vk: u16, beyond: bool) -> String {
    let known = match vk {
        0x10 => "Shift",
        0x11 if beyond => "ControlRight",
        0x11 => "ControlLeft",
        0x12 if beyond => "AltRight",
        0x12 => "AltLeft",
        0x5b | 0x5c => "Meta",
        0x08 => "Backspace",
        0x09 => "Tab",
        0x0d => "Enter",
        0x13 => "Pause",
        0x1b => "Escape",
        0x20 => "Space",
        0x21 => "PageUp",
        0x22 => "PageDown",
        0x23 => "End",
        0x24 => "Home",
        0x25 => "Left",
        0x26 => "Up",
        0x27 => "Right",
        0x28 => "Down",
        0x2d => "Insert",
        0x2e => "Delete",
        0x91 => "ScrollLock",
        _ => "",
    };
    match vk {
        _ if !known.is_empty() => known.into(),
        0x70..=0x87 => format!("F{}", vk - 0x6f),
        _ => char::from_u32(unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_CHAR) } & 0x7fff).filter(|c| c.is_ascii_graphic()).map_or(String::new(), Into::into),
    }
}

impl App {
    fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }
    fn k(&self) -> f32 {
        dpi(self.win) as f32 / 96.0
    }

    fn draw(&mut self) {
        self.drawn = self.now();
        self.moving = self.page.frame(self.drawn);
        match Sheet::take(self.sheet.take(), self.page.picture()) {
            Ok(s) => {
                let dc = unsafe { GetDC(Some(self.win)) };
                if let Err(e) = s.lay(dc) {
                    eprintln!("draw: {e}");
                }
                unsafe { ReleaseDC(Some(self.win), dc) };
                self.sheet = Some(s);
            }
            Err(e) => eprintln!("draw: {e}"),
        }
    }

    /// What was done on the page goes to the app.
    fn flush(&mut self) {
        for (what, with) in self.page.out.drain(..) {
            tell(&json!({ "t": "do", "what": what, "with": with }));
        }
    }

    fn fit(&mut self) {
        let mut r = RECT::default();
        if unsafe { GetClientRect(self.win, &mut r) }.is_ok() && r.right > 0 && r.bottom > 0 {
            let k = self.k();
            self.page.large = unsafe { IsZoomed(self.win) }.as_bool();
            self.page.resize(r.right as f32 / k, r.bottom as f32 / k, k);
            self.draw();
        }
    }

    fn look(&mut self, a: &Ask) {
        let dark = a.yes("dark");
        let on = dark as i32;
        // It decides about the glass and the edge of the window.
        let _ = unsafe { DwmSetWindowAttribute(self.win, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const on).cast(), 4) };
        self.page.look(dark, a.yes("solid") || !self.glass, a.yes("still"));
    }

    fn take(&mut self, a: &Ask) -> std::result::Result<Value, String> {
        self.moving = true;
        match a.t.as_str() {
            "set" => {
                if let Some(v) = a.with.get("state") {
                    self.page.facts.state = v.clone();
                }
                if let Some(Value::Object(new)) = a.with.get("lists") {
                    if !self.page.facts.lists.is_object() {
                        self.page.facts.lists = json!({});
                    }
                    for (key, v) in new {
                        self.page.facts.lists[key] = v.clone();
                    }
                }
                match a.with.get("settings") {
                    Some(v) => self.page.settings(v.clone()),
                    None => self.page.changed(),
                }
            }
            "look" => self.look(a),
            "go" => self.page.go(&a.text("section"), self.now()),
            "front" => self.then.push(Then::Front),
            "test" => return self.test(a),
            t => return Err(format!("{t} is not known here")),
        }
        Ok(Value::Null)
    }

    /// For the app's own tests only.
    fn test(&mut self, a: &Ask) -> std::result::Result<Value, String> {
        let what = a.text("what");
        Ok(match a.text("do").as_str() {
            "names" => json!(self.page.names()),
            "section" => json!(self.page.current()),
            "use" => json!(self.page.use_named(&what)),
            "type" => {
                self.page.write(&what);
                Value::Null
            }
            "enter" => {
                self.page.key(Key::Enter, self.now());
                Value::Null
            }
            "say" => {
                self.page.out.push((what, vec![]));
                Value::Null
            }
            "close" => {
                self.then.push(Then::Button(2));
                Value::Null
            }
            "picture" => {
                self.draw();
                self.page.picture().save_png(what).map_err(|e| e.to_string())?;
                Value::Null
            }
            // Where something is on the screen.
            "at" => {
                let k = self.k();
                let mut zero = POINT::default();
                let _ = unsafe { ClientToScreen(self.win, &mut zero) };
                self.page.spot_of(&what).map_or(Value::Null, |r| json!([zero.x + (r.x * k) as i32, zero.y + (r.y * k) as i32, (r.w * k) as i32, (r.h * k) as i32]))
            }
            t => return Err(format!("no test is called {t}")),
        })
    }

    fn place(&self, l: LPARAM, screen: bool) -> (f32, f32) {
        let mut p = point(l);
        if screen {
            let _ = unsafe { ScreenToClient(self.win, &mut p) };
        }
        (p.x as f32 / self.k(), p.y as f32 / self.k())
    }

    /// The mouse is over it. Windows says once when it no longer is.
    fn hover(&mut self, l: LPARAM, screen: bool) {
        let (x, y) = self.place(l, screen);
        self.page.moved(x, y);
        self.moving = true;
        let mut t = TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: if screen { TME_LEAVE | TME_NONCLIENT } else { TME_LEAVE },
            hwndTrack: self.win,
            dwHoverTime: 0,
        };
        let _ = unsafe { TrackMouseEvent(&mut t) };
    }

    fn key(&mut self, vk: u16, beyond: bool) -> bool {
        let (ctrl, shift, alt, now) = (held(0x11), held(0x10), held(0x12), self.now());
        self.moving = true;
        if self.page.records() {
            self.page.record(&name_of(vk, beyond), ctrl, alt, shift);
            return true;
        }
        if alt {
            return false;
        }
        if self.page.writes() {
            let by = if ctrl { Step::Word } else { Step::Letter };
            match vk {
                0x25 | 0x27 => self.page.edit(vk == 0x25, by, false, shift),
                0x24 | 0x23 => self.page.edit(vk == 0x24, Step::All, false, shift),
                0x08 | 0x2e => self.page.edit(vk == 0x08, by, true, false),
                0x41 | 0x43 | 0x58 | 0x59 | 0x5a if ctrl => {
                    let win = self.win;
                    let Some(f) = self.page.field_mut() else { return true };
                    match vk {
                        0x41 => f.all(),
                        0x59 => f.undo(true),
                        0x5a => f.undo(shift),
                        _ => {
                            copy(win, f.selected());
                            if vk == 0x58 && !f.selected().is_empty() {
                                f.insert("");
                            }
                        }
                    }
                }
                0x56 if ctrl => self.then.push(Then::Paste),
                0x09 => self.page.key(Key::Tab(shift), now),
                0x0d => self.page.key(Key::Enter, now),
                0x1b => self.page.key(Key::Escape, now),
                _ => return false,
            }
            return true;
        }
        let key = match vk {
            0x09 => Key::Tab(shift),
            0x0d => Key::Enter,
            0x20 => Key::Space,
            0x1b => Key::Escape,
            0x21 => Key::PageUp,
            0x22 => Key::PageDown,
            0x23 => Key::End,
            0x24 => Key::Home,
            0x25 => Key::Left,
            0x26 => Key::Up,
            0x27 => Key::Right,
            0x28 => Key::Down,
            _ => return false,
        };
        self.page.key(key, now);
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
            if self.page.writes() {
                self.page.write(c.encode_utf8(&mut [0; 4]));
            } else {
                self.page.letter(c);
            }
        }
        self.moving = true;
    }
}

/// What had to wait until nothing was borrowed.
fn follow(win: HWND) {
    while let Some(Some(t)) = with(|a| a.then.pop()) {
        match t {
            Then::Front => unsafe {
                if with(|a| !std::mem::replace(&mut a.visible, true)) == Some(true) {
                    with(App::draw);
                    let _ = ShowWindow(win, SW_SHOW);
                } else if IsIconic(win).as_bool() {
                    let _ = ShowWindow(win, SW_RESTORE);
                }
                let _ = SetForegroundWindow(win);
            },
            Then::Paste => {
                let text = paste(win).replace(['\r', '\n'], " ");
                with(|a| {
                    a.page.write(text.trim_end());
                    a.moving = true;
                });
            }
            Then::Button(0) => _ = unsafe { ShowWindow(win, SW_MINIMIZE) },
            Then::Button(1) => _ = unsafe { ShowWindow(win, if IsZoomed(win).as_bool() { SW_RESTORE } else { SW_MAXIMIZE }) },
            Then::Button(_) => {
                with(|a| {
                    a.page.front(false);
                    a.visible = false;
                    a.flush();
                });
                let _ = unsafe { ShowWindow(win, SW_HIDE) };
                // The app lets go of it then, and that ends it.
                tell(&json!({ "t": "closed" }));
            }
        }
    }
    with(App::flush);
}

/// What the mouse is over, for Windows.
fn part(win: HWND, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let mut r = RECT::default();
    let mut p = point(lp);
    let inside = unsafe { ScreenToClient(win, &mut p).as_bool() && GetClientRect(win, &mut r).is_ok() } && p.x >= 0 && p.y >= 0 && p.x < r.right && p.y < r.bottom;
    if !inside {
        return unsafe { DefWindowProcW(win, WM_NCHITTEST, wp, lp) };
    }
    let near = edge(win);
    if p.y < near / 2 && !unsafe { IsZoomed(win) }.as_bool() {
        return LRESULT(if p.x < near { HTTOPLEFT } else if p.x >= r.right - near { HTTOPRIGHT } else { HTTOP } as isize);
    }
    let what = with(|a| {
        let (x, y) = a.place(lp, true);
        match a.page.caption(x, y) {
            // Over the second one Windows 11 offers places for the window.
            Some(i) => [HTMINBUTTON, HTMAXBUTTON, HTCLOSE][i],
            None if a.page.grip(x, y) => HTCAPTION,
            None => HTCLIENT,
        }
    });
    LRESULT(what.unwrap_or(HTCLIENT) as isize)
}

extern "system" fn heard(win: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let button = [HTMINBUTTON, HTMAXBUTTON, HTCLOSE].iter().position(|&h| h as usize == wp.0);
    let otherwise = || unsafe { DefWindowProcW(win, msg, wp, lp) };
    match msg {
        NEWS => {
            while let Some(Some(a)) = with(|a| a.news.try_recv().ok()) {
                if let Some(done) = with(|app| app.take(&a)) {
                    answer(a.id, done);
                }
            }
        }
        WM_NCCALCSIZE if wp.0 != 0 => {
            // Safety: with this wParam, Windows gives a pointer to exactly that.
            let p = unsafe { &mut *(lp.0 as *mut NCCALCSIZE_PARAMS) };
            let top = p.rgrc[0].top;
            otherwise();
            // Our picture goes up to the upper edge. A window that fills the screen lies over it by its frame.
            p.rgrc[0].top = top + if unsafe { IsZoomed(win) }.as_bool() { edge(win) } else { 0 };
        }
        WM_NCHITTEST => return part(win, wp, lp),
        WM_NCMOUSEMOVE => {
            with(|a| a.hover(lp, true));
            return otherwise();
        }
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK => {
            with(|a| {
                a.page.close();
                (a.held, a.moving) = (button, true);
            });
            if button.is_none() {
                return otherwise();
            }
        }
        WM_NCLBUTTONUP => match button {
            Some(b) => {
                with(|a| {
                    if a.held.take() == Some(b) {
                        a.then.push(Then::Button(b));
                    }
                });
            }
            None => return otherwise(),
        },
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            unsafe { SetCapture(win) };
            with(|a| {
                let ((x, y), now) = (a.place(lp, false), a.now());
                a.page.press(x, y, msg == WM_LBUTTONDBLCLK, now);
                a.moving = true;
            });
        }
        WM_LBUTTONUP => {
            with(|a| {
                let ((x, y), now) = (a.place(lp, false), a.now());
                a.page.release(x, y, now);
                a.moving = true;
            });
            let _ = unsafe { ReleaseCapture() };
        }
        WM_MOUSEMOVE => _ = with(|a| a.hover(lp, false)),
        m if LEFT.contains(&m) => _ = with(|a| (a.page.left(), a.moving = true)),
        WM_MOUSEWHEEL => {
            let by = -((wp.0 >> 16) as i16 as f32) / 120.0 * 100.0;
            with(|a| (a.page.wheel(by, a.now()), a.moving = true));
        }
        WM_SETCURSOR if (lp.0 & 0xffff) as u32 == HTCLIENT => {
            let mut p = POINT::default();
            let _ = unsafe { GetCursorPos(&mut p) };
            let text = with(|a| {
                let (x, y) = a.place(LPARAM((p.y as isize) << 16 | (p.x as isize & 0xffff)), true);
                a.page.over_text(x, y)
            });
            unsafe { SetCursor(LoadCursorW(None, if text == Some(true) { IDC_IBEAM } else { IDC_ARROW }).ok()) };
            return LRESULT(1);
        }
        WM_KEYDOWN if with(|a| a.key(wp.0 as u16, lp.0 >> 24 & 1 == 1)) == Some(true) => {}
        // With Alt they come like this, and otherwise they belong to the system.
        WM_SYSKEYDOWN if with(|a| a.page.records() && a.key(wp.0 as u16, lp.0 >> 24 & 1 == 1)) == Some(true) => {}
        WM_CHAR => _ = with(|a| a.letter(wp.0 as u16)),
        WM_IME_STARTCOMPOSITION => {
            if let Some((x, y, below)) = with(|a| {
                let ((x, y), k) = (a.page.caret_at(), a.k());
                ((x * k) as i32, (y * k) as i32, (24.0 * k) as i32)
            }) {
                compose(win, x, y, below);
            }
            return otherwise();
        }
        WM_ACTIVATE => {
            let on = wp.0 & 0xffff != 0;
            with(|a| {
                a.page.front(on);
                (a.front, a.moving) = (on, true);
            });
            if on {
                // Some of it may have changed meanwhile, for example in the settings of the system.
                tell(&json!({ "t": "focus" }));
            }
            return otherwise();
        }
        WM_SIZE if wp.0 != SIZE_MINIMIZED as usize => _ = with(App::fit),
        WM_GETMINMAXINFO => {
            // Safety: Windows gives a pointer to exactly that.
            let m = unsafe { &mut *(lp.0 as *mut MINMAXINFO) };
            let k = dpi(win) as f32 / 96.0;
            m.ptMinTrackSize = POINT { x: (LEAST.0 * k) as i32 + 2 * edge(win), y: (LEAST.1 * k) as i32 + edge(win) };
        }
        WM_DPICHANGED => {
            // Safety: Windows gives a pointer to exactly that.
            let r = unsafe { *(lp.0 as *const RECT) };
            let _ = unsafe { SetWindowPos(win, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE) };
            with(App::fit);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            let mut p = PAINTSTRUCT::default();
            let dc = unsafe { BeginPaint(win, &mut p) };
            with(|a| a.sheet.as_ref().map(|s| s.lay(dc)));
            let _ = unsafe { EndPaint(win, &p) };
        }
        WM_SETTINGCHANGE if read_aloud() => std::process::exit(READER),
        WM_CLOSE => _ = with(|a| a.then.push(Then::Button(2))),
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => return otherwise(),
    }
    LRESULT(0)
}

/// The window, still hidden, in the middle of the screen where the mouse is. True with glass behind it.
fn window(icon: Option<&str>) -> Result<(HWND, bool)> {
    unsafe {
        let me = GetModuleHandleW(None)?.into();
        RegisterClassW(&WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(heard), hInstance: me, lpszClassName: w!("GlyphsSettings"), ..Default::default() });
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromPoint(at, MONITOR_DEFAULTTOPRIMARY), &mut screen);
        let area = screen.rcWork;
        // On that screen first, so that it has its sharpness.
        let win = CreateWindowExW(WINDOW_EX_STYLE(0), w!("GlyphsSettings"), w!("Glyphs settings"), STYLE, area.left, area.top, 100, 100, None, None, Some(me), None)?;
        let k = dpi(win) as f32 / 96.0;
        let mut r = RECT { left: 0, top: 0, right: (SIZE.0 * k) as i32, bottom: (SIZE.1 * k) as i32 };
        AdjustWindowRectExForDpi(&mut r, STYLE, false, WINDOW_EX_STYLE(0), dpi(win))?;
        let (w, h) = ((r.right - r.left).min(area.right - area.left), r.bottom.min(area.bottom - area.top));
        let (x, y) = ((area.left + area.right - w) / 2, (area.top + area.bottom - h) / 2);
        SetWindowPos(win, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED)?;

        if let Some(path) = icon {
            let path: Vec<u16> = path.encode_utf16().chain([0]).collect();
            let (mut large, mut small) = (HICON::default(), HICON::default());
            ExtractIconExW(PCWSTR(path.as_ptr()), 0, Some(&mut large), Some(&mut small), 1);
            for (which, i) in [(ICON_BIG, large), (ICON_SMALL, small)] {
                SendMessageW(win, WM_SETICON, Some(WPARAM(which as usize)), Some(LPARAM(i.0 as isize)));
            }
        }
        // Frosted glass behind all of it, as other windows of Windows 11 have it.
        let kind = 3i32; // DWMSBT_TRANSIENTWINDOW
        let glass = DwmSetWindowAttribute(win, DWMWA_SYSTEMBACKDROP_TYPE, (&raw const kind).cast(), 4)
            .and_then(|()| DwmExtendFrameIntoClientArea(win, &MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 }))
            .inspect_err(|e| eprintln!("glass: {e}"));
        Ok((win, glass.is_ok()))
    }
}

/// `icon` is the program that has the icon in it.
pub fn run(icon: Option<&str>) -> Result<()> {
    if read_aloud() {
        std::process::exit(READER);
    }
    // It belongs to the same button of the taskbar as the app.
    let _ = unsafe { SetCurrentProcessExplicitAppUserModelID(w!("app.glyphs.desktop")) };
    let (win, glass) = window(icon)?;
    let (to, news) = mpsc::channel::<Ask>();
    let page = Settings::new(dpi(win) as f32 / 96.0);
    APP.set(Some(App { win, page, sheet: None, news, start: Instant::now(), moving: true, drawn: 0.0, glass, visible: false, front: false, held: None, high: 0, then: Vec::new() }));
    with(App::fit);

    let here = win.0 as isize;
    std::thread::spawn(move || {
        let win = || Some(HWND(here as *mut c_void));
        // It goes to the window and not to the thread, so that it also arrives while the window is being moved.
        asked(|a| to.send(a).is_ok() && unsafe { PostMessageW(win(), NEWS, WPARAM(0), LPARAM(0)) }.is_ok());
        // The app is gone, or has let go of it.
        let _ = unsafe { PostMessageW(win(), WM_QUIT, WPARAM(0), LPARAM(0)) };
    });
    tell(&json!({ "t": "ready" }));

    let mut msg = MSG::default();
    loop {
        while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
            if msg.message == WM_QUIT {
                return Ok(());
            }
            unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            follow(win);
        }
        let (moving, wait) = with(|a| {
            if !a.visible {
                return (false, u32::MAX);
            }
            let (since, blinks) = (a.now() - a.drawn, a.front && a.page.writes());
            // On a fast screen some of its pictures are left out.
            if a.moving && since > 0.007 || blinks && since > 0.26 {
                a.draw();
            }
            (a.moving, if a.moving { 1 } else if blinks { 270 } else { u32::MAX })
        })
        .unwrap_or((false, u32::MAX));
        if moving {
            let _ = unsafe { DwmFlush() };
        }
        unsafe { MsgWaitForMultipleObjectsEx(None, wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
    }
}
