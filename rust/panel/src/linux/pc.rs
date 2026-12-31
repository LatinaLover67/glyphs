//! What the system itself is asked: volume, folders, the lock, what is installed, and to open something.
use super::{
    access,
    apps::{self, home, place},
    bus::{Bus, SOON, V},
};
use crate::{app::opener::App, mind::quick::System};
use serde_json::Value;
use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

type Said = Result<(String, Option<System>), String>;

/// One of the user's own folders. A file says where they are, in whatever language they are named.
pub fn folder(which: &str) -> Option<PathBuf> {
    let (key, usual) = match which {
        "desktop" => ("DESKTOP", "Desktop"),
        "documents" => ("DOCUMENTS", "Documents"),
        "downloads" => ("DOWNLOAD", "Downloads"),
        "music" => ("MUSIC", "Music"),
        "pictures" => ("PICTURES", "Pictures"),
        "videos" => ("VIDEOS", "Videos"),
        _ => return Some(home()),
    };
    let text = std::fs::read_to_string(place("XDG_CONFIG_HOME", ".config").join("user-dirs.dirs")).unwrap_or_default();
    Some(in_list(&text, key, &home()).unwrap_or_else(|| home().join(usual)))
}

fn in_list(text: &str, key: &str, home: &Path) -> Option<PathBuf> {
    let line = text.lines().find_map(|l| l.trim().strip_prefix("XDG_")?.strip_prefix(key)?.strip_prefix("_DIR="))?;
    let path = line.trim().trim_matches('"');
    Some(match path.strip_prefix("$HOME") {
        Some(rest) => home.join(rest.trim_start_matches('/')),
        None => PathBuf::from(path),
    })
    .filter(|p| p.is_absolute())
}

/// What a small program of the system says, if it is there.
pub fn said(name: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(name).args(args).env("LC_ALL", "C").stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_owned())
}

// ---- What the system can be told ------------------------------------------------------------------------------------

/// PulseAudio's program. PipeWire answers to it as well.
fn sound(what: &str, more: &[&str]) -> Result<String, String> {
    let args: Vec<&str> = [what, "@DEFAULT_SINK@"].iter().chain(more).copied().collect();
    said("pactl", &args).ok_or_else(|| "The sound of this computer did not answer. It needs the program \"pactl\".".into())
}
fn level(said: &str) -> u32 {
    said.split('%').next().and_then(|s| s.rsplit(|c: char| !c.is_ascii_digit()).next()?.parse().ok()).unwrap_or(0)
}
fn is_mute() -> Result<bool, String> {
    Ok(sound("get-sink-mute", &[])?.to_lowercase().ends_with("yes"))
}

pub fn system(what: &System) -> Said {
    match what {
        System::Volume { to } => {
            let back = System::Volume { to: level(&sound("get-sink-volume", &[])?) };
            sound("set-sink-volume", &[&format!("{}%", to.min(&100))])?;
            // Nobody asks for a volume in order to hear nothing.
            if *to > 0 && is_mute()? {
                sound("set-sink-mute", &["0"])?;
            }
            Ok((format!("The volume is at {to}%."), Some(back)))
        }
        System::Mute { on } => {
            let said = if *on { "The sound is off.".into() } else { format!("The sound is on, at {}%.", level(&sound("get-sink-volume", &[])?)) };
            if is_mute()? == *on {
                return Ok((said, None));
            }
            sound("set-sink-mute", &[if *on { "1" } else { "0" }])?;
            Ok((said, Some(System::Mute { on: !on })))
        }
        System::Dark { .. } => Err("Every Linux desktop has its own switch for that. Ask me to find it in the settings.".into()),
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
        System::Lock => said("loginctl", &["lock-session"]).map(|_| ("Locked.".into(), None)).ok_or_else(|| "The system did not lock the screen.".into()),
    }
}

// ---- What is there, and opening it ------------------------------------------------------------------------------------

pub fn installed() -> Vec<App> {
    apps::installed().into_iter().map(|e| App { name: e.name, id: e.id }).collect()
}

/// It goes on when Glyphs ends, and says nothing here.
fn begin(name: impl AsRef<OsStr>, args: &[String]) -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    let mut c = Command::new(name);
    c.args(args).current_dir(home()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0);
    // Meant for this program only.
    for v in ["APPIMAGE", "APPDIR", "ARGV0", "OWD"] {
        c.env_remove(v);
    }
    let mut child = c.spawn().map_err(|e| e.to_string())?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// The command comes from the file of the program itself, never from Claude, and goes through no shell.
fn begin_entry(file: &str, more: Option<&str>) -> Result<(), String> {
    let e = apps::at(file).ok_or("It does not say how it is started.")?;
    let args: Vec<String> = e.command[1..].iter().cloned().chain(more.map(Into::into)).collect();
    begin(&e.command[0], &args)
}
pub fn start(a: &App) -> Result<(), String> {
    begin_entry(&a.id, None)
}

/// Hands an address or a folder to whatever the desktop uses for it.
pub fn open(what: &str) -> Result<(), String> {
    ["xdg-open", "gio"].iter().find_map(|p| if *p == "gio" { begin(p, &["open".into(), what.into()]) } else { begin(p, &[what.into()]) }.ok()).ok_or_else(|| "It needs the program \"xdg-open\".".into())
}
pub fn open_folder(which: &str) -> Result<(), String> {
    let path = folder(which).filter(|p| p.is_dir()).ok_or("That folder is not there.")?;
    open(&path.to_string_lossy())
}

/// The file that starts it.
pub fn browser(name: &str) -> Option<PathBuf> {
    apps::browser(name, &apps::installed()).map(|e| e.id.into())
}
pub fn start_browser(file: &Path, url: &str) -> Result<(), String> {
    begin_entry(&file.to_string_lossy(), Some(url))
}

// ---- How things are -------------------------------------------------------------------------------------------------

/// What the desktop answers to all programs about the looks of things.
fn setting(space: &str, key: &str) -> Option<V> {
    const PORTAL: &str = "org.freedesktop.portal.Desktop";
    let bus = Bus::shared()?;
    bus.ask(PORTAL, "/org/freedesktop/portal/desktop", "org.freedesktop.portal.Settings", "Read", &[space.into(), key.into()], SOON)?.into_iter().next().map(|v| v.bare().clone())
}

pub fn is_dark() -> bool {
    match setting("org.freedesktop.appearance", "color-scheme").map(|v| v.number() as u32) {
        Some(1) => true,
        Some(2) => false,
        // The desktop has no opinion, or cannot be asked. Then the name of the theme says it.
        _ => theme().is_some_and(|t| t.to_lowercase().contains("dark")),
    }
}
fn theme() -> Option<String> {
    if let Ok(t) = std::env::var("GTK_THEME") {
        return Some(t);
    }
    let file = std::fs::read_to_string(place("XDG_CONFIG_HOME", ".config").join("gtk-3.0/settings.ini")).unwrap_or_default();
    let line = |key: &str| file.lines().find_map(|l| l.trim().strip_prefix(key)?.trim_start().strip_prefix('=').map(|v| v.trim().to_owned()));
    if line("gtk-application-prefer-dark-theme").is_some_and(|v| v == "1" || v == "true") {
        return Some("dark".into());
    }
    said("gsettings", &["get", "org.gnome.desktop.interface", "gtk-theme"]).filter(|t| !t.is_empty()).or_else(|| line("gtk-theme-name"))
}

/// The user has told the desktop that nothing should move.
pub fn still() -> bool {
    setting("org.gnome.desktop.interface", "enable-animations") == Some(V::B(false))
}
/// The user needs strong contrasts.
pub fn solid() -> bool {
    setting("org.freedesktop.appearance", "contrast").is_some_and(|v| v.number() as u32 == 1)
}
/// There is no such switch here.
pub fn may_listen() -> bool {
    true
}

/// Opens a file of plain words to be changed.
pub fn write_in(file: &Path) -> Result<(), String> {
    open(&file.to_string_lossy())
}
/// What the desktop has to allow, for the settings. An X server asks for nothing.
pub fn permissions() -> Vec<Value> {
    access::list()
}
/// The button for one of them. What comes back takes the place of the list for now.
pub fn allow(id: &str) -> Result<Option<Value>, String> {
    Ok(Some(access::allow(id).into()))
}

/// In bytes.
pub fn memory() -> u64 {
    let text = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    text.lines().find_map(|l| l.strip_prefix("MemTotal:")?.split_whitespace().next()?.parse::<u64>().ok()).unwrap_or(0) * 1024
}

// ---- Starting with the computer, and the menu -------------------------------------------------------------------------

/// The name of its file.
pub const ENTRY: &str = "glyphs";
const HEAD: &str = "[Desktop Entry]\nType=Application\nName=Glyphs\n";

/// The way the specification wants it: in quotes, with these four characters marked, and a percent sign twice.
fn exec(path: &Path) -> String {
    let marked: String = path.to_string_lossy().chars().flat_map(|c| if "\"`$\\".contains(c) { vec!['\\', c] } else if c == '%' { vec!['%', '%'] } else { vec![c] }).collect();
    format!("\"{marked}\"")
}

/// What the system starts this app with: the command that came with it, or an AppImage, which unpacks itself somewhere
/// else each time.
pub fn own_program() -> PathBuf {
    if let Some(p) = std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|p| p.is_absolute()) {
        return p;
    }
    let me = std::env::current_exe().unwrap_or_default();
    if me == Path::new("/opt/Glyphs/Glyphs") && Path::new("/usr/bin/glyphs").exists() { "/usr/bin/glyphs".into() } else { me }
}

fn autostart(name: &str) -> PathBuf {
    place("XDG_CONFIG_HOME", ".config").join("autostart").join(format!("{name}.desktop"))
}

/// Adds Glyphs to what starts with the computer, or takes it off again: a file in a folder that every desktop looks
/// through. One that is there stays as it is, unless the user has just used the switch: they may have turned it off in
/// the settings of their desktop, and that counts too.
pub fn start_with_system(name: &str, on: bool, asked: bool) {
    let (file, line) = (autostart(name), format!("Exec={}", exec(&own_program())));
    let text = std::fs::read_to_string(&file).unwrap_or_default();
    let off = text.lines().any(|l| matches!(l.trim(), "Hidden=true" | "X-GNOME-Autostart-enabled=false"));
    if (text.contains(&line) && !off) == on && !(asked && on) {
        return;
    }
    if on && off && !asked && text.contains(&line) {
        return;
    }
    if on {
        write(&file, format!("{HEAD}{line} --hidden\nIcon=glyphs\nX-GNOME-Autostart-enabled=true\n").as_bytes());
    } else {
        let _ = std::fs::remove_file(file);
    }
}

fn write(file: &Path, what: &[u8]) {
    let _ = std::fs::create_dir_all(file.parent().unwrap_or(file)).and_then(|()| std::fs::write(file, what));
}

fn in_menu() -> [PathBuf; 2] {
    let data = place("XDG_DATA_HOME", ".local/share");
    [data.join("applications/glyphs.desktop"), data.join("icons/hicolor/512x512/apps/glyphs.png")]
}
/// Puts an AppImage into the menu of programs. A package does that by itself.
pub fn add_to_menu() {
    let [entry, icon] = in_menu();
    let text = format!("{HEAD}Comment=An assistant that sees your screen and works alongside you\nExec={}\nIcon=glyphs\nStartupWMClass=Glyphs\nCategories=Utility;\n", exec(&own_program()));
    if std::fs::read_to_string(&entry).is_ok_and(|t| t == text) {
        return;
    }
    write(&icon, include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/icon.png")));
    write(&entry, text.as_bytes());
}
pub fn remove_from_menu() {
    for f in in_menu() {
        let _ = std::fs::remove_file(f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_have_names_in_every_language() {
        let text = "# a note\nXDG_DESKTOP_DIR=\"$HOME/Schreibtisch\"\nXDG_DOWNLOAD_DIR=\"/data/Downloads\"\nXDG_MUSIC_DIR=\"nowhere\"\n";
        let f = |k| in_list(text, k, Path::new("/home/pat"));
        assert_eq!((f("DESKTOP"), f("DOWNLOAD"), f("MUSIC"), f("VIDEOS")), (Some("/home/pat/Schreibtisch".into()), Some("/data/Downloads".into()), None, None));
    }

    #[test]
    fn what_programs_say_is_understood() {
        assert_eq!(level("Volume: front-left: 42598 /  65% / -11.23 dB,   front-right: 42598 /  65%"), 65);
        assert_eq!((level("nothing"), exec(Path::new("/a b/$x%.AppImage"))), (0, "\"/a b/\\$x%%.AppImage\"".into()));
        assert!(memory() > 1 << 28);
    }

    #[test]
    fn it_starts_with_the_system_unless_the_user_said_otherwise() {
        let name = format!("glyphs-test-{}", std::process::id());
        let file = autostart(&name);
        start_with_system(&name, true, false);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains(" --hidden\n"), "{text}");
        // Turned off in the settings of the desktop.
        std::fs::write(&file, text.replace("enabled=true", "enabled=false")).unwrap();
        start_with_system(&name, true, false);
        assert!(std::fs::read_to_string(&file).unwrap().contains("enabled=false"));
        start_with_system(&name, true, true);
        assert!(std::fs::read_to_string(&file).unwrap().contains("enabled=true"));
        start_with_system(&name, false, true);
        assert!(!file.exists());
    }
}
