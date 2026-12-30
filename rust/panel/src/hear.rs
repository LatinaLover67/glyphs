//! The microphone. It hands recordings to the app, which has them written down on this computer; it cannot reach the network.
//!
//! It is open between `start` and `finish`, and everything it hears in between is kept. It is also open between `attend` and
//! `ignore`, and then only what somebody says is handed over, to see whether it begins with "Hey Glyphs". When the chosen
//! microphone gives nothing but perfect silence, another one listens as well. The same rules as in src/renderer/voice.
use crate::{
    ear::{self, BEFORE, Ear, FRAME, Heard, NOTHING, PER_SECOND, Pause, Piece, volume},
    line::{self, Open, Sound, Want, Watch, listen},
    say::Mouth,
    wire::{Ask, answer, asked, base64, tell},
};
use serde_json::{Value, json};
use std::{
    collections::{HashSet, VecDeque},
    sync::mpsc::{self, RecvTimeoutError, Sender},
    time::{Duration, Instant},
};
use windows::Win32::Media::Audio::IMMNotificationClient;

const fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}
const fn pieces(seconds: f32) -> usize {
    (seconds * PER_SECOND + 0.5) as usize
}
/// Most people let go of the key while the last word is still on its way.
const TAIL: Duration = ms(250);
const FIRST_CAPTION: usize = pieces(1.3);
const CAPTION_EVERY: usize = pieces(1.6);
const CAPTION: usize = pieces(12.0);
/// "Hey Glyphs" is said within this time.
const HEAD: usize = pieces(2.2);
/// So long without any sound arriving, and the line is dead.
const DEAD: Duration = ms(3000);
const FIRST: Duration = ms(5000);
/// So long nothing but perfect silence, and another microphone helps out. With the key held somebody is speaking right now.
const SILENT: Duration = ms(4000);
const SILENT_KEY: Duration = ms(250);
/// When none of them hears anything, it does not go on trying all the time. Nor is one that works given up sooner.
const REST: Duration = ms(60_000);

enum News {
    Ask(Ask),
    Devices,
    Gone,
}

struct Line {
    id: u64,
    _open: Open,
    label: String,
    device: String,
    recent: VecDeque<Piece>,
    came: Instant,
    /// When it last gave something that was not perfectly silent.
    sound: Instant,
    arrived: bool,
}

struct Side {
    line: Line,
    all: Vec<Piece>,
    heard: bool,
}

/// One time the key is held.
struct Take {
    asked: Option<u64>,
    begun: Instant,
    sides: Vec<Side>,
    captions: bool,
    noise: bool,
    pause: Pause,
    pauses: usize,
    help: Option<Instant>,
    finish: Option<(u64, Instant)>,
}

impl Take {
    /// The chosen microphone, unless only the other one hears anything.
    fn best(&self) -> usize {
        self.sides.iter().position(|s| s.heard).unwrap_or(0)
    }
}

/// While it waits for its name.
struct Wait {
    asked: Option<u64>,
    begun: Instant,
    chosen: String,
    noise: bool,
    lines: Vec<(Line, Ear)>,
    tried: HashSet<String>,
    helping: bool,
    rest: Option<Instant>,
    /// It has given sound before. Some headsets are perfectly silent between words, and need no help.
    lively: bool,
    looked: Instant,
}

struct Ears {
    sounds: Sender<(u64, Sound)>,
    file: Option<String>,
    lines: u64,
    take: Option<Take>,
    wait: Option<Wait>,
    metered: bool,
    /// Microphones that gave nothing the last time.
    mute: HashSet<String>,
    level: Instant,
    known: String,
}

fn event(what: Value) {
    tell(&what);
}
fn recording(all: &[Piece]) -> String {
    base64(&ear::wav(all))
}

impl Ears {
    fn open(&mut self, want: Want, noise: bool) -> Line {
        self.lines += 1;
        let now = Instant::now();
        let open = listen(want, noise, self.lines, self.sounds.clone(), self.file.clone());
        Line { id: self.lines, _open: open, label: String::new(), device: String::new(), recent: VecDeque::new(), came: now, sound: now, arrived: false }
    }

    fn show(&mut self, v: f32) {
        if self.level.elapsed() > ms(45) {
            self.level = Instant::now();
            event(json!({ "t": "level", "value": (v * 9.0).min(1.0) }));
        }
    }

    // ---- The key ------------------------------------------------------------------------------
    fn start(&mut self, id: u64, chosen: String, captions: bool, noise: bool) {
        if let Some((id, _)) = self.take.as_ref().and_then(|t| t.finish) {
            self.finished(id);
        }
        self.cancel();
        let now = Instant::now();
        let mut take = Take { asked: Some(id), begun: now, sides: Vec::new(), captions, noise, pause: Pause::new(), pauses: 0, help: Some(now + SILENT_KEY), finish: None };
        // It is listening already: then not even the first word is lost.
        match self.wait.take() {
            Some(w) if w.asked.is_none() && w.chosen == chosen && w.noise == noise && w.lines[0].0.came.elapsed() < ms(500) => {
                take.sides = w.lines.into_iter().map(|(line, _)| {
                    let all: Vec<Piece> = line.recent.iter().cloned().collect();
                    Side { heard: all.iter().any(|p| p.raw > NOTHING), all, line }
                }).collect();
                take.asked = None;
                answer(id, Ok(Value::Null));
                if self.mute.contains(&take.sides[0].line.device) {
                    take.help = Some(now);
                }
            }
            old => {
                Self::drop_wait(old);
                take.sides = vec![Side { line: self.open(Want::Chosen(chosen), noise), all: Vec::new(), heard: false }];
            }
        }
        self.take = Some(take);
    }

    fn cancel(&mut self) {
        let Some(t) = self.take.take() else { return };
        if let Some(id) = t.asked {
            answer(id, Err("AbortError: It was closed again.".into()));
        }
        if let Some((id, _)) = t.finish {
            answer(id, Err("The microphone was not open.".into()));
        }
        event(json!({ "t": "level", "value": 0 }));
    }

    fn fail(&mut self, why: String) {
        let Some(t) = self.take.take() else { return };
        event(json!({ "t": "level", "value": 0 }));
        match t.asked.or(t.finish.map(|f| f.0)) {
            Some(id) => answer(id, Err(why)),
            None => event(json!({ "t": "error", "message": "The device was disconnected." })),
        }
    }

    fn finish(&mut self, id: u64) {
        match &mut self.take {
            None => answer(id, Err("The microphone was not open.".into())),
            // After a pause there is no last word to wait for.
            Some(t) if t.pause.over => self.finished(id),
            Some(t) => t.finish = Some((id, Instant::now() + TAIL)),
        }
    }

    fn finished(&mut self, id: u64) {
        let Some(t) = self.take.take() else { return };
        event(json!({ "t": "level", "value": 0 }));
        let at = t.best();
        if t.sides[0].heard {
            self.mute.remove(&t.sides[0].line.device);
        }
        let all = &t.sides[at].all;
        let mut clip = json!({ "wav": recording(all), "loud": ear::loudness(all), "seconds": all.len() as f32 / PER_SECOND });
        if t.pause.over {
            clip["pause"] = t.pauses.into();
        }
        if at > 0 {
            clip["instead"] = json!({ "silent": t.sides[0].line.label, "used": t.sides[at].line.label });
        }
        answer(id, Ok(clip));
    }

    fn take_hears(&mut self, i: usize, p: Piece) {
        let Some(t) = &mut self.take else { return };
        let side = &mut t.sides[i];
        side.heard |= p.raw > NOTHING;
        side.all.push(p.clone());
        if i == 0 && let Some(id) = t.asked.take() {
            answer(id, Ok(Value::Null));
        }
        let at = t.best();
        if i != at {
            return;
        }
        let v = volume(&p.sound);
        let n = t.sides[at].all.len();
        if t.pause.hear(v) {
            t.pauses += 1;
            if n <= CAPTION {
                event(json!({ "t": "paused", "n": t.pauses, "wav": recording(&t.sides[at].all) }));
            }
        }
        if t.captions && n >= FIRST_CAPTION && (n - FIRST_CAPTION).is_multiple_of(CAPTION_EVERY) {
            event(json!({ "t": "so-far", "wav": recording(&t.sides[at].all[n.saturating_sub(CAPTION)..]), "whole": n <= CAPTION }));
        }
        self.show(v);
    }

    // ---- Waiting to be called --------------------------------------------------------------------
    fn attend(&mut self, id: u64, chosen: String, noise: bool) {
        self.ignore();
        if self.take.is_some() {
            return answer(id, Ok(Value::Bool(false)));
        }
        let (now, line) = (Instant::now(), self.open(Want::Chosen(chosen.clone()), noise));
        self.wait = Some(Wait { asked: Some(id), begun: now, chosen, noise, lines: vec![(line, Ear::new())], tried: HashSet::new(), helping: false, rest: None, lively: false, looked: now });
    }

    fn drop_wait(w: Option<Wait>) {
        if let Some(id) = w.and_then(|w| w.asked) {
            answer(id, Ok(Value::Bool(false)));
        }
    }
    fn ignore(&mut self) {
        Self::drop_wait(self.wait.take());
    }

    fn deaf(&mut self, why: String) {
        let Some(w) = self.wait.take() else { return };
        match w.asked {
            Some(id) => answer(id, Err(why)),
            None => event(json!({ "t": "deaf" })),
        }
    }

    fn wait_hears(&mut self, i: usize, p: Piece) {
        let Some(w) = &mut self.wait else { return };
        if i == 0 && let Some(id) = w.asked.take() {
            answer(id, Ok(Value::Bool(true)));
        }
        let sounds = i > 0 || p.raw > NOTHING;
        match w.lines[i].1.hear(&p) {
            Some((Heard::Stir(on), _)) => event(json!({ "t": "stir", "on": on })),
            Some((Heard::Said, all)) => {
                let head = recording(&all[..all.len().min(HEAD)]);
                event(json!({ "t": "heard", "head": head, "all": if all.len() > HEAD { recording(&all).into() } else { Value::Null } }));
            }
            None => {}
        }
        if i == 0 && sounds {
            w.lively = true;
            // The chosen one is back.
            if w.lines.len() > 1 {
                w.lines.truncate(1);
                w.tried.clear();
                self.mute.remove(&w.lines[0].0.device);
            }
        }
        if self.metered && sounds {
            self.show(volume(&p.sound));
        }
    }

    /// Now and then, while it waits: whether the line is still alive, and whether another one has to help.
    fn watch(&mut self) {
        let Some(w) = &mut self.wait else { return };
        if w.looked.elapsed() < ms(1000) {
            return;
        }
        w.looked = Instant::now();
        let (first, last) = (&w.lines[0].0, &w.lines[w.lines.len() - 1].0);
        if first.came.elapsed() > if w.asked.is_some() { FIRST } else { DEAD } && w.begun.elapsed() > DEAD {
            return self.deaf("It gives no sound.".into());
        }
        if w.asked.is_some() || w.helping || w.rest.is_some_and(|r| Instant::now() < r) || last.sound.elapsed() < SILENT || first.sound.elapsed() < if w.lively { REST } else { SILENT } {
            return;
        }
        self.mute.insert(last.device.clone());
        w.tried.insert(last.device.clone());
        w.helping = true;
        let (besides, noise) = (w.tried.iter().cloned().chain([first.device.clone()]).collect(), w.noise);
        let line = self.open(Want::Spare(besides), noise);
        if let Some(w) = &mut self.wait {
            w.lines.truncate(1);
            w.lines.push((line, Ear::new()));
        }
    }

    // ---- What arrives ------------------------------------------------------------------------------
    fn sound(&mut self, id: u64, s: Sound) {
        let in_take = self.take.as_ref().and_then(|t| t.sides.iter().position(|s| s.line.id == id));
        let in_wait = self.wait.as_ref().and_then(|w| w.lines.iter().position(|l| l.0.id == id));
        let line = match (in_take, in_wait) {
            (Some(i), _) => self.take.as_mut().map(|t| &mut t.sides[i].line),
            (_, Some(i)) => self.wait.as_mut().map(|w| &mut w.lines[i].0),
            _ => None,
        };
        // One that is closed already may still have something to say.
        let Some(line) = line else { return };
        match s {
            Sound::Opened { label, device } => {
                (line.label, line.device, line.came, line.sound) = (label, device, Instant::now(), Instant::now());
                let known = self.mute.contains(&line.device);
                if let (Some(0), Some(t)) = (in_take, &mut self.take) && t.sides.len() == 1 {
                    t.help = Some(Instant::now() + if known { Duration::ZERO } else { SILENT_KEY });
                }
                if let (Some(1..), Some(w)) = (in_wait, &mut self.wait) {
                    w.helping = false;
                }
            }
            Sound::Piece(sound, raw) => {
                let p = Piece { sound: sound.into(), raw };
                line.came = Instant::now();
                line.arrived = true;
                if raw > NOTHING {
                    line.sound = line.came;
                }
                line.recent.push_back(p.clone());
                if line.recent.len() > BEFORE {
                    line.recent.pop_front();
                }
                match (in_take, in_wait) {
                    (Some(i), _) => self.take_hears(i, p),
                    (_, Some(i)) => self.wait_hears(i, p),
                    _ => {}
                }
            }
            Sound::Over(why) => match (in_take, in_wait) {
                (Some(0), _) => {
                    let Some(t) = &mut self.take else { return };
                    // Another program may keep it to itself. Then the first one that opens will do.
                    if t.asked.is_some() && !t.sides[0].line.arrived && t.sides[0].line.device.is_empty() && why.starts_with("NotReadable") {
                        let noise = t.noise;
                        let line = self.open(Want::Spare(Vec::new()), noise);
                        if let Some(t) = &mut self.take {
                            t.sides[0].line = line;
                            // A second time it is told as it is.
                            t.sides[0].line.device = "another".into();
                        }
                        return;
                    }
                    self.fail(why);
                }
                (Some(i), _) => {
                    if let Some(t) = &mut self.take {
                        t.sides.remove(i);
                    }
                }
                (_, Some(0)) => self.deaf(why),
                (_, Some(i)) => {
                    if let Some(w) = &mut self.wait {
                        w.lines.remove(i);
                        // There was none that could be opened.
                        if w.helping {
                            w.tried.clear();
                            w.rest = Some(Instant::now() + REST);
                        }
                        w.helping = false;
                    }
                }
                _ => {}
            },
        }
    }

    fn due(&mut self) {
        let now = Instant::now();
        self.watch();
        let Some(t) = &mut self.take else { return };
        if let Some((id, at)) = t.finish && now >= at {
            return self.finished(id);
        }
        if t.asked.is_some() && t.sides[0].line.came.elapsed() > FIRST && t.begun.elapsed() > FIRST {
            if t.sides.len() > 1 {
                let id = t.asked.take();
                answer(id.unwrap_or_default(), Ok(Value::Null));
            } else {
                return self.fail("It gives no sound.".into());
            }
        }
        let Some(t) = &mut self.take else { return };
        if t.help.is_some_and(|h| now >= h) && !t.sides[0].line.device.is_empty() {
            t.help = None;
            if t.sides.len() == 1 && !t.sides[0].heard {
                let (device, noise) = (t.sides[0].line.device.clone(), t.noise);
                self.mute.insert(device.clone());
                let line = self.open(Want::Spare(vec![device]), noise);
                if let Some(t) = &mut self.take {
                    t.sides.push(Side { line, all: Vec::new(), heard: false });
                }
            }
        }
    }

    fn devices(&mut self) {
        let now = line::inputs_now();
        if now != self.known {
            self.known = now;
            self.mute.clear();
            if self.wait.as_ref().is_some_and(|w| w.asked.is_none()) {
                event(json!({ "t": "deaf", "soon": true }));
            }
        }
    }
}

pub fn run(file: Option<String>) {
    line::com();
    let (to, news) = mpsc::channel::<News>();
    let (sounds, heard) = mpsc::channel::<(u64, Sound)>();
    let (ask, changed) = (to.clone(), to);
    std::thread::spawn(move || {
        asked(|a| ask.send(News::Ask(a)).is_ok());
        let _ = ask.send(News::Gone);
    });
    let all = line::devices();
    let watch: IMMNotificationClient = Watch(move || {
        let _ = changed.send(News::Devices);
    })
    .into();
    if let Ok(all) = &all {
        let _ = unsafe { all.RegisterEndpointNotificationCallback(&watch) };
    }
    let mouth = Mouth::new();
    let mut ears = Ears { sounds, file, lines: 0, take: None, wait: None, metered: false, mute: HashSet::new(), level: Instant::now(), known: line::inputs_now() };
    tell(&json!({ "t": "ready" }));
    let mut look_at: Option<Instant> = None;
    loop {
        // Sound comes thirty times a second. Without any, it sleeps until somebody wants something.
        let open = ears.take.is_some() || ears.wait.is_some();
        let next = if open { news.recv_timeout(ms(8)) } else if look_at.is_some() { news.recv_timeout(ms(100)) } else { news.recv().map_err(|_| RecvTimeoutError::Disconnected) };
        match next {
            Err(RecvTimeoutError::Disconnected) | Ok(News::Gone) => return,
            Err(RecvTimeoutError::Timeout) => {}
            Ok(News::Devices) => look_at = Some(Instant::now() + ms(300)),
            Ok(News::Ask(a)) => {
                let id = a.id;
                match a.t.as_str() {
                    "start" => ears.start(id, a.text("deviceId"), a.yes("captions"), a.yes("noise")),
                    "finish" => ears.finish(id),
                    "attend" => ears.attend(id, a.text("deviceId"), a.yes("noise")),
                    t => {
                        match t {
                            "cancel" => ears.cancel(),
                            "ignore" => ears.ignore(),
                            "meter" => {
                                ears.metered = a.yes("on");
                                if !ears.metered {
                                    event(json!({ "t": "level", "value": 0 }));
                                }
                            }
                            "speak" => mouth.speak(a.text("text"), a.number("rate"), a.number("rings") as usize),
                            "play" => mouth.play(a.number("n") as u64, a.text("pcm"), a.yes("last"), a.number("rings") as usize),
                            "hush" => mouth.hush(),
                            _ => {}
                        }
                        let value = if t == "inputs" {
                            line::devices().and_then(|d| line::inputs(&d)).unwrap_or_default().into_iter().map(|i| json!({ "id": i.id, "name": i.name })).collect()
                        } else {
                            Value::Null
                        };
                        answer(id, Ok(value));
                    }
                }
            }
        }
        while let Ok((id, s)) = heard.try_recv() {
            ears.sound(id, s);
        }
        if look_at.is_some_and(|t| Instant::now() >= t) {
            look_at = None;
            ears.devices();
        }
        ears.due();
    }
}

const _: () = assert!(FRAME == 512);
