//! A Wayland desktop gives an app nothing by itself. This is about what Glyphs may do there, and asks for it the way each
//! desktop wants it. On an X server every app may do everything, and there is nothing to ask for.
use super::{
    bus::{V, options},
    extension,
    pc::own_program,
    portal::{Portal, of},
    x::{X, gnome, wayland},
};
use crate::app::{
    TALK,
    desktop::Display,
    key,
    news::News,
    shell::tell,
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

/// So long the user may think about a question of the desktop.
pub const THINKING_MS: u64 = 120_000;
const CUSTOM: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/glyphs/";
const MEDIA: &str = "org.gnome.settings-daemon.plugins.media-keys";

// ---- What the desktop has already agreed to -------------------------------------------------------------------------------

fn file(dir: &Path) -> PathBuf {
    dir.join("desktop-access.json")
}
fn read(dir: &Path) -> Value {
    std::fs::read(file(dir)).ok().and_then(|b| serde_json::from_slice(&b).ok()).filter(Value::is_object).unwrap_or_else(|| json!({}))
}
/// With this the desktop does not ask again before it shows the screen. Empty when it has not agreed.
pub fn token(dir: &Path) -> String {
    read(dir)["screen"].as_str().unwrap_or_default().into()
}
pub fn keep(dir: &Path, what: &str, value: Value) {
    let mut all = read(dir);
    all[what] = value;
    let _ = std::fs::create_dir_all(dir);
    // Nobody else on this computer needs to see it.
    let f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(file(dir));
    let _ = f.and_then(|mut f| std::io::Write::write_all(&mut f, all.to_string().as_bytes()));
}

// ---- Keys that work in every app -------------------------------------------------------------------------------------------

/// The name of a key as it stands in the settings, in the words of the portal. None for one that is only held together
/// with others, such as the right Ctrl key: it cannot be a shortcut by itself there.
fn trigger(keys: &str) -> Option<String> {
    let mut parts: Vec<&str> = keys.split('+').collect();
    let key = parts.pop()?;
    if key.is_empty() || ["Control", "Alt", "Shift", "Meta"].iter().any(|m| key.strip_prefix(m).is_some_and(|s| s == "Left" || s == "Right")) {
        return None;
    }
    let mut out = Vec::new();
    for m in parts {
        out.push(match m {
            "CommandOrControl" | "Control" => "CTRL",
            "Alt" => "ALT",
            "Shift" => "SHIFT",
            "Meta" | "Super" => "LOGO",
            _ => return None,
        });
    }
    let small = key.to_lowercase();
    out.push(match key {
        "Space" => "space",
        "ScrollLock" => "Scroll_Lock",
        "PageUp" => "Prior",
        "PageDown" => "Next",
        "Enter" => "Return",
        k if k.len() == 1 => &small,
        k => k,
    });
    Some(out.join("+"))
}

/// The desktop shows the user which keys Glyphs wants, and only tells about those: when they go down, and when they are
/// let go.
struct Shortcuts {
    portal: &'static Portal,
    session: Mutex<String>,
    /// What the desktop calls the keys that the user agreed to.
    bound: Mutex<HashMap<String, String>>,
}

static HELD: AtomicBool = AtomicBool::new(false);
/// Whether the key to talk is down, as far as the desktop has told.
pub fn held() -> bool {
    HELD.load(Ordering::SeqCst)
}

fn shortcuts() -> Option<&'static Shortcuts> {
    static ONE: OnceLock<Option<Shortcuts>> = OnceLock::new();
    ONE.get_or_init(|| {
        let portal = Portal::shared()?;
        if portal.get("GlobalShortcuts", "version") == 0 {
            return None;
        }
        for (what, down) in [("Activated", true), ("Deactivated", false)] {
            portal.bus.hear("org.freedesktop.portal.GlobalShortcuts", what, move |m| {
                let [session, id, ..] = &m.with[..] else { return };
                if shortcuts().is_none_or(|s| *s.session.lock().unwrap() != session.text()) {
                    return;
                }
                match id.text() {
                    "talk" => HELD.store(down, Ordering::SeqCst),
                    _ if down => tell(News::Shortcut),
                    _ => {}
                }
            });
        }
        Some(Shortcuts { portal, session: Mutex::default(), bound: Mutex::default() })
    })
    .as_ref()
}

impl Shortcuts {
    /// The user is only asked about those that the desktop does not know yet.
    fn bind(&self, talk: &str, open: &str, patience: u64, over: &str) -> bool {
        let old = std::mem::take(&mut *self.session.lock().unwrap());
        if !old.is_empty() {
            self.portal.close(&old);
        }
        HELD.store(false, Ordering::SeqCst);
        let Some(session) = self.portal.session("GlobalShortcuts") else { return false };
        *self.session.lock().unwrap() = session.clone();
        let one = |id: &str, about: &str, keys: &str| {
            let mut with = vec![("description", V::from(about))];
            with.extend(trigger(keys).map(|t| ("preferred_trigger", V::from(t))));
            V::R(vec![id.into(), options(&with)])
        };
        let mut list = vec![one("talk", "Hold to talk to Glyphs", talk)];
        if !open.is_empty() {
            list.push(one("open", "Show Glyphs", open));
        }
        let got = self.portal.request("GlobalShortcuts", "BindShortcuts", &[of(&session), V::A("(sa{sv})".into(), list), over.into()], &[], patience);
        let mut bound = self.bound.lock().unwrap();
        bound.clear();
        for s in got.as_ref().and_then(|g| g.get("shortcuts")).map(|v| v.bare().list()).unwrap_or_default() {
            bound.insert(s.at(0).text().into(), s.at(1).get("trigger_description").map(|d| d.bare().text().to_owned()).unwrap_or_default());
        }
        !bound.is_empty()
    }
}

// ---- What the app asks ---------------------------------------------------------------------------------------------------

/// What this needs from the rest of the app.
pub struct Asks {
    pub dir: PathBuf,
    /// Asks the part that has the mouse, and waits so many milliseconds at most.
    pub input: Box<dyn Fn(Value, u64) -> Result<Value, String> + Send + Sync>,
    /// The key to talk and the shortcut, as they stand in the settings.
    pub keys: Box<dyn Fn() -> (String, String) + Send + Sync>,
}
static IT: OnceLock<Asks> = OnceLock::new();
/// The user has just made the key a command of GNOME's.
static BY_HAND: AtomicBool = AtomicBool::new(false);

/// Which of our windows the question of the desktop belongs to. Without one it may end up behind them.
pub fn over() -> String {
    let Some(x) = X::open() else { return String::new() };
    let front = x.numbers(x.root, "_NET_ACTIVE_WINDOW").first().copied().unwrap_or(0);
    let ours = front != 0 && x.numbers(front, "_NET_WM_PID").first().is_some_and(|p| crate::app::part::is_ours(*p));
    if ours { format!("x11:{front:x}") } else { String::new() }
}

/// The line that starts this app, for the settings of a desktop.
fn command(with: &str) -> String {
    let p = own_program().to_string_lossy().into_owned();
    if p == "/usr/bin/glyphs" {
        return format!("glyphs {with}");
    }
    let plain = p.chars().all(|c| c.is_ascii_alphanumeric() || "./_+-".contains(c));
    if plain { format!("{p} {with}") } else { format!("\"{p}\" {with}") }
}

impl Asks {
    fn talk(&self) -> String {
        let k = (self.keys)().0;
        if k.is_empty() { "ControlRight".into() } else { k }
    }
    fn bind(&self, patience: u64, over: &str) -> bool {
        shortcuts().is_some_and(|s| s.bind(&self.talk(), &(self.keys)().1, patience, over))
    }
    /// Older GNOME has no such question, but its settings have a list of keys that start something.
    fn gnome_key(&self) -> Result<(), String> {
        let trigger = trigger(&self.talk()).ok_or("Choose another key first, for example F9. This one cannot be used by itself here.")?;
        extension::add_to(MEDIA, "custom-keybindings", CUSTOM)?;
        let one = format!("{MEDIA}.custom-keybinding:{CUSTOM}");
        let words = |s: &str| format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"));
        extension::set(&one, "name", &words("Talk to Glyphs"))?;
        extension::set(&one, "command", &words(&command(TALK)))?;
        extension::set(&one, "binding", &words(&trigger))
    }

    fn list(&self) -> Vec<Value> {
        let kept = read(&self.dir);
        let a = (self.input)(json!({ "t": "access" }), 10_000).unwrap_or_else(|e| json!({ "way": "none", "why": e }));
        let (way, ready, places) = (a["way"].as_str().unwrap_or("none"), a["ready"] == true, a["places"] == true);
        let screen = kept["screen"].as_str().is_some_and(|s| !s.is_empty());
        let mut control = json!({
            "id": "control", "title": "Seeing and controlling the screen",
            "why": a["why"].as_str().filter(|w| !w.is_empty()).unwrap_or(if way == "open" {
                "To see your screen and use the mouse and the keyboard while a task is running. This desktop offers it to every app."
            } else {
                "To see your screen and use the mouse and the keyboard while a task is running. Your desktop asks you. Choose all screens there and allow remote interaction."
            }),
            "status": match way { "none" => "denied", "open" => "not-needed", _ if ready || screen => "granted", _ => "unknown" },
        });
        if way == "asks" && (screen || !ready) {
            control["ask"] = json!(if screen { "Take back" } else { "Allow" });
        }
        let mut list = vec![control];
        if gnome() && way != "none" && !places {
            let there = extension::is_there();
            let mut w = json!({
                "id": "windows", "title": "Where windows are", "status": "unknown",
                "why": if there { "The extension is there. Log out and in again, and then GNOME uses it." } else {
                    "GNOME tells no app where its windows are. With a small extension from Glyphs it can also read buttons by their names, bring windows to the front, and hide only the private ones. It needs one new login."
                },
            });
            if !there {
                w["ask"] = json!("Add extension");
            }
            list.push(w);
        }
        let (talk, portal) = (self.talk(), shortcuts());
        let name = key::name(&talk);
        let bound = portal.and_then(|s| s.bound.lock().unwrap().get("talk").cloned());
        let (keys, by_hand) = (kept["keys"] == true, BY_HAND.load(Ordering::SeqCst));
        let mut k = json!({
            "id": "keyboard", "title": "The key to talk",
            "why": if portal.is_some() {
                let what = match bound.as_deref() {
                    Some(b) if !b.is_empty() => format!("Your desktop uses {b} for it."),
                    _ => format!("To hear when you hold {name}, whatever app is in front."),
                };
                format!("{what} You can change it in the settings of your desktop.")
            } else if gnome() {
                format!("This GNOME can start talking with {name}. Press it once to talk and once more when you are done.")
            } else {
                format!("This desktop only takes keys from its own settings. Give one the command “{}”. Press it once to talk and once more when you are done.", command(TALK))
            },
            "status": if keys && (bound.is_some() || by_hand || portal.is_none()) { "granted" } else if portal.is_some() || gnome() { "unknown" } else { "not-needed" },
        });
        if (portal.is_some() || gnome()) && !(keys && (bound.is_some() || portal.is_none())) {
            k["ask"] = json!("Allow");
        }
        list.push(k);
        list
    }

    /// The user has pressed the button for it. What comes back is a problem, if there is one.
    fn allow(&self, id: &str) -> Result<(), String> {
        match id {
            "control" if !token(&self.dir).is_empty() => {
                keep(&self.dir, "screen", json!(""));
                let _ = (self.input)(json!({ "t": "forget" }), 4000);
                Err("Taken back. Your desktop asks again before Glyphs sees the screen.".into())
            }
            "control" => {
                let v = (self.input)(json!({ "t": "connect", "ask": true, "over": over() }), THINKING_MS + 10_000)?;
                if v["ok"] == true { Ok(()) } else { Err(v["why"].as_str().unwrap_or("The desktop did not allow it.").into()) }
            }
            "windows" => extension::add(),
            "keyboard" => {
                if shortcuts().is_some() {
                    if self.bind(THINKING_MS, &over()) {
                        keep(&self.dir, "keys", json!(true));
                    }
                    return Ok(());
                }
                self.gnome_key()?;
                BY_HAND.store(true, Ordering::SeqCst);
                keep(&self.dir, "keys", json!(true));
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

/// Once, when the app begins.
pub fn open(a: Asks) {
    if IT.set(a).is_ok() && wayland() {
        std::thread::spawn(|| {
            if let Some(a) = IT.get().filter(|a| read(&a.dir)["keys"] == true) {
                a.bind(8000, "");
            }
        });
    }
}
fn it() -> Option<&'static Asks> {
    IT.get().filter(|_| wayland())
}
/// Another key was chosen.
pub fn changed() {
    let Some(a) = it().filter(|a| read(&a.dir)["keys"] == true) else { return };
    std::thread::spawn(move || {
        if shortcuts().is_some() { _ = a.bind(THINKING_MS, "") } else { _ = a.gnome_key() }
    });
}
pub fn list() -> Vec<Value> {
    it().map(Asks::list).unwrap_or_default()
}
pub fn allow(id: &str) -> Vec<Value> {
    let Some(a) = it() else { return Vec::new() };
    let done = a.allow(id);
    let mut list = a.list();
    if let (Err(why), Some(p)) = (done, list.iter_mut().find(|p| p["id"] == id)) {
        p["why"] = json!(why);
    }
    list
}
/// Whether the desktop would come up with its question as soon as a task begins.
pub fn will_ask() -> bool {
    it().is_some_and(|a| token(&a.dir).is_empty() && (a.input)(json!({ "t": "access" }), 10_000).is_ok_and(|v| v["way"] == "asks" && v["ready"] != true))
}

/// The screens, where there is no X server that could tell.
pub fn screens() -> Vec<Display> {
    super::see_wayland::screens()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_get_the_names_of_the_portal() {
        let t = |k: &str| trigger(k);
        assert_eq!((t("CommandOrControl+Shift+Space").as_deref(), t("F2").as_deref(), t("Alt+G").as_deref()), (Some("CTRL+SHIFT+space"), Some("F2"), Some("ALT+g")));
        assert_eq!((t("ScrollLock").as_deref(), t("ControlRight"), t("AltRight"), t("")), (Some("Scroll_Lock"), None, None, None));
    }

    #[test]
    fn what_was_agreed_is_kept_and_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("glyphs-access-{}", std::process::id()));
        assert_eq!(token(&dir), "");
        keep(&dir, "screen", json!("abc"));
        keep(&dir, "keys", json!(true));
        assert_eq!((token(&dir).as_str(), read(&dir)["keys"].as_bool()), ("abc", Some(true)));
        assert_eq!(std::fs::metadata(file(&dir)).unwrap().permissions().mode() & 0o777, 0o600);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
