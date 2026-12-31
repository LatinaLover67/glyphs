//! What Glyphs does without a browser. On Windows `glyphs-panel` shows the panel, `glyphs-panel see` looks at the screen,
//! `glyphs-panel hear` has the microphone and speaks, `glyphs-panel draw` has the agent's cursor and its drawings, and
//! `glyphs-panel settings` is the window with the settings. `picture`, `drawn` and `set` put what is to be seen of that
//! into a file, anywhere. `same` is for a test, see `mind`. It also installs and removes itself, see `install`.
#![cfg_attr(windows, windows_subsystem = "windows")]
#![cfg_attr(not(windows), allow(dead_code))]
#[cfg(any(windows, target_os = "linux"))]
mod above;
#[cfg(unix)]
mod act;
mod app;
mod draw;
mod ear;
mod ease;
mod field;
#[cfg(windows)]
mod files;
#[cfg(any(windows, target_os = "linux"))]
mod gift;
#[cfg(windows)]
mod glass;
mod glow;
#[cfg(any(windows, target_os = "linux"))]
mod hear;
mod install;
mod leaf;
#[cfg(windows)]
mod line;
#[cfg(target_os = "linux")]
mod linux;
mod look;
#[cfg(any(windows, target_os = "linux"))]
mod mic;
mod mind;
#[cfg(windows)]
mod over;
mod page;
mod paint;
mod panel;
#[cfg(any(windows, target_os = "linux"))]
mod say;
#[cfg(windows)]
mod see;
mod settings;
#[cfg(windows)]
mod settings_window;
#[cfg(windows)]
mod sheet;
mod stage;
mod state;
mod still;
mod text;
#[cfg(windows)]
mod tools;
#[cfg(any(windows, target_os = "linux"))]
mod watch;
#[cfg(windows)]
mod window;
mod wire;

#[cfg(target_os = "linux")]
use linux::{line, over, see, settings_window, tools, window};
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

/// The settings with what a file says: {"settings":…,"state":…,"lists":…}. After that, the names of what is to be used.
fn set(args: &[String]) -> Result<(), String> {
    let [facts, out, scale, dark, section, using @ ..] = args else { return Err("set <facts.json> <out.png> <scale> <dark|light> <section> <name>…".into()) };
    let text = std::fs::read_to_string(facts).map_err(|e| e.to_string())?;
    let facts: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let k = scale.parse().map_err(|_| "that is no scale")?;
    let mut s = settings::Settings::new(k);
    s.resize(settings::SIZE.0, settings::SIZE.1, k);
    s.look(dark == "dark", true, false);
    (s.facts.state, s.facts.lists) = (facts["state"].clone(), facts["lists"].clone());
    s.settings(facts["settings"].clone());
    let (mut now, mut slowest, mut took, mut n) = (0.0, 0f64, 0.0, 0);
    let mut run = |s: &mut settings::Settings| {
        for _ in 0..50 {
            let start = std::time::Instant::now();
            s.frame(now);
            let ms = start.elapsed().as_secs_f64() * 1000.0;
            (now, n, took, slowest) = (now + 1.0 / 60.0, n + 1, took + ms, slowest.max(if n > 0 { ms } else { 0.0 }));
        }
        now
    };
    let at = run(&mut s);
    s.go(section, at);
    run(&mut s);
    for name in using {
        if !s.use_named(name) {
            return Err(format!("there is no {name} in {:?}", s.names()));
        }
        run(&mut s);
    }
    println!("{:.1} ms a frame, {slowest:.1} at most", took / n as f64);
    s.picture().save_png(out).map_err(|e| e.to_string())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(windows)]
    if install::wanted(&args) {
        return if install::run(&args).is_ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE };
    }
    let done = match args.first().map(String::as_str) {
        Some("picture") => picture(&args[1..]),
        Some("drawn") => drawn(&args[1..]),
        Some("set") => set(&args[1..]),
        Some("pack") => install::pack(&args[1..]),
        Some("pages") => install::pages(&args[1..]),
        Some("same") => mind::same::run(),
        #[cfg(windows)]
        Some("settings") => settings_window::run(args.get(1).map(String::as_str)).map_err(|e| e.to_string()),
        #[cfg(windows)]
        Some("choose") => files::dialog(args.get(1).and_then(|a| a.parse().ok()).unwrap_or(0)).map_err(|e| e.to_string()),
        #[cfg(target_os = "linux")]
        Some("settings") => settings_window::run(),
        #[cfg(any(windows, target_os = "linux"))]
        Some("see") => {
            watch::run();
            Ok(())
        }
        #[cfg(any(windows, target_os = "linux"))]
        Some("hear") => {
            hear::run(args.get(1).cloned());
            Ok(())
        }
        #[cfg(any(windows, target_os = "linux"))]
        Some("draw") => over::run().map_err(|e| e.to_string()),
        #[cfg(windows)]
        Some("read") => app::wic::lock_away().map_err(|e| e.message()).and_then(|()| app::given::run(&app::wic::paint)),
        #[cfg(unix)]
        Some("read") => app::pictures::lock_away().and_then(|()| app::given::run(&app::pictures::paint)),
        #[cfg(target_os = "linux")]
        Some("controls") => {
            linux::atspi::run();
            Ok(())
        }
        #[cfg(target_os = "linux")]
        Some(app::WELCOME) => app::welcome(linux::welcome::run),
        #[cfg(target_os = "linux")]
        Some("act") => linux::act(std::path::Path::new(args.get(1).map_or("", String::as_str))),
        #[cfg(any(windows, target_os = "linux"))]
        Some("proof") => app::run(&[], false, args.get(1).map(String::as_str)),
        #[cfg(any(windows, target_os = "linux"))]
        Some("--self-check") => app::run(&args, true, None),
        // As Glyphs.exe it is the app itself. Until then the app starts it for its panel.
        #[cfg(any(windows, target_os = "linux"))]
        Some("app") => app::run(&args[1..], false, None),
        #[cfg(any(windows, target_os = "linux"))]
        _ if std::env::current_exe().is_ok_and(|e| e.file_stem().is_some_and(|n| n.eq_ignore_ascii_case("glyphs"))) => app::run(&args, false, None),
        #[cfg(any(windows, target_os = "linux"))]
        _ => window::run().map_err(|e| e.to_string()),
        #[cfg(not(any(windows, target_os = "linux")))]
        _ => Err("for now, there is no window on this system".into()),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
