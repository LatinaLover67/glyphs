//! What is installed, from the files that put programs into the menu of the system.
use crate::mind::js::re;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    /// The path of the file.
    pub id: String,
    /// What starts it, without the places for files and addresses.
    pub command: Vec<String>,
    /// What its windows call themselves, when that is written down.
    pub class: String,
}

pub fn home() -> PathBuf {
    std::env::var_os("HOME").filter(|h| !h.is_empty()).map_or_else(|| "/".into(), Into::into)
}
/// A folder that the environment may put somewhere else.
pub fn place(var: &str, usual: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home().join(usual))
}

/// Splits what stands behind "Exec=" the way the specification says. Nothing of it ever goes through a shell.
pub fn split(exec: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut c = exec.chars().peekable();
    loop {
        while c.next_if(|c| c.is_whitespace()).is_some() {}
        let Some(first) = c.peek().copied() else { return out };
        let quoted = first == '"';
        if quoted {
            c.next();
        }
        let (mut word, mut place) = (String::new(), false);
        while let Some(n) = c.next_if(|n| if quoted { *n != '"' } else { !n.is_whitespace() }) {
            match n {
                '\\' if quoted => word.extend(c.next()),
                // %u and its like stand for what would be opened with it. "%%" is a percent sign.
                '%' => match c.next_if(|n| !n.is_whitespace()) {
                    Some('%') => word.push('%'),
                    _ => place = true,
                },
                n => word.push(n),
            }
        }
        if quoted {
            c.next();
        }
        if !word.is_empty() || !place {
            out.push(word);
        }
    }
}

/// None when it does not belong in a list of programs.
pub fn read(text: &str, id: &str, desktops: &[String]) -> Option<Entry> {
    let main = text.lines().skip_while(|l| l.trim_end() != "[Desktop Entry]").skip(1).take_while(|l| !l.starts_with('['));
    let all: Vec<(&str, &str)> = main.filter_map(|l| l.split_once('=')).map(|(k, v)| (k.trim_end(), v.trim())).collect();
    let get = |key: &str| all.iter().find(|a| a.0 == key).map_or("", |a| a.1);
    let listed = |key: &str| get(key).split(';').any(|d| desktops.iter().any(|e| e == d));
    let command = split(&get("Exec").replace("\\\\", "\\"));
    let hidden = ["NoDisplay", "Hidden", "Terminal"].iter().any(|k| get(k) == "true");
    if get("Type") != "Application" || get("Name").is_empty() || command.is_empty() || hidden {
        return None;
    }
    if !get("OnlyShowIn").is_empty() && !listed("OnlyShowIn") || listed("NotShowIn") {
        return None;
    }
    Some(Entry { name: get("Name").into(), id: id.into(), command, class: get("StartupWMClass").into() })
}

fn desktops() -> Vec<String> {
    std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().split(':').filter(|d| !d.is_empty()).map(Into::into).collect()
}

/// The one in this file.
pub fn at(file: &str) -> Option<Entry> {
    read(&std::fs::read_to_string(file).ok()?, file, &desktops())
}

fn below(dir: &Path, deep: u32, to: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.extension().is_some_and(|x| x == "desktop") {
            to.push(p);
        } else if deep > 0 && p.is_dir() {
            below(&p, deep - 1, to);
        }
    }
}

/// Every program in the menu. Where two files have the same name, the first one counts, which is how the user can replace one.
pub fn installed() -> Vec<Entry> {
    let dirs = std::env::var("XDG_DATA_DIRS").ok().filter(|d| !d.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let mut folders = vec![place("XDG_DATA_HOME", ".local/share")];
    folders.extend(dirs.split(':').filter(|d| !d.is_empty()).map(PathBuf::from));
    folders.extend([home().join(".local/share/flatpak/exports/share"), "/var/lib/flatpak/exports/share".into(), "/var/lib/snapd/desktop".into()]);
    let (mut seen, mut out, desktops) = (HashSet::new(), Vec::new(), desktops());
    for f in folders.iter().map(|f| f.join("applications")) {
        let mut files = Vec::new();
        below(&f, 3, &mut files);
        for p in files {
            if !seen.insert(p.strip_prefix(&f).unwrap_or(&p).to_owned()) {
                continue;
            }
            // Some are links that lead nowhere.
            if let Ok(t) = std::fs::read_to_string(&p) {
                out.extend(read(&t, &p.to_string_lossy(), &desktops));
            }
        }
    }
    out
}

fn last(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The name of the program itself: a snap is started as "env HINT=... /snap/bin/firefox".
pub fn program(e: &Entry) -> &str {
    let mut c = e.command.iter();
    let first = c.next().map_or("", |c| last(c));
    if first == "env" { c.find(|c| !c.contains('=')).map_or("", |c| last(c)) } else { first }
}

/// The program that a window belongs to, by what it calls itself.
pub fn of_class<'a>(class: &str, all: &'a [Entry]) -> Option<&'a Entry> {
    let c = class.to_lowercase();
    if c.is_empty() {
        return None;
    }
    let file = |e: &Entry| last(&e.id).trim_end_matches(".desktop").to_lowercase();
    let find = |fits: &dyn Fn(&Entry) -> bool| all.iter().find(|e| fits(e));
    find(&|e| e.class.to_lowercase() == c)
        .or_else(|| find(&|e| file(e) == c))
        .or_else(|| find(&|e| file(e).rsplit('.').next() == Some(&c)))
        .or_else(|| find(&|e| program(e).to_lowercase() == c))
}

/// The browsers people know, by the names of their programs.
pub fn browser(name: &str, all: &[Entry]) -> Option<Entry> {
    let programs: &[&str] = match name {
        "chrome" => &["google-chrome-stable", "google-chrome", "chromium", "chromium-browser"],
        "edge" => &["microsoft-edge-stable", "microsoft-edge"],
        "firefox" => &["firefox", "firefox-esr"],
        "brave" => &["brave-browser-stable", "brave-browser", "brave"],
        "opera" => &["opera"],
        "vivaldi" => &["vivaldi-stable", "vivaldi"],
        _ => return None,
    };
    // As it is started from the menu, so that one from a box of its own works, too.
    let known = programs.iter().find_map(|p| all.iter().find(|e| program(e) == *p));
    known.or_else(|| all.iter().find(|e| re!(r"[^a-z]+").split(&e.name.to_lowercase()).any(|w| w == name))).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_is_split_like_the_specification_says() {
        assert_eq!(split(r#""/opt/My App/run" --new "a \"b\"" %U"#), ["/opt/My App/run", "--new", "a \"b\""]);
        assert_eq!(split("env BAMF=/x.desktop /snap/bin/firefox %u 100%%"), ["env", "BAMF=/x.desktop", "/snap/bin/firefox", "100%"]);
        assert!(split("  ").is_empty());
    }

    #[test]
    fn only_what_belongs_in_a_menu() {
        let f = |more: &str| read(&format!("# a note\n[Desktop Entry]\nType=Application\nName = Text Editor\nExec=gedit %U\n{more}\n[Desktop Action new]\nName=New\nExec=gedit -n"), "/a/org.gnome.gedit.desktop", &["XFCE".into()]);
        let e = f("StartupWMClass=Gedit").unwrap();
        assert_eq!((&*e.name, e.command.clone(), &*e.class), ("Text Editor", vec!["gedit".to_owned()], "Gedit"));
        assert!(f("NoDisplay=true").is_none() && f("OnlyShowIn=GNOME;").is_none() && f("NotShowIn=KDE;XFCE;").is_none() && f("OnlyShowIn=XFCE;GNOME").is_some());
        let all = [e];
        for c in ["gedit", "GEDIT", "org.gnome.gedit"] {
            assert!(of_class(c, &all).is_some(), "{c}");
        }
        assert!(of_class("", &all).is_none() && of_class("kate", &all).is_none());
    }

    #[test]
    fn a_browser_is_found_however_it_came() {
        let e = |name: &str, exec: &str| Entry { name: name.into(), id: format!("/{name}.desktop"), command: split(exec), class: String::new() };
        let all = [e("Files", "nautilus"), e("Firefox Web Browser", "env X=1 /snap/bin/firefox"), e("Vivaldi", "/usr/bin/flatpak run com.vivaldi.Vivaldi")];
        assert_eq!(browser("firefox", &all).unwrap().name, "Firefox Web Browser");
        assert_eq!(browser("vivaldi", &all).unwrap().name, "Vivaldi");
        assert!(browser("chrome", &all).is_none() && browser("safari", &all).is_none());
    }
}
