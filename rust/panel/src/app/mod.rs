//! The main program: it holds everything together, and nothing of it draws or listens itself.
#![allow(dead_code)]
pub mod brain;
pub mod cut;
pub mod desk;
pub mod desktop;
#[cfg(windows)]
pub mod dialog;
pub mod download;
pub mod drawings;
pub mod engine;
#[cfg(test)]
mod engine_tests;
pub mod eyes;
pub mod given;
pub mod hands;
pub mod keep;
pub mod key;
pub mod later;
pub mod live;
pub mod local;
pub mod opener;
#[cfg(windows)]
pub mod pane;
pub mod part;
#[cfg(windows)]
pub mod pc;
#[cfg(windows)]
pub mod plain;
pub mod ports;
#[cfg(windows)]
pub mod proof;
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
#[cfg(windows)]
pub mod whole;
#[cfg(windows)]
pub mod wic;

/// Started by Windows and not by the user: it waits in the tray.
pub const HIDDEN: &str = "--hidden";
/// The installer asks the Glyphs that is running to close, before it puts a new one in its place.
pub const QUIT: &str = "--quit";

/// Glyphs itself. `proof` is a folder for a test, which gets a profile of its own there.
#[cfg(windows)]
pub fn run(args: &[String], check: bool, proof: Option<&str>) -> Result<(), String> {
    use std::{path::PathBuf, sync::Arc};
    let has = |a: &str| args.iter().any(|b| b == a);
    let at = |k: &str| std::env::var_os(k).map(|d| PathBuf::from(d).join("Glyphs")).ok_or_else(|| format!("Windows does not say where {k} is."));
    let own = match proof {
        Some(p) => Some(PathBuf::from(p)),
        None => check.then(|| std::env::temp_dir().join(format!("glyphs-check-{}", std::process::id()))),
    };
    let (dir, heavy) = match &own {
        Some(d) => (d.clone(), d.clone()),
        None => (at("APPDATA")?, at("LOCALAPPDATA")?),
    };
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    if own.is_none() && (!shell::alone(&dir, args) || has(QUIT)) {
        return Ok(());
    }
    let helper = std::env::var_os("GLYPHS_HANDS").filter(|_| own.is_some()).map(PathBuf::from);
    let helper = helper.or_else(|| Some(std::env::current_exe().ok()?.parent()?.join("helper.exe"))).unwrap_or_default();
    let stand_in = proof.map(|_| Arc::new(proof::Proof::default()));
    let app = whole::App::new(whole::Options {
        dir: dir.clone(),
        heavy,
        real: own.is_none(),
        hidden: has(HIDDEN) || check,
        installer: setup::line_in(args),
        helper,
        sound: std::env::var("GLYPHS_SOUND").ok().filter(|_| own.is_some()),
        proof: stand_in.clone().or_else(|| check.then(Arc::default)),
    });
    let on = app.clone();
    shell::open(&dir, own.is_none(), move |n| on.news(n)).map_err(|e| e.message())?;
    app.start()?;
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
