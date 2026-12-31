//! What Windows itself is asked: volume, dark mode, folders, the lock, what is installed, and to open something. That
//! takes a few milliseconds, and leaves the mouse and the window in front alone.
use super::opener::App;
use crate::{line, mind::quick::System};
use serde_json::{Value, json};
use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    process::Command,
    time::UNIX_EPOCH,
};
use windows::{
    Win32::{
        Foundation::{LPARAM, WPARAM},
        Media::Audio::{Endpoints::IAudioEndpointVolume, eMultimedia, eRender},
        System::{
            Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree},
            Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
            Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_DWORD, RRF_RT_REG_DWORD, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW},
            Shutdown::LockWorkStation,
            SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
            Variant::VARIANT,
        },
        UI::{
            Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
            Shell::{
                BHID_EnumItems, FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Videos, IEnumShellItems, IShellItem, IShellWindows, IWebBrowser2, KF_FLAG_DEFAULT,
                PathCreateFromUrlW, SHCreateItemFromParsingName, SHGetKnownFolderPath, SIGDN, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING, ShellExecuteW, ShellWindows,
            },
            WindowsAndMessaging::{
                HWND_BROADCAST, SMTO_ABORTIFHUNG, SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST, SW_SHOWNORMAL, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SendMessageTimeoutW, SystemParametersInfoW, WM_SETTINGCHANGE,
            },
        },
    },
    core::{BOOL, HSTRING, Interface, PCWSTR, PWSTR, Result, w},
};

const THEME: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");

type Said = std::result::Result<(String, Option<System>), String>;

fn windows_folder() -> PathBuf {
    std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into()).into()
}

fn taken(p: PWSTR) -> OsString {
    // SAFETY: Windows gave this text away, so it is read once and freed.
    unsafe {
        let s = OsString::from_wide(p.as_wide());
        CoTaskMemFree(Some(p.0.cast()));
        s
    }
}

/// One of the user's own folders.
pub fn folder(which: &str) -> Option<PathBuf> {
    let id = match which {
        "desktop" => &FOLDERID_Desktop,
        "documents" => &FOLDERID_Documents,
        "downloads" => &FOLDERID_Downloads,
        "music" => &FOLDERID_Music,
        "pictures" => &FOLDERID_Pictures,
        "videos" => &FOLDERID_Videos,
        _ => return std::env::var_os("USERPROFILE").map(Into::into),
    };
    // SAFETY: it only gives a text.
    unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }.ok().map(|p| taken(p).into())
}

// ---- What the system can be told ------------------------------------------------------------------------------------

/// The volume of whatever the sound comes out of right now. Asked anew each time, because a headset may have been plugged
/// in.
fn speakers() -> Result<IAudioEndpointVolume> {
    line::com();
    // SAFETY: plain questions to Windows.
    unsafe { line::devices()?.GetDefaultAudioEndpoint(eRender, eMultimedia)?.Activate(CLSCTX_ALL, None) }
}

fn number(name: PCWSTR) -> Option<u32> {
    let (mut v, mut size) = (0u32, 4u32);
    // SAFETY: it writes at most four bytes.
    unsafe { RegGetValueW(HKEY_CURRENT_USER, THEME, name, RRF_RT_REG_DWORD, None, Some((&raw mut v).cast()), Some(&mut size)) }.is_ok().then_some(v)
}

pub fn is_dark() -> bool {
    // Not written down yet means light, the way Windows comes.
    number(w!("AppsUseLightTheme")) == Some(0)
}

pub fn system(what: &System) -> Said {
    let no = |_: windows::core::Error| "Windows did not let me at the volume.".to_owned();
    let null = std::ptr::null();
    match what {
        System::Volume { to } => {
            let v = speakers().map_err(no)?;
            // SAFETY: plain questions to Windows.
            unsafe {
                let back = System::Volume { to: (v.GetMasterVolumeLevelScalar().map_err(no)? * 100.0).round() as u32 };
                v.SetMasterVolumeLevelScalar((*to).min(100) as f32 / 100.0, null).map_err(no)?;
                // Nobody asks for a volume in order to hear nothing.
                if *to > 0 && v.GetMute().map_err(no)?.as_bool() {
                    v.SetMute(false, null).map_err(no)?;
                }
                Ok((format!("The volume is at {to}%."), Some(back)))
            }
        }
        System::Mute { on } => {
            let v = speakers().map_err(no)?;
            // SAFETY: the same.
            unsafe {
                let said = if *on { "The sound is off.".into() } else { format!("The sound is on, at {}%.", (v.GetMasterVolumeLevelScalar().map_err(no)? * 100.0).round()) };
                if v.GetMute().map_err(no)?.as_bool() == *on {
                    return Ok((said, None));
                }
                v.SetMute(*on, null).map_err(no)?;
                Ok((said, Some(System::Mute { on: !on })))
            }
        }
        System::Dark { on } => {
            let name = if *on { "dark" } else { "light" };
            if is_dark() == *on {
                return Ok((format!("Windows is {name} already."), None));
            }
            let light = u32::from(!on);
            for key in [w!("AppsUseLightTheme"), w!("SystemUsesLightTheme")] {
                // SAFETY: it reads four bytes.
                unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, THEME, key, REG_DWORD.0, Some((&raw const light).cast()), 4) }.ok().map_err(|e| e.message())?;
            }
            // Every open window hears of the new colours. One that hangs is not waited for.
            let which = w!("ImmersiveColorSet");
            // SAFETY: the text outlives the call.
            unsafe { SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(which.0 as isize), SMTO_ABORTIFHUNG, 100, None) };
            Ok((format!("Windows is {name} now."), Some(System::Dark { on: !on })))
        }
        System::Folder { name, place } => {
            let path = folder(place).ok_or("Windows did not tell me where that folder is.")?.join(name);
            let there = if place == "desktop" { "on your desktop".to_owned() } else { format!("in your {place} folder") };
            if path.exists() {
                return Ok((format!("There is something called “{name}” {there} already."), None));
            }
            std::fs::create_dir(&path).map_err(|e| e.to_string())?;
            Ok((format!("The folder “{name}” is {there}."), Some(System::Unfolder { path: path.to_string_lossy().into_owned() })))
        }
        System::Unfolder { path } => unfold(Path::new(path)),
        System::UnfolderHere { window, name, since } => {
            // A window may hold several tabs. Only one of them can have an empty folder of this name that is this new.
            let new = |p: &PathBuf| {
                let made = std::fs::metadata(p).ok().filter(|m| m.is_dir()).and_then(|m| m.created().ok()?.duration_since(UNIX_EPOCH).ok());
                made.is_some_and(|t| t.as_millis() as i64 >= since - 2000)
            };
            let mut found: Vec<PathBuf> = open_folders(window.parse().unwrap_or(0)).map_err(|_| "Windows did not tell me which folder that was.")?.into_iter().map(|d| d.join(name)).filter(new).collect();
            found.sort();
            found.dedup();
            match found.as_slice() {
                [one] => unfold(one),
                _ => Err(format!("I did not find the folder “{name}” anymore, so I left everything as it is.")),
            }
        }
        // SAFETY: it only locks the screen.
        System::Lock => unsafe { LockWorkStation() }.map(|()| ("Locked.".into(), None)).map_err(|_| "Windows did not lock the screen.".into()),
    }
}

/// Takes a folder away, which only works while it is empty.
fn unfold(path: &Path) -> Said {
    std::fs::remove_dir(path).map(|()| ("The folder is gone again.".into(), None)).map_err(|_| "Something is in the folder by now, so I left it there.".into())
}

/// What a window of File Explorer shows, one folder for each of its tabs.
fn open_folders(window: isize) -> Result<Vec<PathBuf>> {
    line::com();
    let mut out = Vec::new();
    // SAFETY: plain questions to Windows, with room for the longest path.
    unsafe {
        let all: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
        for i in 0..all.Count()? {
            let Ok(w) = all.Item(&VARIANT::from(i)).and_then(|w| w.cast::<IWebBrowser2>()) else { continue };
            if w.HWND().is_ok_and(|h| h.0 == window)
                && let Ok(at) = w.LocationURL()
            {
                let (mut path, mut n) = (vec![0u16; 2084], 2084u32);
                if PathCreateFromUrlW(&HSTRING::from_wide(&at), PWSTR(path.as_mut_ptr()), &mut n, 0).is_ok() {
                    out.push(OsString::from_wide(&path[..n as usize]).into());
                }
            }
        }
    }
    Ok(out)
}

// ---- What is there, and opening it ------------------------------------------------------------------------------------

/// Everything in the Start menu, with the names Windows has for it.
pub fn installed() -> Vec<App> {
    line::com();
    let text = |i: &IShellItem, how: SIGDN| unsafe { i.GetDisplayName(how) }.ok().map(|p| taken(p).to_string_lossy().into_owned());
    let all = || -> Result<Vec<App>> {
        let mut out = Vec::new();
        // SAFETY: plain questions to Windows.
        unsafe {
            let folder: IShellItem = SHCreateItemFromParsingName(w!("shell:AppsFolder"), None)?;
            let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
            loop {
                let mut one = [None];
                let mut n = 0;
                if items.Next(&mut one, Some(&mut n)).is_err() || n == 0 {
                    return Ok(out);
                }
                if let Some(i) = &one[0]
                    && let (Some(name), Some(id)) = (text(i, SIGDN_NORMALDISPLAY), text(i, SIGDN_PARENTRELATIVEPARSING))
                {
                    out.push(App { name, id });
                }
            }
        }
    };
    all().unwrap_or_default()
}

fn begin(c: &mut Command) -> std::result::Result<(), String> {
    c.spawn().map(drop).map_err(|e| e.to_string())
}

/// The id comes from Windows' own list, never from Claude.
pub fn start(a: &App) -> std::result::Result<(), String> {
    begin(Command::new(windows_folder().join("explorer.exe")).arg(format!("shell:AppsFolder\\{}", a.id)))
}

/// Hands an address or a folder to whatever Windows uses for it.
pub fn open(what: &str) -> std::result::Result<(), String> {
    line::com();
    // SAFETY: the texts outlive the call.
    let how = unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(what), None, None, SW_SHOWNORMAL) };
    if how.0 as isize > 32 { Ok(()) } else { Err("Windows did not open it.".into()) }
}

pub fn open_folder(which: &str) -> std::result::Result<(), String> {
    let path = folder(which).filter(|p| p.is_dir()).ok_or("Windows did not tell me where that folder is.")?;
    open(&path.to_string_lossy())
}

/// Windows notes where each browser is.
pub fn browser(name: &str) -> Option<PathBuf> {
    let exe = match name {
        "edge" => "msedge.exe".into(),
        "chrome" | "firefox" | "brave" | "opera" | "vivaldi" => format!("{name}.exe"),
        _ => return None,
    };
    let key = HSTRING::from(format!("Software\\Microsoft\\Windows\\CurrentVersion\\App Paths\\{exe}"));
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().filter_map(|hive| words(hive, &key)).map(|p| PathBuf::from(p.trim_matches('"'))).find(|p| p.is_file() && p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(&*exe)))
}

fn words(hive: HKEY, key: &HSTRING) -> Option<String> {
    value(hive, key, PCWSTR::null())
}

fn value(hive: HKEY, key: &HSTRING, name: PCWSTR) -> Option<String> {
    let mut b = [0u16; 1024];
    let mut size = size_of_val(&b) as u32;
    // SAFETY: it writes at most as much as there is room for, and says how much that was.
    unsafe { RegGetValueW(hive, key, name, RRF_RT_REG_SZ, None, Some(b.as_mut_ptr().cast()), Some(&mut size)) }.is_ok().then(|| String::from_utf16_lossy(&b[..(size as usize / 2).saturating_sub(1)]))
}

pub fn start_browser(exe: &Path, url: &str) -> std::result::Result<(), String> {
    begin(Command::new(exe).arg(url))
}

// ---- How things are -------------------------------------------------------------------------------------------------

/// The user has told Windows that nothing should move.
pub fn still() -> bool {
    let mut on = BOOL(1);
    // SAFETY: it writes one number.
    let _ = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut on).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    !on.as_bool()
}

/// The user has told Windows that nothing should be see-through, or needs strong contrasts. While it
/// saves the battery Windows does not blur, and would show a dull grey instead.
pub fn solid() -> bool {
    let mut c = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    let mut power = SYSTEM_POWER_STATUS::default();
    // SAFETY: it only fills that in.
    let saves = unsafe { GetSystemPowerStatus(&mut power) }.is_ok() && power.SystemStatusFlag == 1;
    // SAFETY: the size says which kind it is.
    let _ = unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, c.cbSize, Some((&raw mut c).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    number(w!("EnableTransparency")) == Some(0) || c.dwFlags.contains(HCF_HIGHCONTRASTON) || saves
}

/// Windows has a switch for all microphones, and one for programs like this one.
pub fn may_listen() -> bool {
    const PLACE: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\microphone";
    let no = |hive, more: &str| value(hive, &HSTRING::from(format!("{PLACE}{more}")), w!("Value")).is_some_and(|v| v == "Deny");
    !(no(HKEY_LOCAL_MACHINE, "") || no(HKEY_CURRENT_USER, "") || no(HKEY_CURRENT_USER, "\\NonPackaged"))
}

/// In bytes.
pub fn memory() -> u64 {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: the size says which kind it is.
    let _ = unsafe { GlobalMemoryStatusEx(&mut m) };
    m.ullTotalPhys
}

// ---- Starting with the computer ----------------------------------------------------------------------------------------

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
/// Where the Task Manager notes what the user has turned off there.
const APPROVED: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
pub const ENTRY: &str = "app.glyphs.desktop";

/// Adds Glyphs to what starts with the computer, or takes it off again. An entry that is there stays as it is, unless the
/// user has just used the switch: they may have turned it off in the Task Manager, and that counts too.
pub fn start_with_system(name: &str, on: bool, asked: bool) {
    let Ok(exe) = std::env::current_exe() else { return };
    let (line, name) = (format!("\"{}\" --hidden", exe.display()), HSTRING::from(name));
    let is = value(HKEY_CURRENT_USER, &HSTRING::from_wide(unsafe { RUN.as_wide() }), PCWSTR(name.as_ptr())).is_some_and(|v| v.eq_ignore_ascii_case(&line));
    if is == on && !(asked && on) {
        return;
    }
    let line: Vec<u16> = line.encode_utf16().chain([0]).collect();
    // SAFETY: the texts outlive the calls, and the sizes are theirs.
    unsafe {
        if on {
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, RUN, &name, REG_SZ.0, Some(line.as_ptr().cast()), size_of_val(&line[..]) as u32);
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED, &name);
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, &name);
        }
    }
}

/// Opens a file of plain words to be changed.
pub fn write_in(file: &Path) -> std::result::Result<(), String> {
    Command::new("notepad.exe").arg(file).spawn().map(drop).map_err(|e| e.to_string())
}

/// What the system has to allow, for the settings.
pub fn permissions() -> Vec<Value> {
    let one = |id: &str, title: &str, why: &str, status: &str| json!({ "id": id, "title": title, "why": why, "status": status });
    vec![
        one("screen", "Screen recording", "To see your screen while a task is running.", "not-needed"),
        one("control", "Accessibility", "To move the pointer, type, and read button names.", "not-needed"),
        one("keyboard", "Input monitoring", "To notice when you press a key, so you can always interrupt.", "not-needed"),
        one("microphone", "Microphone", "To hear you while you hold the key, and “Hey Glyphs” in the tray.", if may_listen() { "granted" } else { "denied" }),
    ]
}
/// The button for one of them. What comes back takes the place of the list for now.
pub fn allow(id: &str) -> std::result::Result<Option<Value>, String> {
    if id == "microphone" { open("ms-settings:privacy-microphone").map(|()| None) } else { Ok(None) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_answers() {
        assert!(folder("desktop").unwrap().is_absolute() && folder("home").unwrap().is_dir());
        let all = installed();
        assert!(all.len() > 5 && all.iter().all(|a| !a.id.is_empty()), "{all:?}");
        assert!(browser("edge").is_some_and(|p| p.is_file()) && browser("safari").is_none());
    }

    #[test]
    fn a_folder_comes_and_goes_while_it_is_empty() {
        let name = format!("glyphs test {}", std::process::id());
        let (said, back) = system(&System::Folder { name: name.clone(), place: "documents".into() }).unwrap();
        assert!(said.contains("in your documents folder"), "{said}");
        let Some(System::Unfolder { path }) = &back else { panic!("{back:?}") };
        assert!(system(&System::Folder { name, place: "documents".into() }).unwrap().1.is_none());
        std::fs::write(Path::new(path).join("a"), "a").unwrap();
        assert!(system(back.as_ref().unwrap()).unwrap_err().contains("Something is in the folder"));
        std::fs::remove_file(Path::new(path).join("a")).unwrap();
        assert_eq!(system(back.as_ref().unwrap()).unwrap().0, "The folder is gone again.");
    }

    #[test]
    fn it_starts_with_windows_unless_the_user_said_otherwise() {
        let name = format!("glyphs test {}", std::process::id());
        let entry = || value(HKEY_CURRENT_USER, &HSTRING::from_wide(unsafe { RUN.as_wide() }), PCWSTR(HSTRING::from(&name).as_ptr()));
        start_with_system(&name, true, false);
        assert!(entry().is_some_and(|v| v.ends_with("\" --hidden")));
        start_with_system(&name, false, true);
        assert_eq!(entry(), None);
        assert!(memory() > 1 << 30);
        let _ = (still(), solid(), may_listen());
    }
}
