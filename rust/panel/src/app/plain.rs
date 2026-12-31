//! Glyphs for whoever has the screen read to them. What the panel draws says nothing to a screen reader, so this window is
//! made of the usual fields and buttons of Windows, which every one of them knows.
use super::{
    live::{Role, State},
    pane::Other,
    whole::{App, Side},
};
use crate::mind::ui::Rect;
use serde_json::{Value, json};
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
/// What stands on each button, and what it does.
const BUTTONS: [(&str, &str); 9] = [
    ("&Send", "send"),
    ("S&top", "agent:stop"),
    ("Allo&w", "yes"),
    ("&Don’t allow", "no"),
    ("Hand &back", "agent:resume"),
    ("&New conversation", "agent:new"),
    ("&Talk", "voice:toggle"),
    ("&Connect Claude", "claude:connect"),
    ("S&ettings", "settings"),
];
const FIRST: usize = 20;

struct Here {
    app: Arc<App>,
    win: HWND,
    told: String,
    status: String,
    may: Vec<bool>,
}

thread_local! {
    static HERE: RefCell<Option<Here>> = const { RefCell::new(None) };
}
static WIN: AtomicIsize = AtomicIsize::new(0);

/// What has been said, one line for each.
fn all_said(s: &State) -> String {
    let mut out: String = s.messages.iter().map(|m| format!("{}: {}\r\n", match m.role { Role::User => "You", _ => "Glyphs" }, m.text.replace('\n', "\r\n"))).collect();
    if let Some(q) = &s.question {
        out += &format!("Glyphs asks: {} {}\r\n", q.text, q.options.join(", "));
    }
    out
}

fn status(s: &State) -> String {
    match (&s.approval, s.claude.status) {
        (Some(a), _) => format!("May Glyphs do this? {}. {} {}", a.action, a.detail.as_deref().unwrap_or(""), a.reason),
        (_, "ready") if s.status.is_empty() => "Ready".into(),
        (_, "ready") => s.status.clone(),
        _ => "Connect Claude to start.".into(),
    }
}

/// Which buttons can be used now.
fn usable(s: &State) -> Vec<bool> {
    use super::live::Phase::*;
    let busy = s.phase != Idle;
    BUTTONS.iter().map(|b| match b.1 {
        "agent:stop" => busy,
        "yes" | "no" => s.approval.is_some(),
        "agent:resume" => matches!(s.phase, User | Paused),
        "claude:connect" => s.claude.status != "ready",
        _ => true,
    }).collect()
}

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
    fn ask(&self, what: &str, with: Vec<Value>) {
        let (app, what) = (self.app.clone(), what.to_owned());
        std::thread::spawn(move || {
            if let Err(e) = app.ask(Side::Panel, &what, &with) {
                eprintln!("plain: {e}");
            }
        });
    }

    fn press(&mut self, n: usize) {
        let what = BUTTONS[n].1;
        match what {
            "send" => {
                let field = child(self.win, TEXT);
                let text = read(field);
                if text.trim().is_empty() {
                    return;
                }
                let question = self.app.live.see(|s| s.question.as_ref().map(|q| q.id.clone()));
                match question {
                    Some(id) => self.ask("agent:answer", vec![json!(id), json!(text)]),
                    None => self.ask("agent:send", vec![json!(text)]),
                }
                let _ = unsafe { SetWindowTextW(field, w!("")) };
            }
            "yes" | "no" => {
                if let Some(id) = self.app.live.see(|s| s.approval.as_ref().map(|a| a.id.clone())) {
                    self.ask("agent:approve", vec![json!(id), json!(what == "yes")]);
                }
            }
            "settings" => self.app.settings_by_file(),
            what => self.ask(what, Vec::new()),
        }
    }

    /// Several times a second. Only what has changed is touched, or the reader would begin anew each time.
    fn follow(&mut self) {
        let (said, now, may) = self.app.live.see(|s| (all_said(s), status(s), usable(s)));
        // SAFETY: our own fields, on their own thread.
        unsafe {
            if said != self.told {
                let _ = SetWindowTextW(child(self.win, SAID), &HSTRING::from(said.as_str()));
                SendMessageW(child(self.win, SAID), WM_VSCROLL, Some(WPARAM(SB_BOTTOM.0 as usize)), None);
                // What is new is read aloud as well.
                let last = said.trim_end().rsplit("\r\n").next().unwrap_or_default();
                let _ = SetWindowTextW(child(self.win, STATUS), &HSTRING::from(last));
                NotifyWinEvent(EVENT_OBJECT_LIVEREGIONCHANGED, child(self.win, STATUS), OBJID_CLIENT.0, 0);
                self.told = said;
            } else if now != self.status {
                let _ = SetWindowTextW(child(self.win, STATUS), &HSTRING::from(now.as_str()));
                NotifyWinEvent(EVENT_OBJECT_LIVEREGIONCHANGED, child(self.win, STATUS), OBJID_CLIENT.0, 0);
                self.status = now;
            }
            for (i, on) in may.iter().enumerate() {
                if self.may.get(i) != Some(on) {
                    let _ = EnableWindow(child(self.win, FIRST + i), *on);
                }
            }
        }
        self.may = may;
        self.place();
    }

    fn place(&self) {
        let mut r = RECT::default();
        // SAFETY: it only writes the place.
        let there = unsafe { GetWindowRect(self.win, &mut r).is_ok() && IsWindowVisible(self.win).as_bool() };
        let front = unsafe { GetForegroundWindow() } == self.win;
        let r = Rect { x: r.left as f64, y: r.top as f64, width: (r.right - r.left) as f64, height: (r.bottom - r.top) as f64 };
        self.app.pane.place(if there { vec![r] } else { Vec::new() }, there && front);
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
        WM_CLOSE => with(&mut |h| h.ask("panel:hide", Vec::new())),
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
        let here = Here { app, win, told: String::new(), status: String::new(), may: Vec::new() };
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::live::{Live, Question};

    #[test]
    fn everything_the_panel_shows_is_there_in_words() {
        let l = Live::new(State::default(), |_| {});
        l.say(Role::User, "Hi", None, Vec::new());
        l.change(|s| s.question = Some(Question { id: "1".into(), text: "Which one?".into(), options: vec!["A".into(), "B".into()] }));
        l.see(|s| {
            assert_eq!(all_said(s), "You: Hi\r\nGlyphs asks: Which one? A, B\r\n");
            assert_eq!(status(s), "Connect Claude to start.");
            assert_eq!(usable(s).iter().filter(|u| **u).count(), 5);
        });
    }
}
