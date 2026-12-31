//! The installer's window: glass as large as the card, and on top of it a picture of what is to be seen. The picture is a
//! window of its own, since the glass covers whatever is drawn on it.
use super::{
    flow::{Flow, Todo, Work},
    line::{Line, News},
    parcel::{Parcel, Trouble},
    sys,
    view::{H, Hit, On, ROOM, W},
};
use crate::{
    field::Step,
    glass::Glass,
    sheet::Sheet,
    tools::{copy, held, paste},
};
use std::{cell::RefCell, ffi::c_void, process::Command, sync::mpsc, time::Instant};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{
            Dwm::DwmFlush,
            Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint},
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent},
            Shell::ExtractIconExW,
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, PCWSTR, Result, w},
};

const NEWS: u32 = WM_APP + 1;
/// WM_MOUSELEAVE
const LEFT: u32 = 0x02a3;

enum Came {
    Worked(std::result::Result<Option<usize>, Trouble>),
    Line(News),
    Chose(String),
}

/// Goes to the window from any thread.
#[derive(Clone)]
struct Post(mpsc::Sender<Came>, isize);
impl Post {
    fn put(&self, c: Came) {
        let _ = self.0.send(c);
        // SAFETY: a number. If the window has gone, nothing happens.
        let _ = unsafe { PostMessageW(Some(HWND(self.1 as *mut c_void)), NEWS, WPARAM(0), LPARAM(0)) };
    }
}

pub struct How {
    /// What is started in place of the installed app, with what it is started with. Only tests have that.
    pub start: Option<(String, Vec<String>)>,
    /// Shown for so many seconds and without taking the keyboard. For tests, too.
    pub seconds: Option<f64>,
    pub at: Option<(i32, i32)>,
}

struct App {
    win: HWND,
    picture: HWND,
    flow: Flow,
    parcel: Option<&'static Parcel>,
    how: How,
    glass: Option<Glass>,
    sheet: Option<Sheet>,
    line: Option<Line>,
    post: Post,
    news: mpsc::Receiver<Came>,
    start: Instant,
    drawn: f64,
    moving: bool,
    small: bool,
    /// What to do once it is out of sight.
    ending: Option<Todo>,
    drag: Option<(POINT, RECT)>,
    high: u16,
    named: &'static str,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}
/// Some calls make Windows send another message right away, so nothing may be borrowed during those.
fn with<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}

fn dpi(win: HWND) -> f32 {
    // SAFETY: a plain question.
    unsafe { GetDpiForWindow(win) }.max(96) as f32 / 96.0
}

impl App {
    fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }
    fn k(&self) -> f32 {
        self.flow.view.letters.k
    }

    fn draw(&mut self) -> Result<()> {
        self.drawn = self.now();
        self.moving = self.flow.frame(self.drawn);
        let sheet = Sheet::take(self.sheet.take(), self.flow.view.picture())?;
        sheet.show(self.picture, None, 1.0)?;
        self.sheet = Some(sheet);
        if let Some(g) = &self.glass {
            let (r, round, solid) = self.flow.view.card();
            g.shape(r, round, self.k(), solid)?;
        }
        Ok(())
    }

    fn place(&self, l: LPARAM) -> (f32, f32) {
        let (x, y) = ((l.0 & 0xffff) as i16, ((l.0 >> 16) & 0xffff) as i16);
        (x as f32 / self.k(), y as f32 / self.k())
    }
    fn frame(&self) -> RECT {
        let mut r = RECT::default();
        // SAFETY: it only writes that.
        let _ = unsafe { GetWindowRect(self.win, &mut r) };
        r
    }
    /// Both windows at once.
    fn go(&self, x: i32, y: i32) -> Result<()> {
        let how = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        let edge = (ROOM * self.k()).round() as i32;
        // SAFETY: both windows are ours.
        unsafe {
            let both = DeferWindowPos(BeginDeferWindowPos(2)?, self.win, None, x, y, 0, 0, how)?;
            EndDeferWindowPos(DeferWindowPos(both, self.picture, None, x - edge, y - edge, 0, 0, how)?)
        }
    }
    fn scale(&mut self, k: f32) -> Result<()> {
        let old = self.frame();
        self.flow.view.scale(k);
        let (w, h) = ((W * k).round() as i32, (H * k).round() as i32);
        let (x, y) = ((old.left + old.right - w) / 2, (old.top + old.bottom - h) / 2);
        // SAFETY: the window is ours.
        unsafe { SetWindowPos(self.win, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE)? };
        if let Some((from, r)) = &mut self.drag {
            // SAFETY: it only writes that.
            let _ = unsafe { GetCursorPos(from) };
            *r = RECT { left: x, top: y, right: x + w, bottom: y + h };
        }
        self.moving = true;
        self.go(x, y)
    }

    fn take(&mut self, c: Came) {
        self.moving = true;
        match c {
            Came::Worked(r) => self.flow.worked(r),
            Came::Line(News::Heard(l)) => self.flow.heard(&l),
            Came::Line(News::Lost) => {
                if self.line.take().is_some() {
                    self.flow.lost();
                }
            }
            Came::Chose(f) => self.flow.chose(&f),
        }
    }

    fn work(&self, w: Work) {
        let (mut job, parcel, post, same) = (self.flow.job.clone(), self.parcel, self.post.clone(), self.flow.is_same());
        std::thread::spawn(move || {
            sys::com();
            let done = match (w, parcel) {
                (Work::Remove, p) => job.remove(p),
                (Work::Install, Some(p)) => job.install(p),
                (Work::Repair, Some(p)) => job.repair(p, same),
                (_, None) => Err("There is nothing in this file to install. Download it again.".into()),
            };
            post.put(Came::Worked(done.map(|()| job.broken)));
        });
    }

    /// The installed app, or what a test has in its place.
    fn program(&self) -> Option<Command> {
        let mut c = match &self.how.start {
            Some((exe, args)) => {
                let mut c = Command::new(exe);
                c.args(args);
                c
            }
            None if self.flow.job.apart => return None,
            None => Command::new(self.flow.job.folder.join(super::job::EXE)),
        };
        if self.how.start.is_none() {
            c.current_dir(&self.flow.job.folder);
        }
        Some(c)
    }

    fn key(&mut self, vk: u16, beyond: bool) -> bool {
        let (ctrl, shift) = (held(0x11), held(0x10));
        self.moving = true;
        let f = &mut self.flow;
        let writes = f.view.focus == Some(Hit::Where) && f.view.page().on == On::Choose;
        match vk {
            0x1b => f.escape(),
            0x09 => f.view.tab(shift),
            _ if f.view.page().name == "key" && ![0x0d, 0x20, 0x25, 0x26, 0x27, 0x28, 0x10, 0x5b, 0x5c].contains(&vk) && (vk != 0x12 || beyond) => match vk {
                0x11 if beyond => f.pressed("ControlRight"),
                0x2d => f.pressed("Insert"),
                0x13 => f.pressed("Pause"),
                0x91 => f.pressed("ScrollLock"),
                0x70..=0x87 => f.pressed(&format!("F{}", vk - 0x6f)),
                _ => f.pressed("other"),
            },
            0x0d | 0x20 if !writes || vk == 0x0d => {
                let h = if writes { Some(Hit::Yes) } else { f.view.focused().or(f.view.main()) };
                if let Some(h) = h {
                    f.hit(h);
                }
            }
            _ if writes => {
                let by = if ctrl { Step::Word } else { Step::Letter };
                let field = &mut f.view.place;
                match vk {
                    0x25 | 0x27 => field.go(vk == 0x25, by, shift),
                    0x24 | 0x23 => field.go(vk == 0x24, Step::All, shift),
                    0x08 | 0x2e => field.delete(vk == 0x08, by),
                    0x41 if ctrl => field.all(),
                    0x59 if ctrl => field.undo(true),
                    0x5a if ctrl => field.undo(shift),
                    0x43 | 0x58 if ctrl => {
                        copy(self.win, field.selected());
                        if vk == 0x58 && !field.selected().is_empty() {
                            field.insert("");
                        }
                    }
                    0x56 if ctrl => {
                        let text = paste(self.win).replace(['\r', '\n'], " ");
                        field.insert(text.trim());
                    }
                    _ => return false,
                }
                f.typed();
            }
            _ if f.view.page().on == On::Read => match vk {
                0x28 => f.view.wheel(60.0),
                0x26 => f.view.wheel(-60.0),
                0x22 => f.view.wheel(260.0),
                0x21 => f.view.wheel(-260.0),
                0x23 => f.view.wheel(1e5),
                0x24 => f.view.wheel(-1e5),
                _ => return false,
            },
            0x25 | 0x26 => f.view.tab(true),
            0x27 | 0x28 => f.view.tab(false),
            _ => return false,
        }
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
        if self.flow.view.focus != Some(Hit::Where) || self.flow.view.page().on != On::Choose {
            return;
        }
        for c in char::decode_utf16(units.iter().copied()).flatten().filter(|c| !c.is_control()) {
            self.flow.view.place.insert(c.encode_utf8(&mut [0; 4]));
        }
        self.flow.typed();
        self.moving = true;
    }
}

/// Does what the pages have asked for. Nothing is borrowed while Windows is asked.
fn act(win: HWND) {
    while let Some(Some(t)) = with(|a| if a.flow.todo.is_empty() { None } else { Some(a.flow.todo.remove(0)) }) {
        match t {
            Todo::Work(w) => _ = with(|a| a.work(w)),
            Todo::Call => _ = with(|a| match a.program() {
                Some(mut c) => {
                    c.arg(crate::app::HIDDEN);
                    let post = a.post.clone();
                    a.line = Some(Line::open(c, move |n| post.put(Came::Line(n))));
                }
                None => a.flow.no_line(),
            }),
            Todo::Say(what) => {
                // Glyphs is about to take the keyboard, and it may.
                if what == "open" {
                    crate::app::shell::let_forward(u32::MAX);
                }
                with(|a| a.line.as_ref().map(|l| l.say(&what)));
            }
            Todo::Start => {
                crate::app::shell::let_forward(u32::MAX);
                with(|a| a.program().map(|mut c| c.spawn()));
            }
            Todo::Browse => {
                if let Some(post) = with(|a| a.post.clone()) {
                    std::thread::spawn(move || {
                        if let Some(f) = sys::choose(post.1) {
                            post.put(Came::Chose(f));
                        }
                    });
                }
            }
            Todo::Web => _ = crate::app::pc::open("https://getglyphs.vercel.app/privacy"),
            // It comes back to the front without taking the keyboard from anybody.
            Todo::Raise => {
                if with(|a| a.how.seconds.is_some()) == Some(false) {
                    // SAFETY: the window is ours.
                    unsafe {
                        if IsIconic(win).as_bool() {
                            let _ = ShowWindow(win, SW_SHOWNOACTIVATE);
                        }
                        for order in [HWND_TOPMOST, HWND_NOTOPMOST] {
                            let _ = SetWindowPos(win, Some(order), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                        }
                    }
                }
            }
            Todo::Shrink | Todo::End => {
                with(|a| {
                    if a.ending.is_none() {
                        a.flow.view.appear(false, if t == Todo::End { 0.97 } else { 0.88 });
                        (a.ending, a.moving) = (Some(t), true);
                    }
                });
            }
        }
    }
    // Once it is out of sight
    if with(|a| a.ending.is_some() && a.flow.view.gone()) == Some(true) {
        match with(|a| a.ending.take()).flatten() {
            Some(Todo::Shrink) => _ = unsafe { ShowWindow(win, SW_MINIMIZE) },
            // SAFETY: the window is ours.
            _ => _ = unsafe { DestroyWindow(win) },
        }
    }
}

extern "system" fn heard(win: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let otherwise = || unsafe { DefWindowProcW(win, msg, wp, lp) };
    match msg {
        NEWS => {
            while let Some(Some(c)) = with(|a| a.news.try_recv().ok()) {
                with(|a| a.take(c));
            }
        }
        // It looks the same whether it is in front or not, and has no frame that Windows would draw.
        WM_NCACTIVATE => return unsafe { DefWindowProcW(win, msg, WPARAM(1), LPARAM(-1)) },
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            unsafe { SetCapture(win) };
            with(|a| {
                let (x, y) = a.place(lp);
                if !a.flow.view.press(x, y) {
                    let mut from = POINT::default();
                    let _ = unsafe { GetCursorPos(&mut from) };
                    a.drag = Some((from, a.frame()));
                } else if msg == WM_LBUTTONDBLCLK && a.flow.view.at(x, y) == Some(Hit::Where) {
                    let at = a.flow.view.place.at;
                    a.flow.view.place.word(at);
                }
                a.moving = true;
            });
        }
        WM_MOUSEMOVE => {
            let to = with(|a| {
                if let Some((from, r)) = a.drag {
                    let mut now = POINT::default();
                    let _ = unsafe { GetCursorPos(&mut now) };
                    return Some((r.left + now.x - from.x, r.top + now.y - from.y));
                }
                let (x, y) = a.place(lp);
                a.flow.view.moved(x, y);
                a.moving = true;
                let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: win, dwHoverTime: 0 };
                let _ = unsafe { TrackMouseEvent(&mut t) };
                None
            });
            if let Some(Some((x, y))) = to {
                with(|a| a.go(x, y));
            }
        }
        WM_LBUTTONUP => {
            let _ = unsafe { ReleaseCapture() };
            with(|a| {
                let (x, y) = a.place(lp);
                a.moving = true;
                if a.drag.take().is_none()
                    && let Some(h) = a.flow.view.release(x, y)
                {
                    a.flow.hit(h);
                }
            });
        }
        WM_CAPTURECHANGED => _ = with(|a| a.drag = None),
        LEFT => _ = with(|a| (a.flow.view.left(), a.moving = true)),
        WM_MOUSEWHEEL => {
            let by = -((wp.0 >> 16) as i16 as f32) * 0.8;
            with(|a| (a.flow.view.wheel(by), a.moving = true));
        }
        WM_SETCURSOR if (lp.0 & 0xffff) as u32 == HTCLIENT => {
            let mut p = POINT::default();
            let _ = unsafe { GetCursorPos(&mut p) };
            let text = with(|a| {
                let r = a.frame();
                a.flow.view.at((p.x - r.left) as f32 / a.k(), (p.y - r.top) as f32 / a.k()) == Some(Hit::Where)
            });
            unsafe { SetCursor(LoadCursorW(None, if text == Some(true) { IDC_IBEAM } else { IDC_ARROW }).ok()) };
            return LRESULT(1);
        }
        // Held keys only count where one writes. F10 and Alt come as those of the system.
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let (vk, beyond, again, alt) = (wp.0 as u16, lp.0 >> 24 & 1 == 1, lp.0 >> 30 & 1 == 1, held(0x12) && wp.0 != 0x12);
            let ours = !alt && with(|a| (again && a.flow.view.focus != Some(Hit::Where)) || a.key(vk, beyond)) == Some(true);
            if !ours {
                return otherwise();
            }
        }
        WM_CHAR => _ = with(|a| a.letter(wp.0 as u16)),
        WM_SIZE => {
            // Also when it was the taskbar that made it small.
            with(|a| {
                let small = wp.0 == SIZE_MINIMIZED as usize;
                if small != a.small {
                    a.small = small;
                    if !small && a.ending.is_none() {
                        a.flow.view.appear(true, 0.88);
                    }
                    a.moving = !small;
                }
            });
        }
        WM_DPICHANGED => {
            let k = (wp.0 & 0xffff) as f32 / 96.0;
            if let Some(Err(e)) = with(|a| a.scale(k)) {
                eprintln!("scale: {e}");
            }
        }
        WM_CLOSE => _ = with(|a| a.flow.close()),
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => return otherwise(),
    }
    LRESULT(0)
}

/// Both windows, still hidden, in the middle of the screen where the mouse is.
fn windows(title: &str, how: &How) -> Result<(HWND, HWND)> {
    // SAFETY: plain calls with texts that outlive them.
    unsafe {
        let me = GetModuleHandleW(None)?.into();
        RegisterClassW(&WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(heard), hInstance: me, lpszClassName: w!("GlyphsSetup"), ..Default::default() });
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(still), hInstance: me, lpszClassName: w!("GlyphsSetupPicture"), ..Default::default() });
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromPoint(at, MONITOR_DEFAULTTOPRIMARY), &mut screen);
        let area = screen.rcWork;
        let quiet = if how.seconds.is_some() { WS_EX_NOACTIVATE } else { WINDOW_EX_STYLE(0) };
        // On that screen first, so that it has its sharpness.
        let style = WS_POPUP | WS_MINIMIZEBOX | WS_SYSMENU;
        let win = CreateWindowExW(WS_EX_APPWINDOW | WS_EX_NOREDIRECTIONBITMAP | quiet, w!("GlyphsSetup"), &HSTRING::from(title), style, area.left, area.top, 10, 10, None, None, Some(me), None)?;
        let k = dpi(win);
        let (w, h, edge) = ((W * k).round() as i32, (H * k).round() as i32, (ROOM * k).round() as i32);
        let (x, y) = how.at.unwrap_or(((area.left + area.right - w) / 2, (area.top + area.bottom - h) / 2));
        SetWindowPos(win, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE)?;
        // Clicks on it reach the window below, and beside the card whatever is behind.
        let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        let picture = CreateWindowExW(ex, w!("GlyphsSetupPicture"), PCWSTR::null(), WS_POPUP, x - edge, y - edge, w + 2 * edge, h + 2 * edge, Some(win), None, Some(me), None)?;
        if let Ok(exe) = std::env::current_exe() {
            let (mut large, mut small) = (HICON::default(), HICON::default());
            ExtractIconExW(&HSTRING::from(exe.as_os_str()), 0, Some(&mut large), Some(&mut small), 1);
            for (which, i) in [(ICON_BIG, large), (ICON_SMALL, small)] {
                SendMessageW(win, WM_SETICON, Some(WPARAM(which as usize)), Some(LPARAM(i.0 as isize)));
            }
        }
        Ok((win, picture))
    }
}
extern "system" fn still(win: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(win, msg, wp, lp) }
}

/// Another installer is open. It comes to the front.
pub fn other() {
    // SAFETY: plain calls.
    unsafe {
        if let Ok(w) = FindWindowW(w!("GlyphsSetup"), PCWSTR::null()) {
            let _ = ShowWindow(w, SW_RESTORE);
            let _ = SetForegroundWindow(w);
        }
    }
}

/// Shows the window until the user closes it. `make` gets how sharp the screen is, and whether there is glass.
pub fn run(title: &str, how: How, parcel: Option<&'static Parcel>, make: impl FnOnce(f32, bool) -> Flow) -> Result<()> {
    let (win, picture) = windows(title, &how)?;
    let glass = if crate::app::pc::solid() { None } else { Glass::new(win).inspect_err(|e| eprintln!("glass: {e}")).ok() };
    let mut flow = make(dpi(win), glass.is_some());
    flow.view.appear(true, 0.94);
    let (to, news) = mpsc::channel();
    let (quiet, end, tests) = (how.seconds.is_some(), how.seconds.unwrap_or(f64::MAX), flow.job.apart);
    APP.set(Some(App {
        win,
        picture,
        flow,
        parcel,
        how,
        glass,
        sheet: None,
        line: None,
        post: Post(to, win.0 as isize),
        news,
        start: Instant::now(),
        drawn: -1.0,
        moving: true,
        small: false,
        ending: None,
        drag: None,
        high: 0,
        named: "",
    }));
    if let Some(Err(e)) = with(App::draw) {
        eprintln!("draw: {e}");
    }
    // SAFETY: both windows are ours.
    unsafe {
        _ = (ShowWindow(win, if quiet { SW_SHOWNOACTIVATE } else { SW_SHOW }), ShowWindow(picture, SW_SHOWNOACTIVATE));
        if !quiet {
            let _ = SetForegroundWindow(win);
        }
    }

    let mut msg = MSG::default();
    loop {
        // SAFETY: the usual loop.
        while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
            if msg.message == WM_QUIT {
                // It ends the line, too.
                APP.set(None);
                return Ok(());
            }
            unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            act(win);
        }
        let (moving, wait) = with(|a| {
            if a.now() > end && a.ending.is_none() {
                a.flow.todo.push(Todo::End);
                a.moving = true;
            }
            let (since, blinks) = (a.now() - a.drawn, a.flow.view.focus == Some(Hit::Where));
            if !a.small && (a.moving && since > 0.007 || blinks && since > 0.26) && let Err(e) = a.draw() {
                eprintln!("draw: {e}");
            }
            let wait = if a.small { 200 } else if a.moving { 1 } else if blinks { 270 } else if end < f64::MAX { 100 } else { u32::MAX };
            (a.moving && !a.small, wait)
        })
        .unwrap_or((false, 50));
        act(win);
        // A test finds out from it which page is there.
        if tests && let Some(Some(name)) = with(|a| {
            let name = a.flow.view.page().name;
            (std::mem::replace(&mut a.named, name) != name).then_some(name)
        }) {
            // SAFETY: the window is ours.
            let _ = unsafe { SetWindowTextW(win, &HSTRING::from(format!("Glyphs: {name}"))) };
        }
        if moving {
            // SAFETY: plain calls.
            let _ = unsafe { DwmFlush() };
        }
        unsafe { MsgWaitForMultipleObjectsEx(None, wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
    }
}
