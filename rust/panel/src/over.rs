//! Shows on Windows what draw.rs paints. Each picture is a small window that clicks go through, so that nothing has to be
//! kept for the rest of the screen.
//!
//! In: {"id":1,"t":"over","event":{…}} and {"id":2,"t":"protect","on":true}, which says whether that worked.
use crate::{
    draw::{Event, Over, Patch},
    sheet::Sheet,
    wire::{Ask, answer, asked, tell},
};
use serde_json::{Value, json};
use std::{rc::Rc, sync::mpsc, time::Instant};
use tiny_skia::Pixmap;
use windows::{
    Win32::{
        Foundation::{E_ACCESSDENIED, HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM},
        Graphics::Dwm::DwmFlush,
        System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
        UI::WindowsAndMessaging::*,
    },
    core::{PCWSTR, Result, w},
};

/// So many windows are kept for the next pictures. The trail needs new ones all the time.
const SPARE: usize = 16;

struct Pane {
    win: HWND,
    patch: Patch,
    sheet: Sheet,
}

struct Panes {
    me: HINSTANCE,
    /// From the bottom to the top.
    shown: Vec<Pane>,
    spare: Vec<HWND>,
    /// Pictures and recordings of the screen may not show them.
    private: bool,
}

impl Panes {
    fn hide_from_pictures(win: HWND, on: bool) -> bool {
        let how = if on { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
        unsafe { SetWindowDisplayAffinity(win, how) }.inspect_err(|e| eprintln!("protect: {e}")).is_ok()
    }

    fn window(&mut self) -> Result<HWND> {
        if let Some(w) = self.spare.pop() {
            return Ok(w);
        }
        let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT;
        let win = unsafe { CreateWindowExW(ex, w!("GlyphsOver"), PCWSTR::null(), WS_POPUP, 0, 0, 1, 1, None, None, Some(self.me), None)? };
        if self.private && !Self::hide_from_pictures(win, true) {
            // Nobody may see it who was not meant to.
            let _ = unsafe { DestroyWindow(win) };
            return Err(E_ACCESSDENIED.into());
        }
        Ok(win)
    }

    fn protect(&mut self, on: bool) -> Result<bool> {
        self.private = on;
        if self.shown.is_empty() && self.spare.is_empty() {
            // Then it is found out before there is anything to see.
            self.private = false;
            let win = self.window()?;
            self.private = on;
            self.spare.push(win);
        }
        let all: Vec<HWND> = self.shown.iter().map(|p| p.win).chain(self.spare.iter().copied()).collect();
        // Every one of them is asked, also after one that did not work.
        Ok(all.into_iter().filter(|w| !Self::hide_from_pictures(*w, on)).count() == 0)
    }

    fn away(&mut self, win: HWND) {
        unsafe {
            let _ = ShowWindow(win, SW_HIDE);
            if self.spare.len() < SPARE {
                self.spare.push(win);
            } else {
                let _ = DestroyWindow(win);
            }
        }
    }

    fn show(&mut self, patches: Vec<Patch>) -> Result<()> {
        let mut old: Vec<Option<Pane>> = std::mem::take(&mut self.shown).into_iter().map(Some).collect();
        // What is gone leaves first, so that its window can be used again.
        for o in &mut old {
            if o.as_ref().is_some_and(|o| !patches.iter().any(|p| p.key == o.patch.key)) {
                let Pane { win, .. } = o.take().expect("looked at above");
                self.away(win);
            }
        }
        // From the top to the bottom: a new one goes right behind the one above it.
        let (mut above, mut wrong) = (HWND_TOPMOST, None);
        for p in patches.into_iter().rev() {
            let known = old.iter_mut().find(|o| o.as_ref().is_some_and(|o| o.patch.key == p.key)).and_then(Option::take);
            match self.pane(known, p, above) {
                Ok(p) => {
                    above = p.win;
                    self.shown.push(p);
                }
                Err(e) => wrong = Some(e),
            }
        }
        self.shown.reverse();
        wrong.map_or(Ok(()), Err)
    }

    fn pane(&mut self, known: Option<Pane>, p: Patch, above: HWND) -> Result<Pane> {
        let (new, (win, was, sheet)) = match known {
            Some(Pane { win, patch, sheet }) => (false, (win, Some(patch), Some(sheet))),
            None => (true, (self.window()?, None, None)),
        };
        let same = |a: &Rc<Pixmap>| Rc::ptr_eq(a, &p.image);
        let done = || -> Result<Sheet> {
            let sheet = match (sheet, &was) {
                (Some(s), Some(was)) if same(&was.image) => s,
                (s, _) => Sheet::take(s, &p.image)?,
            };
            if was.as_ref().is_none_or(|w| !same(&w.image) || (w.x, w.y, w.opacity) != (p.x, p.y, p.opacity)) {
                sheet.show(win, Some(POINT { x: p.x, y: p.y }), p.opacity)?;
            }
            if new {
                unsafe { SetWindowPos(win, Some(above), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW)? };
            }
            Ok(sheet)
        };
        match done() {
            Ok(sheet) => Ok(Pane { win, patch: p, sheet }),
            Err(e) => {
                self.away(win);
                Err(e)
            }
        }
    }
}

extern "system" fn over(win: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => unsafe { DefWindowProcW(win, msg, wp, lp) },
    }
}

pub fn run() -> Result<()> {
    let me: HINSTANCE = unsafe { GetModuleHandleW(None)? }.into();
    unsafe { RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(over), hInstance: me, lpszClassName: w!("GlyphsOver"), ..Default::default() }) };
    let mut msg = MSG::default();
    // Only with this can other threads send something to this one.
    let _ = unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE) };
    let (to, news) = mpsc::channel::<Ask>();
    let here = unsafe { GetCurrentThreadId() };
    std::thread::spawn(move || {
        asked(|a| to.send(a).is_ok() && unsafe { PostThreadMessageW(here, WM_APP, WPARAM(0), LPARAM(0)) }.is_ok());
        // The app is gone.
        let _ = unsafe { PostThreadMessageW(here, WM_QUIT, WPARAM(0), LPARAM(0)) };
    });
    tell(&json!({ "t": "ready" }));

    let (start, mut paint) = (Instant::now(), Over::new());
    let mut panes = Panes { me, shown: Vec::new(), spare: Vec::new(), private: true };
    let mut due: Option<f64> = None;
    loop {
        while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
            if msg.message == WM_QUIT {
                return Ok(());
            }
            unsafe { DispatchMessageW(&msg) };
        }
        let now = start.elapsed().as_secs_f64();
        while let Ok(a) = news.try_recv() {
            let done = match a.t.as_str() {
                "over" => a.as_a::<Event>("event").map(|e| {
                    paint.take(e, now);
                    due = Some(now);
                    Value::Null
                }),
                "protect" => panes.protect(a.yes("on")).map(|ok| json!(ok)).map_err(|e| e.message()),
                t => Err(format!("{t} is not known here")),
            };
            answer(a.id, done);
        }
        if due.is_some_and(|d| now >= d) {
            let (patches, next) = paint.frame(now);
            if let Err(e) = panes.show(patches) {
                eprintln!("draw: {e}");
            }
            // On a fast screen some of its pictures are left out.
            due = next.map(|n| now + n.max(0.007));
            if next == Some(0.0) {
                let _ = unsafe { DwmFlush() };
            }
        }
        let wait = due.map_or(u32::MAX, |d| ((d - start.elapsed().as_secs_f64()).max(0.0) * 1000.0).ceil() as u32);
        unsafe { MsgWaitForMultipleObjectsEx(None, wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
    }
}
