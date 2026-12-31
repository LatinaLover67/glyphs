//! The main program: it holds everything together, and nothing of it draws or listens itself.
#![allow(dead_code)]
pub mod brain;
pub mod cut;
pub mod desk;
pub mod desktop;
pub mod dialog;
pub mod download;
pub mod drawings;
pub mod engine;
#[cfg(test)]
mod engine_tests;
pub mod eyes;
pub mod given;
pub mod hands;
pub mod home;
pub mod keep;
pub mod key;
pub mod later;
pub mod live;
pub mod local;
pub mod news;
#[cfg(unix)]
pub mod only;
pub mod opener;
pub mod pane;
pub mod part;
#[cfg(target_os = "linux")]
pub use crate::linux::{pc, plain, shell};
#[cfg(target_os = "macos")]
pub use crate::mac::{pc, plain, shell};
#[cfg(windows)]
pub mod pc;
#[cfg(windows)]
pub mod plain;
#[cfg(unix)]
pub mod pictures;
pub mod ports;
pub mod proof;
pub mod said;
pub mod server;
pub mod session;
pub mod setup;
#[cfg(windows)]
pub mod shell;
pub mod start;
pub mod steps;
pub mod trouble;
pub mod updater;
pub mod voice;
pub mod web;
pub mod whole;
#[cfg(windows)]
pub mod wic;

/// Started by Windows and not by the user: it waits in the tray.
pub const HIDDEN: &str = "--hidden";
/// The installer asks the Glyphs that is running to close, before it puts a new one in its place.
pub const QUIT: &str = "--quit";

/// The window with the first steps, as a program of its own.
#[cfg(unix)]
pub const WELCOME: &str = "welcome";

/// A key of the desktop that starts a command begins to listen with this, and ends it with the next one.
pub const TALK: &str = "--talk";

/// The number of one that broke down. This one takes its place.
const AFTER: &str = "--after=";
/// One that breaks down again so soon stays down.
const LONG_ENOUGH_S: u64 = 60;

/// A fault ends the whole program, so that nothing goes on half broken. Then it starts anew.
fn come_back(dir: &std::path::Path, pane: std::sync::Arc<pane::Pane>) {
    let (born, log) = (std::time::Instant::now(), dir.join("fault.txt"));
    std::panic::set_hook(Box::new(move |why| {
        eprintln!("{why}");
        let _ = std::fs::write(&log, format!("{}\n{why}\n", option_env!("GLYPHS_VERSION").unwrap_or_default()));
        if born.elapsed().as_secs() < LONG_ENOUGH_S {
            return;
        }
        if let Ok(me) = std::env::current_exe() {
            let mut c = std::process::Command::new(me);
            c.arg(format!("{AFTER}{}", std::process::id()));
            if !pane.was_visible() {
                c.arg(HIDDEN);
            }
            let _ = c.spawn();
        }
    }));
}

#[cfg(windows)]
fn wait_for(pid: u32) {
    use windows::Win32::{Foundation::CloseHandle, System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject}};
    // SAFETY: the handle is ours, and is closed.
    unsafe {
        if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(p, 10_000);
            let _ = CloseHandle(p);
        }
    }
}

#[cfg(unix)]
fn wait_for(pid: u32) {
    // SAFETY: with 0 it only asks whether it is there.
    let is = || unsafe { libc::kill(pid as i32, 0) } == 0;
    for _ in 0..500 {
        if !is() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// Where the settings are, and where the downloads. Only Windows has two places for that.
#[cfg(windows)]
fn folders() -> Result<(std::path::PathBuf, std::path::PathBuf), String> {
    let at = |k: &str| std::env::var_os(k).map(|d| std::path::PathBuf::from(d).join("Glyphs")).ok_or_else(|| format!("Windows does not say where {k} is."));
    Ok((at("APPDATA")?, at("LOCALAPPDATA")?))
}
#[cfg(target_os = "linux")]
fn folders() -> Result<(std::path::PathBuf, std::path::PathBuf), String> {
    let d = crate::linux::apps::place("XDG_CONFIG_HOME", ".config").join("Glyphs");
    Ok((d.clone(), d))
}

#[cfg(target_os = "macos")]
fn folders() -> Result<(std::path::PathBuf, std::path::PathBuf), String> {
    let d = pc::home().join("Library/Application Support/Glyphs");
    Ok((d.clone(), d))
}

/// What the window with the first steps has to know: where the settings are, and whether it is dark.
#[cfg(unix)]
pub fn welcome(run: impl FnOnce(&std::path::Path, bool) -> Result<(), String>) -> Result<(), String> {
    let dir = folders()?.0;
    let all: serde_json::Value = std::fs::read(dir.join("settings.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let dark = match all["theme"].as_str() {
        Some("dark") => true,
        Some("light") => false,
        _ => pc::is_dark(),
    };
    run(&dir, dark)
}

/// Glyphs itself. `proof` is a folder for a test, which gets a profile of its own there.
pub fn run(args: &[String], check: bool, proof: Option<&str>) -> Result<(), String> {
    use std::{path::PathBuf, sync::Arc};
    let has = |a: &str| args.iter().any(|b| b == a);
    let own = match proof {
        Some(p) => Some(PathBuf::from(p)),
        None => check.then(|| std::env::temp_dir().join(format!("glyphs-check-{}", std::process::id()))),
    };
    let (dir, heavy) = match &own {
        Some(d) => (d.clone(), d.clone()),
        None => folders()?,
    };
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let fell = args.iter().find_map(|a| a.strip_prefix(AFTER)?.parse().ok());
    if let Some(pid) = fell {
        wait_for(pid);
    }
    if own.is_none() && (!shell::alone(&dir, args) || has(QUIT)) {
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    let by_itself = shell::begin()?;
    #[cfg(not(target_os = "macos"))]
    let by_itself = false;
    let helper = std::env::var_os("GLYPHS_HANDS").filter(|_| own.is_some()).map(PathBuf::from);
    let me = std::env::current_exe().unwrap_or_default();
    let helper = helper.unwrap_or_else(|| if cfg!(windows) { me.with_file_name("helper.exe") } else { me });
    let stand_in = proof.map(|_| Arc::new(proof::Proof::default()));
    let app = whole::App::new(whole::Options {
        dir: dir.clone(),
        heavy,
        real: own.is_none(),
        hidden: has(HIDDEN) || check || by_itself,
        installer: setup::line_in(args),
        helper,
        sound: std::env::var("GLYPHS_SOUND").ok().filter(|_| own.is_some()),
        proof: stand_in.clone().or_else(|| check.then(Arc::default)),
    });
    let on = app.clone();
    shell::open(&dir, own.is_none(), move |n| on.news(n)).map_err(|e| e.to_string())?;
    app.start()?;
    #[cfg(target_os = "macos")]
    {
        let a = app.clone();
        shell::at_the_end(move || a.end());
    }
    if own.is_none() {
        come_back(&dir, app.pane.clone());
        #[cfg(target_os = "linux")]
        if std::env::var_os("APPIMAGE").is_some() {
            pc::add_to_menu();
        }
        if has(TALK) {
            app.news(news::News::Again(args.to_vec()));
        }
    }
    if fell.is_some() {
        app.live.say(live::Role::Notice, "Something went wrong, so Glyphs had to start again.", None, Vec::new());
    }
    let (ok, me) = (Arc::new(std::sync::atomic::AtomicBool::new(true)), app.clone());
    let went = ok.clone();
    if let Some(p) = stand_in {
        std::thread::spawn(move || {
            proof::listen(&p, &me);
            shell::quit();
        });
    } else if check {
        std::thread::spawn(move || {
            let (ok, said) = proof::check(&me);
            println!("{said:#}");
            went.store(ok, std::sync::atomic::Ordering::SeqCst);
            shell::quit();
        });
    }
    shell::run();
    app.end();
    if check {
        let _ = std::fs::remove_dir_all(&dir);
    }
    if ok.load(std::sync::atomic::Ordering::SeqCst) { Ok(()) } else { Err("Not everything works here.".into()) }
}
