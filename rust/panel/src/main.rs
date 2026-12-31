//! What Glyphs does without a browser. On Windows `glyphs-panel` shows the panel, `glyphs-panel see` looks at the screen,
//! `glyphs-panel hear` has the microphone and speaks, and `glyphs-panel draw` has the agent's cursor and its drawings.
//! `glyphs-panel picture` and `glyphs-panel drawn` do what is to be seen of that into a file, anywhere.
#![cfg_attr(windows, windows_subsystem = "windows")]
#![cfg_attr(not(windows), allow(dead_code))]
mod draw;
mod ear;
mod ease;
mod field;
#[cfg(windows)]
mod files;
#[cfg(windows)]
mod hear;
#[cfg(windows)]
mod line;
#[cfg(windows)]
mod over;
mod paint;
mod panel;
#[cfg(windows)]
mod say;
#[cfg(windows)]
mod see;
#[cfg(windows)]
mod sheet;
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

/// Everything that lies over the screen at one moment. The file has what happened, and when: [[0.5, {"t":"mode",…}], …]
fn drawn(args: &[String]) -> Result<(), String> {
    let [events, out, width, height, at] = args else { return Err("drawn <events.json> <out.png> <width> <height> <seconds>".into()) };
    let text = std::fs::read_to_string(events).map_err(|e| e.to_string())?;
    let mut events: Vec<(f64, draw::Event)> = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let size = |s: &str| s.parse::<f32>().map_err(|_| format!("{s} is no size"));
    let mut page = paint::Layer::new(size(width)?, size(height)?, 1.0);
    let end: f64 = at.parse().map_err(|_| "those are no seconds")?;
    let (mut over, mut slowest, mut patches, mut took) = (draw::Over::new(), 0f64, Vec::new(), 0.0);
    let frames = (end * 60.0) as u32;
    for i in 0..=frames {
        let now = i as f64 / 60.0;
        while events.first().is_some_and(|e| e.0 <= now) {
            over.take(events.remove(0).1, now);
        }
        let start = std::time::Instant::now();
        patches = over.frame(now).0;
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        (slowest, took) = (slowest.max(ms), took + ms);
    }
    for p in &patches {
        page.put(&p.image, p.x as f32, p.y as f32, p.opacity);
    }
    let bytes: usize = patches.iter().map(|p| p.image.data().len()).sum();
    println!("{:.2} ms a frame, {slowest:.1} at most, {} pictures of {} KB", took / (frames + 1) as f64, patches.len(), bytes / 1024);
    page.px.save_png(out).map_err(|e| e.to_string())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = match args.first().map(String::as_str) {
        Some("picture") => picture(&args[1..]),
        Some("drawn") => drawn(&args[1..]),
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
        Some("draw") => over::run().map_err(|e| e.to_string()),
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
