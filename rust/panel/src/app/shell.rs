//! Glyphs where Windows knows it: the icon in the tray with its menu, the shortcut, waking up, and that there is only one.
//! All of that comes to a window that nobody ever sees.
use std::{
    cell::RefCell,
    path::Path,
    sync::{
        OnceLock,
        atomic::{AtomicBool, AtomicIsize, Ordering},
    },
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::{
            DataExchange::COPYDATASTRUCT,
            LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW},
            RemoteDesktop::{NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification},
            SystemInformation::GetTickCount,
            Threading::CreateMutexW,
        },
        UI::{
            Input::KeyboardAndMouse::{GetLastInputInfo, HOT_KEY_MODIFIERS, LASTINPUTINFO, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey, UnregisterHotKey, VkKeyScanW},
            Shell::{ExtractIconExW, NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFY_ICON_MESSAGE, NOTIFYICONDATAW, SetCurrentProcessExplicitAppUserModelID, Shell_NotifyIconW},
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, PCSTR, PCWSTR, Result, w},
};

#[derive(Debug, PartialEq)]
pub enum News {
    Show,
    Settings,
    Stop,
    Quit,
    /// The shortcut was pressed.
    Shortcut,
    /// The computer has slept.
    Awake,
    Unlocked,
    /// Light or dark, still or not: something about how things look has changed.
    Looks,
    /// It was started once more, with this.
    Again(Vec<String>),
}

const TRAY: u32 = WM_APP + 1;
const SHORTCUT: u32 = WM_APP + 2;
const CLASS: PCWSTR = w!("GlyphsMain");
const MENU: [(&str, usize); 5] = [("Show Glyphs", 1), ("Settings", 2), ("", 0), ("Stop the current task", 3), ("Quit", 4)];

struct Here {
    on: Box<dyn Fn(News)>,
    icon: HICON,
    tip: String,
    /// The bar with the tray was started anew, and has forgotten everything.
    bar: u32,
}

thread_local! {
    static HERE: RefCell<Option<Here>> = const { RefCell::new(None) };
}
static WIN: AtomicIsize = AtomicIsize::new(0);
static LOCKED: AtomicBool = AtomicBool::new(false);
static TIP: OnceLock<std::sync::Mutex<String>> = OnceLock::new();

fn win() -> HWND {
    HWND(WIN.load(Ordering::SeqCst) as *mut _)
}

// ---- Only one of it ---------------------------------------------------------------------------------------------------

/// One for each place that keeps settings, so that a test never talks to the Glyphs of the user.
fn name_of(dir: &Path) -> String {
    let sum = dir.to_string_lossy().to_lowercase().bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3));
    format!("Glyphs {sum:016x}")
}

/// Whether this is the only one. Another one is told what this one was started with.
pub fn alone(dir: &Path, args: &[String]) -> bool {
    let name = name_of(dir);
    // SAFETY: the texts outlive the calls. The mutex is meant to stay until the end.
    unsafe {
        let lock = CreateMutexW(None, false, &HSTRING::from(format!("Local\\{name}")));
        if lock.is_err() || GetLastError() != ERROR_ALREADY_EXISTS {
            return true;
        }
        // It may still be starting.
        for _ in 0..50 {
            if let Ok(w) = FindWindowW(CLASS, &HSTRING::from(&name)) {
                let mut pid = 0;
                GetWindowThreadProcessId(w, Some(&mut pid));
                let _ = AllowSetForegroundWindow(pid);
                let said = serde_json::json!(args).to_string();
                let data = COPYDATASTRUCT { dwData: 1, cbData: said.len() as u32, lpData: said.as_ptr() as *mut _ };
                SendMessageTimeoutW(w, WM_COPYDATA, WPARAM(0), LPARAM(&raw const data as isize), SMTO_ABORTIFHUNG, 5000, None);
                return false;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    false
}

// ---- The shortcut -------------------------------------------------------------------------------------------------------

/// "CommandOrControl+Shift+Space", the way it stands in the settings.
fn keys_of(name: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let (mut held, mut key) = (MOD_NOREPEAT, None);
    for part in name.split('+') {
        match part {
            "CommandOrControl" | "Control" | "Ctrl" => held |= MOD_CONTROL,
            "Alt" => held |= MOD_ALT,
            "Shift" => held |= MOD_SHIFT,
            "Super" | "Meta" => held |= MOD_WIN,
            // The key "+" itself, which was cut in two.
            "" | "Plus" => key = Some(0xbb),
            k => key = Some(number(k)?),
        }
    }
    Some((held, key?))
}

fn number(name: &str) -> Option<u32> {
    if let Some(n) = name.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
        return (1..=24).contains(&n).then_some(0x6f + n);
    }
    let mut c = name.encode_utf16();
    if let (Some(one), None) = (c.next(), c.next()) {
        // SAFETY: it only looks into the keyboard's layout.
        let vk = unsafe { VkKeyScanW(one) };
        return (vk != -1).then_some(vk as u32 & 0xff);
    }
    Some(match name {
        "Backspace" => 0x08,
        "Tab" => 0x09,
        "Enter" | "Return" => 0x0d,
        "Pause" => 0x13,
        "Escape" | "Esc" => 0x1b,
        "Space" => 0x20,
        "PageUp" => 0x21,
        "PageDown" => 0x22,
        "End" => 0x23,
        "Home" => 0x24,
        "Left" => 0x25,
        "Up" => 0x26,
        "Right" => 0x27,
        "Down" => 0x28,
        "Insert" => 0x2d,
        "Delete" => 0x2e,
        "ScrollLock" | "Scrolllock" => 0x91,
        _ => return None,
    })
}

/// False when another program has it.
pub fn shortcut(name: &str) -> bool {
    // An empty one takes the old one away.
    let Some((held, key)) = (if name.is_empty() { Some(Default::default()) } else { keys_of(name) }) else { return false };
    // Windows ties it to the thread that asks, so the window does.
    // SAFETY: two numbers are sent to our own window.
    unsafe { SendMessageW(win(), SHORTCUT, Some(WPARAM(held.0 as usize)), Some(LPARAM(key as isize))) }.0 == 1
}

// ---- Asked from anywhere ----------------------------------------------------------------------------------------------

/// What stands beside the icon when the mouse rests on it.
pub fn tip(text: &str) {
    let mut now = TIP.get_or_init(Default::default).lock().unwrap();
    if *now != text {
        *now = text.into();
        // SAFETY: a message without anything in it.
        let _ = unsafe { PostMessageW(Some(win()), TRAY, WPARAM(1), LPARAM(0)) };
    }
}

pub fn quit() {
    // SAFETY: the same.
    let _ = unsafe { PostMessageW(Some(win()), WM_CLOSE, WPARAM(0), LPARAM(0)) };
}

/// Nobody can see what happens on the screen.
pub fn locked() -> bool {
    LOCKED.load(Ordering::SeqCst)
}

/// Windows only lets a program take the keyboard when the one that has it agrees.
pub fn let_forward(pid: u32) {
    // SAFETY: a number.
    let _ = unsafe { AllowSetForegroundWindow(pid) };
}

/// How long nobody has touched the mouse or the keyboard.
pub fn idle() -> Duration {
    let mut i = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, ..Default::default() };
    // SAFETY: it only writes the time.
    let known = unsafe { GetLastInputInfo(&mut i) }.as_bool();
    Duration::from_millis(if known { unsafe { GetTickCount() }.wrapping_sub(i.dwTime) as u64 } else { 0 })
}

// ---- The window ---------------------------------------------------------------------------------------------------------

/// Lets go of what it holds before it calls, because the answer may be another message.
fn tell(n: News) {
    HERE.with(|h| {
        if let Ok(h) = h.try_borrow()
            && let Some(h) = &*h
        {
            (h.on)(n);
        }
    });
}

fn icon(win: HWND, how: NOTIFY_ICON_MESSAGE) {
    HERE.with(|h| {
        let Ok(mut h) = h.try_borrow_mut() else { return };
        let Some(h) = &mut *h else { return };
        h.tip.clone_from(&TIP.get_or_init(Default::default).lock().unwrap());
        let mut d = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: win, uID: 1, uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP, uCallbackMessage: TRAY, hIcon: h.icon, ..Default::default() };
        for (to, from) in d.szTip.iter_mut().take(127).zip(h.tip.encode_utf16()) {
            *to = from;
        }
        // SAFETY: the size says which kind it is.
        let _ = unsafe { Shell_NotifyIconW(how, &d) };
    });
}

fn menu(win: HWND) {
    // SAFETY: plain calls, and the menu is taken away again.
    let chosen = unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        for (text, id) in MENU {
            let _ = if id == 0 { AppendMenuW(m, MF_SEPARATOR, 0, None) } else { AppendMenuW(m, MF_STRING, id, &HSTRING::from(text)) };
        }
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        // Without this it would stay when somebody clicks elsewhere.
        let _ = SetForegroundWindow(win);
        let chosen = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | TPM_BOTTOMALIGN, at.x, at.y, None, win, None).0;
        let _ = DestroyMenu(m);
        chosen
    };
    match chosen {
        1 => tell(News::Show),
        2 => tell(News::Settings),
        3 => tell(News::Stop),
        4 => tell(News::Quit),
        _ => {}
    }
}

extern "system" fn heard(win: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    const RESUMED: usize = 0x12;
    const LOCK: usize = 7;
    const UNLOCK: usize = 8;
    match msg {
        TRAY if wp.0 == 1 && lp.0 == 0 => icon(win, NIM_MODIFY),
        TRAY => match lp.0 as u32 & 0xffff {
            WM_LBUTTONUP | WM_LBUTTONDBLCLK => tell(News::Show),
            WM_RBUTTONUP | WM_CONTEXTMENU => menu(win),
            _ => {}
        },
        SHORTCUT => unsafe {
            // SAFETY: this is the thread it belongs to.
            let _ = UnregisterHotKey(Some(win), 1);
            let none = lp.0 == 0;
            return LRESULT((none || RegisterHotKey(Some(win), 1, HOT_KEY_MODIFIERS(wp.0 as u32), lp.0 as u32).is_ok()) as isize);
        },
        WM_HOTKEY => tell(News::Shortcut),
        WM_COPYDATA => {
            // SAFETY: Windows has copied it here for the length of this message.
            let said = unsafe {
                let d = &*(lp.0 as *const COPYDATASTRUCT);
                if d.lpData.is_null() || d.cbData > 1 << 16 { &[] } else { std::slice::from_raw_parts(d.lpData.cast::<u8>(), d.cbData as usize) }
            };
            if let Ok(args) = serde_json::from_slice(said) {
                tell(News::Again(args));
            }
            return LRESULT(1);
        }
        WM_POWERBROADCAST if wp.0 == RESUMED => tell(News::Awake),
        WM_WTSSESSION_CHANGE if matches!(wp.0, LOCK | UNLOCK) => {
            LOCKED.store(wp.0 == LOCK, Ordering::SeqCst);
            if wp.0 == UNLOCK {
                tell(News::Unlocked);
            }
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE => tell(News::Looks),
        // The computer is being shut down.
        WM_ENDSESSION if wp.0 != 0 => tell(News::Quit),
        WM_CLOSE => {
            icon(win, NIM_DELETE);
            // SAFETY: our own window, on its own thread.
            let _ = unsafe { DestroyWindow(win) };
        }
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => {
            if msg >= 0xc000 && HERE.with(|h| h.try_borrow().is_ok_and(|h| h.as_ref().is_some_and(|h| h.bar == msg))) {
                icon(win, NIM_ADD);
            }
            return unsafe { DefWindowProcW(win, msg, wp, lp) };
        }
    }
    LRESULT(0)
}

/// Menus follow the theme of the system. Windows has no public name for that, so nothing depends on it.
fn dark_menus() {
    // SAFETY: both take a number or nothing, in every Windows since 2019. Older ones do not have them under these numbers.
    unsafe {
        let Ok(m) = LoadLibraryW(w!("uxtheme.dll")) else { return };
        if let (Some(mode), Some(flush)) = (GetProcAddress(m, PCSTR(135 as *const u8)), GetProcAddress(m, PCSTR(136 as *const u8))) {
            let mode: extern "system" fn(i32) -> i32 = std::mem::transmute(mode);
            let flush: extern "system" fn() = std::mem::transmute(flush);
            mode(1);
            flush();
        }
    }
}

/// Makes the window. `run` has to follow on the same thread.
pub fn open(dir: &Path, tray: bool, on: impl Fn(News) + 'static) -> Result<()> {
    // SAFETY: plain calls, and all texts outlive them.
    unsafe {
        SetCurrentProcessExplicitAppUserModelID(w!("app.glyphs.desktop"))?;
        dark_menus();
        let me = GetModuleHandleW(None)?.into();
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(heard), hInstance: me, lpszClassName: CLASS, ..Default::default() });
        let win = CreateWindowExW(WS_EX_TOOLWINDOW, CLASS, &HSTRING::from(name_of(dir)), WS_POPUP, 0, 0, 0, 0, None, None, Some(me), None)?;
        // Another Glyphs may run with other rights, and still has to be able to say what it was started with.
        let _ = ChangeWindowMessageFilterEx(win, WM_COPYDATA, MSGFLT_ALLOW, None);
        let (mut small, exe) = (HICON::default(), std::env::current_exe().unwrap_or_default());
        ExtractIconExW(&HSTRING::from(exe.as_os_str()), 0, None, Some(&mut small), 1);
        if small.is_invalid() {
            small = LoadIconW(None, IDI_APPLICATION)?;
        }
        WIN.store(win.0 as isize, Ordering::SeqCst);
        HERE.set(Some(Here { on: Box::new(on), icon: small, tip: String::new(), bar: RegisterWindowMessageW(w!("TaskbarCreated")) }));
        *TIP.get_or_init(Default::default).lock().unwrap() = "Glyphs".into();
        if tray {
            icon(win, NIM_ADD);
        }
        let _ = WTSRegisterSessionNotification(win, NOTIFY_FOR_THIS_SESSION);
    }
    Ok(())
}

/// Until it is told to quit.
pub fn run() {
    let mut msg = MSG::default();
    // SAFETY: the usual loop.
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    HERE.set(None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_are_understood() {
        assert_eq!(keys_of("CommandOrControl+Shift+Space"), Some((MOD_NOREPEAT | MOD_CONTROL | MOD_SHIFT, 0x20)));
        assert_eq!(keys_of("Alt+F9"), Some((MOD_NOREPEAT | MOD_ALT, 0x78)));
        assert_eq!(keys_of("Super+G"), Some((MOD_NOREPEAT | MOD_WIN, 0x47)));
        assert_eq!((keys_of("Alt+Nonsense"), keys_of("Alt"), keys_of("")), (None, None, Some((MOD_NOREPEAT, 0xbb))));
    }

    #[test]
    fn a_second_one_tells_the_first_and_leaves() {
        let d = std::env::temp_dir().join("glyphs-only-one");
        assert!(alone(&d, &[]));
        let (tx, rx) = std::sync::mpsc::channel();
        open(&d, false, move |n| tx.send(n).unwrap()).unwrap();
        let there = d.clone();
        let other = std::thread::spawn(move || alone(&there, &["--quit".into()]));
        let mut msg = MSG::default();
        let mut got = None;
        for _ in 0..200 {
            while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
                unsafe { DispatchMessageW(&msg) };
            }
            got = rx.try_iter().find(|n| matches!(n, News::Again(_))).or(got);
            if got.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!other.join().unwrap());
        assert_eq!(got, Some(News::Again(vec!["--quit".into()])));
        assert!(shortcut("CommandOrControl+Alt+Shift+F11") && shortcut("") && !shortcut("Alt+Nonsense"));
        assert!(idle() < Duration::from_secs(1 << 31));
    }
}
