//! Opens what has a name: installed apps, websites, searches, settings pages and the user's own folders. Never a file
//! or a command.
use super::{
    hands::a_moment,
    ports::{Opened, Opening, Openings, Seek},
};
use crate::mind::{
    js::{len, re},
    places::{self, Place, bare_name, is_browser, plain, read_address, search_for},
    request::{self, Known, Target, browser_named},
    ui::Window,
};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct App {
    pub name: String,
    pub id: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Thing {
    App(App),
    Place(Place),
}

impl Thing {
    fn name(&self) -> &str {
        match self {
            Thing::App(a) => &a.name,
            Thing::Place(Place::Web { name, .. } | Place::Settings { name, .. } | Place::Folder { name, .. }) => name,
        }
    }
}

/// What the system does for it.
pub trait Around: Send + Sync {
    /// Open windows, front to back, without our own.
    fn windows(&self) -> Vec<Window>;
    fn focus(&self, id: &str) -> bool;
    fn installed(&self) -> Vec<App>;
    fn start(&self, a: &App) -> Result<(), String>;
    /// Hands an address to whatever the system uses for it.
    fn open_url(&self, url: &str) -> Result<(), String>;
    fn open_folder(&self, which: &str) -> Result<(), String>;
    /// Where the browser of this name is. None when it is not installed: then the usual one opens the page.
    fn browser(&self, name: &str) -> Option<PathBuf>;
    fn start_browser(&self, exe: PathBuf, url: &str) -> Result<(), String>;
}

/// From this score on, there is no doubt that the app is meant: it has this very name, or this is its last word.
const CERTAIN: f64 = 80.5;
const STEP_MS: u64 = 100;
const PATIENCE_MS: u64 = 5000;
/// After that, something may have been installed.
const OLD: Duration = Duration::from_secs(300);

fn simplify(s: &str) -> String {
    let t = re!(r"\.(exe|app|lnk)$").put(&s.to_lowercase(), "");
    re!(r"[^\p{L}\p{N}]+", "gu").put_all(&t, " ").trim().into()
}

/// Which of these names fits best to one that was typed or spoken.
pub fn match_app<'a, T>(query: &str, all: &'a [T], name: impl Fn(&T) -> &str, at_least: f64) -> Option<&'a T> {
    let q = simplify(query);
    if q.is_empty() {
        return None;
    }
    let (mut best, mut most) = (None, at_least);
    for a in all {
        let n = simplify(name(a));
        let words: Vec<&str> = n.split(' ').collect();
        let score = if n.is_empty() || re!(r"\b(uninstall|help|readme|website)\b").is(&n) {
            0
        } else if n == q {
            100
        } else if words.last() == Some(&q.as_str()) {
            85 // "Chrome" for "Google Chrome"
        } else if n.starts_with(&format!("{q} ")) {
            80
        } else if words.contains(&q.as_str()) {
            70
        } else if q.split(' ').all(|w| words.contains(&w)) {
            65
        } else if n.starts_with(&q) {
            55
        } else {
            0
        };
        // The shorter name on a tie.
        let score = if score > 0 { score as f64 - len(&n) as f64 / 100.0 } else { 0.0 };
        if score > most {
            (best, most) = (Some(a), score);
        }
    }
    best
}

pub struct Opener {
    a: Arc<dyn Around>,
    list: Mutex<Option<(Instant, Vec<App>)>>,
    me: Weak<Opener>,
}

/// The user's own words, compared with what there is.
struct Here<'a>(&'a Opener);

impl Known for Here<'_> {
    type Thing = Thing;
    fn find(&mut self, t: &Target) -> Option<Thing> {
        self.0.certain(t)
    }
    /// The name of a site that is in no list. A search finds it.
    fn guess(&mut self, t: &Target) -> Option<Thing> {
        let Target::Open { what, browser, create: false } = t else { return None };
        if browser.is_none() && !re!(r"\b(?:web\s?site|site|web\s?page|homepage)[\s.!?]*$", "i").is(what) {
            return None;
        }
        let name = t.name();
        let fits = !name.is_empty() && plain(&name).split(' ').count() <= 6 && !re!(r"^(?:new|another|next|previous|last|this|that|it)\b", "i").is(&name);
        fits.then(|| search_for(&name, "google")).flatten().map(Thing::Place)
    }
    fn site(&self, t: &Thing) -> Option<String> {
        match t {
            Thing::Place(Place::Web { name, .. }) => Some(if name == "your browser" { "google".into() } else { name.clone() }),
            Thing::App(a) if browser_named(&a.name).is_some() => Some("google".into()),
            _ => None,
        }
    }
}

fn web(a: &places::Address) -> Thing {
    Thing::Place(Place::Web { name: a.host.strip_prefix("www.").unwrap_or(&a.host).into(), url: a.href(), seek: None })
}

impl Opener {
    pub fn new(a: Arc<dyn Around>) -> Arc<Opener> {
        Arc::new_cyclic(|me| Opener { a, list: Mutex::default(), me: me.clone() })
    }

    // ---- What there is -----------------------------------------------------------------------------------------

    pub fn apps(&self) -> Vec<App> {
        let mut l = self.list.lock().unwrap();
        if let Some((when, all)) = &mut *l {
            if when.elapsed() > OLD && let Some(me) = self.me.upgrade() {
                *when = Instant::now();
                std::thread::spawn(move || me.look_up());
            }
            return all.clone();
        }
        let all = self.a.installed();
        // An empty answer means it did not work, so the next question asks again.
        *l = (!all.is_empty()).then(|| (Instant::now(), all.clone()));
        all
    }
    fn look_up(&self) {
        let all = self.a.installed();
        if !all.is_empty() {
            *self.list.lock().unwrap() = Some((Instant::now(), all));
        }
    }
    fn app(&self, name: &str, at_least: f64) -> Option<Thing> {
        match_app(name, &self.apps(), |a| &a.name, at_least).cloned().map(Thing::App)
    }

    /// What is certainly meant by the user's own words. Everything less than certain is for Claude to find out.
    fn certain(&self, t: &Target) -> Option<Thing> {
        let (what, browser, create) = match t {
            Target::Search { what, on, .. } => return search_for(what, on).map(Thing::Place),
            Target::Open { what, browser, create } => (what, browser, *create),
        };
        let name = bare_name(what);
        if let Some(a) = read_address(&name) {
            return Some(web(&a));
        }
        let place = places::find(what, true, false, create);
        if browser.is_some() || create {
            return place.filter(|p| matches!(p, Place::Web { .. })).map(Thing::Place);
        }
        // An app of exactly this name comes before a website, and a website before an app that is only called something like it.
        let exact = self.apps().into_iter().find(|a| simplify(&a.name) == simplify(&name));
        exact.map(Thing::App).or(place.map(Thing::Place)).or_else(|| self.app(&name, CERTAIN))
    }

    // ---- Opening it --------------------------------------------------------------------------------------------

    pub fn plan(&self, request: &str, here: Option<&str>) -> Option<Openings> {
        let plan = request::read(request, &mut Here(self), here)?;
        let me = self.me.upgrade()?;
        let things = plan.steps.into_iter().map(|mut s| {
            let browser = s.target.browser().clone();
            let seek = match &s.thing {
                Thing::Place(Place::Web { name, seek: Some(what), .. }) => Some(Seek { what: what.clone(), site: name.clone(), anew: browser.as_ref().is_some_and(|b| b != "default") }),
                _ => None,
            };
            let (me, name) = (me.clone(), s.thing.name().to_owned());
            Opening { name, open: Arc::new(move || me.start(&s.thing, browser.as_deref())), seek }
        });
        Some(Openings { things: things.collect(), rest: plan.rest })
    }

    pub fn open(&self, name: &str) -> Opened {
        let not = |message: String| Opened { ok: false, name: name.into(), message };
        if re!("^ms-settings:[a-z-]{1,60}$", "i").is(name.trim()) {
            return self.start(&Thing::Place(Place::Settings { name: "Settings".into(), url: name.trim().to_lowercase() }), None);
        }
        if let Some(a) = read_address(name) {
            if !a.is_harmless() {
                return not("Only plain addresses are opened this way, without \"?\" or \"#\". Open the website first, then go on from there.".into());
            }
            return self.start(&web(&a), None);
        }
        let thing = self
            .certain(&Target::Open { what: name.into(), browser: None, create: false })
            .or_else(|| places::find(name, true, true, false).map(Thing::Place))
            .or_else(|| self.app(name, 0.0));
        match thing {
            Some(t) => self.start(&t, None),
            // It may be running without being installed.
            None => self.bring_forward(name).unwrap_or_else(|| not(format!("No app or website called \"{name}\" was found."))),
        }
    }

    fn bring_forward(&self, name: &str) -> Option<Opened> {
        let all = self.a.windows();
        let last = |w: &Window| re!(" [-–—] ").split(&w.title).last().map(|s| s.to_string()).unwrap_or_default();
        let titled: Vec<(String, &Window)> = all.iter().map(|w| (last(w), w)).collect();
        let (id, name) = match match_app(name, &all, |w| &w.name, 0.0) {
            Some(w) => (&w.id, w.name.clone()),
            None => match_app(name, &titled, |t| &t.0, 0.0).map(|t| (&t.1.id, t.0.clone()))?,
        };
        self.a.focus(id).then(|| Opened { ok: true, message: format!("{name} was already open and is now in front."), name })
    }

    fn start(&self, thing: &Thing, browser: Option<&str>) -> Opened {
        let before = self.a.windows();
        let name = thing.name().to_owned();
        let done = match thing {
            Thing::App(a) => {
                if let Some(there) = self.bring_forward(&a.name) {
                    return there;
                }
                self.a.start(a)
            }
            Thing::Place(Place::Web { url, .. }) => match browser.filter(|b| *b != "default").and_then(|b| self.a.browser(b)) {
                Some(exe) => self.a.start_browser(exe, url),
                None => self.a.open_url(url),
            },
            Thing::Place(Place::Settings { url, .. }) => self.a.open_url(url),
            Thing::Place(Place::Folder { folder, .. }) => self.a.open_folder(folder),
        };
        if let Err(e) = done {
            return Opened { ok: false, message: format!("Could not open {name}. {e}"), name };
        }
        self.to_front(&before, |w| match thing {
            Thing::App(a) => match_app(&a.name, std::slice::from_ref(w), |w| &w.name, 0.0).is_some(),
            Thing::Place(Place::Web { .. }) => is_browser(&w.app),
            Thing::Place(Place::Settings { .. }) => re!("^(ApplicationFrameHost|SystemSettings|gnome-control-center|systemsettings)", "i").is(&w.app),
            Thing::Place(Place::Folder { .. }) => re!(r"^(explorer|finder|nautilus|org\.gnome\.nautilus|nemo|caja|thunar|dolphin|pcmanfm)", "i").is(&w.app),
        });
        Opened { ok: true, message: format!("Opening {name}. It may take a moment to appear."), name }
    }

    /// Waits until what was opened is in front. When the request was spoken, the keyboard belongs to some other app,
    /// and Windows then leaves the new window behind it.
    fn to_front(&self, before: &[Window], fits: impl Fn(&Window) -> bool) {
        let changed = |w: &Window| !before.iter().any(|b| b.id == w.id && b.title == w.title);
        for waited in (STEP_MS..=PATIENCE_MS).step_by(STEP_MS as usize) {
            a_moment(STEP_MS);
            let now: Vec<Window> = self.a.windows().into_iter().filter(|w| !w.minimized).collect();
            if now.first().is_some_and(|w| fits(w) && (changed(w) || waited >= 1000)) {
                return;
            }
            if waited >= 1400 && let Some(behind) = now.iter().find(|w| fits(w) && (changed(w) || waited >= 2600)) {
                self.a.focus(&behind.id);
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Pc {
        open: Mutex<Vec<Window>>,
        did: Mutex<Vec<String>>,
    }
    fn window(id: &str, name: &str, app: &str, title: &str) -> Window {
        Window { id: id.into(), name: name.into(), app: app.into(), title: title.into(), ..Default::default() }
    }
    impl Pc {
        fn note(&self, s: String, w: Window) -> Result<(), String> {
            self.did.lock().unwrap().push(s);
            self.open.lock().unwrap().insert(0, w);
            Ok(())
        }
    }
    impl Around for Pc {
        fn windows(&self) -> Vec<Window> {
            self.open.lock().unwrap().clone()
        }
        fn focus(&self, id: &str) -> bool {
            self.did.lock().unwrap().push(format!("focus {id}"));
            true
        }
        fn installed(&self) -> Vec<App> {
            ["Google Chrome", "Notepad", "Notepad++", "Uninstall Notepad", "Spotify"].map(|n| App { name: n.into(), id: format!("id-{n}") }).into()
        }
        fn start(&self, a: &App) -> Result<(), String> {
            self.note(format!("start {}", a.id), window("9", &a.name, "x.exe", &a.name))
        }
        fn open_url(&self, url: &str) -> Result<(), String> {
            self.note(format!("url {url}"), window("8", "Microsoft Edge", "msedge.exe", url))
        }
        fn open_folder(&self, which: &str) -> Result<(), String> {
            Err(format!("no {which}"))
        }
        fn browser(&self, name: &str) -> Option<PathBuf> {
            (name == "chrome").then(|| "chrome.exe".into())
        }
        fn start_browser(&self, exe: PathBuf, url: &str) -> Result<(), String> {
            self.note(format!("{} {url}", exe.display()), window("7", "Google Chrome", "chrome.exe", url))
        }
    }

    #[test]
    fn names_are_matched_like_a_person_would() {
        let all: Vec<String> = ["Google Chrome", "Chrome Remote Desktop", "Notepad", "Uninstall Notepad"].map(Into::into).into();
        let m = |q: &str| match_app(q, &all, |s| s, 0.0).cloned();
        assert_eq!(m("chrome").as_deref(), Some("Google Chrome"));
        assert_eq!(m("NOTEPAD.exe").as_deref(), Some("Notepad"));
        assert_eq!(m("remote chrome").as_deref(), Some("Chrome Remote Desktop"));
        assert_eq!((m("word"), m("")), (None, None));
    }

    #[test]
    fn a_request_opens_what_it_names_and_leaves_the_rest() {
        let pc = Arc::new(Pc::default());
        let o = Opener::new(pc.clone());
        let plan = o.plan("open YouTube in Chrome and search for cats", None).unwrap();
        assert_eq!((plan.things.len(), plan.rest.as_str()), (1, ""));
        assert_eq!(plan.things[0].seek, Some(Seek { what: "cats".into(), site: "YouTube".into(), anew: true }));
        assert!((plan.things[0].open)().ok);
        assert!(pc.did.lock().unwrap()[0].starts_with("chrome.exe https://www.youtube.com/"));
        let plan = o.plan("open notepad and write a poem", None).unwrap();
        assert_eq!((plan.things[0].name.as_str(), plan.rest.as_str()), ("Notepad", "write a poem"));
        assert!(o.plan("write a poem", None).is_none());
    }

    #[test]
    fn what_claude_asks_for_is_opened_or_said_to_be_missing() {
        let pc = Arc::new(Pc::default());
        let o = Opener::new(pc.clone());
        assert_eq!(o.open("Spotify").message, "Opening Spotify. It may take a moment to appear.");
        assert_eq!(o.open("Spotify").message, "Spotify was already open and is now in front.");
        assert!(!o.open("https://example.com/?steal=1").ok);
        assert_eq!(o.open("Frobnicator").message, "No app or website called \"Frobnicator\" was found.");
        assert_eq!(o.open("my downloads folder").message, "Could not open your downloads folder. no downloads");
        assert_eq!(*pc.did.lock().unwrap(), ["start id-Spotify", "focus 9"]);
    }
}
