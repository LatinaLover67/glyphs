//! Glyphs' installer for Linux. It finds out which Linux this is, gets the package for it, and has the system install it.
//! scripts/linux-installer.mjs makes one file out of it that runs on both kinds of chips.
#[allow(dead_code)]
#[path = "../../panel/src/paint.rs"]
mod paint;
#[allow(dead_code)]
#[path = "../../panel/src/text.rs"]
mod text;

/// The tests of the shared parts look for the icons there.
#[cfg(test)]
mod panel {
    pub use crate::view::ICONS;
}

mod get;
mod put;
mod system;
mod view;
mod window;

use get::Source;
use std::{
    io::{IsTerminal, Write},
    process::ExitCode,
};
use system::System;

/// Without a window: in a terminal, or for scripts.
fn in_text(system: &System, from: &Source, sure: bool) -> Result<(), String> {
    println!("Glyphs for Linux\nYou're on {} ({}).", system.name, system.arch);
    if !sure {
        print!("Install Glyphs? [Y/n] ");
        std::io::stdout().flush().ok();
        let mut said = String::new();
        std::io::stdin().read_line(&mut said).map_err(|e| e.to_string())?;
        if !matches!(said.trim().to_lowercase().as_str(), "" | "y" | "yes") {
            return Err("Nothing was changed.".into());
        }
    }
    let mut shown = 0;
    let program = put::install(system, from, true, &mut |news| {
        match news {
            put::Step::Getting { done, total } => {
                let part = done * 10 / total.max(1);
                if part > shown {
                    shown = part;
                    println!("Downloaded {} of {} MB", done / 1_000_000, total / 1_000_000);
                }
            }
            put::Step::Putting => println!("Installing"),
        }
        true
    })?;
    println!("Glyphs is installed. Open it from your apps, or run {}", program.display());
    Ok(())
}

fn picture(args: &[String]) -> Result<(), String> {
    let [what, out, scale, look] = args else { return Err("picture <ready|getting|putting|done|failed> <out.png> <scale> <dark|light>".into()) };
    let mut v = view::View::new(scale.parse().map_err(|_| "that is no scale")?, look == "dark", "Ubuntu 24.04.3 LTS", 0.0);
    v.show(view::sample(what).ok_or("that is no page")?, 0.0);
    for i in 0..=90 {
        v.frame(i as f64 / 60.0);
    }
    v.picture().save_png(out).map_err(|e| e.to_string())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "picture") {
        return finish(picture(&args[1..]));
    }
    if args.iter().any(|a| a == "--works") {
        return ExitCode::SUCCESS;
    }
    let has = |flag: &str| args.iter().any(|a| a == flag);
    // For the tests, and for whoever has the files already.
    let from = args.iter().find_map(|a| a.strip_prefix("--from=")).map_or_else(Source::newest, |f| Source::Folder(f.into()));
    let system = System::find();
    if has("--what") {
        println!("{}\n{}", system.name, system.key());
        return ExitCode::SUCCESS;
    }
    if !has("--yes") && !has("--text") {
        let (s, f) = (system.clone(), from.clone());
        // Parts of the desktop that are missing can end in a panic, and then the terminal is still there.
        match std::panic::catch_unwind(move || window::run(s, f)) {
            Ok(Ok(())) => return ExitCode::SUCCESS,
            Ok(Err(e)) => eprintln!("No window could be opened: {e}"),
            Err(_) => eprintln!("No window could be opened."),
        }
        if !std::io::stdin().is_terminal() {
            return ExitCode::FAILURE;
        }
    }
    finish(in_text(&system, &from, has("--yes")))
}

fn finish(done: Result<(), String>) -> ExitCode {
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
