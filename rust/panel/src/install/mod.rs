//! Installs Glyphs, and takes it off again. It is the app's own program: with a parcel in it, it is the installer that is
//! downloaded as Glyphs.exe, and with `--uninstall` it removes the app it belongs to. After installing it lets the user
//! choose the colour and the key to talk, connects Claude and gets the voice, so that nothing is left to set up.
//!
//!   --quiet          no window; the exit code says whether it worked
//!   --folder=...     where to
//!   --again=hidden   with --quiet: starts Glyphs afterwards, in the tray (or =shown). Glyphs updates itself this way.
//!   --log=file       with --quiet: what went wrong
//! For tests: --apart=folder --key=name (leave the real one and its settings alone), --start=program|arguments (started in
//! place of the installed app), --theme=dark, --for=seconds --at=x,y (show the window without taking the keyboard).
mod flow;
mod job;
#[cfg(windows)]
mod line;
pub mod parcel;
#[cfg(windows)]
mod sys;
mod view;
#[cfg(windows)]
mod window;

use std::path::Path;

/// The same text as on the website. It is in this file, so it can be read without a connection.
const POLICY: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/privacy.txt"));

/// `pack <folder> <version> <file>`: what goes into the installer.
pub fn pack(args: &[String]) -> Result<(), String> {
    let [folder, version, out] = args else { return Err("pack <folder> <version> <file>".into()) };
    let all = parcel::pack(Path::new(folder), version).map_err(|e| e.to_string())?;
    println!("{} bytes", all.len());
    std::fs::write(out, all).map_err(|e| e.to_string())
}

/// Nothing is done, only shown.
struct Nowhere;
impl job::System for Nowhere {
    fn free(&self, _: &Path) -> Option<u64> {
        None
    }
    fn link(&self, _: &Path, _: &Path, _: &str) -> Result<(), parcel::Trouble> {
        Ok(())
    }
    fn target(&self, _: &Path) -> Option<std::path::PathBuf> {
        None
    }
    fn entry(&self, _: &str) -> Option<job::Entry> {
        None
    }
    fn list(&self, _: &str, _: &job::Entry) -> Result<(), parcel::Trouble> {
        Ok(())
    }
    fn unlist(&self, _: &str) {}
    fn forget(&self, _: &Path) {}
    fn quit(&self, _: &Path) {}
    fn running(&self, _: &Path) -> Vec<u32> {
        Vec::new()
    }
    fn kill(&self, _: u32) {}
}

#[cfg(unix)]
pub use {
    flow::{Flow, Todo},
    view::{H, ROOM, W},
};
#[cfg(target_os = "linux")]
pub use view::ROUND;
/// The pages for the first start, where another program has installed it. `dir` has the settings.
#[cfg(unix)]
pub fn first(dir: &Path, k: f32, dark: bool) -> Flow {
    let job = job::Job::new(std::sync::Arc::new(Nowhere), job::Places { data: dir.into(), ..Default::default() }, dir.into());
    let motion = job.setting("motion").unwrap_or_default();
    view::quiet(motion == "off" || motion == "system" && crate::app::pc::still());
    let about = flow::About { version: env!("CARGO_PKG_VERSION").into(), size: 0, present: None, removing: false, first: true, windows: "" };
    Flow::new(view::View::new(k, dark, false, POLICY), job, about)
}

/// `pages <folder> <scale> <dark|light> [removing]`: every page as a picture.
pub fn pages(args: &[String]) -> Result<(), String> {
    let [to, scale, dark, more @ ..] = args else { return Err("pages <folder> <scale> <dark|light> [removing]".into()) };
    let job = job::Job::new(std::sync::Arc::new(Nowhere), job::Places::default(), "C:\\Users\\You\\AppData\\Local\\Programs\\Glyphs".into());
    let view = view::View::new(scale.parse().map_err(|_| "that is no scale")?, dark == "dark", true, POLICY);
    let about = flow::About { version: env!("CARGO_PKG_VERSION").into(), size: 30 << 20, present: None, removing: !more.is_empty(), first: false, windows: "Windows 11" };
    flow::pictures(flow::Flow::new(view, job, about), Path::new(to))
}

/// This is the installer, or is meant to remove.
#[cfg(windows)]
pub fn wanted(args: &[String]) -> bool {
    args.iter().any(|a| a == REMOVE) || sys::parcel().is_some()
}
#[cfg(windows)]
const REMOVE: &str = "--uninstall";

#[cfg(windows)]
pub fn run(args: &[String]) -> Result<(), String> {
    let given = |name: &str| args.iter().find_map(|a| a.strip_prefix("--")?.strip_prefix(name)?.strip_prefix('='));
    let quiet = args.iter().any(|a| a == "--quiet");
    let done = start(args, &given, quiet);
    if args.iter().any(|a| a == REMOVE) && given("folder").is_some() {
        sys::leave();
    }
    match done {
        Err(parcel::Trouble::Said(why)) => {
            if !quiet {
                sys::message(&why, Default::default());
            } else if let Some(log) = given("log") {
                let _ = std::fs::write(log, &why);
            }
            Err(why)
        }
        Err(parcel::Trouble::Stopped) => Err("Stopped".into()),
        Ok(()) => Ok(()),
    }
}

#[cfg(windows)]
fn start<'a>(args: &'a [String], given: &impl Fn(&str) -> Option<&'a str>, quiet: bool) -> Result<(), parcel::Trouble> {
    use job::Job;
    use parcel::{Parcel, Trouble};
    use std::{path::PathBuf, process::Command, sync::Arc};
    let has = |a: &str| args.iter().any(|b| b == a);
    let removing = has(REMOVE);
    let here = std::env::current_exe()?;
    let mut places = sys::places().ok_or("Windows does not say where your folders are.")?;
    let home = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or(places.big.with_file_name("")).join("Programs").join(job::APP);
    if let Some(apart) = given("apart").map(PathBuf::from) {
        places = job::Places { data: apart.join("data"), big: apart.join("big"), desktop: apart.join("Desktop"), programs: apart };
    }
    let mut job = Job::new(Arc::new(sys::Windows), places, home);
    job.apart = given("apart").is_some();
    if let Some(key) = given("key") {
        job.key = key.into();
    }
    let parcel: Option<&'static Parcel> = match sys::parcel().filter(|_| !removing) {
        Some(p) => Some(Box::leak(Box::new(Parcel::read(p)?))),
        None => None,
    };
    let present = if removing { None } else { job.present() };
    if removing {
        job.folder = here.parent().unwrap_or(&here).into();
    }
    if let Some(f) = given("folder") {
        job.folder = job::tidy(f)?;
    }
    (job.desktop, job.everything) = (has("--desktop"), has("--everything"));

    // A program cannot remove itself, so a copy of it does.
    if removing && given("folder").is_none() {
        let temp = std::env::temp_dir().join(format!("Glyphs-{}", line::name()));
        std::fs::create_dir_all(&temp)?;
        let copy = temp.join(job::EXE);
        std::fs::copy(&here, &copy)?;
        crate::app::shell::let_forward(u32::MAX);
        // Nobody can wait for it here: this program lies in the folder that has to go.
        Command::new(copy).args(args).arg(format!("--folder={}", job.folder.display())).current_dir(temp).spawn()?;
        return Ok(());
    }

    let name = format!("{}{}", if removing { "Glyphs.Remove" } else { "Glyphs.Setup" }, if job.apart { &job.key } else { "" });
    if !sys::alone(&name) {
        if quiet {
            return Err("Another Glyphs installer is open.".into());
        }
        window::other();
        return Ok(());
    }
    let start = given("start").map(|s| s.split_once('|').unwrap_or((s, ""))).map(|(exe, more)| (exe.to_owned(), more.split_whitespace().map(str::to_owned).collect::<Vec<_>>()));
    if quiet {
        sys::com();
        let done = match parcel {
            _ if removing => job.remove(None),
            Some(p) => job.install(p),
            None => Ok(()),
        };
        // Whatever came of it, the user has a Glyphs that runs.
        if let Some(how) = given("again") {
            let (exe, more) = start.unwrap_or((job.folder.join(job::EXE).to_string_lossy().into_owned(), Vec::new()));
            if (!job.apart || given("start").is_some()) && Path::new(&exe).exists() {
                let mut c = Command::new(&exe);
                c.args(more).args((how == "hidden").then_some(crate::app::HIDDEN));
                c.current_dir(Path::new(&exe).parent().unwrap_or(&here)).spawn()?;
            }
        }
        return done;
    }
    if crate::tools::read_aloud() {
        return aloud(job, parcel, present, removing);
    }

    let motion = job.setting("motion").unwrap_or_default();
    // As in the app: things move unless the user has said there that they should not.
    view::quiet(motion == "off" || motion == "system" && crate::app::pc::still());
    let dark = match given("theme").map(str::to_owned).or(job.setting("theme")).as_deref() {
        Some("dark") => true,
        Some("light") => false,
        _ => crate::app::pc::is_dark(),
    };
    let how = window::How {
        start,
        seconds: given("for").and_then(|s| s.parse().ok()),
        at: given("at").and_then(|a| a.split_once(',')).and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?))),
    };
    let about = flow::About { version: parcel.map_or(String::new(), |p| p.version.clone()), size: parcel.map_or(0, Parcel::size), present, removing, first: false, windows: sys::windows() };
    window::run(if removing { "Remove Glyphs" } else { "Glyphs" }, how, parcel, move |k, glass| flow::Flow::new(view::View::new(k, dark, glass, POLICY), job, about)).map_err(|e| Trouble::Said(e.message()))
}

/// For whoever has the screen read to them: what is only drawn says nothing to a screen reader, and these windows do.
#[cfg(windows)]
fn aloud(mut job: job::Job, parcel: Option<&'static parcel::Parcel>, present: Option<String>, removing: bool) -> Result<(), parcel::Trouble> {
    use windows::Win32::UI::WindowsAndMessaging::{MB_OK, MB_YESNO};
    sys::com();
    let Some(p) = parcel.filter(|_| !removing) else {
        if sys::message("Uninstall Glyphs? It is closed and taken off this computer. Your settings stay, in case you come back.", MB_YESNO) {
            job.remove(None)?;
            sys::message("Glyphs is gone.", MB_OK);
        }
        return Ok(());
    };
    let ask = match &present {
        None => format!("Install Glyphs {}? It sees your screen and does things for you, with your own mouse and keyboard. The privacy policy is at getglyphs.vercel.app/privacy.", p.version),
        Some(old) if *old == p.version => format!("Glyphs {old} is installed. Repair it? Your settings stay as they are. To remove it, use the installed apps in the settings of Windows."),
        Some(old) => format!("Glyphs {old} is installed. Replace it with version {}? Your settings stay as they are.", p.version),
    };
    if !sys::message(&ask, MB_YESNO) {
        return Ok(());
    }
    let same = present.as_ref() == Some(&p.version);
    if present.is_some() { job.repair(p, same)? } else { job.install(p)? }
    // It sets up the rest itself, in a window that can be read aloud.
    if sys::message("Glyphs is installed. It waits beside the clock. Open it now?", MB_YESNO) {
        crate::app::shell::let_forward(u32::MAX);
        std::process::Command::new(job.folder.join(job::EXE)).current_dir(&job.folder).spawn()?;
    }
    Ok(())
}
