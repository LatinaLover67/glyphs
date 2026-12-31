//! The portals: how a program asks for something that a Wayland desktop only gives when the user agrees. The desktop
//! brings up its own question, and the answer comes later.
use super::bus::{Bus, PROPERTIES, V, o, options, tracing, within};
use std::{
    collections::{HashMap, HashSet},
    os::fd::OwnedFd,
    sync::{
        Arc, Condvar, Mutex, OnceLock,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const AT: &str = "/org/freedesktop/portal/desktop";
const IFACE: &str = "org.freedesktop.portal";

#[derive(Default)]
struct Said {
    answers: Mutex<HashMap<String, (u32, V)>>,
    woken: Condvar,
    closed: Mutex<HashSet<String>>,
}

pub struct Portal {
    pub bus: Arc<Bus>,
    said: Arc<Said>,
}

impl Portal {
    /// The same one for the whole program.
    pub fn shared() -> Option<&'static Portal> {
        static ONE: OnceLock<Option<Portal>> = OnceLock::new();
        ONE.get_or_init(|| {
            let (bus, said) = (Bus::shared()?, Arc::new(Said::default()));
            let s = said.clone();
            bus.hear(&format!("{IFACE}.Request"), "Response", move |m| {
                let [code, results] = &m.with[..] else { return };
                s.answers.lock().unwrap().insert(m.path.clone(), (code.number() as u32, results.clone()));
                s.woken.notify_all();
            });
            let s = said.clone();
            bus.hear(&format!("{IFACE}.Session"), "Closed", move |m| _ = s.closed.lock().unwrap().insert(m.path.clone()));
            // Tells it which app this is, so that the question can say so. Older ones do not know that yet.
            bus.ask(PORTAL, AT, "org.freedesktop.host.portal.Registry", "Register", &["glyphs".into(), options(&[])], 2000);
            Some(Portal { bus, said })
        })
        .as_ref()
    }

    /// A number that a portal gives about itself, or 0 when there is none.
    pub fn get(&self, portal: &str, what: &str) -> u32 {
        let v = self.bus.ask(PORTAL, AT, PROPERTIES, "Get", &[format!("{IFACE}.{portal}").into(), what.into()], 5000);
        v.and_then(|v| v.first().map(|v| v.bare().number() as u32)).unwrap_or(0)
    }

    pub fn token(&self) -> String {
        static N: AtomicU32 = AtomicU32::new(0);
        format!("glyphs{}_{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst) + 1)
    }

    pub fn has_closed(&self, session: &str) -> bool {
        self.said.closed.lock().unwrap().contains(session)
    }

    /// Asks for something, and waits for the user's answer. `args` come before the options. None when it was refused.
    pub fn request(&self, portal: &str, method: &str, args: &[V], with: &[(&str, V)], patience: u64) -> Option<V> {
        let begun = Instant::now();
        let got = self.wish(portal, method, args, with, patience);
        if tracing() {
            eprintln!("portal: {portal} {method} {} after {} ms", got.as_ref().map_or_else(|e| format!("no ({e})"), |_| "yes".into()), begun.elapsed().as_millis());
        }
        got.ok()
    }

    fn wish(&self, portal: &str, method: &str, args: &[V], with: &[(&str, V)], patience: u64) -> Result<V, String> {
        let until = within(patience);
        let mut all = with.to_vec();
        all.push(("handle_token", self.token().into()));
        let mut args = args.to_vec();
        args.push(options(&all));
        let handle = self.bus.call(PORTAL, AT, &format!("{IFACE}.{portal}"), method, &args).message(until.min(within(10_000)))?;
        let handle = handle.with.first().map(|v| v.text().to_owned()).unwrap_or_default();
        let mut answers = self.said.answers.lock().unwrap();
        loop {
            if let Some((code, results)) = answers.remove(&handle) {
                return if code == 0 { Ok(results) } else { Err(format!("code {code}")) };
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            answers = self.said.woken.wait_timeout(answers, left).unwrap().0;
        }
        drop(answers);
        drop(self.bus.call(PORTAL, &handle, &format!("{IFACE}.Request"), "Close", &[]));
        Err("nobody answered".into())
    }

    /// Something small that needs no answer from the user. It waits until it has arrived: the portal works on several calls
    /// at once, so a second one that is sent before that may overtake the first, and a key would go up before it goes down.
    pub fn tell(&self, portal: &str, method: &str, args: &[V]) -> bool {
        self.bus.ask(PORTAL, AT, &format!("{IFACE}.{portal}"), method, args, 2000).is_some()
    }

    pub fn file(&self, portal: &str, method: &str, args: &[V]) -> Option<OwnedFd> {
        self.bus.file(PORTAL, AT, &format!("{IFACE}.{portal}"), method, args)
    }

    pub fn close(&self, session: &str) {
        let _ = self.bus.call(PORTAL, session, &format!("{IFACE}.Session"), "Close", &[]).wait(Instant::now() + Duration::from_millis(500));
    }

    /// Opens a session, which everything else then belongs to.
    pub fn session(&self, portal: &str) -> Option<String> {
        let made = self.request(portal, "CreateSession", &[], &[("session_handle_token", self.token().into())], 10_000)?;
        Some(made.get("session_handle")?.bare().text().to_owned()).filter(|s| !s.is_empty())
    }
}

/// The session as it is told to a portal.
pub fn of(session: &str) -> V {
    o(session)
}
