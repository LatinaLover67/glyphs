//! What more than one window on Windows needs.
use windows::{
    Win32::{
        Foundation::{CloseHandle, GlobalFree, HANDLE, HGLOBAL, HWND, POINT},
        System::{
            DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData},
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
            Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE},
        },
        UI::{
            Input::{
                Ime::{CANDIDATEFORM, CFS_CANDIDATEPOS, CFS_POINT, COMPOSITIONFORM, ImmGetContext, ImmReleaseContext, ImmSetCandidateWindow, ImmSetCompositionWindow},
                KeyboardAndMouse::GetKeyState,
            },
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

const TEXT: u32 = 13; // CF_UNICODETEXT
/// A window ends with this number when somebody has the screen read to them.
pub const READER: i32 = 3;

pub fn held(vk: i32) -> bool {
    unsafe { GetKeyState(vk) < 0 }
}

pub fn paste(win: HWND) -> String {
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

pub fn copy(win: HWND, text: &str) {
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

/// A drawn window says nothing to a screen reader. The app shows its other panel then.
pub fn read_aloud() -> bool {
    let mut on = 0i32;
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETSCREENREADER, 0, Some((&raw mut on).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        on != 0 || OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, w!("NarratorRunning")).is_ok_and(|h| CloseHandle(h).is_ok())
    }
}

/// Shows what an input method writes at the caret, and what it offers so far below it.
pub fn compose(win: HWND, x: i32, y: i32, below: i32) {
    let at = POINT { x, y };
    unsafe {
        let c = ImmGetContext(win);
        let _ = ImmSetCompositionWindow(c, &COMPOSITIONFORM { dwStyle: CFS_POINT, ptCurrentPos: at, ..Default::default() });
        let _ = ImmSetCandidateWindow(c, &CANDIDATEFORM { dwStyle: CFS_CANDIDATEPOS, ptCurrentPos: POINT { y: y + below, ..at }, ..Default::default() });
        let _ = ImmReleaseContext(win, c);
    }
}
