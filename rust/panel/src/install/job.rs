//! Puts Glyphs on the computer, brings it up to date, and takes it off again. Only for this user, so it never asks for
//! administrator rights. It notes every file and shortcut it makes, and removes nothing else.
use super::parcel::{Parcel, Trouble, safe};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
    thread::sleep,
    time::Duration,
};

pub const APP: &str = "Glyphs";
pub const EXE: &str = "Glyphs.exe";
const NOTE: &str = "installed.txt";
const FULL_PATH: &str = "Give the whole path, such as C:\\Apps\\Glyphs.";

type Done = Result<(), Trouble>;

/// What Windows lists it as.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub folder: PathBuf,
    pub version: String,
    /// Only written. In bytes.
    pub size: u64,
}

/// What only the system can do.
pub trait System: Send + Sync {
    fn free(&self, folder: &Path) -> Option<u64>;
    fn link(&self, at: &Path, target: &Path, about: &str) -> Done;
    fn target(&self, link: &Path) -> Option<PathBuf>;
    fn entry(&self, key: &str) -> Option<Entry>;
    fn list(&self, key: &str, e: &Entry) -> Done;
    fn unlist(&self, key: &str);
    /// It no longer starts with the computer.
    fn forget(&self, exe: &Path);
    /// Asks the Glyphs that runs to close.
    fn quit(&self, exe: &Path);
    fn running(&self, folder: &Path) -> Vec<u32>;
    fn kill(&self, id: u32);
}

/// Folders of the user.
#[derive(Clone, Debug, Default)]
pub struct Places {
    /// The app's settings, and its downloads.
    pub data: PathBuf,
    pub big: PathBuf,
    pub programs: PathBuf,
    pub desktop: PathBuf,
}

/// How far it is. The window looks at this, and may break it off.
#[derive(Default)]
pub struct Going {
    pub cancelled: AtomicBool,
    /// From here on it is too late to stop.
    pub settled: AtomicBool,
    now: Mutex<(f64, &'static str)>,
}
impl Going {
    fn say(&self, much: f64, what: &'static str) {
        let mut n = self.now.lock().unwrap();
        *n = (n.0.max(much), what);
    }
    pub fn now(&self) -> (f64, &'static str) {
        *self.now.lock().unwrap()
    }
    fn on(&self) -> bool {
        !self.cancelled.load(SeqCst)
    }
}

#[derive(Clone)]
pub struct Job {
    pub sys: Arc<dyn System>,
    pub at: Places,
    pub folder: PathBuf,
    /// Only tests use another name.
    pub key: String,
    pub desktop: bool,
    pub startup: bool,
    pub updates: bool,
    /// Removing takes the settings, too.
    pub everything: bool,
    /// A copy for tests: it leaves the Glyphs that is in use alone.
    pub apart: bool,
    /// How many files Repair found broken. None when it did not look, because another version was put in place.
    pub broken: Option<usize>,
    pub going: Arc<Going>,
    listed: Option<PathBuf>,
}

fn low(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/").trim_end_matches('/').to_lowercase()
}
fn same(a: &Path, b: &Path) -> bool {
    low(a) == low(b)
}
pub fn within(file: &Path, folder: &Path) -> bool {
    low(file).starts_with(&(low(folder) + "/"))
}

/// Makes a folder out of what was typed, or says what is wrong with it.
pub fn tidy(typed: &str) -> Result<PathBuf, Trouble> {
    let typed = typed.trim().trim_matches('"').replace('/', "\\");
    let mut parts = typed.split('\\');
    let drive = parts.next().unwrap_or_default();
    if typed.len() < 4 || drive.len() != 2 || !drive.starts_with(|c: char| c.is_ascii_alphabetic()) || !drive.ends_with(':') {
        return Err(FULL_PATH.into());
    }
    let mut all = Vec::new();
    for p in parts {
        // Windows drops those at the end of a name.
        let p = if p == ".." { p } else { p.trim_end_matches(['.', ' ']) };
        match p {
            "" => {}
            ".." => _ = all.pop(),
            p if p.contains(|c: char| c < ' ' || "<>:\"|?*".contains(c)) => return Err("A folder cannot be called that.".into()),
            p => all.push(p),
        }
    }
    // Always a folder of its own, so that nothing gets mixed up.
    if all.last().is_none_or(|l| !l.eq_ignore_ascii_case(APP)) {
        all.push(APP);
    }
    Ok(format!("{drive}\\{}", all.join("\\")).into())
}

/// Tries again for a while: virus scanners look into new files for a moment and hold on to them.
fn patient(mut f: impl FnMut() -> std::io::Result<()>) -> std::io::Result<()> {
    for _ in 0..25 {
        if f().is_ok() {
            return Ok(());
        }
        sleep(Duration::from_millis(200));
    }
    f()
}

/// Removes one of our own working folders. What was not made by us is never handed to this.
fn clear(folder: &Path) -> std::io::Result<()> {
    match fs::symlink_metadata(folder) {
        Err(_) => Ok(()),
        // A way to somewhere else. Only that is removed.
        Ok(m) if m.is_symlink() => fs::remove_dir(folder).or_else(|_| fs::remove_file(folder)),
        Ok(_) => fs::remove_dir_all(folder),
    }
}

fn files(folder: &Path, to: &mut Vec<PathBuf>) {
    for e in fs::read_dir(folder).into_iter().flatten().flatten() {
        match e.file_type() {
            Ok(t) if t.is_dir() => files(&e.path(), to),
            Ok(_) => to.push(e.path()),
            Err(_) => {}
        }
    }
}

/// What somebody else has put into the folder stays there.
fn keep(old: &Path, folder: &Path, ours: &HashSet<String>) -> std::io::Result<()> {
    let mut all = Vec::new();
    files(old, &mut all);
    for f in all {
        let Ok(name) = f.strip_prefix(old) else { continue };
        let to = folder.join(name);
        if ours.contains(&low(name)) || to.exists() {
            continue;
        }
        fs::create_dir_all(to.parent().unwrap_or(folder))?;
        fs::rename(f, to)?;
    }
    Ok(())
}

impl Job {
    pub fn new(sys: Arc<dyn System>, at: Places, folder: PathBuf) -> Self {
        Job { sys, at, folder, key: APP.into(), desktop: false, startup: true, updates: true, everything: false, apart: false, broken: None, going: Arc::default(), listed: None }
    }

    /// One of the settings in the app.
    pub fn setting(&self, name: &str) -> Option<String> {
        let all: serde_json::Value = serde_json::from_slice(&fs::read(self.at.data.join("settings.json")).ok()?).ok()?;
        Some(all[name].as_str()?.to_owned())
    }
    /// It was here before, with settings of its own.
    pub fn known(&self) -> bool {
        self.at.data.join("settings.json").exists()
    }
    /// The version that is installed. Also when files of it are missing: then it can be repaired.
    pub fn present(&mut self) -> Option<String> {
        let e = self.sys.entry(&self.key)?;
        if !e.folder.join(EXE).exists() && !e.folder.join(NOTE).exists() {
            return None;
        }
        (self.folder, self.listed) = (e.folder.clone(), Some(e.folder));
        Some(e.version)
    }

    fn noted_here(&self) -> bool {
        self.folder.join(NOTE).exists()
    }
    /// Ours, even if the note in it is lost.
    fn mine(&self) -> bool {
        self.noted_here() || self.listed.as_ref().is_some_and(|l| same(l, &self.folder))
    }
    /// What was noted when it was installed: its files, or its links.
    fn noted(&self, what: &str) -> Vec<String> {
        let all = fs::read(self.folder.join(NOTE)).unwrap_or_default();
        String::from_utf8_lossy(&all).lines().filter_map(|l| l.split_once('\t')).filter(|l| l.0 == what).map(|l| l.1.to_owned()).collect()
    }

    /// The shortcuts it has or should have.
    fn links(&self) -> Vec<PathBuf> {
        let name = format!("{APP}.lnk");
        let (first, second) = (self.at.programs.join(&name), self.at.desktop.join(&name));
        // An update leaves a shortcut where it is.
        let two = self.desktop || self.noted("link").iter().any(|l| same(Path::new(l), &second));
        if two { vec![first, second] } else { vec![first] }
    }
    fn note(&self, folder: &Path, p: &Parcel, links: &[PathBuf]) -> std::io::Result<()> {
        let mut all = format!("key\t{}\n", self.key);
        links.iter().for_each(|l| all += &format!("link\t{}\n", l.display()));
        p.items.iter().for_each(|i| all += &format!("file\t{}\n", i.path));
        fs::write(folder.join(NOTE), all)
    }
    fn announce(&self, p: &Parcel, links: &[PathBuf]) -> Done {
        for l in links {
            fs::create_dir_all(l.parent().unwrap_or(l))?;
            self.sys.link(l, &self.folder.join(EXE), "Sees your screen and works alongside you")?;
        }
        self.sys.list(&self.key, &Entry { folder: self.folder.clone(), version: p.version.clone(), size: p.size() })
    }

    fn room(&self, size: u64) -> Done {
        let root: String = self.folder.to_string_lossy().chars().take(2).collect();
        let free = self.sys.free(&self.folder).ok_or_else(|| Trouble::Said(format!("There is no drive {root} on this computer.")))?;
        if free < size + (200 << 20) {
            return Err(Trouble::Said(format!("There is not enough room on {root} Glyphs needs {} MB.", (size >> 20) + 200)));
        }
        Ok(())
    }

    /// Asks a running Glyphs to close, waits, and only then closes what still runs out of our folder.
    fn close(&self, instead: &Path) -> Done {
        let own = self.folder.join(EXE);
        // The one that is installed knows best how to reach itself.
        let exe = if own.exists() { &own } else { instead };
        if !self.apart && exe.exists() && !self.sys.running(&self.folder).is_empty() {
            self.sys.quit(exe);
        }
        for waited in 0..90 {
            let all = self.sys.running(&self.folder);
            if all.is_empty() {
                return Ok(());
            }
            if waited >= 60 {
                all.into_iter().for_each(|id| self.sys.kill(id));
            }
            sleep(Duration::from_millis(100));
        }
        Err("Glyphs is still running. Close it, then try again.".into())
    }

    pub fn install(&self, p: &Parcel) -> Done {
        let foreign = fs::read_dir(&self.folder).is_ok_and(|mut d| d.next().is_some()) && !self.mine();
        if foreign {
            return Err(Trouble::Said(format!("There are other things in {} already. Choose another folder.", self.folder.display())));
        }
        self.room(p.size())?;
        let beside = |end: &str| PathBuf::from(format!("{}{end}", self.folder.display()));
        let (fresh, old) = (beside(".new"), beside(".old"));
        let done = self.swap(p, &fresh, &old);
        if done.is_err() {
            let _ = clear(&fresh);
        }
        done
    }

    fn swap(&self, p: &Parcel, fresh: &Path, old: &Path) -> Done {
        let g = &self.going;
        g.say(0.0, "Unpacking");
        clear(fresh)?;
        fs::create_dir_all(fresh)?;
        p.unpack(fresh, &mut |v| {
            g.say(v * 0.94, "Unpacking");
            g.on()
        })?;
        g.settled.store(true, SeqCst);
        // Between the last look and this, somebody may have clicked.
        if !g.on() {
            return Err(Trouble::Stopped);
        }
        g.say(0.95, "Putting it in place");
        let links = self.links();
        self.note(fresh, p, &links)?;

        self.close(&fresh.join(EXE))?;
        clear(old)?;
        let before = self.folder.exists();
        let mut ours: HashSet<String> = self.noted("file").iter().map(|f| low(Path::new(f))).collect();
        ours.insert(NOTE.into());
        if before {
            patient(|| fs::rename(&self.folder, old))?;
        }
        if let Err(e) = patient(|| fs::rename(fresh, &self.folder)) {
            if before {
                fs::rename(old, &self.folder)?;
            }
            return Err(e.into());
        }
        g.say(0.98, "Putting it in place");
        if before {
            keep(old, &self.folder, &ours)?;
        }
        self.announce(p, &links)?;
        if !(self.startup && self.updates) && !self.known() && !self.apart {
            fs::create_dir_all(&self.at.data)?;
            fs::write(self.at.data.join("settings.json"), format!("{{ \"startup\": {}, \"autoUpdate\": {} }}", self.startup, self.updates))?;
        }
        // Something may still read in it. Then the next update takes it away.
        let _ = clear(old);
        g.say(1.0, "Done");
        Ok(())
    }

    /// Looks at every file. If one is missing or changed, all are put in place anew, and otherwise only the shortcuts and
    /// the entry in Windows.
    pub fn repair(&mut self, p: &Parcel, same: bool) -> Done {
        if !same {
            return self.install(p);
        }
        let g = self.going.clone();
        g.say(0.0, "Checking every file");
        let n = p.broken(&self.folder, &mut |v| {
            g.say(v * 0.4, "Checking every file");
            g.on()
        })?;
        self.broken = Some(n + !self.noted_here() as usize);
        if self.broken != Some(0) {
            return self.install(p);
        }
        g.settled.store(true, SeqCst);
        g.say(0.9, "Renewing the shortcuts");
        let links = self.links();
        self.note(&self.folder, p, &links)?;
        self.announce(p, &links)?;
        g.say(1.0, "Done");
        Ok(())
    }

    /// With the parcel at hand, also when the note of what was installed is lost.
    #[allow(clippy::permissions_set_readonly_false)]
    pub fn remove(&self, p: Option<&Parcel>) -> Done {
        let lost = !self.noted_here();
        let (g, here) = (&self.going, &self.folder);
        let files: Vec<PathBuf> = match p {
            Some(p) if lost && self.mine() => p.items.iter().filter_map(|i| safe(&i.path)).collect(),
            _ if lost => return Err(Trouble::Said(format!("Glyphs is not in {} any more.", here.display()))),
            _ => self.noted("file").iter().filter_map(|f| safe(f)).collect(),
        };
        g.settled.store(true, SeqCst);
        g.say(0.05, "Closing Glyphs");
        let key = self.noted("key").into_iter().next().unwrap_or(self.key.clone());
        let links = if lost { self.links() } else { self.noted("link").into_iter().map(PathBuf::from).collect() };
        self.close(&here.join(EXE))?;
        g.say(0.2, "Removing");
        for l in links {
            if self.sys.target(&l).is_some_and(|t| within(&t, here)) {
                fs::remove_file(l)?;
            }
        }
        for (n, f) in files.iter().map(PathBuf::as_path).chain([Path::new(NOTE)]).enumerate() {
            let path = here.join(f);
            patient(|| match fs::metadata(&path) {
                Err(_) => Ok(()),
                Ok(m) => {
                    if m.permissions().readonly() {
                        let mut may = m.permissions();
                        may.set_readonly(false);
                        fs::set_permissions(&path, may)?;
                    }
                    fs::remove_file(&path)
                }
            })?;
            g.say(0.2 + 0.6 * (n + 1) as f64 / (files.len() + 1) as f64, "Removing");
        }
        // Deepest first, and only what is empty now.
        let mut folders: Vec<&Path> = files.iter().flat_map(|f| f.ancestors().skip(1)).filter(|d| !d.as_os_str().is_empty()).collect();
        folders.sort_by_key(|d| std::cmp::Reverse(d.as_os_str().len()));
        folders.dedup();
        for d in folders {
            let _ = fs::remove_dir(here.join(d));
        }
        let _ = fs::remove_dir(here);
        if self.sys.entry(&key).is_some_and(|e| same(&e.folder, here)) {
            self.sys.unlist(&key);
        }
        self.sys.forget(&here.join(EXE));
        if !self.apart {
            let _ = clear(&self.at.big.join("updates"));
            if self.everything {
                g.say(0.85, "Removing your settings");
                patient(|| clear(&self.at.data))?;
                patient(|| clear(&self.at.big))?;
            }
        }
        g.say(1.0, "Done");
        Ok(())
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::install::parcel::pack;

    /// A system that only remembers.
    #[derive(Default)]
    pub struct Fake {
        pub entries: Mutex<Vec<(String, Entry)>>,
        pub did: Mutex<Vec<String>>,
        /// Runs until it is asked this often whether it still does.
        pub runs: Mutex<usize>,
        pub full: AtomicBool,
    }
    impl System for Fake {
        fn free(&self, _: &Path) -> Option<u64> {
            Some(if self.full.load(SeqCst) { 5 } else { 1 << 40 })
        }
        fn link(&self, at: &Path, target: &Path, _: &str) -> Done {
            Ok(fs::write(at, target.to_string_lossy().as_bytes())?)
        }
        fn target(&self, link: &Path) -> Option<PathBuf> {
            fs::read_to_string(link).ok().map(Into::into)
        }
        fn entry(&self, key: &str) -> Option<Entry> {
            self.entries.lock().unwrap().iter().find(|e| e.0 == key).map(|e| e.1.clone())
        }
        fn list(&self, key: &str, e: &Entry) -> Done {
            self.unlist(key);
            self.entries.lock().unwrap().push((key.into(), e.clone()));
            Ok(())
        }
        fn unlist(&self, key: &str) {
            self.entries.lock().unwrap().retain(|e| e.0 != key);
        }
        fn forget(&self, _: &Path) {
            self.did.lock().unwrap().push("forget".into());
        }
        fn quit(&self, exe: &Path) {
            self.did.lock().unwrap().push(format!("quit {}", exe.parent().unwrap().file_name().unwrap().to_string_lossy()));
        }
        fn running(&self, _: &Path) -> Vec<u32> {
            let mut n = self.runs.lock().unwrap();
            *n = n.saturating_sub(1);
            if *n > 0 { vec![7] } else { vec![] }
        }
        fn kill(&self, _: u32) {
            *self.runs.lock().unwrap() = 0;
        }
    }

    pub fn parcel(at: &Path, version: &str, files: &[(&str, &str)]) -> Parcel {
        let d = at.join(format!("parcel-{version}"));
        for (name, text) in files {
            let f = d.join(name);
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            fs::write(f, text).unwrap();
        }
        Parcel::read(pack(&d, version).unwrap().leak()).ok().unwrap()
    }
    pub fn place(name: &str) -> (PathBuf, Arc<Fake>, Job) {
        let d = std::env::temp_dir().join(format!("glyphs-job-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let (sys, at) = (Arc::new(Fake::default()), |n: &str| d.join(n));
        let job = Job::new(sys.clone(), Places { data: at("data"), big: at("big"), programs: at("menu"), desktop: at("desk") }, d.join("Programs").join(APP));
        (d, sys, job)
    }
    fn anew(j: &Job) -> Job {
        Job { going: Arc::default(), ..j.clone() }
    }

    #[test]
    fn what_is_typed_becomes_a_folder() {
        let is = |t: &str| tidy(t).map(|p| p.to_string_lossy().into_owned());
        assert_eq!(is(" \"D:/Apps\" "), Ok("D:\\Apps\\Glyphs".into()));
        assert_eq!(is("c:\\Apps\\..\\glyphs\\"), Ok("c:\\glyphs".into()));
        for bad in ["", "Apps", "C:", "\\\\host\\share", "C:Apps\\x", "%TEMP%"] {
            assert_eq!(is(bad), Err(FULL_PATH.into()), "{bad}");
        }
        assert!(is("C:\\a|b").is_err() && is("C:\\a:b").is_err());
        assert!(within(Path::new("C:\\A\\Glyphs\\x.exe"), Path::new("c:\\a\\glyphs")) && !within(Path::new("C:\\A\\Glyphs2\\x"), Path::new("C:\\A\\Glyphs")));
    }

    #[test]
    fn it_comes_is_renewed_and_goes() {
        let (d, sys, mut j) = place("whole");
        (j.desktop, j.startup) = (true, false);
        let one = parcel(&d, "1.0.0", &[(EXE, "one"), ("old/gone.dll", "x"), ("LICENSE.txt", "l")]);
        assert_eq!(j.install(&one), Ok(()));
        assert_eq!(j.going.now(), (1.0, "Done"));
        assert_eq!(fs::read_to_string(j.folder.join(EXE)).unwrap(), "one");
        assert_eq!(fs::read_to_string(d.join("data/settings.json")).unwrap(), "{ \"startup\": false, \"autoUpdate\": true }");
        assert!(d.join("menu/Glyphs.lnk").exists() && d.join("desk/Glyphs.lnk").exists());

        // A newer one. The shortcut and what somebody else has put there stay, and it is asked to close.
        fs::write(j.folder.join("mine.txt"), "mine").unwrap();
        let mut j = anew(&j);
        (j.desktop, j.folder) = (false, d.join("elsewhere"));
        assert_eq!(j.present(), Some("1.0.0".into()));
        *sys.runs.lock().unwrap() = 4;
        let two = parcel(&d, "2.0.0", &[(EXE, "two"), ("helper.exe", "h")]);
        assert_eq!(j.install(&two), Ok(()));
        assert_eq!(sys.did.lock().unwrap().join(","), "quit Glyphs");
        assert!(j.folder.join("helper.exe").exists() && j.folder.join("mine.txt").exists() && !j.folder.join("old").exists());
        assert!(d.join("desk/Glyphs.lnk").exists() && !d.join("Programs/Glyphs.old").exists() && !d.join("Programs/Glyphs.new").exists());

        // Nothing is broken, and then two are.
        let mut j = anew(&j);
        fs::remove_file(d.join("menu/Glyphs.lnk")).unwrap();
        assert_eq!((j.repair(&two, true), j.broken), (Ok(()), Some(0)));
        assert!(d.join("menu/Glyphs.lnk").exists());
        fs::remove_file(j.folder.join("helper.exe")).unwrap();
        fs::write(j.folder.join(EXE), "bad").unwrap();
        let mut j = anew(&j);
        assert_eq!((j.repair(&two, true), j.broken), (Ok(()), Some(2)));
        assert_eq!(fs::read_to_string(j.folder.join(EXE)).unwrap(), "two");

        // A shortcut of the same name that leads elsewhere is not ours.
        fs::write(d.join("desk/Glyphs.lnk"), "/somewhere/else").unwrap();
        fs::create_dir_all(d.join("big/updates")).unwrap();
        let mut j = anew(&j);
        assert_eq!(j.remove(None), Ok(()));
        assert!(!d.join("menu/Glyphs.lnk").exists() && d.join("desk/Glyphs.lnk").exists());
        assert_eq!(fs::read_dir(&j.folder).unwrap().count(), 1);
        assert!(j.present().is_none() && d.join("data/settings.json").exists() && d.join("big").exists() && !d.join("big/updates").exists());
        assert!(matches!(j.remove(None), Err(Trouble::Said(t)) if t.ends_with("any more.")));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn it_leaves_other_things_alone() {
        let (d, sys, j) = place("other");
        let p = parcel(&d, "1.0.0", &[(EXE, "one"), ("sub/a", "a")]);
        fs::create_dir_all(&j.folder).unwrap();
        fs::write(j.folder.join("photo.png"), "p").unwrap();
        assert!(matches!(j.install(&p), Err(Trouble::Said(t)) if t.starts_with("There are other things in")));
        fs::remove_file(j.folder.join("photo.png")).unwrap();
        sys.full.store(true, SeqCst);
        assert!(matches!(j.install(&p), Err(Trouble::Said(t)) if t.ends_with("needs 200 MB.")));
        sys.full.store(false, SeqCst);
        j.going.cancelled.store(true, SeqCst);
        assert_eq!(j.install(&p), Err(Trouble::Stopped));
        assert!(!d.join("Programs/Glyphs.new").exists());

        // The note is lost: with the parcel it can still be removed, and everything with it.
        let mut j2 = anew(&j);
        assert_eq!(j2.install(&p), Ok(()));
        fs::remove_file(j2.folder.join(NOTE)).unwrap();
        fs::create_dir_all(d.join("data")).unwrap();
        assert!(j2.present().is_some());
        assert!(j2.remove(None).is_err());
        j2.everything = true;
        assert_eq!(j2.remove(Some(&p)), Ok(()));
        assert!(!j2.folder.exists() && !d.join("data").exists() && !d.join("big").exists() && d.join("Programs").exists());
        fs::remove_dir_all(d).unwrap();
    }
}
