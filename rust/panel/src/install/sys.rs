//! What installing needs from Windows itself.
use super::{
    job::{Entry, Places, System, within},
    parcel::Trouble,
};
use std::{
    ffi::OsStr,
    os::windows::{ffi::OsStrExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HWND},
        Storage::FileSystem::GetDiskFreeSpaceExW,
        System::{
            Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile, STGM},
            Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS},
            LibraryLoader::{FindResourceW, LoadResource, LockResource, SizeofResource},
            Registry::*,
            Threading::{CreateMutexW, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess},
        },
        UI::{
            Shell::{
                FOLDERID_Desktop, FOLDERID_LocalAppData, FOLDERID_Programs, FOLDERID_RoamingAppData, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog,
                IShellLinkW, KF_FLAG_DEFAULT, SHGetKnownFolderPath, SIGDN_FILESYSPATH, SLGP_RAWPATH, ShellLink,
            },
            WindowsAndMessaging::{MB_ICONINFORMATION, MESSAGEBOX_STYLE, MessageBoxW, IDYES, MB_SETFOREGROUND},
        },
    },
    core::{GUID, HSTRING, Interface, PCWSTR, PWSTR, w},
};

const UNINSTALLS: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\";
const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
/// CREATE_NO_WINDOW
pub const NO_WINDOW: u32 = 0x0800_0000;

pub struct Windows;

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain([0]).collect()
}
fn said(e: windows::core::Error) -> Trouble {
    Trouble::Said(e.message())
}

/// A text in the registry of this user, or of the whole computer.
pub fn text(hive: HKEY, key: &HSTRING, name: &HSTRING) -> Option<String> {
    let mut b = [0u16; 2048];
    let mut size = size_of_val(&b) as u32;
    // SAFETY: it writes at most as much as there is room for, and says how much that was.
    unsafe { RegGetValueW(hive, key, name, RRF_RT_REG_SZ, None, Some(b.as_mut_ptr().cast()), Some(&mut size)) }.is_ok().then(|| String::from_utf16_lossy(&b[..(size as usize / 2).saturating_sub(1)]))
}

fn known(id: &GUID) -> Option<PathBuf> {
    // SAFETY: Windows gives a text away, which is read once and freed.
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0.cast()));
        s.map(Into::into)
    }
}

pub fn places() -> Option<Places> {
    Some(Places {
        data: known(&FOLDERID_RoamingAppData)?.join("Glyphs"),
        big: known(&FOLDERID_LocalAppData)?.join("Glyphs"),
        programs: known(&FOLDERID_Programs)?,
        desktop: known(&FOLDERID_Desktop)?,
    })
}

/// Every thread that makes shortcuts or shows a window for choosing needs this once.
pub fn com() {
    // SAFETY: a plain call. That it was done already is fine.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
}

/// What was packed into this very file.
pub fn parcel() -> Option<&'static [u8]> {
    // SAFETY: a resource stays where it is for as long as the program runs.
    unsafe {
        let r = FindResourceW(None, w!("PARCEL"), PCWSTR(10 as *const u16)); // RT_RCDATA
        if r.is_invalid() {
            return None;
        }
        let at = LockResource(LoadResource(None, r).ok()?);
        (!at.is_null()).then(|| std::slice::from_raw_parts(at.cast(), SizeofResource(None, r) as usize))
    }
}

/// Windows 11 still calls itself Windows 10 in the registry. The build number tells them apart.
pub fn windows() -> &'static str {
    let build = text(HKEY_LOCAL_MACHINE, &HSTRING::from("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"), &HSTRING::from("CurrentBuildNumber"));
    match build.and_then(|b| b.parse().ok()).unwrap_or(0) {
        22000.. => "Windows 11",
        10240.. => "Windows 10",
        _ => "Windows",
    }
}

fn link() -> windows::core::Result<IShellLinkW> {
    // SAFETY: a plain call.
    unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }
}

fn exe_of(id: u32) -> Option<PathBuf> {
    // SAFETY: the handle is ours and is closed, and the text has the room that is stated.
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?;
        let (mut b, mut n) = ([0u16; 2048], 2048);
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        ok.then(|| String::from_utf16_lossy(&b[..n as usize]).into())
    }
}

impl System for Windows {
    fn free(&self, folder: &Path) -> Option<u64> {
        let root: String = folder.to_string_lossy().chars().take(2).chain(['\\']).collect();
        let mut free = 0;
        // SAFETY: it only writes that number.
        unsafe { GetDiskFreeSpaceExW(&HSTRING::from(root), Some(&mut free), None, None) }.ok().map(|()| free)
    }

    fn link(&self, at: &Path, target: &Path, about: &str) -> Result<(), Trouble> {
        // SAFETY: the texts outlive the calls.
        unsafe {
            let l = link().map_err(said)?;
            l.SetPath(&HSTRING::from(target.as_os_str())).map_err(said)?;
            l.SetWorkingDirectory(&HSTRING::from(target.parent().unwrap_or(target).as_os_str())).map_err(said)?;
            l.SetDescription(&HSTRING::from(about)).map_err(said)?;
            l.cast::<IPersistFile>().and_then(|f| f.Save(&HSTRING::from(at.as_os_str()), true)).map_err(said)
        }
    }

    fn target(&self, at: &Path) -> Option<PathBuf> {
        let mut b = [0u16; 1024];
        // SAFETY: it writes no more than there is room for.
        unsafe {
            let l = link().ok()?;
            l.cast::<IPersistFile>().and_then(|f| f.Load(&HSTRING::from(at.as_os_str()), STGM(0))).ok()?;
            // As it was written down.
            l.GetPath(&mut b, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32).ok()?;
        }
        Some(String::from_utf16_lossy(&b[..b.iter().position(|&u| u == 0)?]).into())
    }

    fn entry(&self, key: &str) -> Option<Entry> {
        let get = |name: &str| text(HKEY_CURRENT_USER, &HSTRING::from(format!("{UNINSTALLS}{key}")), &HSTRING::from(name));
        Some(Entry { folder: get("InstallLocation").filter(|f| !f.is_empty())?.into(), version: get("DisplayVersion").unwrap_or_default(), size: 0 })
    }

    fn list(&self, key: &str, e: &Entry) -> Result<(), Trouble> {
        let at = HSTRING::from(format!("{UNINSTALLS}{key}"));
        let exe = e.folder.join(super::job::EXE);
        let remove = format!("\"{}\" --uninstall", exe.display());
        let day = chrono::Local::now().format("%Y%m%d").to_string();
        let texts = [
            ("DisplayName", key.to_owned()),
            ("DisplayVersion", e.version.clone()),
            ("DisplayIcon", exe.display().to_string()),
            ("Publisher", "Glyphs".into()),
            ("InstallLocation", e.folder.display().to_string()),
            ("InstallDate", day),
            ("QuietUninstallString", format!("{remove} --quiet")),
            ("UninstallString", remove),
        ];
        for (name, v) in texts {
            let v = wide(OsStr::new(&v));
            // SAFETY: the text outlives the call, and the size is its own.
            unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &at, &HSTRING::from(name), REG_SZ.0, Some(v.as_ptr().cast()), size_of_val(&v[..]) as u32) }.ok().map_err(said)?;
        }
        for (name, v) in [("EstimatedSize", (e.size >> 10) as u32), ("NoModify", 1), ("NoRepair", 1)] {
            // SAFETY: the number outlives the call.
            unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &at, &HSTRING::from(name), REG_DWORD.0, Some((&raw const v).cast()), 4) }.ok().map_err(said)?;
        }
        Ok(())
    }

    fn unlist(&self, key: &str) {
        if !key.is_empty() && !key.contains('\\') {
            // SAFETY: a plain call.
            let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(format!("{UNINSTALLS}{key}"))) };
        }
    }

    fn forget(&self, exe: &Path) {
        let exe = exe.to_string_lossy().to_lowercase();
        // SAFETY: the texts have the room that is stated, and the key is closed.
        unsafe {
            let mut key = HKEY::default();
            if RegOpenKeyExW(HKEY_CURRENT_USER, RUN, None, KEY_READ | KEY_SET_VALUE, &mut key).is_err() {
                return;
            }
            let mut ours = Vec::new();
            for i in 0.. {
                let (mut b, mut n) = ([0u16; 512], 512);
                if RegEnumValueW(key, i, Some(PWSTR(b.as_mut_ptr())), &mut n, None, None, None, None).is_err() {
                    break;
                }
                let name = HSTRING::from_wide(&b[..n as usize]);
                if text(HKEY_CURRENT_USER, &HSTRING::from_wide(RUN.as_wide()), &name).is_some_and(|v| v.to_lowercase().contains(&exe)) {
                    ours.push(name);
                }
            }
            for name in ours {
                let _ = RegDeleteValueW(key, &name);
            }
            let _ = RegCloseKey(key);
        }
    }

    fn quit(&self, exe: &Path) {
        let Ok(mut c) = Command::new(exe).arg(crate::app::QUIT).current_dir(std::env::temp_dir()).spawn() else { return };
        let since = Instant::now();
        while since.elapsed() < Duration::from_secs(6) && matches!(c.try_wait(), Ok(None)) {
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn running(&self, folder: &Path) -> Vec<u32> {
        let (mut all, me) = (Vec::new(), std::process::id());
        // SAFETY: the handle is ours and is closed, and the entry says how large it is.
        unsafe {
            let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return all };
            let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut more = Process32FirstW(s, &mut e).is_ok();
            while more {
                let id = e.th32ProcessID;
                if id != me && exe_of(id).is_some_and(|f| within(&f, folder)) {
                    all.push(id);
                }
                more = Process32NextW(s, &mut e).is_ok();
            }
            let _ = CloseHandle(s);
        }
        all
    }

    fn kill(&self, id: u32) {
        // SAFETY: the handle is ours and is closed.
        unsafe {
            if let Ok(p) = OpenProcess(PROCESS_TERMINATE, false, id) {
                let _ = TerminateProcess(p, 1);
                let _ = CloseHandle(p);
            }
        }
    }
}

/// Whether this is the only one with that name. It stays so until the program ends.
pub fn alone(name: &str) -> bool {
    // SAFETY: the text outlives the call, and the handle is meant to stay.
    unsafe { CreateMutexW(None, false, &HSTRING::from(name)).is_err() || GetLastError() != ERROR_ALREADY_EXISTS }
}

/// Lets the user choose a folder. It comes back when that is over.
pub fn choose(owner: isize) -> Option<String> {
    com();
    // SAFETY: the text is read once and freed.
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetOptions(d.GetOptions().ok()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        d.SetTitle(w!("Where should Glyphs go?")).ok()?;
        d.Show(Some(HWND(owner as *mut _))).ok()?;
        let name = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = name.to_string().ok();
        CoTaskMemFree(Some(name.0.cast()));
        s
    }
}

/// A plain message, or a question. True means yes.
pub fn message(text: &str, how: MESSAGEBOX_STYLE) -> bool {
    // SAFETY: the texts outlive the call.
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("Glyphs"), how | MB_ICONINFORMATION | MB_SETFOREGROUND) == IDYES }
}

/// Takes away the copy that did the removing, once it has ended. Nothing but such a copy.
pub fn leave() {
    let Some(here) = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.to_owned())) else { return };
    let temp = std::env::temp_dir();
    if !within(&here, &temp) || !here.file_name().is_some_and(|n| n.to_string_lossy().starts_with("Glyphs-")) {
        return;
    }
    let cmd = std::env::var_os("SystemRoot").map_or("C:\\Windows".into(), PathBuf::from).join("System32\\cmd.exe");
    let _ = Command::new(cmd).raw_arg(format!("/d /c ping -n 4 127.0.0.1 >nul & rd /s /q \"{}\"", here.display())).creation_flags(NO_WINDOW).current_dir(temp).spawn();
}
