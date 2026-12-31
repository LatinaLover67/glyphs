//! Glyphs while the installer's window sets it up. The installer shows the steps, and what they do is done here, by the
//! same parts that Settings uses. It is told how Claude and the voice are coming along, and may ask for the few things
//! below and for nothing else. Neither side ever sees a password: that stays in the browser.
use super::live::State;
use crate::mind::js::re;

/// The installer starts Glyphs with this, and with the name of the line it listens on.
pub const SETUP: &str = "--setup=";

/// Where the installer listens. Only a name the installer gives, so it can be nothing on another computer.
pub fn line_in(args: &[String]) -> Option<String> {
    let name = args.iter().find_map(|a| a.strip_prefix(SETUP))?;
    re!(r"^Glyphs\.Setup\.[0-9a-f]{32}$").is(name).then(|| format!(r"\\.\pipe\{name}"))
}

#[derive(Clone, Debug, PartialEq)]
pub enum Wish {
    /// One choice for both: the cursor goes along with the accent.
    Ink(String),
    Key(String),
    Connect,
    Cancel,
    Voice,
    Open,
    /// The system is to be asked for this.
    #[cfg(unix)]
    Allow(String),
    /// The window was there, and the user has closed it.
    #[cfg(unix)]
    Done,
}

pub fn wish(said: &str) -> Option<Wish> {
    let (what, value) = said.trim().split_once(' ').unwrap_or((said.trim(), ""));
    Some(match what {
        "ink" if re!("^#[0-9a-f]{6}$", "i").is(value) => Wish::Ink(value.into()),
        "key" if re!(r"^(ControlRight|AltRight|F([1-9]|1\d|2[0-4])|Insert|Pause|ScrollLock)$").is(value) => Wish::Key(value.into()),
        "connect" => Wish::Connect,
        "cancel" => Wish::Cancel,
        "voice" => Wish::Voice,
        "open" => Wish::Open,
        #[cfg(unix)]
        "allow" if re!("^[a-z]+$").is(value) => Wish::Allow(value.into()),
        _ => return None,
    })
}

pub fn line(parts: &[&dyn std::fmt::Display]) -> String {
    let parts: Vec<String> = parts.iter().map(|p| re!(r"[\t\r\n]+").put_all(&p.to_string(), " ")).collect();
    parts.join("\t") + "\n"
}

pub fn news(s: &State) -> String {
    let (c, v) = (&s.claude, &s.local);
    line(&[&"claude", &c.status, &c.done, &c.total, &c.plan, &c.error]) + &line(&[&"voice", &v.status, &v.done, &v.total, &v.error])
}

/// What the system has to allow, for the window with the first steps.
#[cfg(unix)]
pub fn asks(list: &[serde_json::Value]) -> String {
    let one = |p: &serde_json::Value| {
        let t = |k: &str| p[k].as_str().unwrap_or_default().to_owned();
        line(&[&"allow", &t("id"), &t("title"), &t("why"), &t("ask"), &t("status")])
    };
    list.iter().filter(|p| p["status"] != "not-needed").map(one).collect()
}

/// Only one side of such a line can be busy at a time, so one thread looks after both.
#[cfg(windows)]
mod follow {
    use super::*;
    use std::{
        fs::{File, OpenOptions},
        io::{Read, Write},
        os::windows::io::AsRawHandle,
        sync::{Arc, Mutex},
        time::Duration,
    };
    use windows::Win32::{Foundation::HANDLE, System::Pipes::PeekNamedPipe};

    #[derive(Default)]
    struct Now {
        say: String,
        told: String,
        over: bool,
    }

    /// Ends when nobody holds it anymore.
    #[derive(Clone)]
    pub struct Setup(Arc<Mutex<Now>>);

    impl Setup {
        /// `end` is also called when the installer was never there.
        pub fn follow(path: String, first: String, on: impl Fn(Wish) + Send + 'static, end: impl FnOnce(&Setup) + Send + 'static) -> Setup {
            let me = Setup(Arc::new(Mutex::new(Now { say: first, ..Now::default() })));
            let it = me.clone();
            std::thread::spawn(move || {
                if let Ok(mut f) = OpenOptions::new().read(true).write(true).open(&path) {
                    while it.turn(&mut f, &on).is_ok() {
                        std::thread::sleep(Duration::from_millis(30));
                    }
                }
                end(&it);
            });
            me
        }

        fn turn(&self, f: &mut File, on: &impl Fn(Wish)) -> std::io::Result<()> {
            let say = {
                let mut n = self.0.lock().unwrap();
                if n.over {
                    return Err(std::io::ErrorKind::BrokenPipe.into());
                }
                std::mem::take(&mut n.say)
            };
            if !say.is_empty() {
                f.write_all(say.as_bytes())?;
            }
            let mut there = 0;
            // SAFETY: the file outlives the call, which only writes that number.
            unsafe { PeekNamedPipe(HANDLE(f.as_raw_handle()), None, 0, None, Some(&mut there), None) }?;
            if there > 0 {
                let mut b = vec![0; there as usize];
                let n = f.read(&mut b)?;
                // The installer writes whole lines.
                String::from_utf8_lossy(&b[..n]).lines().filter_map(wish).for_each(on);
            }
            Ok(())
        }

        /// To be called whenever something may have changed.
        pub fn tell(&self, s: &State) {
            let (now, mut n) = (news(s), self.0.lock().unwrap());
            if n.told != now {
                n.say += &now;
                n.told = now;
            }
        }

        pub fn end(&self) {
            self.0.lock().unwrap().over = true;
        }
        pub fn is(&self, other: &Setup) -> bool {
            Arc::ptr_eq(&self.0, &other.0)
        }
    }
}
/// Without an installer Glyphs brings that window itself, at its first start (`glyphs-panel welcome`).
#[cfg(unix)]
mod follow {
    use super::*;
    use crate::app::part::ours;
    use std::{
        io::{BufRead, BufReader, Write},
        process::{ChildStdin, Command, Stdio},
        sync::{Arc, Mutex},
    };

    #[derive(Default)]
    struct Now {
        to: Option<ChildStdin>,
        told: String,
        asked: String,
    }

    /// The window closes when nobody talks to it anymore.
    #[derive(Clone)]
    pub struct Setup(Arc<Mutex<Now>>);

    impl Setup {
        /// `end` is also called when the window could not be shown.
        pub fn follow(what: String, first: String, on: impl Fn(Wish) + Send + 'static, end: impl FnOnce(&Setup) + Send + 'static) -> Setup {
            let me = Setup(Arc::default());
            let it = me.clone();
            let child = std::env::current_exe().and_then(|exe| Command::new(exe).arg(what).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn());
            let child = child.map(|mut c| {
                ours(c.id(), true);
                me.0.lock().unwrap().to = c.stdin.take();
                me.say(&first);
                c
            });
            std::thread::spawn(move || {
                if let Ok(mut c) = child {
                    for l in c.stdout.take().into_iter().flat_map(|o| BufReader::new(o).lines()).map_while(Result::ok) {
                        wish(&l).into_iter().for_each(&on);
                    }
                    let pid = c.id();
                    if c.wait().is_ok_and(|s| s.success()) {
                        on(Wish::Done);
                    }
                    ours(pid, false);
                }
                end(&it);
            });
            me
        }

        fn say(&self, what: &str) {
            if let Some(to) = &mut self.0.lock().unwrap().to {
                let _ = to.write_all(what.as_bytes()).and_then(|()| to.flush());
            }
        }
        /// To be called whenever something may have changed.
        pub fn tell(&self, s: &State) {
            let now = news(s);
            if std::mem::replace(&mut self.0.lock().unwrap().told, now.clone()) != now {
                self.say(&now);
            }
        }
        /// What the system has to allow, whenever it may have changed.
        pub fn allows(&self, list: &[serde_json::Value]) {
            let now = asks(list);
            if std::mem::replace(&mut self.0.lock().unwrap().asked, now.clone()) != now {
                self.say(&now);
            }
        }
        pub fn end(&self) {
            self.0.lock().unwrap().to = None;
        }
        pub fn is(&self, other: &Setup) -> bool {
            Arc::ptr_eq(&self.0, &other.0)
        }
    }
}
pub use follow::Setup;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_installer_is_followed() {
        let name = format!("Glyphs.Setup.{}", "0a".repeat(16));
        assert_eq!(line_in(&["--hidden".into(), format!("--setup={name}")]), Some(format!(r"\\.\pipe\{name}")));
        for bad in ["--setup=", "--setup=Glyphs.Setup.12", r"--setup=\\else\pipe\x"] {
            assert_eq!(line_in(&[bad.into()]), None);
        }
    }

    #[test]
    fn it_may_ask_for_a_few_things_only() {
        assert_eq!(wish("ink #8B3dff\r"), Some(Wish::Ink("#8B3dff".into())));
        assert_eq!((wish("key F2"), wish("key A"), wish("ink red"), wish("send x")), (Some(Wish::Key("F2".into())), None, None, None));
        assert_eq!((wish("connect"), wish("open ")), (Some(Wish::Connect), Some(Wish::Open)));
        assert_eq!(line(&[&"claude", &1, &"a\tb\nc"]), "claude\t1\ta b c\n");
    }
}
