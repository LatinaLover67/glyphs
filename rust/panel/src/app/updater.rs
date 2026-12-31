//! Keeps Glyphs up to date. It looks for a new version on GitHub, fetches the installer, checks its fingerprint, and runs
//! it without a window while Glyphs is not in use. When that fails once, it leaves that version to the user, who has a
//! button for it.
use super::{
    cut::Cut,
    download::{Remote, download},
    later::{Later, after},
    live::Update as State,
    web::Web,
};
use crate::mind::{
    clock,
    js::{first, re},
};
use serde::Deserialize;
use std::{
    collections::HashMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Deserialize)]
struct File {
    #[serde(default)]
    name: String,
    size: u64,
    sha256: String,
}

/// What scripts/release.mjs writes beside the installer.
#[derive(Clone, Debug, Deserialize)]
struct Latest {
    version: String,
    /// The installer for Windows.
    #[serde(flatten)]
    file: File,
    /// The ones for the other systems, by what they are for.
    #[serde(default)]
    files: HashMap<String, File>,
}

pub trait Around: Send + Sync {
    fn on_state(&self, s: State);
    /// The user wants it to happen by itself.
    fn auto(&self) -> bool;
    /// Nothing would be interrupted.
    fn free(&self) -> bool;
    /// Nobody would even notice.
    fn calm(&self) -> bool;
    /// The panel is on the screen, so it has to be there again afterwards.
    fn visible(&self) -> bool;
    /// Runs the installer, which closes this program. Only when that fails, it comes back.
    fn run(&self, installer: &Path, shown: bool, log: &Path) -> Result<(), String>;
}

pub struct Options {
    /// "owner/repository" on GitHub. Empty: this copy does not update itself.
    pub repo: String,
    /// The version that is running.
    pub version: String,
    /// Which of the files is for this computer. Empty: the installer for Windows.
    pub file: String,
    /// The system asks for a password, so it only happens when the user presses the button.
    pub by_hand: bool,
    pub dir: PathBuf,
    pub web: Arc<dyn Web>,
    /// How long until it looks first, how often then, and how often it asks whether it is a good moment. In milliseconds.
    pub times: [u64; 3],
}

const MINUTE: u64 = 60_000;
/// It asks for a file of 127 bytes, so it may ask often.
pub const TIMES: [u64; 3] = [15_000, 10 * MINUTE, 10_000];
/// When the user comes back to Glyphs it looks again, but not each time.
const LATELY: Duration = Duration::from_millis(MINUTE);
/// After a download that failed. The next one could be another hundred megabytes for nothing.
const REST: Duration = Duration::from_millis(30 * MINUTE);
const FAILED: &str = "The update did not work. Press Update now to try again.";

pub fn newer(a: &str, b: &str) -> bool {
    let of = |v: &str| v.split('.').map(|n| n.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    of(a) > of(b)
}

#[derive(Default)]
struct Inner {
    state: State,
    next: Option<Latest>,
    /// Did not work by itself. It is not tried again unless the user asks.
    failed: String,
    /// The user pressed the button.
    asked: bool,
    busy: bool,
    looked: Option<Instant>,
    rest_until: Option<Instant>,
    timers: [Option<Later>; 2],
    going: bool,
}

pub struct Updater {
    o: Options,
    a: Arc<dyn Around>,
    s: Mutex<Inner>,
    cut: Cut,
    me: Weak<Updater>,
}

impl Updater {
    pub fn new(o: Options, a: Arc<dyn Around>) -> Arc<Updater> {
        let on = re!(r"^[\w.-]+\/[\w.-]+$").is(&o.repo);
        let state = State { status: if on { "idle" } else { "off" }, version: o.version.clone(), by_hand: o.by_hand, ..State::default() };
        let u = Arc::new_cyclic(|me| Updater { o, a, s: Mutex::new(Inner { state, ..Inner::default() }), cut: Cut::default(), me: me.clone() });
        if on {
            u.look_back();
        }
        u
    }

    pub fn state(&self) -> State {
        self.s.lock().unwrap().state.clone()
    }

    fn show(&self, f: impl FnOnce(&mut State)) {
        let now = {
            let mut s = self.s.lock().unwrap();
            f(&mut s.state);
            s.state.clone()
        };
        self.a.on_state(now);
    }

    pub fn start(&self) {
        let mut s = self.s.lock().unwrap();
        if s.state.status == "off" {
            return;
        }
        s.going = true;
        s.timers = [self.again(0, self.o.times[0]), self.again(1, self.o.times[2])];
    }

    /// Looks for a new version, or asks whether it is a good moment, and then once more after a while.
    fn again(&self, which: usize, ms: u64) -> Option<Later> {
        let me = self.me.clone();
        Some(after(ms, move || {
            let Some(u) = me.upgrade() else { return };
            {
                let mut s = u.s.lock().unwrap();
                if !s.going {
                    return;
                }
                s.timers[which] = u.again(which, u.o.times[1 + which]);
            }
            if which == 0 { u.check(false) } else { u.settle() }
        }))
    }

    /// The user is there, or the computer is awake again: has anything come out meanwhile?
    pub fn look(&self) {
        let s = self.s.lock().unwrap();
        if s.going && s.looked.is_none_or(|t| t.elapsed() > LATELY) {
            drop(s);
            let me = self.me.clone();
            std::thread::spawn(move || {
                if let Some(u) = me.upgrade() {
                    u.check(false);
                }
            });
        }
    }

    pub fn stop(&self) {
        let mut s = self.s.lock().unwrap();
        s.going = false;
        s.timers = [None, None];
        self.cut.cut();
    }

    /// `asked` when the user pressed the button. Otherwise it says nothing when it cannot look. It takes as long as it
    /// takes, so it is not called where somebody waits.
    pub fn check(&self, asked: bool) {
        let before = {
            let mut s = self.s.lock().unwrap();
            if s.busy || s.state.status == "off" {
                return;
            }
            (s.busy, s.looked) = (true, Some(Instant::now()));
            s.state.clone()
        };
        if asked {
            self.show(|s| (s.status, s.error) = ("checking", String::new()));
        }
        let found = self.ask();
        // The button may have been pressed meanwhile, and the installer is at work.
        if self.state().status != "installing" {
            match found {
                Ok(f) => self.found(f, before),
                Err(why) if !self.cut.is() => self.show(|s| {
                    let error = if asked { why.unwrap_or_else(|| "GitHub cannot be reached. Check your connection.".into()) } else { before.error.clone() };
                    *s = State { error, ..before };
                }),
                Err(_) => {}
            }
        }
        self.s.lock().unwrap().busy = false;
        // A press while it was looking had to wait for that.
        if self.s.lock().unwrap().asked {
            self.settle();
        }
    }

    fn found(&self, f: Latest, before: State) {
        let now = clock::now();
        if !newer(&f.version, &self.o.version) {
            self.s.lock().unwrap().next = None;
            self.tidy(None);
            self.show(|s| (s.status, s.next, s.error, s.checked) = ("idle", String::new(), String::new(), now));
        } else if before.status == "ready" && before.next == f.version {
            self.show(|s| *s = State { checked: now, ..before });
        } else {
            let (rests, failed, get) = {
                let mut s = self.s.lock().unwrap();
                s.next = Some(f.clone());
                let rests = s.rest_until.is_some_and(|t| Instant::now() < t) && !s.asked;
                (rests, s.failed == f.version, self.willful(&s) && !rests)
            };
            let error = match () {
                () if failed && before.error.is_empty() => FAILED.into(),
                () if failed || rests => before.error,
                () => String::new(),
            };
            self.show(|s| *s = State { status: "found", next: f.version, done: 0, total: f.file.size, error, checked: now, ..std::mem::take(s) });
            if get {
                self.get();
            }
        }
    }

    /// The user's button: fetches it if need be, and installs it as soon as no task is running.
    pub fn install(&self) {
        {
            let mut s = self.s.lock().unwrap();
            if s.next.is_none() || s.state.status == "installing" {
                return;
            }
            s.asked = true;
        }
        self.show(|s| s.error.clear());
        self.fetch();
        self.settle();
    }

    /// The switch in Settings was used.
    pub fn changed(&self) {
        let willful = self.willful(&self.s.lock().unwrap());
        if willful {
            self.fetch();
        }
    }

    fn fetch(&self) {
        {
            let mut s = self.s.lock().unwrap();
            if s.busy || s.state.status != "found" {
                return;
            }
            s.busy = true;
        }
        self.get();
        self.s.lock().unwrap().busy = false;
    }

    fn willful(&self, s: &Inner) -> bool {
        s.asked || (!self.o.by_hand && self.a.auto() && s.next.as_ref().is_none_or(|n| n.version != s.failed))
    }
    fn file(&self, v: &str) -> PathBuf {
        self.o.dir.join(match self.o.file.rsplit('-').next() {
            Some(end) if !end.is_empty() => format!("Glyphs-{v}.{end}"),
            _ => format!("Glyphs-Setup-{v}.exe"),
        })
    }
    fn note(&self) -> PathBuf {
        self.o.dir.join("pending.json")
    }
    fn log(&self) -> PathBuf {
        self.o.dir.join("error.txt")
    }
    fn base(&self) -> String {
        format!("https://github.com/{}/releases/latest/download", self.o.repo)
    }

    /// Words for the user, or none when it is the connection.
    fn ask(&self) -> Result<Latest, Option<String>> {
        let page = self.o.web.get(&format!("{}/latest.json", self.base()), 0).map_err(|_| None)?;
        match page.status {
            200 => {}
            404 => return Err(Some("No version has been published yet.".into())),
            _ => return Err(None),
        }
        let mut all = Vec::new();
        page.body.take(1 << 16).read_to_end(&mut all).map_err(|_| None)?;
        let fits = |f: &File| (1..=2_000_000_000).contains(&f.size) && re!(r"^[0-9a-f]{64}$").is(&f.sha256);
        let named = |f: &File| fits(f) && re!(r"^Glyphs[\w.-]{0,80}$").is(&f.name);
        let mut l: Latest = serde_json::from_slice(&all)
            .ok()
            .filter(|l: &Latest| re!(r"^\d{1,5}\.\d{1,5}\.\d{1,5}$").is(&l.version) && fits(&l.file) && l.files.values().all(named))
            .ok_or_else(|| Some("What was published there is not a version of Glyphs.".to_owned()))?;
        if self.o.file.is_empty() {
            l.file.name = "Glyphs.exe".into();
        } else {
            match l.files.remove(&self.o.file) {
                Some(f) => l.file = f,
                // A version that came out for other systems only is none for this one.
                None => l.version.clone_from(&self.o.version),
            }
        }
        Ok(l)
    }

    fn get(&self) {
        let Some(l) = self.s.lock().unwrap().next.clone() else { return };
        let to = self.file(&l.version);
        self.show(|s| (s.status, s.done, s.total, s.error) = ("loading", 0, l.file.size, String::new()));
        let _ = fs::create_dir_all(&self.o.dir);
        self.tidy(Some(&to));
        let f = Remote { name: "The update".into(), url: format!("{}/{}", self.base(), l.file.name), size: l.file.size, sum: l.file.sha256 };
        let mut shown = Instant::now();
        let done = download(&f, &to, &*self.o.web, &self.cut, &mut |done| {
            if shown.elapsed().as_millis() > 250 {
                shown = Instant::now();
                self.show(|s| s.done = done);
            }
        });
        match done {
            Ok(()) => self.show(|s| (s.status, s.done) = ("ready", f.size)),
            Err(why) => {
                {
                    let mut s = self.s.lock().unwrap();
                    (s.asked, s.rest_until) = (false, Some(Instant::now() + REST));
                }
                if !self.cut.is() {
                    self.show(|s| (s.status, s.error) = ("found", why.unwrap_or_else(|| "The update could not be downloaded.".into())));
                }
            }
        }
    }

    /// Installs what is ready, if this is a good moment.
    fn settle(&self) {
        let (next, asked) = {
            let s = self.s.lock().unwrap();
            if s.state.status != "ready" || !self.willful(&s) {
                return;
            }
            (s.state.next.clone(), s.asked)
        };
        if !(if asked { self.a.free() } else { self.a.calm() }) {
            return;
        }
        {
            let mut s = self.s.lock().unwrap();
            // Somebody else was quicker.
            if s.state.status != "ready" {
                return;
            }
            s.state.status = "installing";
        }
        self.show(|s| s.error.clear());
        let _ = fs::remove_file(self.log());
        // Read at the next start, to know whether it worked.
        let _ = fs::write(self.note(), serde_json::json!({ "version": next }).to_string());
        let _ = self.a.run(&self.file(&next), asked || self.a.visible(), &self.log());
        if self.cut.is() {
            return;
        }
        // Still here, so it did not work.
        {
            let mut s = self.s.lock().unwrap();
            (s.asked, s.failed) = (false, next);
        }
        let why = self.reason();
        self.show(|s| (s.status, s.error) = ("ready", why));
    }

    fn reason(&self) -> String {
        let said = fs::read_to_string(self.log()).unwrap_or_default();
        match said.trim_start_matches('\u{feff}').lines().next() {
            Some(l) if !l.is_empty() => first(l, 300).into(),
            _ => FAILED.into(),
        }
    }

    /// What became of the last update.
    fn look_back(&self) {
        let note: Option<serde_json::Value> = super::keep::load(&self.note());
        let Some(version) = note.as_ref().and_then(|n| n["version"].as_str()) else { return };
        if newer(version, &self.o.version) {
            let why = self.reason();
            let mut s = self.s.lock().unwrap();
            (s.failed, s.state.error) = (version.into(), why);
        } else {
            self.tidy(None);
        }
    }

    /// Installers that are done with.
    fn tidy(&self, except: Option<&Path>) {
        let keep = except.and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
        for f in fs::read_dir(&self.o.dir).into_iter().flatten().flatten() {
            let name = f.file_name().to_string_lossy().into_owned();
            let ours = re!(r"^(Glyphs-Setup-[\d.]+\.exe(\.part)?|Glyphs-[\d.]+\.(arm64|x64|appimage|deb)(\.part)?|pending\.json|error\.txt)$").is(&name);
            if ours && keep.as_ref().is_none_or(|k| !name.starts_with(k)) {
                let _ = fs::remove_file(f.path());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{download::tests::folder, web::Page};
    use std::{
        io::{self, Cursor},
        sync::atomic::{AtomicBool, Ordering::SeqCst},
    };

    const SUM: &str = "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9";

    /// GitHub as it finds it, how things are here, and what it did.
    #[derive(Default)]
    struct World {
        published: Mutex<Option<String>>,
        file: Mutex<Vec<u8>>,
        offline: AtomicBool,
        auto: AtomicBool,
        free: AtomicBool,
        calm: AtomicBool,
        /// It does not work, and this is why.
        broken: Mutex<Option<&'static str>>,
        urls: Mutex<Vec<String>>,
        ran: Mutex<Vec<(PathBuf, bool)>>,
    }

    impl Web for World {
        fn get(&self, url: &str, _: u64) -> io::Result<Page> {
            self.urls.lock().unwrap().push(url.rsplit('/').next().unwrap().into());
            if self.offline.load(SeqCst) {
                return Err(io::ErrorKind::NotConnected.into());
            }
            let (status, body) = match self.published.lock().unwrap().clone() {
                _ if url.ends_with(".exe") => (200, self.file.lock().unwrap().clone()),
                Some(p) => (200, p.into_bytes()),
                None => (404, Vec::new()),
            };
            Ok(Page { status, body: Box::new(Cursor::new(body)) })
        }
    }

    impl Around for World {
        fn on_state(&self, _: State) {}
        fn auto(&self) -> bool {
            self.auto.load(SeqCst)
        }
        fn free(&self) -> bool {
            self.free.load(SeqCst)
        }
        fn calm(&self) -> bool {
            self.calm.load(SeqCst)
        }
        fn visible(&self) -> bool {
            false
        }
        fn run(&self, installer: &Path, shown: bool, log: &Path) -> Result<(), String> {
            self.ran.lock().unwrap().push((installer.into(), shown));
            if let Some(why) = *self.broken.lock().unwrap() {
                fs::write(log, format!("\u{feff}{why}\r\n\r\nstack")).unwrap();
                return Err("1".into());
            }
            std::thread::sleep(Duration::from_secs(600));
            Ok(())
        }
    }

    fn published(version: &str) -> String {
        serde_json::json!({ "version": version, "size": 11, "sha256": SUM }).to_string()
    }

    fn make(dir: &Path, version: &str) -> (Arc<Updater>, Arc<World>) {
        let w = Arc::new(World { published: Mutex::new(Some(published("1.3.0"))), file: Mutex::new(b"hello world".to_vec()), ..World::default() });
        for on in [&w.auto, &w.free, &w.calm] {
            on.store(true, SeqCst);
        }
        let o = Options { repo: "someone/glyphs".into(), version: version.into(), file: String::new(), by_hand: false, dir: dir.into(), web: w.clone(), times: [1 << 30, 1 << 30, 10] };
        (Updater::new(o, w.clone()), w)
    }

    fn until(ok: impl Fn() -> bool) {
        for _ in 0..300 {
            if ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("it did not come to that");
    }

    #[test]
    fn a_new_version_waits_for_a_calm_moment_and_installs_itself() {
        assert!(newer("0.14.0", "0.13.9") && newer("0.10.0", "0.9.0") && newer("1.2.10", "1.2.9") && !newer("1.2.3", "1.2.3") && !newer("0.99.99", "1.0.0"));
        let d = folder("update");
        let (u, w) = make(&d, "1.2.9");
        w.calm.store(false, SeqCst);
        u.start();
        u.check(false);
        assert_eq!((w.urls.lock().unwrap().clone(), u.state().status), (vec!["latest.json".into(), "Glyphs.exe".into()], "ready"));
        std::thread::sleep(Duration::from_millis(60));
        assert!(w.ran.lock().unwrap().is_empty(), "not while Glyphs is in use");
        w.calm.store(true, SeqCst);
        until(|| w.ran.lock().unwrap().len() == 1);
        assert_eq!((w.ran.lock().unwrap()[0].clone(), u.state().status), ((d.join("Glyphs-Setup-1.3.0.exe"), false), "installing"));
        u.stop();
        // The next start is the new version, and clears up.
        make(&d, "1.3.0");
        assert_eq!(fs::read_dir(&d).unwrap().count(), 0);
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn nonsense_is_not_run_and_only_bothers_whoever_asked() {
        let d = folder("update-none");
        let (u, w) = make(&d, "1.2.9");
        for (p, says) in [(None, "published yet"), (Some("<html>".into()), "not a version"), (Some(published("9.9.9").replace(SUM, "x")), "not a version"), (Some(published("9.9.9/../..")), "not a version")] {
            *w.published.lock().unwrap() = p;
            u.check(false);
            assert_eq!(u.state().error, "");
            u.check(true);
            assert!(u.state().error.contains(says) && u.state().status == "idle", "{:?}", u.state());
            *w.published.lock().unwrap() = Some(published("1.2.0"));
            u.check(false);
            assert_eq!(u.state().error, "");
        }
        w.offline.store(true, SeqCst);
        u.check(true);
        assert!(u.state().error.contains("connection"));
        w.offline.store(false, SeqCst);
        (*w.published.lock().unwrap(), *w.file.lock().unwrap()) = (Some(published("1.3.0")), b"HELLO WORLD".to_vec());
        let fetched = || w.urls.lock().unwrap().iter().filter(|u| u.ends_with(".exe")).count();
        u.check(false);
        u.check(false);
        assert!(u.state().error.contains("not the file it should be") && u.state().status == "found");
        assert_eq!(fetched(), 1, "it is not begun anew every few minutes");
        u.install();
        assert_eq!((fetched(), w.ran.lock().unwrap().len()), (2, 0));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn the_button_works_when_it_is_off_and_after_it_failed() {
        let d = folder("update-off");
        let (u, w) = make(&d, "1.2.9");
        for no in [&w.auto, &w.calm, &w.free] {
            no.store(false, SeqCst);
        }
        *w.broken.lock().unwrap() = Some("There is not enough room.");
        u.start();
        u.check(false);
        assert_eq!((u.state().status, w.urls.lock().unwrap().len()), ("found", 1));
        u.install();
        assert_eq!((u.state().status, w.ran.lock().unwrap().len()), ("ready", 0), "a task goes first");
        w.free.store(true, SeqCst);
        until(|| w.ran.lock().unwrap().len() == 1 && u.state().status == "ready");
        assert!(w.ran.lock().unwrap()[0].1 && u.state().error == "There is not enough room.");
        w.auto.store(true, SeqCst);
        w.calm.store(true, SeqCst);
        u.check(false);
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(w.ran.lock().unwrap().len(), 1, "not over and over");
        u.stop();
        // Closed by the installer, but the old version came back.
        let (u, _) = make(&d, "1.2.9");
        assert_eq!(u.state().error, "There is not enough room.");
        u.check(false);
        assert_eq!((u.state().status, u.state().error.as_str()), ("found", "There is not enough room."));
        fs::remove_dir_all(d).unwrap();
    }
}
