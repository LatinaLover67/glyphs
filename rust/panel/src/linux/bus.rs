//! D-Bus, the line between programs on Linux.
use std::{
    collections::HashMap,
    io::{Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        linux::net::SocketAddrExt,
        unix::net::{SocketAddr, UnixStream},
    },
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    time::{Duration, Instant},
};

/// Something in a message.
#[derive(Clone, Debug, PartialEq)]
pub enum V {
    Y(u8),
    B(bool),
    N(i16),
    Q(u16),
    I(i32),
    U(u32),
    X(i64),
    T(u64),
    D(f64),
    S(String),
    O(String),
    G(String),
    /// Which of the open files that came with it.
    H(u32),
    /// What kind its parts are, and those.
    A(String, Vec<V>),
    R(Vec<V>),
    E(Box<V>, Box<V>),
    V(Box<V>),
}

static NOTHING: V = V::R(Vec::new());

impl From<&str> for V {
    fn from(s: &str) -> V {
        V::S(s.into())
    }
}
impl From<String> for V {
    fn from(s: String) -> V {
        V::S(s)
    }
}
impl From<bool> for V {
    fn from(b: bool) -> V {
        V::B(b)
    }
}
impl From<u32> for V {
    fn from(n: u32) -> V {
        V::U(n)
    }
}
impl From<i32> for V {
    fn from(n: i32) -> V {
        V::I(n)
    }
}

/// A path to something in another program.
pub fn o(path: &str) -> V {
    V::O(path.into())
}
pub fn boxed(v: impl Into<V>) -> V {
    V::V(Box::new(v.into()))
}
/// Options by name, the way almost everybody wants them.
pub fn options(all: &[(&str, V)]) -> V {
    V::A("{sv}".into(), all.iter().map(|(k, v)| V::E(Box::new((*k).into()), Box::new(V::V(Box::new(v.clone()))))).collect())
}

impl V {
    pub fn sig(&self) -> String {
        match self {
            V::Y(_) => "y".into(),
            V::B(_) => "b".into(),
            V::N(_) => "n".into(),
            V::Q(_) => "q".into(),
            V::I(_) => "i".into(),
            V::U(_) => "u".into(),
            V::X(_) => "x".into(),
            V::T(_) => "t".into(),
            V::D(_) => "d".into(),
            V::S(_) => "s".into(),
            V::O(_) => "o".into(),
            V::G(_) => "g".into(),
            V::H(_) => "h".into(),
            V::A(of, _) => format!("a{of}"),
            V::R(all) => format!("({})", all.iter().map(V::sig).collect::<String>()),
            V::E(k, v) => format!("{{{}{}}}", k.sig(), v.sig()),
            V::V(_) => "v".into(),
        }
    }
    /// Without the box around it.
    pub fn bare(&self) -> &V {
        match self {
            V::V(v) => v.bare(),
            v => v,
        }
    }
    pub fn text(&self) -> &str {
        match self.bare() {
            V::S(s) | V::O(s) | V::G(s) => s,
            _ => "",
        }
    }
    pub fn number(&self) -> f64 {
        match *self.bare() {
            V::Y(n) => n as f64,
            V::B(b) => b as u8 as f64,
            V::N(n) => n as f64,
            V::Q(n) => n as f64,
            V::I(n) => n as f64,
            V::U(n) | V::H(n) => n as f64,
            V::X(n) => n as f64,
            V::T(n) => n as f64,
            V::D(n) => n,
            _ => 0.0,
        }
    }
    pub fn yes(&self) -> bool {
        self.number() != 0.0
    }
    /// The parts of a list or a group.
    pub fn list(&self) -> &[V] {
        match self.bare() {
            V::A(_, l) | V::R(l) => l,
            _ => &[],
        }
    }
    pub fn at(&self, i: usize) -> &V {
        self.list().get(i).unwrap_or(&NOTHING).bare()
    }
    /// What stands behind a name.
    pub fn get(&self, key: &str) -> Option<&V> {
        self.list().iter().find_map(|e| match e {
            V::E(k, v) if k.text() == key => Some(v.bare()),
            _ => None,
        })
    }
}

fn align(of: char) -> usize {
    match of {
        'y' | 'g' | 'v' => 1,
        'n' | 'q' => 2,
        'x' | 't' | 'd' | '(' | '{' => 8,
        _ => 4,
    }
}

fn pad(to: &mut Vec<u8>, by: usize) {
    to.resize(to.len().next_multiple_of(by), 0);
}

fn write(to: &mut Vec<u8>, v: &V) {
    pad(to, align(v.sig().chars().next().unwrap_or('y')));
    match v {
        V::Y(n) => to.push(*n),
        V::B(b) => to.extend((*b as u32).to_le_bytes()),
        V::N(n) => to.extend(n.to_le_bytes()),
        V::Q(n) => to.extend(n.to_le_bytes()),
        V::I(n) => to.extend(n.to_le_bytes()),
        V::U(n) | V::H(n) => to.extend(n.to_le_bytes()),
        V::X(n) => to.extend(n.to_le_bytes()),
        V::T(n) => to.extend(n.to_le_bytes()),
        V::D(n) => to.extend(n.to_le_bytes()),
        V::S(s) | V::O(s) => {
            to.extend((s.len() as u32).to_le_bytes());
            to.extend(s.as_bytes());
            to.push(0);
        }
        V::G(s) => {
            to.push(s.len() as u8);
            to.extend(s.as_bytes());
            to.push(0);
        }
        V::A(of, all) => {
            let at = to.len();
            to.extend([0; 4]);
            // Also an empty one has the gap before its first part, which does not count.
            pad(to, align(of.chars().next().unwrap_or('y')));
            let from = to.len();
            for p in all {
                write(to, p);
            }
            let n = (to.len() - from) as u32;
            to[at..at + 4].copy_from_slice(&n.to_le_bytes());
        }
        V::R(all) => all.iter().for_each(|p| write(to, p)),
        V::E(k, w) => {
            write(to, k);
            write(to, w);
        }
        V::V(w) => {
            write(to, &V::G(w.sig()));
            write(to, w);
        }
    }
}

/// The first whole kind in a list of kinds, and the rest.
fn first(sig: &str) -> Option<(&str, &str)> {
    let b = sig.as_bytes();
    let mut i = 0;
    while b.get(i) == Some(&b'a') {
        i += 1;
    }
    let (open, close) = match b.get(i)? {
        b'(' => (b'(', b')'),
        b'{' => (b'{', b'}'),
        _ => return sig.split_at_checked(i + 1),
    };
    let mut deep = 0;
    for (n, c) in b.iter().enumerate().skip(i) {
        deep += (*c == open) as i32 - (*c == close) as i32;
        if deep == 0 {
            return sig.split_at_checked(n + 1);
        }
    }
    None
}

struct Reading<'a> {
    from: &'a [u8],
    at: usize,
    /// The other order of bytes, which nobody uses anymore, but may.
    big: bool,
    deep: u32,
}

impl Reading<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.at = self.at.next_multiple_of(N);
        let mut b: [u8; N] = self.from.get(self.at..self.at + N)?.try_into().ok()?;
        self.at += N;
        if self.big {
            b.reverse();
        }
        Some(b)
    }
    fn u32(&mut self) -> Option<u32> {
        self.take().map(u32::from_le_bytes)
    }
    fn text(&mut self, n: usize) -> Option<String> {
        let s = String::from_utf8_lossy(self.from.get(self.at..self.at.checked_add(n)?)?).into_owned();
        self.at += n + 1;
        Some(s)
    }
    fn value(&mut self, sig: &str) -> Option<V> {
        let kind = sig.chars().next()?;
        self.deep += 1;
        if self.deep > 64 {
            return None;
        }
        let v = match kind {
            'y' => V::Y(self.take::<1>()?[0]),
            'b' => V::B(self.u32()? != 0),
            'n' => V::N(i16::from_le_bytes(self.take()?)),
            'q' => V::Q(u16::from_le_bytes(self.take()?)),
            'i' => V::I(i32::from_le_bytes(self.take()?)),
            'u' => V::U(self.u32()?),
            'h' => V::H(self.u32()?),
            'x' => V::X(i64::from_le_bytes(self.take()?)),
            't' => V::T(u64::from_le_bytes(self.take()?)),
            'd' => V::D(f64::from_le_bytes(self.take()?)),
            's' | 'o' => {
                let n = self.u32()? as usize;
                let s = self.text(n)?;
                if kind == 's' { V::S(s) } else { V::O(s) }
            }
            'g' => {
                let n = self.take::<1>()?[0] as usize;
                V::G(self.text(n)?)
            }
            'v' => {
                let n = self.take::<1>()?[0] as usize;
                let sig = self.text(n)?;
                V::V(Box::new(self.value(first(&sig)?.0)?))
            }
            'a' => {
                let of = first(&sig[1..])?.0;
                let n = self.u32()? as usize;
                self.at = self.at.next_multiple_of(align(of.chars().next()?));
                let end = self.at.checked_add(n).filter(|e| *e <= self.from.len())?;
                let mut all = Vec::new();
                while self.at < end {
                    all.push(self.value(of)?);
                }
                V::A(of.into(), all)
            }
            '(' => {
                self.at = self.at.next_multiple_of(8);
                V::R(self.all(sig.get(1..sig.len() - 1)?)?)
            }
            '{' => {
                self.at = self.at.next_multiple_of(8);
                let mut both = self.all(sig.get(1..sig.len() - 1)?)?.into_iter();
                V::E(Box::new(both.next()?), Box::new(both.next()?))
            }
            _ => return None,
        };
        self.deep -= 1;
        Some(v)
    }
    fn all(&mut self, mut sig: &str) -> Option<Vec<V>> {
        let mut out = Vec::new();
        while !sig.is_empty() {
            let (one, rest) = first(sig)?;
            out.push(self.value(one)?);
            sig = rest;
        }
        Some(out)
    }
}

const CALL: u8 = 1;
const RETURN: u8 = 2;
const WRONG: u8 = 3;
const SIGNAL: u8 = 4;

/// What came in.
#[derive(Debug, Default)]
pub struct Message {
    kind: u8,
    quiet: bool,
    serial: u32,
    to: u32,
    pub path: String,
    pub iface: String,
    pub member: String,
    pub sender: String,
    pub with: Vec<V>,
    files: Vec<OwnedFd>,
}

fn compose(kind: u8, serial: u32, fields: &[(u8, V)], with: &[V]) -> Vec<u8> {
    let mut body = Vec::new();
    for v in with {
        write(&mut body, v);
    }
    let sig: String = with.iter().map(V::sig).collect();
    let mut head = vec![b'l', kind, 0, 1];
    head.extend((body.len() as u32).to_le_bytes());
    head.extend(serial.to_le_bytes());
    let mut fields: Vec<V> = fields.iter().map(|(n, v)| V::R(vec![V::Y(*n), V::V(Box::new(v.clone()))])).collect();
    if !sig.is_empty() {
        fields.push(V::R(vec![V::Y(8), V::V(Box::new(V::G(sig)))]));
    }
    write(&mut head, &V::A("(yv)".into(), fields));
    pad(&mut head, 8);
    head.extend(body);
    head
}

/// The first message in these bytes, and how long it was. None while something of it is missing.
fn parse(from: &[u8]) -> Option<(usize, Message)> {
    let head = from.get(..16)?;
    let big = head[0] == b'B';
    let mut r = Reading { from, at: 4, big, deep: 0 };
    let (body, serial, fields) = (r.u32()? as usize, r.u32()?, r.u32()? as usize);
    let begin = (16 + fields).next_multiple_of(8);
    let all = from.get(..begin.checked_add(body)?)?;
    let mut m = Message { kind: head[1], quiet: head[2] & 1 != 0, serial, ..Default::default() };
    let mut r = Reading { from: all, at: 12, big, deep: 0 };
    let mut sig = String::new();
    if let Some(V::A(_, fields)) = r.value("a(yv)") {
        for f in &fields {
            let v = f.at(1);
            match f.at(0).number() as u8 {
                1 => m.path = v.text().into(),
                2 => m.iface = v.text().into(),
                3 | 4 => m.member = v.text().into(),
                5 => m.to = v.number() as u32,
                7 => m.sender = v.text().into(),
                8 => sig = v.text().into(),
                _ => {}
            }
        }
    }
    let mut r = Reading { from: &all[begin..], at: 0, big, deep: 0 };
    m.with = r.all(&sig).unwrap_or_default();
    Some((all.len(), m))
}

type Heard = Arc<dyn Fn(&Message) + Send + Sync>;
/// What it answers. None says that there is no such thing.
type Offered = Arc<dyn Fn(&Message) -> Option<Vec<V>> + Send + Sync>;

pub struct Bus {
    line: Mutex<UnixStream>,
    serial: AtomicU32,
    waiting: Mutex<HashMap<u32, Sender<Result<Message, String>>>>,
    heard: Mutex<Vec<(String, String, Heard)>>,
    offered: Mutex<Vec<(String, Offered)>>,
    name: OnceLock<String>,
    gone: AtomicBool,
}

pub const DBUS: &str = "org.freedesktop.DBus";
const AT: &str = "/org/freedesktop/DBus";
pub const PROPERTIES: &str = "org.freedesktop.DBus.Properties";

/// An answer that is on its way.
pub struct Later(Option<Receiver<Result<Message, String>>>);

impl Later {
    pub fn message(self, until: Instant) -> Result<Message, String> {
        let left = until.saturating_duration_since(Instant::now());
        self.0.ok_or("The line is closed.")?.recv_timeout(left).map_err(|_| "Nobody answered.".to_string())?
    }
    pub fn wait(self, until: Instant) -> Option<Vec<V>> {
        self.message(until).ok().map(|m| m.with)
    }
}

pub fn within(ms: u64) -> Instant {
    Instant::now() + Duration::from_millis(ms)
}

/// So long a small question may take.
pub const SOON: u64 = 800;

fn connect(address: &str) -> Option<UnixStream> {
    address.split(';').find_map(|a| {
        let with = a.strip_prefix("unix:")?;
        with.split(',').find_map(|p| match p.split_once('=')? {
            ("path", p) => UnixStream::connect(p).ok(),
            ("abstract", n) => UnixStream::connect_addr(&SocketAddr::from_abstract_name(n).ok()?).ok(),
            _ => None,
        })
    })
}

fn greet(line: &mut UnixStream) -> std::io::Result<bool> {
    // SAFETY: it only gives a number.
    let me: String = unsafe { libc::getuid() }.to_string().bytes().map(|b| format!("{b:02x}")).collect();
    let mut said = |what: &str| -> std::io::Result<String> {
        line.write_all(what.as_bytes())?;
        let (mut all, mut b) = (Vec::new(), [0]);
        while !all.ends_with(b"\r\n") && all.len() < 4096 {
            line.read_exact(&mut b)?;
            all.push(b[0]);
        }
        Ok(String::from_utf8_lossy(&all).into_owned())
    };
    if !said(&format!("\0AUTH EXTERNAL {me}\r\n"))?.starts_with("OK") {
        return Ok(false);
    }
    said("NEGOTIATE_UNIX_FD\r\n")?;
    line.write_all(b"BEGIN\r\n")?;
    Ok(true)
}

/// Bytes, and the open files that came with them.
fn receive(line: &UnixStream, to: &mut [u8], files: &mut Vec<OwnedFd>) -> usize {
    #[repr(align(8))]
    struct Room([u8; 256]);
    let mut room = Room([0; 256]);
    // SAFETY: all of it points to what lives here, and says how large that is. Every file in it belongs to us from now on.
    unsafe {
        let mut part = libc::iovec { iov_base: to.as_mut_ptr().cast(), iov_len: to.len() };
        let mut m: libc::msghdr = std::mem::zeroed();
        (m.msg_iov, m.msg_iovlen, m.msg_control, m.msg_controllen) = (&mut part, 1, room.0.as_mut_ptr().cast(), room.0.len() as _);
        let n = loop {
            let n = libc::recvmsg(line.as_raw_fd(), &mut m, libc::MSG_CMSG_CLOEXEC);
            if n >= 0 || std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
                break n;
            }
        };
        if n <= 0 {
            return 0;
        }
        let mut c = libc::CMSG_FIRSTHDR(&m);
        while !c.is_null() {
            if (*c).cmsg_level == libc::SOL_SOCKET && (*c).cmsg_type == libc::SCM_RIGHTS {
                let count = ((*c).cmsg_len as usize - libc::CMSG_LEN(0) as usize) / 4;
                let from = libc::CMSG_DATA(c).cast::<i32>();
                files.extend((0..count).map(|i| OwnedFd::from_raw_fd(from.add(i).read_unaligned())));
            }
            c = libc::CMSG_NXTHDR(&m, c);
        }
        n as usize
    }
}

impl Bus {
    /// The one that the programs of a user share.
    pub fn session() -> Option<Arc<Bus>> {
        let told = std::env::var("DBUS_SESSION_BUS_ADDRESS").ok().and_then(|a| Bus::at(&a));
        told.or_else(|| Bus::at(&format!("unix:path={}/bus", std::env::var("XDG_RUNTIME_DIR").ok()?)))
    }

    /// The same one for the whole program.
    pub fn shared() -> Option<Arc<Bus>> {
        static ONE: OnceLock<Option<Arc<Bus>>> = OnceLock::new();
        ONE.get_or_init(Bus::session).clone()
    }

    pub fn at(address: &str) -> Option<Arc<Bus>> {
        let mut line = connect(address)?;
        let _ = line.set_read_timeout(Some(Duration::from_secs(3)));
        if !greet(&mut line).ok()? {
            return None;
        }
        let _ = line.set_read_timeout(None);
        let from = line.try_clone().ok()?;
        let bus = Arc::new(Bus {
            line: Mutex::new(line),
            serial: AtomicU32::new(0),
            waiting: Mutex::default(),
            heard: Mutex::default(),
            offered: Mutex::default(),
            name: OnceLock::new(),
            gone: AtomicBool::new(false),
        });
        // What others want may take a while, or need the bus itself, so another thread does it.
        let (to, news) = channel::<Message>();
        let me = bus.clone();
        std::thread::spawn(move || me.read(&from, &to));
        let me = Arc::downgrade(&bus);
        std::thread::spawn(move || {
            while let Ok(m) = news.recv() {
                let Some(b) = me.upgrade() else { return };
                b.does(&m);
            }
        });
        let name = bus.ask(DBUS, AT, DBUS, "Hello", &[], 3000)?;
        let _ = bus.name.set(name.first()?.text().into());
        Some(bus)
    }

    /// What others call this line.
    pub fn name(&self) -> &str {
        self.name.get().map_or("", String::as_str)
    }

    fn read(&self, line: &UnixStream, news: &Sender<Message>) {
        let (mut all, mut part, mut files) = (Vec::new(), vec![0u8; 1 << 16], Vec::new());
        loop {
            let n = receive(line, &mut part, &mut files);
            if n == 0 {
                break;
            }
            all.extend_from_slice(&part[..n]);
            while let Some((n, mut m)) = parse(&all) {
                all.drain(..n);
                // They come with the message they belong to.
                if m.with.iter().any(|v| v.sig().contains('h')) {
                    m.files = std::mem::take(&mut files);
                }
                match m.kind {
                    RETURN | WRONG => {
                        if let Some(to) = self.waiting.lock().unwrap().remove(&m.to) {
                            let _ = to.send(if m.kind == RETURN { Ok(m) } else { Err(format!("{}: {}", m.member, m.with.first().map_or("", V::text))) });
                        }
                    }
                    CALL | SIGNAL => _ = news.send(m),
                    _ => {}
                }
            }
        }
        self.gone.store(true, Ordering::SeqCst);
        self.waiting.lock().unwrap().clear();
    }

    fn does(&self, m: &Message) {
        if m.kind == SIGNAL {
            let who: Vec<Heard> = self.heard.lock().unwrap().iter().filter(|h| h.0 == m.iface && (h.1.is_empty() || h.1 == m.member)).map(|h| h.2.clone()).collect();
            who.iter().for_each(|f| f(m));
            return;
        }
        let who: Vec<Offered> = self.offered.lock().unwrap().iter().filter(|h| h.0 == m.path).map(|h| h.1.clone()).collect();
        let said = if m.iface == "org.freedesktop.DBus.Peer" { Some(Vec::new()) } else { who.iter().find_map(|f| f(m)) };
        if m.quiet {
            return;
        }
        let to = [(5, V::U(m.serial)), (6, V::S(m.sender.clone()))];
        let serial = self.next();
        self.send(&match said {
            Some(with) => compose(RETURN, serial, &to, &with),
            None => compose(WRONG, serial, &[to[0].clone(), to[1].clone(), (4, "org.freedesktop.DBus.Error.UnknownMethod".into())], &["There is no such thing.".into()]),
        });
    }

    fn next(&self) -> u32 {
        self.serial.fetch_add(1, Ordering::SeqCst) + 1
    }
    fn send(&self, what: &[u8]) -> bool {
        self.line.lock().unwrap().write_all(what).is_ok()
    }

    /// Asks, and does not wait.
    pub fn call(&self, to: &str, path: &str, iface: &str, method: &str, with: &[V]) -> Later {
        if self.gone.load(Ordering::SeqCst) {
            return Later(None);
        }
        let (serial, (tell, hear)) = (self.next(), channel());
        self.waiting.lock().unwrap().insert(serial, tell);
        let m = compose(CALL, serial, &[(1, o(path)), (2, iface.into()), (3, method.into()), (6, to.into())], with);
        Later(self.send(&m).then_some(hear))
    }

    /// Asks, and waits so many milliseconds at most. None when it did not work.
    pub fn ask(&self, to: &str, path: &str, iface: &str, method: &str, with: &[V], ms: u64) -> Option<Vec<V>> {
        let done = self.call(to, path, iface, method, with).message(within(ms));
        if let (Err(e), true) = (&done, tracing()) {
            eprintln!("bus: {to} {method}: {e}");
        }
        done.ok().map(|m| m.with)
    }

    /// Asks for an open file.
    pub fn file(&self, to: &str, path: &str, iface: &str, method: &str, with: &[V]) -> Option<OwnedFd> {
        self.call(to, path, iface, method, with).message(within(4000)).ok()?.files.into_iter().next()
    }

    pub fn property(&self, to: &str, path: &str, iface: &str, name: &str, ms: u64) -> Option<V> {
        self.ask(to, path, PROPERTIES, "Get", &[iface.into(), name.into()], ms)?.first().map(|v| v.bare().clone())
    }

    /// Hears signals from now on, all of them when no name is given.
    pub fn hear(&self, iface: &str, member: &str, on: impl Fn(&Message) + Send + Sync + 'static) {
        self.heard.lock().unwrap().push((iface.into(), member.into(), Arc::new(on)));
        let which = if member.is_empty() { String::new() } else { format!(",member='{member}'") };
        self.ask(DBUS, AT, DBUS, "AddMatch", &[format!("type='signal',interface='{iface}'{which}").into()], SOON);
    }

    /// Has something at that place that others may use.
    pub fn offer(&self, path: &str, on: impl Fn(&Message) -> Option<Vec<V>> + Send + Sync + 'static) {
        self.offered.lock().unwrap().push((path.into(), Arc::new(on)));
    }

    pub fn emit(&self, path: &str, iface: &str, member: &str, with: &[V]) {
        let m = compose(SIGNAL, self.next(), &[(1, o(path)), (2, iface.into()), (3, member.into())], with);
        self.send(&m);
    }

    /// Takes a name that others know it by. False when somebody has it already.
    pub fn own(&self, name: &str) -> bool {
        // 4: nobody waits in line for it.
        self.ask(DBUS, AT, DBUS, "RequestName", &[name.into(), V::U(4)], SOON).is_some_and(|v| v[0].number() == 1.0)
    }

    /// Who has a name right now. Empty when nobody does.
    pub fn owner(&self, name: &str) -> String {
        self.ask(DBUS, AT, DBUS, "GetNameOwner", &[name.into()], SOON).and_then(|v| v.first().map(|v| v.text().to_owned())).unwrap_or_default()
    }

    pub fn close(&self) {
        let _ = self.line.lock().unwrap().shutdown(std::net::Shutdown::Both);
    }
}

pub fn tracing() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("GLYPHS_TRACE").is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_there_and_back() {
        let with = vec![
            "Größe".into(),
            V::Y(7),
            V::A("(yv)".into(), vec![V::R(vec![V::Y(1), boxed("a")]), V::R(vec![V::Y(2), boxed(V::A("{sv}".into(), vec![]))])]),
            options(&[("handle_token", "x".into()), ("types", V::U(3)), ("at", V::R(vec![V::I(-4), V::D(0.5)]))]),
            V::A("x".into(), vec![]),
            V::T(9),
            V::A("ay".into(), vec![V::A("y".into(), vec![V::Y(1), V::Y(2)]), V::A("y".into(), vec![])]),
        ];
        let b = compose(CALL, 5, &[(1, o("/a/b")), (2, "a.b".into()), (3, "Do".into())], &with);
        let mut two = b.clone();
        two.extend(&b[..10]);
        let (n, m) = parse(&two).unwrap();
        assert_eq!((n, m.kind, m.serial, m.path.as_str(), m.iface.as_str(), m.member.as_str()), (b.len(), CALL, 5, "/a/b", "a.b", "Do"));
        assert_eq!(m.with, with);
        assert_eq!((m.with[3].get("types").map(V::number), m.with[3].get("at").map(|a| a.at(0).number()), m.with[3].get("no")), (Some(3.0), Some(-4.0), None));
        assert!((0..b.len()).all(|n| parse(&b[..n]).is_none()));
    }

    #[test]
    fn what_is_broken_does_no_harm() {
        let b = compose(SIGNAL, 5, &[(1, o("/a"))], &["abc".into(), V::A("s".into(), vec!["d".into()])]);
        for i in 0..b.len() {
            for v in [0, 1, 0x7f, 0xff] {
                let mut c = b.clone();
                c[i] = v;
                let _ = parse(&c);
            }
        }
        assert_eq!((first("a{s(iv)}u"), first("("), first("a")), (Some(("a{s(iv)}", "u")), None, None));
    }
}
