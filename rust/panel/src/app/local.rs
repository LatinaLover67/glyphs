//! What runs on this computer: one model that writes down speech, and one that speaks. Getting them, removing them and
//! asking them.
use super::{
    cut::Cut,
    download::{Remote, clear, download, find, part_of, present, room, unpack},
    live::Local as State,
    server::{Fault, Server},
    web::Web,
};
use crate::mind::{
    aloud,
    js::{len, re, squeeze},
    sound,
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const SPARE: u64 = 1_000_000_000;
/// Answers like "Done." come again and again.
const KEEP: usize = 30;
const SHORT: usize = 60;
const OFTEN: Duration = Duration::from_millis(250);

const COHERE: &str = "https://huggingface.co/ggml-org/cohere-transcribe-2.0-nano-GGUF/resolve/b136349f147af4160b079e667e00601eda37a4a8";
/// Our own, because nobody else had it: the same file as above in a quarter of the bits.
const SMALLER: &str = "https://github.com/LatinaLover67/glyphs/releases/download/speech-1";
const KOKORO: &str = "https://huggingface.co/ggml-org/Kokoro-82M-GGUF/resolve/ed4a98eab16351c7d803ff011e88267a5b036666";
/// llama.cpp (MIT) runs the models.
const RELEASE: &str = "https://github.com/ggml-org/llama.cpp/releases/download/b13590";

fn file(at: &str, name: &str, size: u64, sum: &str) -> Remote {
    Remote { name: name.into(), url: format!("{at}/{name}"), size, sum: sum.into() }
}

/// Everything that is downloaded, made by the makers of llama.cpp and pinned to one version.
pub struct Files {
    /// First the model, then its ears.
    pub hears: [Remote; 2],
    /// None where nobody made one.
    pub runner: Option<Remote>,
    /// What did the same in earlier versions. It goes on working until the new ones are here.
    pub before: Option<[Remote; 2]>,
    /// First the model, then what turns its thoughts into sound.
    pub speaks: [Remote; 2],
}

pub fn files(system: &str, chip: &str) -> Files {
    let runner = match (system, chip) {
        ("windows", "x86_64") => Some(("win-vulkan-x64.zip", 31_131_519, "9e1bf188ad916d7968794ff4db9ff5e980a570c6f80bdcb327534c23945c96bd")),
        ("windows", "aarch64") => Some(("win-vulkan-arm64.zip", 20_256_503, "0821915e924373c7a7dfb2dc5eb476b4ce0b5ce5106f9d73298027383cb26882")),
        ("linux", "x86_64") => Some(("ubuntu-x64.tar.gz", 24_794_697, "cf51fc734d822337fd0c0518466a8f3fbdb6e3fb5be6f23d33a117b42bb72c93")),
        ("linux", "aarch64") => Some(("ubuntu-arm64.tar.gz", 20_220_844, "b8a4ed6d7401664dede52d1d3b028e242801a6d16e3414c54ab6524dbc045fbe")),
        ("macos", "aarch64") => Some(("macos-arm64.tar.gz", 17_894_984, "9810bfdd8289ab0c82d3f80668d4752e41359c024182748bc872c064f3e7688c")),
        _ => None,
    };
    Files {
        // Cohere Transcribe 2.0 Nano, 450 million parameters, writes down speech in 14 languages (Apache 2.0).
        // With 4 bits for a number it takes up about half as much as with 8, and hears just as well.
        hears: [
            file(COHERE, "cohere-transcribe-2.0-nano-Q4_K_M.gguf", 54_379_904, "06cc8df4a3f2d942a55f90120b2091003933d8d79f5a5daa4e1b77edc3691161"),
            file(SMALLER, "mmproj-cohere-transcribe-2.0-nano-Q4_0.gguf", 204_544_576, "ab4b1a7466cb931c197199519fe76188c2462959cbf2498510d7876a2659ca0a"),
        ],
        runner: runner.map(|(name, size, sum)| file(RELEASE, &format!("llama-b13590-bin-{name}"), size, sum)),
        // Until 0.22.
        before: Some([
            file(COHERE, "cohere-transcribe-2.0-nano-Q8_0.gguf", 89_564_544, "f74c2d3aad7fd4d21a35d4f073c52f773174f23f08e45714310defbc5ca711b7"),
            file(COHERE, "mmproj-cohere-transcribe-2.0-nano-Q8_0.gguf", 383_457_888, "8d63b09ac86cea21f190e35a3e7dabd0a1357499590fa9c7984c6e72c51ef90c"),
        ]),
        // Kokoro, 82 million parameters, speaks English with many voices (Apache 2.0).
        speaks: [
            file(KOKORO, "Kokoro-82M-F32.gguf", 61_774_240, "be19298184f1a2577eb20e4689f1e2b315cbf474c39e113f192991fef3c85c6e"),
            file(KOKORO, "mmproj-Kokoro-82M-F16.gguf", 208_456_512, "071d20f53b7c5d64b08a24bff5dfb77c2ea0df843a7c6c2356998a735ec6929d"),
        ],
    }
}

/// Both on the processor: it is quick enough, needs nothing to get ready, and the graphics card is left to the user's
/// games.
const BOTH: [&str; 10] = ["--parallel", "1", "--cache-ram", "0", "--no-ui", "--n-gpu-layers", "0", "--no-mmproj-offload", "--device", "none"];

/// Files of ours in one folder, and the one attempt at a time to get them.
struct Store {
    dir: PathBuf,
    web: Arc<dyn Web>,
    job: Mutex<Option<Cut>>,
    error: Mutex<String>,
    shown: Mutex<Option<Instant>>,
    on: Box<dyn Fn(State) + Send + Sync>,
}

impl Store {
    fn path(&self, f: &Remote) -> PathBuf {
        self.dir.join(&f.name)
    }
    fn have(&self, f: &Remote) -> u64 {
        present(f, &self.path(f))
    }
    fn whole(&self, all: &[Remote]) -> bool {
        all.iter().all(|f| self.path(f).exists())
    }
    fn begin(&self) -> Option<Cut> {
        let mut job = self.job.lock().unwrap();
        if job.is_some() {
            return None;
        }
        self.error.lock().unwrap().clear();
        let cut = Cut::default();
        *job = Some(cut.clone());
        Some(cut)
    }
    fn end(&self, how: Result<(), Option<String>>) {
        *self.job.lock().unwrap() = None;
        if let Err(Some(why)) = how {
            *self.error.lock().unwrap() = why;
        }
    }
    fn busy(&self) -> bool {
        self.job.lock().unwrap().is_some()
    }
    fn pause(&self) {
        if let Some(c) = &*self.job.lock().unwrap() {
            c.cut();
        }
    }
    fn show(&self, s: State) {
        *self.shown.lock().unwrap() = Some(Instant::now());
        (self.on)(s);
    }
    fn get(&self, f: &Remote, cut: &Cut, state: &dyn Fn() -> State) -> Result<(), Option<String>> {
        let now = state();
        let others = now.done - self.have(f);
        download(f, &self.path(f), &*self.web, cut, &mut |have| {
            if self.shown.lock().unwrap().is_none_or(|t| t.elapsed() > OFTEN) {
                self.show(State { done: others + have, ..now.clone() });
            }
        })
    }
    fn forget(&self, all: &[Remote]) {
        for f in all {
            for p in [self.path(f), part_of(&self.path(f))] {
                // A program that has just ended may still hold it for a moment.
                for _ in 0..10 {
                    if fs::remove_file(&p).is_ok() || !p.exists() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
    }
}

fn program(unpacked: &Path) -> Option<PathBuf> {
    find(unpacked, if cfg!(windows) { "llama-server.exe" } else { "llama-server" })
}

/// Writes down speech.
pub struct Hearing {
    s: Arc<Store>,
    f: Arc<Files>,
    server: Arc<Server>,
}

fn unpacked(dir: &Path, f: &Files) -> PathBuf {
    let name = f.runner.as_ref().map_or("runner", |r| r.name.as_str());
    dir.join(name.trim_end_matches(".zip").trim_end_matches(".tar.gz"))
}

/// The two halves of the model that can be used now.
fn pair<'a>(s: &Store, f: &'a Files) -> Option<&'a [Remote; 2]> {
    if s.whole(&f.hears) { Some(&f.hears) } else { f.before.as_ref().filter(|b| s.whole(&b[..])) }
}

fn started_with(exe: PathBuf, model: [PathBuf; 2], more: &[&str]) -> (PathBuf, Vec<String>) {
    let [model, other] = model.map(|p| p.to_string_lossy().into_owned());
    let args = ["--model".into(), model, "--mmproj".into(), other].into_iter().chain(BOTH.iter().chain(more).map(|s| s.to_string())).collect();
    (exe, args)
}

impl Hearing {
    pub fn new(dir: &Path, f: Arc<Files>, web: Arc<dyn Web>, on: impl Fn(State) + Send + Sync + 'static) -> Hearing {
        let s = Arc::new(Store { dir: dir.into(), web, job: Mutex::default(), error: Mutex::default(), shown: Mutex::default(), on: Box::new(on) });
        let (st, fi) = (s.clone(), f.clone());
        let server = Server::new(move || {
            let two = pair(&st, &fi)?;
            // Should Glyphs ever crash, the memory is freed all the same.
            let mut more = vec!["--sleep-idle-seconds", "900", "--ctx-size", "2048"];
            if cfg!(target_arch = "x86_64") {
                // A second copy of it in another order helps ARM chips. On the others it only takes up memory.
                more.push("--no-repack");
            }
            Some(started_with(program(&unpacked(&st.dir, &fi))?, [st.path(&two[0]), st.path(&two[1])], &more))
        });
        Hearing { s, f, server }
    }

    /// The program that runs models. Archives differ in whether everything sits in a folder of its own.
    pub fn program(&self) -> Option<PathBuf> {
        program(&unpacked(&self.s.dir, &self.f))
    }

    /// The small one comes first: it shows soonest whether downloads work here at all.
    fn all(&self) -> impl Iterator<Item = &Remote> {
        self.f.runner.iter().chain(self.f.hears.iter().rev())
    }

    pub fn state(&self) -> State {
        let total = self.all().map(|f| f.size).sum();
        if self.f.runner.is_none() {
            return State { status: "unsupported", total, ..State::default() };
        }
        let runs = self.program().is_some();
        if runs && pair(&self.s, &self.f).is_some() {
            return State { status: "ready", hears: true, done: total, total, error: String::new() };
        }
        let done = self.all().map(|f| if runs && Some(f) == self.f.runner.as_ref() { f.size } else { self.s.have(f) }).sum();
        State { status: if self.s.busy() { "downloading" } else { "absent" }, hears: false, done, total, error: self.s.error.lock().unwrap().clone() }
    }

    /// Takes as long as it takes.
    pub fn install(&self) {
        if self.f.runner.is_some()
            && self.state().status != "ready"
            && let Some(cut) = self.s.begin()
        {
            self.s.show(self.state());
            let how = self.fetch(&cut);
            self.s.end(if cut.is() { Ok(()) } else { how });
        }
        self.s.show(self.state());
    }

    fn fetch(&self, cut: &Cut) -> Result<(), Option<String>> {
        let broke = |e: std::io::Error| Some(format!("The download did not work. {e}"));
        fs::create_dir_all(&self.s.dir).map_err(broke)?;
        let s = self.state();
        let need = s.total - s.done + SPARE;
        if room(&self.s.dir) < need {
            return Err(Some(format!("This needs {:.1} GB of free disk space.", need as f64 / 1e9)));
        }
        let state = || self.state();
        if self.program().is_none()
            && let Some(f) = &self.f.runner
        {
            self.s.get(f, cut, &state)?;
            let to = unpacked(&self.s.dir, &self.f);
            let into = part_of(&to);
            clear(&into);
            fs::create_dir_all(&into).map_err(broke)?;
            unpack(&self.s.path(f), &into).map_err(broke)?;
            clear(&to);
            fs::rename(&into, &to).map_err(broke)?;
            if self.program().is_none() {
                return Err(Some("The program that runs the model could not be unpacked.".into()));
            }
            self.s.forget(std::slice::from_ref(f));
        }
        for f in self.f.hears.iter().rev() {
            self.s.get(f, cut, &state)?;
            self.s.show(self.state());
        }
        Ok(())
    }

    /// After an update of Glyphs that brought another model: gets it quietly, while the one from before goes on working,
    /// and clears that away the next time. If it does not work now, it does another time.
    pub fn renew(&self) {
        let Some(before) = &self.f.before else { return };
        if self.state().status != "ready" {
            return;
        }
        if self.s.whole(&self.f.hears) {
            return self.s.forget(before);
        }
        let Some(cut) = self.s.begin() else { return };
        if room(&self.s.dir) > self.f.hears.iter().map(|f| f.size).sum::<u64>() + SPARE {
            for f in self.f.hears.iter().rev() {
                if download(f, &self.s.path(f), &*self.s.web, &cut, &mut |_| {}).is_err() {
                    break;
                }
            }
        }
        self.s.end(Ok(()));
    }

    /// What has arrived so far stays, so that it can go on from there.
    pub fn pause(&self) {
        self.s.pause();
    }

    pub fn remove(&self) {
        self.stop();
        self.s.error.lock().unwrap().clear();
        // Only what we put there.
        self.s.forget(&self.all().chain(self.f.before.iter().flatten()).cloned().collect::<Vec<_>>());
        let folder = unpacked(&self.s.dir, &self.f);
        clear(&part_of(&folder));
        clear(&folder);
        self.s.show(self.state());
    }

    /// Writes down what is said in a recording. Nothing, if nothing is said. An empty language is found out.
    pub fn write(&self, wav: &[u8], language: &str, cut: &Cut) -> Result<String, Fault> {
        if sound::is_quiet(wav) {
            return Ok(String::new());
        }
        let mut said = Vec::new();
        for part in sound::split(wav) {
            let (kind, body) = form(&part, language);
            let answer: Value = serde_json::from_slice(&self.server.ask("/v1/audio/transcriptions", &kind, &body, cut)?).unwrap_or_default();
            let text = squeeze(answer["text"].as_str().unwrap_or(""));
            if !text.is_empty() && !sound::is_made_up(&text, &part) {
                said.push(text);
            }
        }
        Ok(said.join(" "))
    }

    /// Loads it, while the user is still speaking.
    pub fn wake(&self) {
        if self.state().hears {
            let s = self.server.clone();
            std::thread::spawn(move || s.wake());
        }
    }

    pub fn stop(&self) {
        self.pause();
        self.server.stop();
    }
}

fn form(wav: &[u8], language: &str) -> (String, Vec<u8>) {
    // Nothing in it can look like this: sound that is the same as thirty letters is never recorded.
    const EDGE: &str = "glyphs-7d1f0a52c94e4b6e8a3bd25f";
    let field = |name: &str, more: &str| format!("--{EDGE}\r\nContent-Disposition: form-data; name=\"{name}\"{more}\r\n");
    let mut body = field("response_format", "\r\n").into_bytes();
    body.extend_from_slice(b"json\r\n");
    if !language.is_empty() {
        body.extend_from_slice(format!("{}{language}\r\n", field("language", "\r\n")).as_bytes());
    }
    body.extend_from_slice(format!("{}Content-Type: audio/wav\r\n\r\n", field("file", "; filename=\"speech.wav\"")).as_bytes());
    body.extend_from_slice(wav);
    body.extend_from_slice(format!("\r\n--{EDGE}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={EDGE}"), body)
}

type Made = Mutex<Vec<(String, Arc<Vec<u8>>)>>;

/// The natural voice.
pub struct Speaking {
    s: Arc<Store>,
    f: Arc<Files>,
    /// The program that runs it. It came with what writes down speech.
    program: Arc<dyn Fn() -> Option<PathBuf> + Send + Sync>,
    server: Arc<Server>,
    made: Made,
}

impl Speaking {
    pub fn new(dir: &Path, f: Arc<Files>, web: Arc<dyn Web>, program: impl Fn() -> Option<PathBuf> + Send + Sync + 'static, on: impl Fn(State) + Send + Sync + 'static) -> Speaking {
        let s = Arc::new(Store { dir: dir.into(), web, job: Mutex::default(), error: Mutex::default(), shown: Mutex::default(), on: Box::new(on) });
        let program: Arc<dyn Fn() -> Option<PathBuf> + Send + Sync> = Arc::new(program);
        let (st, fi, pr) = (s.clone(), f.clone(), program.clone());
        let server = Server::new(move || {
            let exe = pr().filter(|_| st.whole(&fi.speaks))?;
            // On all of the processor: these are short moments, and somebody waits for the words.
            let hands = std::thread::available_parallelism().map_or(4, |n| n.get()).to_string();
            Some(started_with(exe, [st.path(&fi.speaks[0]), st.path(&fi.speaks[1])], &["--threads", &hands]))
        });
        Speaking { s, f, program, server, made: Mutex::default() }
    }

    pub fn state(&self) -> State {
        let (total, done) = (self.f.speaks.iter().map(|f| f.size).sum(), self.f.speaks.iter().map(|f| self.s.have(f)).sum());
        let whole = self.s.whole(&self.f.speaks);
        State { status: if self.s.busy() { "downloading" } else if whole { "ready" } else { "absent" }, hears: false, done, total, error: self.s.error.lock().unwrap().clone() }
    }

    pub fn install(&self) {
        if self.state().status == "ready" {
            return;
        }
        let Some(cut) = self.s.begin() else { return };
        self.s.show(self.state());
        let state = || self.state();
        let how = || {
            fs::create_dir_all(&self.s.dir).map_err(|e| Some(format!("The download did not work. {e}")))?;
            let s = self.state();
            if room(&self.s.dir) < s.total - s.done + SPARE {
                return Err(Some("There is not enough free disk space for the natural voice.".into()));
            }
            self.f.speaks.iter().try_for_each(|f| self.s.get(f, &cut, &state))
        };
        let how = how();
        self.s.end(if cut.is() { Ok(()) } else { how });
        self.s.show(self.state());
    }

    pub fn remove(&self) {
        self.stop();
        self.s.error.lock().unwrap().clear();
        self.s.forget(&self.f.speaks);
        self.s.show(self.state());
    }

    pub fn ready(&self) -> bool {
        self.state().status == "ready" && (self.program)().is_some()
    }

    /// Loads it while the user is still speaking, and makes the most usual answer.
    pub fn wake(&self, who: &str, speed: f64) {
        if self.ready() {
            let _ = self.say("Done.", who, speed, &Cut::default(), &mut |_| true);
        }
    }

    /// The sound of a text, part by part, each as soon as it is made: 16 bits, 24 kHz. Goes on while `on` says so.
    pub fn say(&self, text: &str, who: &str, speed: f64, cut: &Cut, on: &mut dyn FnMut(&[u8]) -> bool) -> Result<(), Fault> {
        for part in aloud::parts(&aloud::spoken(text)) {
            let key = format!("{who} {speed} {part}");
            let known = self.made.lock().unwrap().iter().find(|(k, _)| *k == key).map(|(_, s)| s.clone());
            let sound = match known {
                Some(s) => s,
                None => {
                    let ask = json!({ "input": part, "voice": who, "speed": speed, "response_format": "pcm16" }).to_string();
                    let raw = self.server.ask("/tts", "application/json", ask.as_bytes(), cut)?;
                    let s = Arc::new(aloud::trim(&raw, re!(r#"[.!?]["')]*$"#).is(&part)));
                    if len(&part) <= SHORT {
                        let mut made = self.made.lock().unwrap();
                        made.push((key, s.clone()));
                        if made.len() > KEEP {
                            made.remove(0);
                        }
                    }
                    s
                }
            };
            if cut.is() {
                return Err(Fault::Aborted);
            }
            if !sound.is_empty() && !on(&sound) {
                return Ok(());
            }
        }
        Ok(())
    }

    pub fn stop(&self) {
        self.s.pause();
        self.server.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{
        download::tests::{Shaky, folder},
        server::tests::fake,
    };
    use std::sync::mpsc;

    fn small(name: &str) -> Remote {
        // The fingerprint of "hello world".
        Remote { name: name.into(), url: "https://x/y".into(), size: 11, sum: "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9".into() }
    }
    fn web() -> Arc<dyn Web> {
        Arc::new(Shaky(b"hello world".to_vec(), 6, Mutex::default()))
    }

    #[test]
    fn every_file_is_pinned() {
        let mut sums = std::collections::HashSet::new();
        for (s, c) in [("windows", "x86_64"), ("windows", "aarch64"), ("macos", "aarch64"), ("linux", "x86_64"), ("linux", "aarch64")] {
            let f = files(s, c);
            for r in f.runner.iter().chain(&f.hears).chain(&f.speaks).chain(f.before.iter().flatten()) {
                assert!(r.sum.len() == 64 && r.size > 10_000_000 && r.url.starts_with("https://"), "{r:?}");
                sums.insert(r.sum.clone());
            }
        }
        assert_eq!(sums.len(), 11);
        assert!(files("macos", "x86_64").runner.is_none());
    }

    #[test]
    fn the_new_model_comes_quietly_and_the_old_one_goes_after_it() {
        let d = folder("renew");
        let f = Arc::new(Files { hears: [small("new"), small("ears")], runner: Some(small("run.zip")), before: Some([small("old"), small("old-ears")]), speaks: [small("say"), small("sound")] });
        fs::create_dir_all(d.join("run")).unwrap();
        for n in [if cfg!(windows) { "run/llama-server.exe" } else { "run/llama-server" }, "old", "old-ears"] {
            fs::write(d.join(n), "x").unwrap();
        }
        let h = Hearing::new(&d, f.clone(), web(), |_| {});
        assert!(h.state().hears && pair(&h.s, &f).unwrap()[0].name == "old");
        h.renew();
        assert!(pair(&h.s, &f).unwrap()[0].name == "new" && d.join("old").exists());
        h.renew();
        assert!(!d.join("old").exists() && h.state().status == "ready");
        h.remove();
        assert_eq!((h.state().status, fs::read_dir(&d).unwrap().count()), ("absent", 0));
        let (tx, rx) = mpsc::channel();
        let s = Speaking::new(&d, f, web(), || None, move |s| tx.send((s.status, s.done)).unwrap());
        s.install();
        let shown: Vec<_> = rx.try_iter().collect();
        assert_eq!((shown[0], shown[shown.len() - 1], s.ready()), (("downloading", 0), ("ready", 22), false));
        fs::remove_dir_all(d).unwrap();
    }

    /// Fetches what this system gets, has it say a sentence, and has that written down again.
    #[test]
    #[ignore = "it fetches 700 MB"]
    fn for_real_it_speaks_and_understands_itself() {
        let (d, f, web) = (folder("real"), Arc::new(files(std::env::consts::OS, std::env::consts::ARCH)), Arc::new(crate::app::web::Net));
        let h = Arc::new(Hearing::new(&d, f.clone(), web.clone(), |_| {}));
        if h.state().status == "unsupported" {
            return println!("no voice for this kind of computer");
        }
        let (now, by) = (std::time::Instant::now(), h.clone());
        let s = Speaking::new(&d, f, web, move || by.program(), |_| {});
        h.install();
        s.install();
        assert_eq!((h.state().status, h.state().error, s.state().status, s.state().error), ("ready", String::new(), "ready", String::new()));
        println!("fetched after {:.1?}", now.elapsed());
        let now = std::time::Instant::now();
        let mut pcm: Vec<i16> = Vec::new();
        s.say("Open my notes and write that the meeting starts at five.", "af_heart", 1.0, &Cut::default(), &mut |b| {
            if pcm.is_empty() {
                println!("spoken after {:.1?}", now.elapsed());
            }
            pcm.extend(b.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)));
            true
        })
        .unwrap();
        // It speaks with 24,000 values a second, and listens to 16,000.
        let less: Vec<i16> = (0..pcm.len() * 2 / 3).map(|i| if i % 2 == 0 { pcm[i / 2 * 3] } else { ((i32::from(pcm[i / 2 * 3 + 1]) + i32::from(pcm[(i / 2 * 3 + 2).min(pcm.len() - 1)])) / 2) as i16 }).collect();
        let mut wav = sound::tests::wav(&less);
        let (all, rest) = ((wav.len() - 8) as u32, (less.len() * 2) as u32);
        let head = [b"RIFF".as_slice(), &all.to_le_bytes(), b"WAVEfmt ", &16u32.to_le_bytes(), &[1, 0, 1, 0], &16_000u32.to_le_bytes(), &32_000u32.to_le_bytes(), &[2, 0, 16, 0], b"data", &rest.to_le_bytes()].concat();
        wav[..head.len()].copy_from_slice(&head);
        for _ in 0..2 {
            let now = std::time::Instant::now();
            let heard = h.write(&wav, "en", &Cut::default()).unwrap();
            println!("written after {:.1?}: {heard}", now.elapsed());
            let plain: String = heard.to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == ' ').collect();
            assert!(plain.replace("five", "5").contains("open my notes and write that the meeting starts at 5"), "{heard}");
        }
        s.stop();
        h.stop();
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn it_writes_down_and_speaks() {
        let d = folder("asks");
        let f = Arc::new(files("windows", "x86_64"));
        let h = Hearing { s: Arc::new(Store { dir: d.clone(), web: web(), job: Mutex::default(), error: Mutex::default(), shown: Mutex::default(), on: Box::new(|_| {}) }), f: f.clone(), server: Server::new(|| Some(fake())) };
        let loud = sound::tests::wav(&[3000; 16_000]);
        // The header is what tells it from nothing.
        let mut wav = loud.clone();
        wav[..4].copy_from_slice(b"RIFF");
        assert_eq!(h.write(&wav, "en", &Cut::default()).unwrap(), "Open the calculator. (en, sound)");
        assert_eq!(h.write(&loud, "", &Cut::default()).unwrap(), "Open the calculator. (none, silence)");
        assert_eq!(h.write(&sound::tests::wav(&[3; 16_000]), "", &Cut::default()).unwrap(), "");
        let s = Speaking { s: h.s.clone(), f, program: Arc::new(|| None), server: h.server.clone(), made: Mutex::default() };
        let mut heard = Vec::new();
        s.say("Hello there. This is a second sentence, and it is long enough to be one of its own, is it not?", "af_heart", 1.0, &Cut::default(), &mut |b| {
            heard.push(b.len());
            true
        })
        .unwrap();
        assert_eq!((heard.len() > 1, heard[0], s.made.lock().unwrap().is_empty()), (true, "Hello there.".len() * 200, false));
        let cut = Cut::default();
        cut.cut();
        assert_eq!(s.say("Something else.", "af_heart", 1.0, &cut, &mut |_| true), Err(Fault::Aborted));
        h.stop();
        fs::remove_dir_all(d).unwrap();
    }
}
