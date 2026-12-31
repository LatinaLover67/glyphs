//! What stays on this computer between two starts: the settings, the reminders, what worked before, and the history when
//! the user wants one.
use super::{
    live::{Chip, uid},
    ports::Entry,
    trouble::Trouble,
};
use crate::{
    mind::{
        js::{first, re, squeeze},
        prefs::{History, Prefs},
        routines::{Doing, Routines},
        story::Given,
    },
    wire::unbase64,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, SystemTime},
};

/// None when there is nothing, or it cannot be read.
pub fn load<T: DeserializeOwned>(file: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(file).ok()?).ok()
}

/// Up to 0.25 the windows of Glyphs were made by a browser, which kept things of its own beside ours. Nobody reads them anymore.
pub fn tidy(dir: &Path) {
    const FOLDERS: [&str; 20] = [
        "blob_storage", "Cache", "Code Cache", "Crashpad", "databases", "DawnCache", "DawnGraphiteCache", "DawnWebGPUCache", "Dictionaries", "GPUCache", "IndexedDB", "Local Storage", "Network", "Partitions", "Service Worker", "Session Storage", "Shared Dictionary", "shared_proto_db", "VideoDecodeStats",
        "WebStorage",
    ];
    const FILES: [&str; 16] = [
        "Cookies", "Cookies-journal", "DevToolsActivePort", "DIPS", "DIPS-shm", "DIPS-wal", "Local State", "lockfile", "Network Persistent State", "Preferences", "SharedStorage", "SharedStorage-wal", "SingletonCookie", "SingletonLock", "TransportSecurity", "Trust Tokens",
    ];
    // Without this one, whatever has these names came from somebody else.
    if !dir.join("Local State").is_file() {
        return;
    }
    for f in FOLDERS {
        let _ = fs::remove_dir_all(dir.join(f));
    }
    for f in FILES.iter().filter(|f| **f != "Local State").chain(["SingletonSocket", "Trust Tokens-journal", "Local State"].iter()) {
        let _ = fs::remove_file(dir.join(f));
    }
}

/// Either all of it is there afterwards, or what was there before.
pub fn save(file: &Path, what: &impl Serialize) -> io::Result<()> {
    if let Some(d) = file.parent() {
        fs::create_dir_all(d)?;
    }
    let new = file.with_extension("json.tmp");
    fs::write(&new, serde_json::to_vec_pretty(what)?)?;
    fs::rename(&new, file)
}

// ---- Settings -------------------------------------------------------------------------------------------------------

pub struct Settings {
    file: PathBuf,
    now: Mutex<Prefs>,
}

impl Settings {
    pub fn open(dir: &Path) -> Settings {
        let file = dir.join("settings.json");
        let now = match fs::read(&file) {
            Err(_) => Prefs::default(),
            Ok(all) => serde_json::from_slice(&all).map_err(|e| e.to_string()).and_then(Prefs::read).unwrap_or_else(|why| {
                // The user keeps the unreadable file, instead of having it overwritten.
                let _ = fs::rename(&file, dir.join("settings.json.damaged"));
                eprintln!("settings: could not be read, starting from defaults: {why}");
                Prefs::default()
            }),
        };
        Settings { file, now: Mutex::new(now) }
    }

    pub fn get(&self) -> Prefs {
        self.now.lock().unwrap().clone()
    }

    /// Before, and now.
    pub fn set(&self, patch: &Value) -> Result<(Prefs, Prefs), String> {
        let mut now = self.now.lock().unwrap();
        let next = now.with(patch)?;
        save(&self.file, &next).map_err(|e| format!("The settings could not be saved. {e}"))?;
        Ok((std::mem::replace(&mut *now, next.clone()), next))
    }
}

// ---- What worked before ---------------------------------------------------------------------------------------------

/// In a file of its own. It is sent nowhere.
pub struct Memory {
    file: PathBuf,
    all: Mutex<Routines>,
}

impl Memory {
    pub fn open(dir: &Path) -> Memory {
        let file = dir.join("routines.json");
        // One that cannot be read anymore only held what can be found out again.
        let all: Vec<Value> = load(&file).unwrap_or_default();
        Memory { file, all: Mutex::new(Routines::new(all.into_iter().filter_map(|r| serde_json::from_value(r).ok()).collect())) }
    }

    pub fn with(&self, f: &mut dyn FnMut(&mut Routines)) {
        let mut all = self.all.lock().unwrap();
        f(&mut all);
        if std::mem::take(&mut all.changed)
            && let Err(e) = save(&self.file, &all.all)
        {
            eprintln!("memory: could not be saved: {e}");
        }
    }

    /// For people to read.
    pub fn said(&self) -> Value {
        let step = |s: &crate::mind::routines::Step| {
            if !s.why.is_empty() {
                return s.why.clone();
            }
            match &s.does {
                Doing::Open { name } => format!("Open {name}"),
                Doing::Click { on, .. } => format!("Click {}", on.name),
                Doing::Type { .. } => "Type".into(),
                Doing::Keys { keys, .. } => format!("Press {}", keys.join(" ")),
            }
        };
        self.all.lock().unwrap().all.iter().rev().map(|r| json!({ "ask": r.ask, "used": r.used, "steps": r.steps.iter().map(step).collect::<Vec<_>>() })).collect()
    }
}

// ---- History --------------------------------------------------------------------------------------------------------

const DAY: u64 = 86_400;
const ERRORS: &str = "errors.txt";

/// Optional record of what was done, one line for each thing. Pictures are only kept if the user turns that on, too.
pub struct Journal {
    pub dir: PathBuf,
}

fn stamp() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

impl Journal {
    pub fn new(dir: &Path) -> Journal {
        Journal { dir: dir.join("history") }
    }

    pub fn write(&self, e: &Entry, p: &Prefs) {
        if p.privacy.history == History::Off {
            return;
        }
        let at = stamp();
        let mut line = json!({ "at": at, "kind": e.kind, "text": e.text });
        for (k, v) in [("app", e.app), ("outcome", e.outcome)] {
            if !v.is_empty() {
                line[k] = json!(v);
            }
        }
        if let Err(e) = self.add(&at, line, e.picture.filter(|_| p.privacy.keep_screenshots && e.kind == "action")) {
            eprintln!("history: {e}");
        }
    }

    fn add(&self, at: &str, mut line: Value, picture: Option<&str>) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        if let Some(p) = picture {
            let name = format!("{}.jpg", at.replace([':', '.'], "-"));
            fs::write(self.dir.join(&name), unbase64(&p[p.find(',').map_or(0, |i| i + 1)..]))?;
            line["screenshot"] = json!(name);
        }
        fs::OpenOptions::new().create(true).append(true).open(self.dir.join(format!("{}.jsonl", &at[..10])))?.write_all(format!("{line}\n").as_bytes())
    }

    /// Notes that Claude did not answer, and why. Kept even without a history, or nobody could find out what went wrong.
    /// Never what was said or shown, and only the last 100.
    pub fn trouble(&self, t: &Trouble) {
        let file = self.dir.join(ERRORS);
        let before = fs::read_to_string(&file).unwrap_or_default();
        let mut all: Vec<&str> = before.lines().filter(|l| !l.is_empty()).collect();
        let line = format!("{}  {}  {}", stamp(), t.kind.name(), first(&squeeze(&t.detail), 200));
        all.push(&line);
        let last = all[all.len().saturating_sub(100)..].join("\n") + "\n";
        if let Err(e) = fs::create_dir_all(&self.dir).and_then(|()| fs::write(&file, last)) {
            eprintln!("errors: {e}");
        }
    }

    /// Deletes our own records that are older than the chosen time.
    pub fn prune(&self, p: &Prefs) {
        let days = match p.privacy.history {
            History::Off => 0,
            History::Day => 1,
            History::Week => 7,
            History::Month => 30,
        };
        let since = SystemTime::now() - Duration::from_secs(days * DAY);
        for f in self.files() {
            if fs::metadata(&f).and_then(|m| m.modified()).is_ok_and(|t| t < since) {
                let _ = fs::remove_file(f);
            }
        }
    }

    pub fn clear(&self) {
        for f in self.files().into_iter().chain([self.dir.join(ERRORS)]) {
            let _ = fs::remove_file(f);
        }
    }

    fn files(&self) -> Vec<PathBuf> {
        let ours = |p: &PathBuf| p.file_name().is_some_and(|n| re!(r"^\d{4}-\d{2}-\d{2}.*\.(jsonl|jpg)$").is(&n.to_string_lossy()));
        fs::read_dir(&self.dir).map(|d| d.flatten().map(|e| e.path()).filter(ours).collect()).unwrap_or_default()
    }
}

// ---- Files that the user gives ----------------------------------------------------------------------------------------

pub const FILES: usize = 8;
pub const TOO_MANY: &str = "Glyphs takes 8 files at a time. The others were left out.";

/// Given, but not sent yet.
#[derive(Default)]
pub struct Tray(Vec<(Chip, Given)>);

impl Tray {
    pub fn chips(&self) -> Vec<Chip> {
        self.0.iter().map(|f| f.0.clone()).collect()
    }

    /// What the user should hear about it, if anything.
    pub fn add(&mut self, files: Vec<Given>) -> &'static str {
        let many = files.len() + self.0.len() > FILES;
        for mut f in files.into_iter().take(FILES - self.0.len()) {
            let (Given::Text { name, .. } | Given::Image { name, .. } | Given::Pdf { name, .. }) = &mut f;
            // Names end up between quotation marks in what Claude reads.
            let plain = re!(r#"[\p{C}"<>]"#, "gu").put_all(name, " ");
            *name = match plain.trim() {
                "" => "File".into(),
                n => first(n, 120).into(),
            };
            self.0.push((Chip { id: uid(), ..Chip::of(&f) }, f));
        }
        if many { TOO_MANY } else { "" }
    }

    pub fn remove(&mut self, id: &str) {
        self.0.retain(|f| f.0.id != id);
    }

    /// They go along with the request that is sent now.
    pub fn take(&mut self) -> Vec<Given> {
        std::mem::take(&mut self.0).into_iter().map(|f| f.1).collect()
    }
}

/// What the user can be shown of the reminders.
#[derive(Serialize, Deserialize)]
pub struct Planned {
    pub id: String,
    pub when: String,
    pub what: String,
    pub task: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{download::tests::folder, trouble::Kind};

    #[test]
    fn only_what_the_browser_left_goes() {
        let d = std::env::temp_dir().join(format!("glyphs-tidy-{}", std::process::id()));
        fs::create_dir_all(d.join("Cache/x")).unwrap();
        fs::create_dir_all(d.join("models")).unwrap();
        fs::write(d.join("settings.json"), "{}").unwrap();
        tidy(&d);
        assert!(d.join("Cache/x").exists());
        fs::write(d.join("Local State"), "{}").unwrap();
        tidy(&d);
        let mut left: Vec<_> = fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, ["models", "settings.json"]);
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn settings_last_and_a_damaged_file_is_kept() {
        let d = folder("settings");
        let s = Settings::open(&d);
        let (old, new) = s.set(&json!({ "voice": { "key": "F2" } })).unwrap();
        assert_eq!((old.voice.key.as_str(), new.voice.key.as_str()), ("", "F2"));
        assert!(s.set(&json!({ "ink": "red" })).is_err());
        assert_eq!(Settings::open(&d).get(), new);
        fs::write(d.join("settings.json"), "{ no").unwrap();
        assert_eq!(Settings::open(&d).get(), Prefs::default());
        assert!(d.join("settings.json.damaged").exists());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_history_only_when_it_is_wanted() {
        let d = folder("history");
        let j = Journal::new(&d);
        let mut p = Prefs::default();
        let e = Entry { kind: "action", text: "Clicked", picture: Some("data:image/jpeg;base64,AAEC"), ..Entry::default() };
        j.write(&e, &p);
        assert!(!j.dir.exists());
        p.privacy.history = History::Week;
        j.write(&e, &p);
        p.privacy.keep_screenshots = true;
        j.write(&e, &p);
        assert_eq!(j.files().len(), 2);
        j.prune(&p);
        assert_eq!(j.files().len(), 2);
        for _ in 0..110 {
            j.trouble(&Trouble::from(Kind::Offline));
        }
        assert_eq!(fs::read_to_string(j.dir.join(ERRORS)).unwrap().lines().count(), 100);
        j.clear();
        assert_eq!(fs::read_dir(&j.dir).unwrap().count(), 0);
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn eight_files_at_a_time() {
        let mut t = Tray::default();
        let f = |n: &str| Given::Text { name: n.into(), text: "x".into() };
        assert_eq!(t.add(vec![f("a \"b\".txt"), f("  ")]), "");
        assert_eq!(t.chips().iter().map(|c| c.name.clone()).collect::<Vec<_>>(), ["a  b .txt", "File"]);
        assert!(!t.add((0..9).map(|_| f("n")).collect()).is_empty());
        let id = t.chips()[0].id.clone();
        t.remove(&id);
        assert_eq!((t.take().len(), t.chips().len()), (7, 0));
    }
}
