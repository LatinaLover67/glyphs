//! What the system itself is asked: volume, folders, the screen, what is installed, what it allows, and to open something.
use super::cf::{self, AXIsProcessTrusted, CGPreflightListenEventAccess, CGPreflightScreenCaptureAccess, CGRequestListenEventAccess, CGRequestScreenCaptureAccess};
use crate::{app::opener::App, mind::quick::System};
use block2::RcBlock;
use objc2::{
    class, msg_send,
    rc::Retained,
    runtime::{AnyObject, Bool},
};
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSFileManager, NSString, NSURL, NSUserDefaults};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    time::Duration,
};

type Said = Result<(String, Option<System>), String>;

pub fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| "/".into())
}
/// One of the user's own folders. The Finder shows them in the user's language, and on the disk they are always called this.
pub fn folder(which: &str) -> Option<PathBuf> {
    let name = match which {
        "desktop" => "Desktop",
        "documents" => "Documents",
        "downloads" => "Downloads",
        "music" => "Music",
        "pictures" => "Pictures",
        "videos" => "Movies",
        _ => return Some(home()),
    };
    Some(home().join(name))
}

fn said(name: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(name).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_owned())
}

// ---- What the system can be told ------------------------------------------------------------------------------------

fn script(text: &str) -> Option<String> {
    said("/usr/bin/osascript", &["-e", text])
}
fn sound(text: &str) -> Result<String, String> {
    script(text).ok_or_else(|| "The sound of this Mac did not answer.".into())
}
/// It says "missing value" for a loudspeaker that has a knob of its own.
fn level() -> Result<u32, String> {
    Ok(sound("output volume of (get volume settings)")?.parse().unwrap_or(0))
}
fn is_mute() -> Result<bool, String> {
    Ok(sound("output muted of (get volume settings)")? == "true")
}
fn dark(to: Option<bool>) -> Result<bool, String> {
    let what = to.map_or("get dark mode".into(), |on| format!("set dark mode to {on}"));
    let said = script(&format!("tell application \"System Events\" to tell appearance preferences to {what}"));
    said.map(|s| s == "true").ok_or_else(|| "macOS did not let me. Allow Glyphs to control System Events in System Settings, under Privacy & Security, Automation.".into())
}

pub fn system(what: &System) -> Said {
    match what {
        System::Volume { to } => {
            let back = System::Volume { to: level()? };
            sound(&format!("set volume output volume {}", to.min(&100)))?;
            // Nobody asks for a volume in order to hear nothing.
            if *to > 0 && is_mute()? {
                sound("set volume output muted false")?;
            }
            Ok((format!("The volume is at {to}%."), Some(back)))
        }
        System::Mute { on } => {
            let said = if *on { "The sound is off.".into() } else { format!("The sound is on, at {}%.", level()?) };
            if is_mute()? == *on {
                return Ok((said, None));
            }
            sound(&format!("set volume output muted {on}"))?;
            Ok((said, Some(System::Mute { on: !on })))
        }
        System::Dark { on } => {
            let word = if *on { "dark" } else { "light" };
            if dark(None)? == *on {
                return Ok((format!("Your Mac is {word} already."), None));
            }
            dark(Some(*on))?;
            Ok((format!("Your Mac is {word} now."), Some(System::Dark { on: !on })))
        }
        System::Folder { name, place } => {
            let path = folder(place).ok_or("I did not find that folder.")?.join(name);
            let there = if place == "desktop" { "on your desktop".to_owned() } else { format!("in your {place} folder") };
            if path.exists() {
                return Ok((format!("There is something called “{name}” {there} already."), None));
            }
            std::fs::create_dir(&path).map_err(|e| e.to_string())?;
            Ok((format!("The folder “{name}” is {there}."), Some(System::Unfolder { path: path.to_string_lossy().into_owned() })))
        }
        System::Unfolder { path } => std::fs::remove_dir(path).map(|()| ("The folder is gone again.".into(), None)).map_err(|_| "Something is in the folder by now, so I left it there.".into()),
        System::UnfolderHere { name, .. } => Err(format!("I did not find the folder “{name}” anymore, so I left everything as it is.")),
        System::Lock => said("/usr/bin/pmset", &["displaysleepnow"]).map(|_| ("The screen is off.".into(), None)).ok_or_else(|| "The system did not lock the screen.".into()),
    }
}

// ---- What is there, and opening it ------------------------------------------------------------------------------------

/// Apps in this folder, and in the folders in it that are none themselves.
fn apps_in(dir: &Path, deep: bool, to: &mut Vec<App>) {
    for path in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if let Some(name) = name.strip_suffix(".app") {
            if !name.starts_with('.') && !to.iter().any(|a| a.name == name) {
                to.push(App { name: name.into(), id: path.to_string_lossy().into_owned() });
            }
        } else if deep && !name.starts_with('.') && path.is_dir() {
            apps_in(&path, false, to);
        }
    }
}
pub fn installed() -> Vec<App> {
    let mut all = Vec::new();
    for dir in [home().join("Applications"), "/Applications".into(), "/System/Applications".into(), "/System/Cryptexes/App/System/Applications".into()] {
        apps_in(&dir, true, &mut all);
    }
    let finder = "/System/Library/CoreServices/Finder.app";
    if Path::new(finder).exists() {
        all.push(App { name: "Finder".into(), id: finder.into() });
    }
    all
}

/// It goes through the system, which also knows when something is open already.
fn begin(args: &[&str]) -> Result<(), String> {
    let mut child = Command::new("/usr/bin/open").args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    std::thread::spawn(move || child.wait());
    Ok(())
}
pub fn start(a: &App) -> Result<(), String> {
    begin(&[&a.id])
}
pub fn open(what: &str) -> Result<(), String> {
    begin(&[what])
}
pub fn open_folder(which: &str) -> Result<(), String> {
    let path = folder(which).filter(|p| p.is_dir()).ok_or("That folder is not there.")?;
    open(&path.to_string_lossy())
}
/// Opens a file of plain words to be changed.
pub fn write_in(file: &Path) -> Result<(), String> {
    begin(&["-t", &file.to_string_lossy()])
}

pub fn browser(name: &str) -> Option<PathBuf> {
    let name = match name {
        "chrome" => "Google Chrome",
        "edge" => "Microsoft Edge",
        "firefox" => "Firefox",
        "brave" => "Brave Browser",
        "opera" => "Opera",
        "vivaldi" => "Vivaldi",
        "safari" => "Safari",
        _ => return None,
    };
    installed().into_iter().find(|a| a.name == name).map(|a| a.id.into())
}
pub fn start_browser(file: &Path, url: &str) -> Result<(), String> {
    begin(&["-a", &file.to_string_lossy(), url])
}

/// Puts something of ours into the bin.
pub fn trash(path: &Path) -> bool {
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    NSFileManager::defaultManager().trashItemAtURL_resultingItemURL_error(&url, None).is_ok()
}

// ---- How things are -------------------------------------------------------------------------------------------------

pub fn is_dark() -> bool {
    NSUserDefaults::standardUserDefaults().stringForKey(&NSString::from_str("AppleInterfaceStyle")).is_some_and(|s| s.to_string() == "Dark")
}
/// The user has told the system that nothing should move.
pub fn still() -> bool {
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}
/// The user wants nothing to shine through.
pub fn solid() -> bool {
    let w = NSWorkspace::sharedWorkspace();
    w.accessibilityDisplayShouldReduceTransparency() || w.accessibilityDisplayShouldIncreaseContrast()
}
/// In bytes.
pub fn memory() -> u64 {
    let (mut to, mut n) = (0u64, size_of::<u64>());
    // SAFETY: there is room for the answer, which is a number of that size.
    unsafe { libc::sysctlbyname(c"hw.memsize".as_ptr(), (&raw mut to).cast(), &mut n, std::ptr::null_mut(), 0) };
    to
}

// ---- What the system allows -------------------------------------------------------------------------------------------

#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {}
#[link(name = "ServiceManagement", kind = "framework")]
unsafe extern "C" {}

const SOUND: &str = "soun";
/// 0: it has not been asked yet, 3: yes.
fn microphone() -> isize {
    // SAFETY: the system has it since long ago, and this is what it takes and gives.
    unsafe { msg_send![class!(AVCaptureDevice), authorizationStatusForMediaType: &*NSString::from_str(SOUND)] }
}
/// Asks the user, and waits for the answer.
fn ask_for_microphone() {
    let (to, from) = mpsc::channel();
    let then = RcBlock::new(move |_: Bool| _ = to.send(()));
    // SAFETY: as above, and the system keeps the block for as long as it needs it.
    let () = unsafe { msg_send![class!(AVCaptureDevice), requestAccessForMediaType: &*NSString::from_str(SOUND), completionHandler: &*then] };
    let _ = from.recv_timeout(Duration::from_secs(120));
}
pub fn may_listen() -> bool {
    if microphone() == 0 {
        ask_for_microphone();
    }
    microphone() == 3
}

pub fn permissions() -> Vec<Value> {
    let yes = |on: bool| if on { "granted" } else { "denied" };
    // SAFETY: plain questions.
    let (screen, control, keyboard) = unsafe { (CGPreflightScreenCaptureAccess(), AXIsProcessTrusted() != 0, CGPreflightListenEventAccess()) };
    let sound = match microphone() {
        0 => "unknown",
        3 => "granted",
        _ => "denied",
    };
    [
        ("screen", "Screen recording", "To see your screen while a task is running.", yes(screen)),
        ("control", "Accessibility", "To move the pointer, type, and read button names.", yes(control)),
        ("keyboard", "Input monitoring", "To notice when you press a key, so you can always interrupt.", yes(keyboard)),
        ("microphone", "Microphone", "To hear you while you hold the key, and “Hey Glyphs” in the menu bar.", sound),
    ]
    .map(|(id, title, why, status)| json!({ "id": id, "title": title, "why": why, "status": status, "ask": if status == "granted" { Value::Null } else { json!("Allow") } }))
    .into()
}

/// The system asks by itself the first time. After that there is only the page in its settings.
pub fn allow(id: &str) -> Result<Option<Value>, String> {
    let page = match id {
        "microphone" if microphone() == 0 => {
            ask_for_microphone();
            return Ok(None);
        }
        "microphone" => "Privacy_Microphone",
        "control" => {
            cf::ask_for_control();
            return Ok(None);
        }
        // SAFETY: it only brings up the question of the system.
        "keyboard" if unsafe { CGRequestListenEventAccess() } => return Ok(None),
        "keyboard" => "Privacy_ListenEvent",
        // SAFETY: as above.
        "screen" if unsafe { CGRequestScreenCaptureAccess() } => return Ok(None),
        "screen" => "Privacy_ScreenCapture",
        _ => return Err(format!("There is no {id}.")),
    };
    open(&format!("x-apple.systempreferences:com.apple.preference.security?{page}")).map(|()| None)
}

// ---- Starting with the computer -----------------------------------------------------------------------------------------

pub const ENTRY: &str = "app.glyphs.desktop";

/// Whether this program is in an app. Only those can start with the computer.
fn in_app() -> bool {
    std::env::current_exe().is_ok_and(|e| e.to_string_lossy().contains(".app/Contents/MacOS/"))
}

/// Adds Glyphs to what starts with the computer, or takes it off again. What the user has decided in the settings of the
/// system counts, unless they have just used the switch.
pub fn start_with_system(_: &str, on: bool, asked: bool) {
    const ON: isize = 1;
    const FORBIDDEN: isize = 2;
    if !in_app() {
        return;
    }
    // SAFETY: every system that Glyphs runs on has it, and this is what it takes and gives.
    unsafe {
        let me: Retained<AnyObject> = msg_send![class!(SMAppService), mainAppService];
        let now: isize = msg_send![&*me, status];
        let none = std::ptr::null_mut::<*mut AnyObject>();
        if on && now != ON && (asked || now != FORBIDDEN) {
            let _: Bool = msg_send![&*me, registerAndReturnError: none];
        } else if !on && matches!(now, ON | FORBIDDEN) {
            let _: Bool = msg_send![&*me, unregisterAndReturnError: none];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_knows_this_mac() {
        assert!(memory() > 1 << 30);
        assert!(installed().iter().any(|a| a.name == "Safari") && installed().iter().any(|a| a.name == "TextEdit"));
        assert!(browser("safari").is_some() && browser("nothing").is_none());
        assert_eq!(permissions().len(), 4);
    }

    #[test]
    fn what_is_ours_goes_into_the_bin() {
        let f = std::env::temp_dir().join(format!("glyphs-bin-{}", std::process::id()));
        std::fs::write(&f, "x").unwrap();
        assert!(trash(&f) && !f.exists());
    }
}
