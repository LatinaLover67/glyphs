//! A model that runs on this computer: llama.cpp's server, started when it is needed, and gone from the memory some time
//! after its last answer. A random key, new for every start, keeps other programs out.
use super::{
    cut::Cut,
    later::{Later, after},
    session::quiet,
};
use crate::mind::js::re;
use serde_json::Value;
use std::{
    collections::VecDeque,
    fmt::Write as _,
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, Shutdown, TcpListener, TcpStream},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};

const ANSWER: Duration = Duration::from_secs(120);
const START: Duration = Duration::from_secs(180);
/// It takes more memory than all the rest of Glyphs, and is ready again while somebody is still speaking.
const IDLE_MS: u64 = 2 * 60_000;

#[derive(Clone, Debug, PartialEq)]
pub enum Fault {
    Aborted,
    /// In words for the user.
    Said(String),
}

impl Fault {
    fn said(s: &str) -> Fault {
        Fault::Said(s.into())
    }
    pub fn missing() -> Fault {
        Fault::said("The part for voice is not downloaded yet.")
    }
}

struct Running {
    child: Child,
    port: u16,
    key: String,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

type Told = Arc<Mutex<VecDeque<String>>>;
/// The program and what it is started with. None while it is not here.
type Start = Box<dyn Fn() -> Option<(PathBuf, Vec<String>)> + Send + Sync>;

#[derive(Default)]
struct Use {
    busy: usize,
    idle: Option<Later>,
}

pub struct Server {
    start: Start,
    /// Held while it starts, so that everybody waits for the same one.
    now: Mutex<Option<Running>>,
    used: Mutex<Use>,
    lines: Told,
    me: Weak<Server>,
}

/// Where it listens, for one question.
struct Line {
    port: u16,
    key: String,
}

fn key() -> String {
    let mut b = [0u8; 24];
    #[cfg(windows)]
    {
        use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
        // SAFETY: it fills exactly these bytes.
        let s = unsafe { BCryptGenRandom(None, &mut b, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
        assert!(s.is_ok(), "there is no chance here");
    }
    #[cfg(not(windows))]
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).expect("there is no chance here");
    b.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

impl Server {
    pub fn new(start: impl Fn() -> Option<(PathBuf, Vec<String>)> + Send + Sync + 'static) -> Arc<Server> {
        Arc::new_cyclic(|me| Server { start: Box::new(start), now: Mutex::default(), used: Mutex::default(), lines: Told::default(), me: me.clone() })
    }

    /// Gets it ready, and keeps it for a while.
    pub fn wake(&self) -> Result<(), Fault> {
        self.lend(|| self.ready().map(drop))
    }

    /// Asks for one thing. The answer comes whole.
    pub fn ask(&self, path: &str, kind: &str, body: &[u8], cut: &Cut) -> Result<Vec<u8>, Fault> {
        let done = self.lend(|| {
            // Whoever stops waiting does not stop the start: the next question will want it.
            let line = self.ready_unless(cut)?;
            let (status, answer) = send(&line, "POST", path, Some((kind, body)), ANSWER, cut)?;
            if status == 200 {
                return Ok(answer);
            }
            let said = serde_json::from_slice::<Value>(&answer).ok().and_then(|v| v["error"]["message"].as_str().map(String::from));
            Err(self.explain(&said.unwrap_or_else(|| format!("HTTP {status}")), status < 500))
        });
        if cut.is() { Err(Fault::Aborted) } else { done }
    }

    fn lend<T>(&self, job: impl FnOnce() -> Result<T, Fault>) -> Result<T, Fault> {
        {
            let mut u = self.used.lock().unwrap();
            u.busy += 1;
            u.idle = None;
        }
        let done = job();
        let mut u = self.used.lock().unwrap();
        u.busy -= 1;
        if u.busy == 0 {
            let me = self.me.clone();
            u.idle = Some(after(IDLE_MS, move || {
                if let Some(s) = me.upgrade() {
                    s.stop();
                }
            }));
        }
        done
    }

    pub fn stop(&self) {
        drop(self.now.lock().unwrap().take());
    }

    fn ready_unless(&self, cut: &Cut) -> Result<Line, Fault> {
        let (tx, rx) = std::sync::mpsc::channel();
        let broken = tx.clone();
        let _telling = cut.tell(move || {
            let _ = broken.send(Err(Fault::Aborted));
        });
        let me = self.me.upgrade().ok_or(Fault::Aborted)?;
        std::thread::spawn(move || {
            let _ = tx.send(me.ready());
        });
        rx.recv().unwrap_or(Err(Fault::Aborted))
    }

    fn ready(&self) -> Result<Line, Fault> {
        let mut now = self.now.lock().unwrap();
        if let Some(r) = now.as_mut()
            && matches!(r.child.try_wait(), Ok(None))
        {
            return Ok(Line { port: r.port, key: r.key.clone() });
        }
        *now = None;
        let r = self.launch()?;
        let line = Line { port: r.port, key: r.key.clone() };
        *now = Some(r);
        Ok(line)
    }

    fn launch(&self) -> Result<Running, Fault> {
        let (exe, args) = (self.start)().ok_or_else(Fault::missing)?;
        let folder = exe.parent().map(PathBuf::from).unwrap_or_default();
        if cfg!(windows) {
            // It would load this and the driver of the graphics card, although all of it runs on the processor.
            let _ = std::fs::remove_file(folder.join("ggml-vulkan.dll"));
        }
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).and_then(|l| l.local_addr()).map_err(|e| self.explain(&e.to_string(), false))?.port();
        let key = key();
        let mut c = Command::new(&exe);
        // Settings for llama.cpp that happen to be set on this computer are not meant for us.
        for (k, _) in std::env::vars_os() {
            if ["LLAMA_", "GGML_", "MTMD_"].iter().any(|p| k.to_string_lossy().to_uppercase().starts_with(p)) {
                c.env_remove(k);
            }
        }
        quiet(&mut c);
        c.args(args).args(["--host", "127.0.0.1", "--port", &port.to_string()]).env("LLAMA_API_KEY", &key);
        if folder.is_dir() {
            c.current_dir(folder);
        }
        self.lines.lock().unwrap().clear();
        let mut child = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| self.explain(&e.to_string(), false))?;
        let (out, err) = (child.stdout.take(), child.stderr.take());
        self.read(out);
        self.read(err);
        let mut r = Running { child, port, key };
        let (line, end) = (Line { port, key: r.key.clone() }, Instant::now() + START);
        loop {
            if let Ok(Some(s)) = r.child.try_wait() {
                return Err(self.explain(&format!("It ended with code {}.", s.code().unwrap_or(-1)), false));
            }
            if send(&line, "GET", "/health", None, Duration::from_secs(2), &Cut::default()).is_ok_and(|a| a.0 == 200) {
                return Ok(r);
            }
            if Instant::now() > end {
                return Err(Fault::said("The model took too long to answer."));
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    }

    fn read(&self, from: Option<impl Read + Send + 'static>) {
        let lines = self.lines.clone();
        std::thread::spawn(move || {
            for l in from.into_iter().flat_map(|f| BufReader::new(f).lines()).map_while(Result::ok).filter(|l| !l.is_empty()) {
                let mut all = lines.lock().unwrap();
                all.push_back(l);
                if all.len() > 60 {
                    all.pop_front();
                }
            }
        });
    }

    /// What went wrong often stands in the program's own output.
    fn explain(&self, detail: &str, refused: bool) -> Fault {
        let lines = self.lines.lock().unwrap();
        let all = lines.iter().fold(detail.to_owned(), |s, l| s + "\n" + l);
        if re!("out of (device )?memory|OutOfDeviceMemory|failed to allocate|unable to allocate", "i").is(&all) {
            return Fault::said("There is not enough free memory for this. Close a game or another heavy app, then try again.");
        }
        let last = lines.iter().rfind(|l| re!("error|failed|fatal", "i").is(l)).map_or("", String::as_str);
        eprintln!("model: {detail} {last}");
        Fault::said(if refused { "The model rejected the request." } else { "The model stopped working." })
    }
}

fn send(line: &Line, how: &str, path: &str, what: Option<(&str, &[u8])>, most: Duration, cut: &Cut) -> Result<(u16, Vec<u8>), Fault> {
    let stopped = |_: std::io::Error| Fault::said("The model stopped working.");
    let late = |e: std::io::Error| {
        if matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock) { Fault::said("The model took too long to answer.") } else { stopped(e) }
    };
    let mut to = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, line.port).into(), Duration::from_secs(2)).map_err(stopped)?;
    let _ = (to.set_read_timeout(Some(most)), to.set_nodelay(true));
    let other = to.try_clone().map_err(stopped)?;
    let _telling = cut.tell(move || {
        let _ = other.shutdown(Shutdown::Both);
    });
    let mut head = format!("{how} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {}\r\nConnection: close\r\n", line.key);
    let (kind, body) = what.unwrap_or_default();
    if what.is_some() {
        let _ = write!(head, "Content-Type: {kind}\r\nContent-Length: {}\r\n", body.len());
    }
    to.write_all(format!("{head}\r\n").as_bytes()).and_then(|()| to.write_all(body)).map_err(stopped)?;
    let mut all = Vec::new();
    // It closes the line when it has said everything.
    if let Err(e) = to.read_to_end(&mut all) {
        return Err(late(e));
    }
    read_answer(&all).ok_or_else(|| Fault::said("The model stopped working."))
}

fn read_answer(all: &[u8]) -> Option<(u16, Vec<u8>)> {
    let at = all.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&all[..at]).to_ascii_lowercase();
    let status = head.split(' ').nth(1)?.parse().ok()?;
    let body = &all[at + 4..];
    let field = |name: &str| head.lines().find_map(|l| l.strip_prefix(name)).map(str::trim);
    if field("transfer-encoding:") == Some("chunked") {
        let (mut out, mut rest) = (Vec::new(), body);
        loop {
            let end = rest.windows(2).position(|w| w == b"\r\n")?;
            let n = usize::from_str_radix(std::str::from_utf8(&rest[..end]).ok()?.split(';').next()?.trim(), 16).ok()?;
            if n == 0 {
                return Some((status, out));
            }
            out.extend_from_slice(rest.get(end + 2..end + 2 + n)?);
            rest = rest.get(end + 4 + n..)?;
        }
    }
    // Less than it should be is no answer.
    let n = field("content-length:").and_then(|n| n.parse().ok()).unwrap_or(body.len());
    body.get(..n).map(|b| (status, b.to_vec()))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Stands in for llama.cpp's server. See test/unit/fake-runner.mjs.
    pub fn fake() -> (PathBuf, Vec<String>) {
        let script = std::env::current_dir().unwrap().join("../../test/unit/fake-runner.mjs");
        ("node".into(), vec![script.to_string_lossy().into_owned()])
    }

    #[test]
    fn answers_are_read_whole_or_not_at_all() {
        assert_eq!(read_answer(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhi"), Some((200, b"hi".to_vec())));
        assert_eq!(read_answer(b"HTTP/1.1 500 No\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n1;x=1\r\nd\r\n0\r\n\r\n"), Some((500, b"abcd".to_vec())));
        assert_eq!((read_answer(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nhi"), read_answer(b"")), (None, None));
        assert_eq!((key().len(), key() == key()), (48, false));
    }

    #[test]
    fn one_that_is_not_here_or_ends_at_once_is_told() {
        assert_eq!(Server::new(|| None).wake(), Err(Fault::missing()));
        let s = Server::new(|| Some(("node".into(), vec!["-e".into(), "console.error('error: failed to allocate buffer'); process.exit(1)".into(), "--".into()])));
        assert!(matches!(s.wake(), Err(Fault::Said(w)) if w.contains("memory")));
    }
}
