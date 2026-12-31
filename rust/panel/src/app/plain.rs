//! Glyphs for whoever has the screen read to them. What the panel draws says nothing to a screen reader, so this window is
//! made of the usual fields and buttons of Windows, which every one of them knows.
use super::{
    pane::Other,
    said::{BUTTONS, Said},
    whole::App,
};
use crate::mind::ui::Rect;
use std::{
    cell::RefCell,
    sync::{
        Arc,
        atomic::{AtomicIsize, Ordering},
    },
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::{COLOR_WINDOW, DEFAULT_GUI_FONT, GetStockObject, HBRUSH},
        System::LibraryLoader::GetModuleHandleW,
        UI::{Accessibility::NotifyWinEvent, Input::KeyboardAndMouse::{EnableWindow, SetFocus}, WindowsAndMessaging::*},
    },
    core::{HSTRING, PCWSTR, Result, w},
};

const SHOW: u32 = WM_APP + 1;
const SAID: usize = 11;
const TEXT: usize = 12;
const STATUS: usize = 13;
const FIRST: usize = 20;

struct Here {
    s: Said,
    win: HWND,
}

thread_local! {
    static HERE: RefCell<Option<Here>> = const { RefCell::new(None) };
}
static WIN: AtomicIsize = AtomicIsize::new(0);

fn read(win: HWND) -> String {
    // SAFETY: the room is as long as it says.
    unsafe {
        let mut b = vec![0u16; GetWindowTextLengthW(win) as usize + 1];
        let n = GetWindowTextW(win, &mut b) as usize;
        String::from_utf16_lossy(&b[..n])
    }
}

fn child(win: HWND, id: usize) -> HWND {
    unsafe { GetDlgItem(Some(win), id as i32) }.unwrap_or_default()
}

impl Here {
    fn press(&mut self, n: usize) {
        let field = child(self.win, TEXT);
        if self.s.press(n, &read(field)) {
            let _ = unsafe { SetWindowTextW(field, w!("")) };
        }
    }

    /// Several times a second.
    fn follow(&mut self) {
        let c = self.s.changes();
        // SAFETY: our own fields, on their own thread.
        unsafe {
            if let Some(said) = c.said {
                let _ = SetWindowTextW(child(self.win, SAID), &HSTRING::from(said.replace('\n', "\r\n")));
                SendMessageW(child(self.win, SAID), WM_VSCROLL, Some(WPARAM(SB_BOTTOM.0 as usize)), None);
            }
            if let Some(now) = c.status {
                let _ = SetWindowTextW(child(self.win, STATUS), &HSTRING::from(now));
                NotifyWinEvent(EVENT_OBJECT_LIVEREGIONCHANGED, child(self.win, STATUS), OBJID_CLIENT.0, 0);
            }
            for (i, on) in c.may {
                let _ = EnableWindow(child(self.win, FIRST + i), on);
            }
        }
        self.place();
    }

    fn place(&self) {
        let mut r = RECT::default();
        // SAFETY: it only writes the place.
        let there = unsafe { GetWindowRect(self.win, &mut r).is_ok() && IsWindowVisible(self.win).as_bool() };
        let front = unsafe { GetForegroundWindow() } == self.win;
        let r = Rect { x: r.left as f64, y: r.top as f64, width: (r.right - r.left) as f64, height: (r.bottom - r.top) as f64 };
        self.s.app.pane.place(if there { vec![r] } else { Vec::new() }, there && front);
    }

    fn arrange(&self) {
        let mut r = RECT::default();
        // SAFETY: our own window.
        unsafe {
            let _ = GetClientRect(self.win, &mut r);
            let k = r.bottom.max(300) / 12;
            let move_to = |id, x, y, w, h| _ = MoveWindow(child(self.win, id), x, y, w, h, true);
            move_to(STATUS, 8, 8, r.right - 16, k - 8);
            move_to(SAID, 8, k, r.right - 16, r.bottom - 4 * k - 8);
            move_to(TEXT, 8, r.bottom - 3 * k, r.right - 16, k - 8);
            let w = (r.right - 8) / 5;
            for i in 0..BUTTONS.len() as i32 {
                move_to(FIRST + i as usize, 8 + (i % 5) * w, r.bottom - (2 - i / 5) * k, w - 8, k - 8);
            }
        }
    }
}

extern "system" fn heard(win: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let with = |f: &mut dyn FnMut(&mut Here)| {
        HERE.with(|h| {
            if let Ok(mut h) = h.try_borrow_mut()
                && let Some(h) = &mut *h
            {
                f(h);
            }
        });
    };
    match msg {
        WM_SIZE => with(&mut |h| h.arrange()),
        WM_TIMER => with(&mut Here::follow),
        WM_COMMAND if (FIRST..FIRST + BUTTONS.len()).contains(&(wp.0 & 0xffff)) => with(&mut |h| h.press((wp.0 & 0xffff) - FIRST)),
        // Enter, wherever the keyboard is.
        WM_COMMAND if wp.0 & 0xffff == IDOK.0 as usize => with(&mut |h| h.press(0)),
        WM_CLOSE => with(&mut |h| h.s.ask("panel:hide", Vec::new())),
        SHOW => unsafe {
            let _ = ShowWindow(win, [SW_HIDE, SW_SHOWNOACTIVATE, SW_SHOWNORMAL][wp.0.min(2)]);
            if wp.0 == 2 {
                let _ = SetForegroundWindow(win);
                let _ = SetFocus(Some(child(win, TEXT)));
            }
        },
        _ => return unsafe { DefWindowProcW(win, msg, wp, lp) },
    }
    LRESULT(0)
}

fn work(app: Arc<App>) -> Result<()> {
    // SAFETY: plain calls, and all texts outlive them.
    unsafe {
        let me = GetModuleHandleW(None)?.into();
        let class = w!("GlyphsPlain");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(heard), hInstance: me, lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW)?, hbrBackground: HBRUSH((COLOR_WINDOW.0 + 1) as isize as *mut _), ..Default::default() });
        let win = CreateWindowExW(WINDOW_EX_STYLE(0), class, w!("Glyphs"), WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, CW_USEDEFAULT, CW_USEDEFAULT, 760, 560, None, None, Some(me), None)?;
        let make = |kind: PCWSTR, text: &str, style: u32, id: usize| -> Result<HWND> {
            let edge = if kind == w!("EDIT") { WS_EX_CLIENTEDGE } else { WINDOW_EX_STYLE(0) };
            let c = CreateWindowExW(edge, kind, &HSTRING::from(text), WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style), 0, 0, 0, 0, Some(win), Some(HMENU(id as *mut _)), Some(me), None)?;
            SendMessageW(c, WM_SETFONT, Some(WPARAM(GetStockObject(DEFAULT_GUI_FONT).0 as usize)), None);
            Ok(c)
        };
        // What comes right before a field is its name for whoever listens.
        make(w!("STATIC"), "Conversation", 0, STATUS)?;
        make(w!("EDIT"), "", WS_TABSTOP.0 | WS_VSCROLL.0 | (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32, SAID)?;
        make(w!("STATIC"), "Tell Glyphs what to do", 0, 14)?;
        make(w!("EDIT"), "", WS_TABSTOP.0 | ES_AUTOHSCROLL as u32, TEXT)?;
        for (i, (text, _)) in BUTTONS.iter().enumerate() {
            make(w!("BUTTON"), text, WS_TABSTOP.0 | if i == 0 { BS_DEFPUSHBUTTON } else { BS_PUSHBUTTON } as u32, FIRST + i)?;
        }
        if !app.settings.get().privacy.visible_in_recordings {
            let _ = SetWindowDisplayAffinity(win, WDA_EXCLUDEFROMCAPTURE);
        }
        let pane = app.pane.clone();
        let here = Here { s: Said::new(app), win };
        here.arrange();
        HERE.set(Some(here));
        WIN.store(win.0 as isize, Ordering::SeqCst);
        SetTimer(Some(win), 1, 150, None);
        pane.give_way(Box::new(|o| {
            let how = match o {
                Other::Hide => 0,
                Other::Show(false) => 1,
                Other::Show(true) => 2,
            };
            // It has happened when this comes back.
            SendMessageTimeoutW(HWND(WIN.load(Ordering::SeqCst) as *mut _), SHOW, WPARAM(how), LPARAM(0), SMTO_ABORTIFHUNG, 600, None);
        }));
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            if !IsDialogMessageW(win, &msg).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
    Ok(())
}

/// Takes the place of the panel, from now on.
pub fn open(app: &Arc<App>) {
    if WIN.swap(1, Ordering::SeqCst) != 0 {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(e) = work(app) {
            eprintln!("plain: {e}");
        }
    });
}
