//! The settings on Windows: an ordinary window with the system's own glass behind it, and our picture on that.
use crate::{
    leaf::{self, Frame, Then},
    settings::{LEAST, SIZE},
    sheet::Sheet,
    tools::{READER, compose, copy, held, paste, read_aloud},
    wire::{Ask, answer, asked, tell},
};
use serde_json::json;
use std::{cell::RefCell, ffi::c_void, sync::mpsc};
use tiny_skia::Pixmap;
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

struct Here {
    win: HWND,
    sheet: Option<Sheet>,
    news: mpsc::Receiver<Ask>,
    /// Windows has its glass behind it.
    glass: bool,
}

impl Frame for Here {
    fn k(&self) -> f32 {
        dpi(self.win) as f32 / 96.0
    }
    fn large(&self) -> bool {
        unsafe { IsZoomed(self.win) }.as_bool()
    }
    fn look(&mut self, dark: bool) -> bool {
        let on = dark as i32;
        // It decides about the glass and the edge of the window.
        let _ = unsafe { DwmSetWindowAttribute(self.win, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const on).cast(), 4) };
        self.glass
    }
    fn lay(&mut self, picture: &Pixmap) -> std::result::Result<(), String> {
        let s = Sheet::take(self.sheet.take(), picture).map_err(|e| e.message())?;
        let dc = unsafe { GetDC(Some(self.win)) };
        let done = s.lay(dc);
        unsafe { ReleaseDC(Some(self.win), dc) };
        self.sheet = Some(s);
        done.map_err(|e| e.message())
    }
    fn corner(&self) -> (i32, i32) {
        let mut zero = POINT::default();
        let _ = unsafe { ClientToScreen(self.win, &mut zero) };
        (zero.x, zero.y)
    }
    fn copy(&mut self, text: &str) {
        copy(self.win, text);
    }
    fn held(&self, key: i32) -> bool {
        held(key)
    }
}

type App = leaf::App<Here>;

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

fn name_of(vk: u16, beyond: bool) -> String {
    leaf::name_of(vk, beyond).unwrap_or_else(|| char::from_u32(unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_CHAR) } & 0x7fff).filter(|c| c.is_ascii_graphic()).map_or(String::new(), Into::into))
}

fn place(a: &App, l: LPARAM, screen: bool) -> (f32, f32) {
    let mut p = point(l);
    if screen {
        let _ = unsafe { ScreenToClient(a.sys.win, &mut p) };
    }
    (p.x as f32 / a.sys.k(), p.y as f32 / a.sys.k())
}

fn fit(a: &mut App) {
    let mut r = RECT::default();
    if unsafe { GetClientRect(a.sys.win, &mut r) }.is_ok() {
        a.fit(r.right.max(0) as u32, r.bottom.max(0) as u32);
    }
}

/// The mouse is over it. Windows says once when it no longer is.
fn hover(a: &mut App, l: LPARAM, screen: bool) {
    let (x, y) = place(a, l, screen);
    a.page.moved(x, y);
    a.moving = true;
    let mut t = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: if screen { TME_LEAVE | TME_NONCLIENT } else { TME_LEAVE },
        hwndTrack: a.sys.win,
        dwHoverTime: 0,
    };
    let _ = unsafe { TrackMouseEvent(&mut t) };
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
                let text = paste(win);
                with(|a| a.paste(&text));
            }
            Then::Button(0) => _ = unsafe { ShowWindow(win, SW_MINIMIZE) },
            Then::Button(1) => _ = unsafe { ShowWindow(win, if IsZoomed(win).as_bool() { SW_RESTORE } else { SW_MAXIMIZE }) },
            Then::Button(_) => {
                with(App::close);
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
        let (x, y) = place(a, lp, true);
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
            while let Some(Some(a)) = with(|a| a.sys.news.try_recv().ok()) {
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
            with(|a| hover(a, lp, true));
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
            with(|a| a.press(place(a, lp, false), msg == WM_LBUTTONDBLCLK));
        }
        WM_LBUTTONUP => {
            with(|a| a.release(place(a, lp, false)));
            let _ = unsafe { ReleaseCapture() };
        }
        WM_MOUSEMOVE => _ = with(|a| hover(a, lp, false)),
        m if LEFT.contains(&m) => _ = with(|a| (a.page.left(), a.moving = true)),
        WM_MOUSEWHEEL => {
            let by = -((wp.0 >> 16) as i16 as f32) / 120.0 * 100.0;
            with(|a| (a.page.wheel(by, a.now()), a.moving = true));
        }
        WM_SETCURSOR if (lp.0 & 0xffff) as u32 == HTCLIENT => {
            let mut p = POINT::default();
            let _ = unsafe { GetCursorPos(&mut p) };
            let text = with(|a| {
                let (x, y) = place(a, LPARAM((p.y as isize) << 16 | (p.x as isize & 0xffff)), true);
                a.page.over_text(x, y)
            });
            unsafe { SetCursor(LoadCursorW(None, if text == Some(true) { IDC_IBEAM } else { IDC_ARROW }).ok()) };
            return LRESULT(1);
        }
        WM_KEYDOWN if with(|a| a.key(wp.0 as u16, &name_of(wp.0 as u16, lp.0 >> 24 & 1 == 1))) == Some(true) => {}
        // With Alt they come like this, and otherwise they belong to the system.
        WM_SYSKEYDOWN if with(|a| a.page.records() && a.key(wp.0 as u16, &name_of(wp.0 as u16, lp.0 >> 24 & 1 == 1))) == Some(true) => {}
        WM_CHAR => _ = with(|a| a.unit(wp.0 as u16)),
        WM_IME_STARTCOMPOSITION => {
            if let Some([x, y, below]) = with(App::caret) {
                compose(win, x, y, below);
            }
            return otherwise();
        }
        WM_ACTIVATE => {
            let on = wp.0 & 0xffff != 0;
            with(|a| a.focus(on));
            return otherwise();
        }
        WM_SIZE if wp.0 != SIZE_MINIMIZED as usize => _ = with(fit),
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
            with(fit);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            let mut p = PAINTSTRUCT::default();
            let dc = unsafe { BeginPaint(win, &mut p) };
            with(|a| a.sys.sheet.as_ref().map(|s| s.lay(dc)));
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
    APP.set(Some(App::new(Here { win, sheet: None, news, glass })));
    with(fit);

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
        let (moving, wait) = with(|a| a.tick()).unwrap_or_default();
        if moving {
            let _ = unsafe { DwmFlush() };
        }
        unsafe { MsgWaitForMultipleObjectsEx(None, wait.unwrap_or(u32::MAX), QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
    }
}
