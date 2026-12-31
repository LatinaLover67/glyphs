//! Files and pictures as Linux desktops hand them over.
use super::{
    bus::{Bus, V, options},
    clip,
};
use crate::gift::{COUNT, Given};
use std::{
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::channel,
    },
    time::Duration,
};

pub enum Taken {
    Files(Vec<Given>),
    Text(String),
    Nothing,
}

/// The files in a list of addresses.
pub fn paths(list: &str) -> Vec<Given> {
    let local = |l: &str| l.trim().strip_prefix("file://").map(|p| Given::Path(unescaped(&p[p.find('/').unwrap_or(0)..]).into()));
    list.lines().filter(|l| !l.starts_with('#')).filter_map(local).collect()
}

fn unescaped(p: &str) -> String {
    let b = p.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        let code = (b[i] == b'%').then(|| p.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(code.unwrap_or(b[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Files first, then a picture such as one of the screen, and then text.
pub fn pasted() -> Taken {
    let Some((kind, data)) = clip::first(&["text/uri-list", "image/png", "image/jpeg", "image/bmp"]) else {
        let t = clip::text();
        return if t.is_empty() { Taken::Nothing } else { Taken::Text(t) };
    };
    let name = match kind.as_str() {
        "text/uri-list" => {
            let all = paths(&String::from_utf8_lossy(&data));
            return if all.is_empty() { Taken::Text(clip::text()) } else { Taken::Files(all) };
        }
        "image/jpeg" => "Picture.jpg",
        "image/bmp" => "Picture.bmp",
        _ => "Picture.png",
    };
    Taken::Files(vec![Given::Bytes(name.into(), data)])
}

const TITLE: &str = "Give Glyphs files or pictures";

/// Lets the user choose files in the window that their desktop has for it.
pub fn choose(win: Option<u32>, done: impl FnOnce(Vec<Given>) + Send + 'static) {
    static OPEN: AtomicBool = AtomicBool::new(false);
    if OPEN.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        let chosen = by_portal(win).or_else(by_program).unwrap_or_default();
        OPEN.store(false, Ordering::SeqCst);
        done(chosen.into_iter().take(COUNT + 1).collect());
    });
}

/// None when there is no portal. Nothing chosen is an answer as well.
fn by_portal(win: Option<u32>) -> Option<Vec<Given>> {
    const PORTAL: &str = "org.freedesktop.portal.Desktop";
    // Its own line, which ends with the question. The answer cannot be meant for anybody else then.
    let bus = Bus::session()?;
    let (tell, hear) = channel();
    bus.hear("org.freedesktop.portal.Request", "Response", move |m| {
        let all: Vec<String> = m.with.get(1).and_then(|r| r.get("uris")).map(|u| u.list().iter().map(|v| v.text().to_owned()).collect()).unwrap_or_default();
        let _ = tell.send(all);
    });
    let parent = win.map_or(String::new(), |w| format!("x11:{w:x}"));
    let how = options(&[("multiple", V::B(true)), ("modal", V::B(true))]);
    let asked = bus.ask(PORTAL, "/org/freedesktop/portal/desktop", "org.freedesktop.portal.FileChooser", "OpenFile", &[parent.into(), TITLE.into(), how], 10_000);
    let answer = asked.and_then(|_| hear.recv_timeout(Duration::from_secs(1800)).ok());
    bus.close();
    answer.map(|all| paths(&all.join("\n")))
}

fn by_program() -> Option<Vec<Given>> {
    let kde = ["--title", TITLE, "--multiple", "--separate-output", "--getopenfilename", "."];
    let all = [("kdialog", &kde[..]), ("zenity", &["--file-selection", "--multiple", "--separator=\n", "--title", TITLE]), ("yad", &["--file", "--multiple", "--separator=\n", "--title", TITLE])];
    let order: Vec<usize> = if super::x::kde() { vec![0, 1, 2] } else { vec![1, 2, 0] };
    order.into_iter().find_map(|i| {
        let out = Command::new(all[i].0).args(all[i].1).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
        Some(String::from_utf8_lossy(&out.stdout).lines().filter(|l| l.starts_with('/')).map(|l| Given::Path(l.into())).collect())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_become_files() {
        let all = paths("# made by hand\r\nfile:///home/a/B%C3%A4r%20100%25.txt\r\nhttps://example.com/x\r\nfile://host/tmp/y\r\n");
        let names: Vec<String> = all.iter().map(|g| if let Given::Path(p) = g { p.to_string_lossy().into_owned() } else { String::new() }).collect();
        assert_eq!(names, ["/home/a/Bär 100%.txt", "/tmp/y"]);
    }
}
