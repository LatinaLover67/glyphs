//! For tests: `glyphs-panel proof <folder>` is the whole app with a profile of its own, and whoever started it stands in for
//! Claude and for what writes down speech. Both sides talk in lines of JSON, over a line that nobody else can reach.
use super::{
    cut::Cut,
    desktop,
    ports::{Looking, Op, World},
    trouble::{Kind, Trouble},
    whole::{App, Side},
};
use crate::{
    mind::{
        calls::{Button, Point},
        story::{Move, Turn},
        talk::{self, Reply},
        view::{Settling, Sight},
    },
    wire::base64,
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::Write,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct Proof {
    asked: AtomicU64,
    waiting: Mutex<HashMap<u64, mpsc::Sender<Value>>>,
    view: Mutex<Value>,
}

fn put(v: &Value) {
    let mut out = std::io::stdout().lock();
    // Whoever tests is gone: then it does not matter anymore.
    let _ = writeln!(out, "{v}").and_then(|()| out.flush());
}

impl Proof {
    fn ask(&self, t: &str, mut with: Value) -> mpsc::Receiver<Value> {
        let (n, (tx, rx)) = (self.asked.fetch_add(1, Ordering::SeqCst), mpsc::channel());
        self.waiting.lock().unwrap().insert(n, tx);
        (with["t"], with["n"]) = (json!(t), json!(n));
        put(&with);
        rx
    }

    pub fn opened(&self, what: &str) {
        put(&json!({ "t": "opened", "what": what }));
    }

    pub fn write(&self, wav: &[u8]) -> String {
        self.ask("write", json!({ "wav": base64(wav) })).recv().ok().and_then(|v| v["text"].as_str().map(Into::into)).unwrap_or_default()
    }

    /// Where what Claude is shown was on the screen.
    pub fn saw(&self, s: &Sight) {
        *self.view.lock().unwrap() = json!({ "view": s.view, "image": [s.image.0, s.image.1] });
    }

    pub fn think(&self, turns: &[(u64, Turn)], taught: &[String], cut: &Cut, withdraw: &Cut, on_next: &mut dyn FnMut(&str), on_move: &mut dyn FnMut(&Move)) -> Result<Reply, Trouble> {
        let parts = talk::tell(turns.iter().map(|t| &t.1), true, taught);
        let told: Vec<&str> = parts.iter().filter_map(|p| p["text"].as_str()).collect();
        let images: Vec<&Value> = parts.iter().filter(|p| p["type"] == "image").map(|p| &p["source"]["data"]).collect();
        let rx = self.ask("think", json!({ "told": told.join("\n"), "image": images.last(), "pictures": images.len(), "seen": *self.view.lock().unwrap() }));
        let wait = |ms: u64| {
            for _ in 0..ms / 10 {
                std::thread::sleep(Duration::from_millis(10));
                if cut.is() || withdraw.is() {
                    return Err(Trouble::from(Kind::Aborted));
                }
            }
            Ok(())
        };
        let v = loop {
            match rx.try_recv() {
                Ok(v) => break v,
                Err(mpsc::TryRecvError::Disconnected) => return Err(Kind::Stopped.into()),
                Err(_) => wait(10)?,
            }
        };
        if v["broken"] == true {
            return Err(Kind::Stopped.into());
        }
        let (text, calls) = (v["text"].as_str().unwrap_or_default().to_owned(), v["calls"].as_array().cloned().unwrap_or_default());
        let calls: Vec<Move> = calls.into_iter().enumerate().map(|(i, mut c)| Move { id: format!("{}-{i}", self.asked.load(Ordering::SeqCst)), name: c["name"].as_str().unwrap_or_default().into(), args: c["args"].take() }).collect();
        let stalls = v["stall"] == true;
        if calls.is_empty() && !stalls {
            return Ok(Reply { text, ..Reply::default() });
        }
        let next = if text.is_empty() { "Go on".into() } else { text };
        on_next(&next);
        if stalls {
            let gone = wait(60_000);
            put(&json!({ "t": "cut" }));
            gone?;
        }
        // Like the real one: the first move is known before the answer is complete.
        calls.iter().take(1).for_each(on_move);
        wait(60)?;
        Ok(Reply { calls, next, ..Reply::default() })
    }
}

/// Listens until whoever started it is gone.
pub fn listen(p: &Arc<Proof>, app: &Arc<App>) {
    for l in std::io::stdin().lines().map_while(Result::ok) {
        let Ok(v) = serde_json::from_str::<Value>(&l) else { continue };
        if v["t"] == "answer" {
            if let Some(to) = v["n"].as_u64().and_then(|n| p.waiting.lock().unwrap().remove(&n)) {
                let _ = to.send(v);
            }
            continue;
        }
        let app = app.clone();
        std::thread::spawn(move || {
            let said = does(&app, &v);
            put(&match said {
                Ok(s) => json!({ "id": v["id"], "value": s }),
                Err(e) => json!({ "id": v["id"], "error": e }),
            });
        });
    }
}

fn does(app: &Arc<App>, v: &Value) -> Result<Value, String> {
    let text = |k: &str| v[k].as_str().unwrap_or_default();
    let list = |k: &str| v[k].as_array().cloned().unwrap_or_default();
    let number = |k: &str| v[k].as_f64().unwrap_or(0.0);
    let done = json!(true);
    Ok(match text("t") {
        "state" => {
            let mut s = app.live.see(|s| json!(s));
            s["running"] = json!(app.engine().running());
            s["visible"] = json!(app.pane.visible());
            s["rects"] = json!(app.pane.boxes());
            s["settings"] = json!(app.dialog().is_open());
            s
        }
        "chosen" => json!(app.settings.get()),
        "set" => app.set(&v["patch"]).map(|()| done)?,
        "call" => app.ask(if text("side") == "panel" { Side::Panel } else { Side::Settings }, text("what"), &list("with"))?,
        "panel" => app.pane.ask(&list("with")),
        "dialog" => app.dialog().ask(text("do"), text("what")),
        "settings" => {
            app.dialog().show(v["section"].as_str());
            done
        }
        "show" => {
            if v["on"] == true { app.pane.show(v["focus"] == true) } else { app.pane.hide() }
            done
        }
        "send" => {
            app.engine().send(text("text"), Vec::new(), false);
            done
        }
        "voice" => {
            match text("do") {
                "toggle" => app.voice().toggle(),
                "stop" => app.voice().stop(),
                _ => app.voice().refresh(),
            }
            done
        }
        // From here on both are "there".
        "there" => {
            app.live.change(|s| {
                (s.claude.status, s.claude.plan, s.claude.model) = ("ready", "pro".into(), "sonnet".into());
                (s.local.status, s.local.hears) = ("ready", true);
            });
            app.voice().refresh();
            done
        }
        "click" => json!(app.hands().perform(&Op::Click { at: Point { x: number("x"), y: number("y") }, button: Button::Left, count: 1, modifiers: Vec::new() }, "", &Cut::default()).is_ok()),
        "screens" => desktop::now().0.iter().map(|d| json!({ "pixels": d.pixels, "scale": d.scale })).collect(),
        "check" => check(app).1,
        t => return Err(format!("there is no {t}")),
    })
}

/// `write <folder>`: writes down each recording whose path comes in a line, with the speech model in that folder. It is fetched
/// when it is not there.
pub fn write(dir: &str) -> Result<(), String> {
    use super::{local, web::Net};
    let h = local::Hearing::new(dir.as_ref(), Arc::new(local::files(std::env::consts::OS, std::env::consts::ARCH)), Arc::new(Net), |_| {});
    if !h.state().hears {
        h.install();
    }
    let s = h.state();
    if !s.hears {
        return Err(s.error);
    }
    for l in std::io::stdin().lines().map_while(Result::ok) {
        let text = std::fs::read(l).map_err(|e| e.to_string()).and_then(|wav| h.write(&wav, "en", &Cut::default()).map_err(|e| format!("{e:?}")))?;
        put(&json!({ "text": text, "wakes": crate::mind::heard::wakes(&text) }));
    }
    h.stop();
    Ok(())
}

/// Uses every part once, and says what works. It moves nothing, sends nothing and saves no picture.
pub fn check(app: &Arc<App>) -> (bool, Value) {
    let (mut ok, mut all) = (true, json!({}));
    let mut step = |name: &str, run: &dyn Fn() -> Result<String, String>| {
        all[name] = json!(run().unwrap_or_else(|e| {
            ok = false;
            format!("FAILED: {e}")
        }));
    };
    let took = |t: Instant| format!("{} ms", t.elapsed().as_millis());
    let words = |o: super::ports::Off| match o {
        super::ports::Off::Said(s) => s,
        o => format!("{o:?}"),
    };
    let cut = Cut::default();
    step("interface", &|| if app.pane.ask(&[json!("seen")])["buttons"].is_array() { Ok("ready".into()) } else { Err("the panel did not appear".into()) });
    step("glass", &|| Ok(if app.live.see(|s| s.glass) && !super::pc::solid() { "real blur behind the panel" } else { "not available on this system, the panel is solid instead" }.into()));
    step("input control", &|| match app.hands().windows().len() {
        // The desktop itself is no window there.
        0 if cfg!(target_os = "macos") => Ok("ready, no window is open".into()),
        0 => Err("no windows were listed".into()),
        n => Ok(format!("ready, {n} windows")),
    });
    step("screen capture", &|| {
        let eyes = app.eyes();
        eyes.start();
        let run = || {
            let look = |passing| World::observe(&**app, Looking { passing, ..Looking::default() }, &cut).map_err(words);
            look(false)?;
            let t = Instant::now();
            let mut s = look(false)?;
            let picture = took(t);
            let all = s.later.take().map_or(s.sight.elements.len(), |l| l.recv().unwrap_or_default().len());
            let (controls, t) = (took(t), Instant::now());
            if look(true)?.sight.images.is_empty() {
                return Err("no picture on the way".into());
            }
            let (passing, t) = (took(t), Instant::now());
            eyes.settle(Settling { since: crate::mind::clock::now(), quiet: 100, most: 900, ..Settling::default() }, &cut).map_err(words)?;
            let (w, h) = s.sight.image;
            Ok(format!("ready, {w}x{h}, {all} controls in front, picture after {picture}, controls after {controls}, one on the way {passing}, at rest after {}", took(t)))
        };
        let said = run();
        eyes.stop();
        said
    });
    step("microphone and voice", &|| app.sound().ask("inputs", json!({})).map(|l| format!("ready, {} microphones", l.as_array().map_or(0, Vec::len))));
    step("files", &|| app.reads("a.txt", b"Milk").map(|()| "ready".into()));
    step("speech", &|| match app.live.see(|s| s.local.clone()) {
        l if l.status == "unsupported" => Err("there is no version of it for this computer".into()),
        l => Ok(format!("available, {} MB to download", l.total / 1_000_000)),
    });
    all["ok"] = json!(ok);
    (ok, all)
}
