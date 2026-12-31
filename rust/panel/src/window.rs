//! The panel on Windows: a window whose glass is blurred by the system, and right above it a second one with our picture.
use crate::{
    files,
    gift::give,
    glass::Glass,
    panel::{ROOM, Shown, WINDOW},
    sheet::Sheet,
    stage::{self, Done, EAR, News, Stage, Then},
    tools::{READER, compose, copy, held, paste, read_aloud},
};
pub use crate::stage::{Ear, say};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    ffi::c_void,
    io::BufRead,
    sync::atomic::{AtomicIsize, Ordering},
};
use tiny_skia::Pixmap;
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{
            Dwm::DwmFlush,
            Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint},
        },
        System::{
            LibraryLoader::GetModuleHandleW,
            Ole::{OleInitialize, RegisterDragDrop},
        },
        UI::{
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::{GetAsyncKeyState, ReleaseCapture, SetCapture, SetFocus},
            WindowsAndMessaging::*,
        },
    },
    core::{PCWSTR, Result, w},
};

const NEWS: u32 = WM_APP + 1;

static WIN: AtomicIsize = AtomicIsize::new(0);

/// The panel within this program. It comes back once the panel is there, or could not be made.
pub fn open(ear: Ear) -> std::result::Result<(), String> {
    let _ = EAR.set(ear);
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("panel".into())
        .spawn(move || {
            let there = tx.clone();
            if let Err(e) = work(move || _ = there.send(Ok(()))) {
                let _ = tx.send(Err(e.message()));
            }
        })
        .map_err(|e| e.to_string())?;
    rx.recv().unwrap_or_else(|_| Err("The panel did not start.".into()))
}

/// Tells the panel something, in the same words as a line of JSON would.
pub fn news(what: &Value) {
    match News::deserialize(what) {
        Ok(n) => post(n),
        Err(e) => eprintln!("news: {e}"),
    }
}

fn post(n: News) {
    let n = Box::into_raw(Box::new(n));
    let to = HWND(WIN.load(Ordering::SeqCst) as *mut c_void);
    // Safety: whoever gets the message takes the box, and if nobody does it is taken back here.
    unsafe {
        if to.is_invalid() || PostMessageW(Some(to), NEWS, WPARAM(0), LPARAM(n as isize)).is_err() {
            drop(Box::from_raw(n));
        }
    }
}

/// Nobody can read aloud what is only drawn, so something else has to take over.
fn unread() {
    if EAR.get().is_none() {
        std::process::exit(READER);
    }
    say("reader", json!([]));
}

struct Here {
    win: HWND,
    /// Lies on top and only shows. Whatever happens on it reaches the one below.
    picture: HWND,
    glass: Option<Glass>,
    sheet: Option<Sheet>,
}

fn said(e: windows::core::Error) -> String {
    e.message()
}

impl Stage for Here {
    fn frame(&self) -> [i32; 4] {
        let mut r = RECT::default();
        let _ = unsafe { GetWindowRect(self.win, &mut r) };
        [r.left, r.top, r.right, r.bottom]
    }
    /// Both windows in one go, so that neither lags behind.
    fn go(&mut self, x: i32, y: i32) -> Done {
        let how = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        unsafe {
            let both = BeginDeferWindowPos(2).and_then(|d| DeferWindowPos(d, self.win, None, x, y, 0, 0, how)).map_err(said)?;
            DeferWindowPos(both, self.picture, None, x, y, 0, 0, how).and_then(|d| EndDeferWindowPos(d)).map_err(said)
        }
    }
    fn fit(&mut self, x: i32, y: i32, w: i32, h: i32) -> Done {
        for win in [self.win, self.picture] {
            unsafe { SetWindowPos(win, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE) }.map_err(said)?;
        }
        Ok(())
    }
    fn free(&self, x: i32, y: i32) -> Option<[i32; 4]> {
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let known = unsafe { GetMonitorInfoW(MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST), &mut m) }.as_bool();
        known.then_some([m.rcWork.left, m.rcWork.top, m.rcWork.right, m.rcWork.bottom])
    }
    fn mouse(&self) -> Option<(i32, i32)> {
        let mut p = POINT::default();
        unsafe { GetCursorPos(&mut p) }.is_ok().then_some((p.x, p.y))
    }
    fn pressed(&self) -> bool {
        unsafe { GetAsyncKeyState(1) < 0 }
    }
    fn held(&self, key: i32) -> bool {
        held(key)
    }
    fn raise(&mut self) {
        let _ = unsafe { SetWindowPos(self.win, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    }
    fn show(&mut self, on: bool) {
        unsafe {
            if on {
                _ = (ShowWindow(self.win, SW_SHOWNOACTIVATE), ShowWindow(self.picture, SW_SHOWNOACTIVATE));
            } else {
                _ = (ShowWindow(self.picture, SW_HIDE), ShowWindow(self.win, SW_HIDE));
            }
        }
    }
    fn paint(&mut self, picture: &Pixmap, solid: f32) -> Done {
        let sheet = Sheet::take(self.sheet.take(), picture).map_err(said)?;
        sheet.show(self.picture, None, solid).map_err(said)?;
        self.sheet = Some(sheet);
        Ok(())
    }
    fn glass(&self) -> bool {
        self.glass.is_some()
    }
    fn shape(&mut self, s: &Shown, k: f32, strength: f32) -> Done {
        self.glass.as_ref().map_or(Ok(()), |g| g.shape(s.rect, s.radius, k, strength).map_err(said))
    }
    fn through(&mut self, on: bool) {
        unsafe {
            let style = GetWindowLongPtrW(self.win, GWL_EXSTYLE);
            let bit = WS_EX_TRANSPARENT.0 as isize;
            SetWindowLongPtrW(self.win, GWL_EXSTYLE, if on { style | bit } else { style & !bit });
        }
    }
    fn hold(&mut self, on: bool) {
        unsafe {
            if on {
                SetCapture(self.win);
            } else {
                let _ = ReleaseCapture();
            }
        }
    }
    fn beam(&mut self, on: bool) {
        unsafe { SetCursor(LoadCursorW(None, if on { IDC_IBEAM } else { IDC_ARROW }).ok()) };
    }
    fn copy(&mut self, text: &str) {
        copy(self.win, text);
    }
    fn protect(&mut self, on: bool) -> bool {
        let how = if on { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
        [self.win, self.picture].into_iter().all(|w| unsafe { SetWindowDisplayAffinity(w, how) }.inspect_err(|e| eprintln!("protect: {e}")).is_ok())
    }
    fn settle(&mut self) {
        let _ = unsafe { DwmFlush() };
    }
    fn close(&mut self) -> bool {
        unsafe { PostMessageW(Some(self.win), WM_CLOSE, WPARAM(0), LPARAM(0)) }.is_ok()
    }
}

type App = stage::App<Here>;

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Some calls make Windows send another message right away, so nothing may be borrowed during those.
fn with<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}

/// Something is being dragged over it, or no longer.
pub fn offered(on: bool) {
    with(|a| a.offered(on));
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
                    give(files::pasted());
                } else {
                    with(|a| a.paste(&text));
                }
            }
        }
    }
}

/// Where the mouse is in the window, at 100%.
fn place(l: LPARAM, k: f32) -> (f32, f32) {
    ((l.0 & 0xffff) as i16 as f32 / k, ((l.0 >> 16) & 0xffff) as i16 as f32 / k)
}

extern "system" fn heard(win: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        NEWS => {
            // Safety: only the reading thread sends this, and each box once.
            let n = unsafe { Box::from_raw(lp.0 as *mut News) };
            if n.shown == Some(true) && read_aloud() {
                unread();
            }
            with(|a| a.news(*n));
        }
        WM_LBUTTONDOWN => _ = with(|a| a.mouse_down(place(lp, a.k()), false)),
        WM_LBUTTONDBLCLK => _ = with(|a| a.mouse_down(place(lp, a.k()), true)),
        WM_MOUSEMOVE => _ = with(|a| a.mouse_move(place(lp, a.k()))),
        WM_LBUTTONUP => {
            if let Some(Some(h)) = with(|a| a.mouse_up(place(lp, a.k()))) {
                with(|a| a.act(h));
            }
        }
        WM_MOUSEWHEEL => {
            let by = (wp.0 >> 16) as i16 as f32 / 120.0 * 56.0;
            with(|a| (a.panel.wheel(by), a.moving = true));
        }
        // Another window took the mouse away in the middle of something.
        WM_CAPTURECHANGED => _ = with(App::lose),
        WM_SETFOCUS | WM_KILLFOCUS => {
            with(|a| a.focus(msg == WM_SETFOCUS));
        }
        WM_IME_STARTCOMPOSITION => {
            if let Some([x, y, below]) = with(App::caret) {
                compose(win, x, y, below);
            }
            return unsafe { DefWindowProcW(win, msg, wp, lp) };
        }
        WM_KEYDOWN if with(|a| a.key(wp.0 as u16)) == Some(true) => {}
        WM_CHAR => _ = with(|a| a.unit(wp.0 as u16)),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        // Windows would swap the blur for a flat colour when another window is in use, and that is what this panel is for.
        WM_NCACTIVATE => return unsafe { DefWindowProcW(win, msg, WPARAM(1), LPARAM(-1)) },
        // Both windows take their new size together, before the next picture.
        WM_DPICHANGED => {}
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
            if msg == WM_SETTINGCHANGE && read_aloud() {
                unread();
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

/// The panel as a program of its own.
pub fn run() -> Result<()> {
    if read_aloud() {
        unread();
    }
    work(|| {
        std::thread::spawn(|| {
            for line in std::io::stdin().lock().lines().map_while(std::result::Result::ok) {
                match serde_json::from_str(&line) {
                    Ok(n) => post(n),
                    Err(e) => eprintln!("news: {e}"),
                }
            }
            // The app is gone, so the panel goes too.
            let _ = unsafe { PostMessageW(Some(HWND(WIN.load(Ordering::SeqCst) as *mut c_void)), WM_QUIT, WPARAM(0), LPARAM(0)) };
        });
    })
}

fn work(there: impl FnOnce()) -> Result<()> {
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
        APP.set(Some(App::new(Here { win, picture, glass, sheet: None }, k)));
        if let Err(e) = RegisterDragDrop(win, &files::Target::offer()) {
            eprintln!("drop: {e}");
        }
        WIN.store(win.0 as isize, Ordering::SeqCst);
        say("ready", json!([with(|a| a.sys.glass())]));
        there();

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
            let k = GetDpiForWindow(win) as f32 / 96.0;
            let (visible, due) = with(|a| (a.visible, a.tick(k))).unwrap_or_default();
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
