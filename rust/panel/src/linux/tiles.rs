//! Sway and Hyprland, which put windows where they want, and move them when they are told to in their own words.
use super::x::wayland;
use serde_json::Value;
use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
    sync::Mutex,
    time::{Duration, Instant},
};

fn there(path: &str, ms: u64) -> Option<UnixStream> {
    let s = UnixStream::connect(path).ok()?;
    let _ = (s.set_read_timeout(Some(Duration::from_millis(ms))), s.set_write_timeout(Some(Duration::from_millis(ms))));
    Some(s)
}

/// Desktops that put windows side by side. They leave small helpers alone, and so do all others.
pub fn tiling() -> bool {
    let has = |k: &str| std::env::var_os(k).is_some();
    let named = ["river", "bspwm", "awesome", "qtile", "xmonad", "dwm"];
    has("SWAYSOCK") || has("HYPRLAND_INSTANCE_SIGNATURE") || has("I3SOCK") || has("NIRI_SOCKET") || named.iter().any(|n| super::x::desktop().contains(n))
}

// ---- Sway ---------------------------------------------------------------------------------------------

pub fn is_sway() -> bool {
    std::env::var_os("SWAYSOCK").is_some()
}

/// Asks Sway something in the words of i3. None when it is not there.
pub fn sway(kind: u32, text: &str) -> Option<Value> {
    static LINE: Mutex<Option<UnixStream>> = Mutex::new(None);
    let path = std::env::var("SWAYSOCK").ok()?;
    let mut line = LINE.lock().unwrap();
    let mut s = line.take().or_else(|| there(&path, 800))?;
    let mut m = b"i3-ipc".to_vec();
    m.extend((text.len() as u32).to_ne_bytes());
    m.extend(kind.to_ne_bytes());
    m.extend(text.as_bytes());
    s.write_all(&m).ok()?;
    let mut head = [0; 14];
    s.read_exact(&mut head).ok()?;
    let n = u32::from_ne_bytes([head[6], head[7], head[8], head[9]]) as usize;
    let mut all = vec![0; n.min(1 << 26)];
    s.read_exact(&mut all).ok()?;
    *line = Some(s);
    serde_json::from_slice(&all).ok()
}

/// Its rules for one window, by the number the X server has for it. Nothing in the settings of the user changes.
pub fn place(win: u32, x: i32, y: i32) {
    for what in ["floating enable", "border none", "sticky enable", &format!("move absolute position {x} px {y} px")] {
        sway(0, &format!("[id={win}] {what}"));
    }
}

// ---- Hyprland --------------------------------------------------------------------------------------------

fn hypr_path() -> Option<String> {
    Some(format!("{}/hypr/{}/.socket.sock", std::env::var("XDG_RUNTIME_DIR").ok()?, std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?))
}

pub fn is_hypr() -> bool {
    wayland() && hypr_path().is_some()
}

/// One question, one answer. None when it is not there.
pub fn hypr(what: &str) -> Option<String> {
    let mut s = there(&hypr_path()?, 600)?;
    s.write_all(what.as_bytes()).ok()?;
    let mut all = Vec::new();
    let _ = s.read_to_end(&mut all);
    Some(String::from_utf8_lossy(&all).into_owned())
}

pub fn hypr_json(what: &str) -> Option<Value> {
    serde_json::from_str(&hypr(&format!("j/{what}"))?).ok()
}

/// What it does to every window, and that is not wanted: the name now, the one before, and what for.
const EFFECTS: [(&str, &str, &str); 6] =
    [("no_blur", "noblur", "1"), ("no_shadow", "noshadow", "1"), ("no_anim", "noanim", "1"), ("no_dim", "nodim", "1"), ("border_size", "bordersize", "0"), ("rounding", "rounding", "0")];

/// Hyprland blurs what lies behind every window that is see-through, and draws a border and a shadow around it. This
/// switches it off for the windows of this program and for nothing else, and leaves the settings of the user alone.
/// It also pins them: otherwise an app that fills the screen could cover them, and they would stay on one workspace.
/// A pinned window gets every click in its place, however empty it is there, unless it lets them `through`.
///
/// There should be `n` windows. It takes a moment until Hyprland knows a new one.
pub fn plain_in_hypr(through: bool, n: usize) {
    if !is_hypr() {
        return;
    }
    let end = Instant::now() + Duration::from_millis(200);
    let mut all = own();
    while all.len() < n && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5));
        all = own();
    }
    if all.len() < n && super::bus::tracing() {
        eprintln!("wayland: Hyprland knows {} of {n} windows", all.len());
    }
    for (a, pinned, _) in all {
        if lets(&a, through) && !pinned {
            tell(&a, &["hl.dsp.window.pin({ window = \"address:ADDR\", action = \"enable\" })", "pin address:ADDR"]);
        }
        for (now, before, value) in EFFECTS {
            // Newer ones speak Lua, older ones have other names.
            let lua = format!("hl.dsp.window.set_prop({{ window = \"address:ADDR\", prop = \"{now}\", value = \"{value}\" }})");
            tell(&a, &[&lua, &format!("setprop address:ADDR {now} {value}"), &format!("setprop address:ADDR {before} {value}")]);
        }
    }
}

/// The windows of this program: the address, whether it is pinned, and where it is.
fn own() -> Vec<(String, bool, [f64; 4])> {
    let all = hypr_json("clients").unwrap_or_default();
    let mine = all.as_array().into_iter().flatten().filter(|c| c["pid"].as_u64() == Some(std::process::id() as u64));
    mine.filter_map(|c| {
        let a = c["address"].as_str().filter(|a| a.strip_prefix("0x").is_some_and(|h| h.bytes().all(|b| b.is_ascii_hexdigit())))?;
        let n = |what: &str, i: usize| c[what][i].as_f64();
        Some((a.to_owned(), c["pinned"] == true, [n("at", 0)?, n("at", 1)?, n("size", 0)?, n("size", 1)?]))
    })
    .collect()
}

/// The same in the words of different versions. True when it understood one of them.
fn tell(a: &str, ways: &[&str]) -> bool {
    let done = ways.iter().any(|w| hypr(&format!("dispatch {}", w.replace("ADDR", a))).is_some_and(|s| s.starts_with("ok")));
    if !done && super::bus::tracing() {
        eprintln!("wayland: Hyprland does not know {}", ways[0]);
    }
    done
}

fn lets(a: &str, through: bool) -> bool {
    let v = through as u8;
    let lua = format!("hl.dsp.window.set_prop({{ window = \"address:ADDR\", prop = \"no_focus\", value = \"{v}\" }})");
    tell(a, &[&lua, &format!("setprop address:ADDR no_focus {v}"), &format!("setprop address:ADDR nofocus {v}")])
}

/// Whether the windows of this program take the mouse.
pub fn through_in_hypr(on: bool) {
    for (a, ..) in own() {
        lets(&a, on);
        // Only this makes it look again at what is below the mouse.
        tell(&a, &["hl.dsp.window.alter_zorder({ mode = \"top\", window = \"address:ADDR\" })", "alterzorder top,address:ADDR"]);
    }
}

/// How its places become those of the X server: so many times as much, and then so much further. `at` is a window of ours there.
pub fn hypr_scale(at: [i32; 4]) -> Option<[f64; 3]> {
    let [x, y, w, _] = own().first()?.2;
    let k = at[2] as f64 / w.max(1.0);
    Some([k, at[0] as f64 - x * k, at[1] as f64 - y * k])
}

/// Where the mouse is. The X server only knows while it is over a window of its own.
pub fn hypr_mouse([k, x, y]: [f64; 3]) -> Option<(i32, i32)> {
    let p = hypr_json("cursorpos")?;
    Some(((p["x"].as_f64()? * k + x).round() as i32, (p["y"].as_f64()? * k + y).round() as i32))
}
