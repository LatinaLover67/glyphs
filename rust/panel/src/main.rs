//! What Glyphs does without a browser. On Windows `glyphs-panel` shows the panel, `glyphs-panel see` looks at the screen and
//! `glyphs-panel hear` has the microphone and speaks. `glyphs-panel picture` draws the panel into a file, anywhere.
#![cfg_attr(windows, windows_subsystem = "windows")]
#![cfg_attr(not(windows), allow(dead_code))]
mod ear;
mod field;
#[cfg(windows)]
mod files;
#[cfg(windows)]
mod hear;
#[cfg(windows)]
mod line;
mod paint;
mod panel;
#[cfg(windows)]
mod say;
#[cfg(windows)]
mod see;
mod state;
mod still;
mod text;
#[cfg(windows)]
mod window;
mod wire;

use std::process::ExitCode;

fn picture(args: &[String]) -> Result<(), String> {
    let [state, out, scale, dark, ink, at] = args else { return Err("picture <state.json> <out.png> <scale> <dark|light> <#colour> <seconds>".into()) };
    let text = std::fs::read_to_string(state).map_err(|e| e.to_string())?;
    let ink = paint::Rgba::parse(ink).ok_or("that is no colour")?;
    let mut p = panel::Panel::new(scale.parse().map_err(|_| "that is no scale")?, dark == "dark", ink, 0.0);
    p.show(serde_json::from_str(&text).map_err(|e| e.to_string())?, 0.0);
    if out.contains("list") {
        p.frame(0.0);
        p.open_menu(0.0);
    }
    let end: f64 = at.parse().map_err(|_| "those are no seconds")?;
    let frames = (end * 60.0) as u32;
    let start = std::time::Instant::now();
    let (mut shown, mut first) = (p.frame(0.0), 0.0);
    for i in 1..=frames {
        if i == frames - 30 {
            first = start.elapsed().as_secs_f64() * 1000.0;
        }
        shown = p.frame(i as f64 / 60.0);
    }
    let all = start.elapsed().as_secs_f64() * 1000.0;
    println!("{:.1} ms a frame while it comes, {:.1} ms after that, {:.0} high", first / (frames - 30) as f64, (all - first) / 31.0, shown.rect.h);
    p.picture().save_png(out).map_err(|e| e.to_string())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = match args.first().map(String::as_str) {
        Some("picture") => picture(&args[1..]),
        #[cfg(windows)]
        Some("choose") => files::dialog(args.get(1).and_then(|a| a.parse().ok()).unwrap_or(0)).map_err(|e| e.to_string()),
        #[cfg(windows)]
        Some("see") => {
            see::run();
            Ok(())
        }
        #[cfg(windows)]
        Some("hear") => {
            hear::run(args.get(1).cloned());
            Ok(())
        }
        #[cfg(windows)]
        _ => window::run().map_err(|e| e.to_string()),
        #[cfg(not(windows))]
        _ => Err("for now, the window is there on Windows only".into()),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
