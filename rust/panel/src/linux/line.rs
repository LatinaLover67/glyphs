//! Sound on Linux: the microphones, the loudspeaker and the voice that the system has.
//!
//! PulseAudio has them, and PipeWire speaks the same words. Where there is neither, ALSA does it.
use crate::{
    ear::Clean,
    mic::{Input, Sound, Want},
    say::RATE,
};
use pulseaudio::protocol::{
    self as pa, AuthParams, AuthReply, ChannelMap, Command as Cmd, CommandReply, CreatePlaybackStreamReply, CreateRecordStreamReply, DESCRIPTOR_SIZE, MAX_VERSION, PlaybackStreamParams, Prop, Props,
    RecordStreamParams, SampleFormat, SampleSpec, ServerInfo, SetClientNameReply, SourceInfo, SubscriptionMask,
    stream::{BufferAttr, StreamFlags},
};
use std::{
    collections::VecDeque,
    ffi::{CString, c_char, c_int, c_long, c_uint, c_void},
    io::{Cursor, ErrorKind, Read, Write},
    os::unix::net::UnixStream,
    process::{Child, Command, Stdio},
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// Nothing has to be set up here.
pub fn com() {}

const GONE: &str = "AbortError: The microphone is gone.";
const NONE: &str = "NotFoundError: There is no microphone.";
const SILENT: Duration = Duration::from_secs(3);

/// Text for a message.
fn c(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}

// ---- PulseAudio, and PipeWire -------------------------------------------------------------------------------

pub struct Line {
    sock: UnixStream,
    version: u16,
    seq: u32,
    buf: Vec<u8>,
    /// What came while something else was waited for.
    later: VecDeque<Vec<u8>>,
}

#[allow(clippy::large_enum_variant)]
pub enum News {
    /// From a microphone.
    Data(Vec<u8>),
    Command(Cmd),
}

impl Line {
    fn open() -> Option<Line> {
        let sock = UnixStream::connect(pulseaudio::socket_path_from_env()?).ok()?;
        let cookie = pulseaudio::cookie_path_from_env().and_then(|p| std::fs::read(p).ok()).unwrap_or_default();
        let mut l = Line { sock, version: MAX_VERSION, seq: 0, buf: Vec::new(), later: VecDeque::new() };
        let _ = l.sock.set_write_timeout(Some(SILENT));
        let auth: AuthReply = l.ask(&Cmd::Auth(AuthParams { version: MAX_VERSION, supports_shm: false, supports_memfd: false, cookie })).ok()?;
        l.version = auth.version.min(MAX_VERSION);
        let mut about = Props::new();
        about.set(Prop::ApplicationName, c"Glyphs");
        let _: SetClientNameReply = l.ask(&Cmd::SetClientName(about)).ok()?;
        Some(l)
    }

    /// One whole message, or none when nothing comes for so long.
    fn next(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, String> {
        let end = Instant::now() + wait;
        loop {
            if let Some(head) = self.buf.first_chunk::<4>() {
                let n = DESCRIPTOR_SIZE + u32::from_be_bytes(*head) as usize;
                if n > pa::MAX_MEMBLOCKQ_LENGTH * 2 {
                    return Err(GONE.into());
                }
                if self.buf.len() >= n {
                    return Ok(Some(self.buf.drain(..n).collect()));
                }
            }
            let left = end.saturating_duration_since(Instant::now()).max(Duration::from_micros(500));
            let _ = self.sock.set_read_timeout(Some(left));
            let mut part = [0; 1 << 14];
            match self.sock.read(&mut part) {
                Ok(0) => return Err(GONE.into()),
                Ok(n) => self.buf.extend_from_slice(&part[..n]),
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => return Ok(None),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => return Err(GONE.into()),
            }
        }
    }

    fn channel(m: &[u8]) -> u32 {
        m.get(4..8).map_or(0, |b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn news(&mut self, wait: Duration) -> Result<Option<News>, String> {
        let m = match self.later.pop_front() {
            Some(m) => m,
            None => match self.next(wait)? {
                Some(m) => m,
                None => return Ok(None),
            },
        };
        if Self::channel(&m) != u32::MAX {
            return Ok(Some(News::Data(m[DESCRIPTOR_SIZE..].to_vec())));
        }
        // What it does not know is of no interest either.
        Ok(Cmd::read_tag_prefixed(&mut Cursor::new(&m[DESCRIPTOR_SIZE..]), self.version).ok().map(|c| News::Command(c.1)))
    }

    fn send(&mut self, what: &Cmd) -> Result<u32, String> {
        self.seq += 1;
        pa::write_command_message(&mut self.sock, self.seq, what, self.version).map_err(|e| e.to_string())?;
        Ok(self.seq)
    }

    /// The answer to it, as it came.
    fn answer(&mut self, what: &Cmd) -> Result<Vec<u8>, String> {
        let seq = self.send(what)?;
        let end = Instant::now() + SILENT;
        while Instant::now() < end {
            let Some(m) = self.next(end.saturating_duration_since(Instant::now()))? else { break };
            if Self::channel(&m) == u32::MAX {
                match Cmd::read_tag_prefixed(&mut Cursor::new(&m[DESCRIPTOR_SIZE..]), self.version) {
                    Ok((s, Cmd::Reply)) if s == seq => return Ok(m),
                    Ok((s, Cmd::Error(e))) if s == seq => {
                        let name = match e {
                            pa::PulseError::AccessDenied => "NotAllowedError",
                            pa::PulseError::NoEntity => "NotFoundError",
                            _ => "NotReadableError",
                        };
                        return Err(format!("{name}: {e:?}"));
                    }
                    _ => {}
                }
            }
            self.later.push_back(m);
        }
        Err("NotReadableError: Nobody answered.".into())
    }

    fn ask<T: CommandReply>(&mut self, what: &Cmd) -> Result<T, String> {
        let m = self.answer(what)?;
        pa::read_reply_message(&mut Cursor::new(m), self.version).map(|r| r.1).map_err(|e| e.to_string())
    }

    /// The microphones, the usual one first. What the computer plays is none.
    fn sources(&mut self) -> Result<Vec<Input>, String> {
        let usual = self.ask::<ServerInfo>(&Cmd::GetServerInfo)?.default_source_name.unwrap_or_default();
        let all: Vec<SourceInfo> = self.ask(&Cmd::GetSourceInfoList)?;
        let mut out: Vec<Input> = all
            .into_iter()
            .filter(|s| s.monitor_of_sink_index.is_none() && s.monitor_of_sink_name.is_none())
            .map(|s| {
                let (id, bus) = (s.name.to_string_lossy().into_owned(), s.props.get(Prop::DeviceBus).unwrap_or_default().to_vec());
                let name = s.description.as_ref().map_or(id.clone(), |d| d.to_string_lossy().into_owned());
                Input { bluetooth: bus.starts_with(b"bluetooth") || id.starts_with("bluez"), id, name }
            })
            .collect();
        out.sort_by_key(|i| i.id.as_bytes() != usual.to_bytes());
        Ok(out)
    }

    fn record(&mut self, id: &str) -> Result<(), String> {
        let how = RecordStreamParams {
            sample_spec: SampleSpec { format: SampleFormat::Float32Le, channels: 1, sample_rate: 48_000 },
            channel_map: ChannelMap::mono(),
            source_name: Some(c(id)),
            // Ten milliseconds at once.
            buffer_attr: BufferAttr { fragment_size: 1920, ..Default::default() },
            flags: StreamFlags { adjust_latency: true, start_muted: Some(false), ..Default::default() },
            props: named("Listening"),
            ..Default::default()
        };
        self.ask::<CreateRecordStreamReply>(&Cmd::CreateRecordStream(how)).map(|_| ())
    }
}

fn named(what: &str) -> Props {
    let mut p = Props::new();
    p.set(Prop::MediaName, c(what));
    p
}

fn floats(b: &[u8]) -> Vec<f32> {
    b.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect()
}

pub fn inputs() -> Vec<Input> {
    match Line::open() {
        Some(mut l) => l.sources().unwrap_or_default(),
        None => alsa().and_then(|a| Pcm::open(a, true, 48_000).ok()).map(|_| plain()).into_iter().collect(),
    }
}

pub fn usual() -> String {
    inputs().into_iter().next().map_or(String::new(), |i| i.id)
}

/// The only one that ALSA is asked for: whatever the user has chosen there.
fn plain() -> Input {
    Input { id: "default".into(), name: "Default".into(), bluetooth: false }
}

pub fn hear(want: &Want, noise: bool, stop: &AtomicBool, to: &mut dyn FnMut(Sound) -> bool) -> Result<(), String> {
    let Some(mut l) = Line::open() else { return hear_alsa(want, noise, stop, to) };
    let mut all = l.sources()?;
    match want {
        Want::Chosen(id) => {
            // It stays the usual one when the chosen one is not there.
            let at = all.iter().position(|i| i.id == *id).unwrap_or(0);
            all = all.into_iter().skip(at).take(1).collect();
        }
        Want::Spare(besides) => all.retain(|i| !besides.contains(&i.id) && i.helps()),
    }
    let mut why = NONE.to_owned();
    let input = all.into_iter().find(|i| l.record(&i.id).map_err(|e| why = e).is_ok()).ok_or(why)?;
    if !to(Sound::Opened { label: input.name, device: input.id.clone() }) {
        return Ok(());
    }
    let (mut clean, mut wanted, mut last) = (Clean::new(noise), true, Instant::now());
    while wanted && !stop.load(Ordering::Relaxed) {
        match l.news(Duration::from_millis(200))? {
            Some(News::Data(d)) => {
                last = Instant::now();
                clean.push(&floats(&d), |p| wanted &= to(Sound::Piece(p)));
            }
            Some(News::Command(Cmd::RecordStreamKilled(_))) => return Err(GONE.into()),
            Some(_) => {}
            // Not every one of them says so when it goes.
            None if last.elapsed() > SILENT => {
                if !l.sources()?.iter().any(|i| i.id == input.id) {
                    return Err(GONE.into());
                }
                last = Instant::now();
            }
            None => {}
        }
    }
    Ok(())
}

/// Calls it whenever some device came, went, or became the usual one, for as long as the program runs.
pub fn watch(on: impl Fn() + Send + Sync + 'static) {
    std::thread::spawn(move || {
        loop {
            if let Some(mut l) = Line::open()
                && l.answer(&Cmd::Subscribe(SubscriptionMask::SOURCE | SubscriptionMask::SERVER)).is_ok()
            {
                // A device tells a lot at once.
                let mut due: Option<Instant> = None;
                while let Ok(n) = l.news(if due.is_some() { Duration::from_millis(120) } else { Duration::from_secs(600) }) {
                    if matches!(n, Some(News::Command(Cmd::SubscribeEvent(_)))) {
                        due.get_or_insert_with(Instant::now);
                    }
                    if due.is_some_and(|d| n.is_none() || d.elapsed() > Duration::from_millis(400)) {
                        due = None;
                        on();
                    }
                }
                // It was started anew, and has other devices perhaps.
                on();
            }
            std::thread::sleep(Duration::from_secs(5));
        }
    });
}

// ---- What is heard of Glyphs ------------------------------------------------------------------------------------

/// So much of it is with the system already.
const AHEAD: usize = RATE as usize / 5;

/// The loudspeaker. It closes when it is dropped, and is silent at once.
pub enum Out {
    Pulse { line: Box<Line>, channel: u32, room: usize, until: Instant },
    Alsa(Pcm),
}

impl Out {
    pub fn open() -> Option<Self> {
        let Some(mut line) = Line::open() else { return Pcm::open(alsa()?, false, RATE).ok().map(Out::Alsa) };
        let how = PlaybackStreamParams {
            sample_spec: SampleSpec { format: SampleFormat::Float32Le, channels: 1, sample_rate: RATE },
            channel_map: ChannelMap::mono(),
            sink_name: Some(pa::DEFAULT_SINK.to_owned()),
            // It begins as soon as there is anything, because the end of a sentence may be very short.
            buffer_attr: BufferAttr { target_length: AHEAD as u32 * 4, pre_buffering: 4, minimum_request_length: 1920, ..Default::default() },
            flags: StreamFlags { adjust_latency: true, start_muted: Some(false), ..Default::default() },
            props: named("Speaking"),
            ..Default::default()
        };
        let s: CreatePlaybackStreamReply = line.ask(&Cmd::CreatePlaybackStream(how)).ok()?;
        Some(Out::Pulse { line: Box::new(line), channel: s.channel, room: s.requested_bytes as usize, until: Instant::now() })
    }

    /// True while something of it can still be heard, and none when it was unplugged.
    pub fn fill(&mut self, from: &mut VecDeque<f32>) -> Option<bool> {
        match self {
            Out::Alsa(p) => p.fill(from),
            Out::Pulse { line, channel, room, until } => {
                while let Some(n) = line.news(Duration::ZERO).ok()? {
                    match n {
                        News::Command(Cmd::Request(r)) => *room += r.length as usize,
                        News::Command(Cmd::PlaybackStreamKilled(_)) => return None,
                        _ => {}
                    }
                }
                let n = (*room / 4).min(from.len());
                if n > 0 {
                    let part: Vec<u8> = from.drain(..n).flat_map(f32::to_le_bytes).collect();
                    pa::write_memblock(&mut line.sock, *channel, &part, 0).ok()?;
                    *room -= n * 4;
                    // It begins a little after it was handed over.
                    let begins = (*until).max(Instant::now() + Duration::from_millis(60));
                    *until = begins + Duration::from_secs_f64(n as f64 / RATE as f64);
                }
                Some(!from.is_empty() || Instant::now() < *until)
            }
        }
    }
}

impl Drop for Out {
    fn drop(&mut self) {
        if let Out::Pulse { line, channel, .. } = self {
            let _ = line.send(&Cmd::DeletePlaybackStream(*channel));
            let _ = line.sock.flush();
        }
    }
}

// ---- ALSA ----------------------------------------------------------------------------------------------------------

type Handle = *mut c_void;

/// What is used of its library. It is only looked for where nothing else has the sound.
struct Alsa {
    _lib: libloading::Library,
    open: unsafe extern "C" fn(*mut Handle, *const c_char, c_int, c_int) -> c_int,
    params: unsafe extern "C" fn(Handle, c_int, c_int, c_uint, c_uint, c_int, c_uint) -> c_int,
    read: unsafe extern "C" fn(Handle, *mut c_void, u64) -> c_long,
    write: unsafe extern "C" fn(Handle, *const c_void, u64) -> c_long,
    room: unsafe extern "C" fn(Handle) -> c_long,
    delay: unsafe extern "C" fn(Handle, *mut c_long) -> c_int,
    recover: unsafe extern "C" fn(Handle, c_int, c_int) -> c_int,
    drop: unsafe extern "C" fn(Handle) -> c_int,
    close: unsafe extern "C" fn(Handle) -> c_int,
}

fn alsa() -> Option<&'static Alsa> {
    static ONE: OnceLock<Option<Alsa>> = OnceLock::new();
    ONE.get_or_init(|| {
        // SAFETY: these are the names and kinds that its header gives, and the library stays for as long as they do.
        unsafe {
            let lib = libloading::Library::new("libasound.so.2").ok()?;
            Some(Alsa {
                open: *lib.get(b"snd_pcm_open\0").ok()?,
                params: *lib.get(b"snd_pcm_set_params\0").ok()?,
                read: *lib.get(b"snd_pcm_readi\0").ok()?,
                write: *lib.get(b"snd_pcm_writei\0").ok()?,
                room: *lib.get(b"snd_pcm_avail_update\0").ok()?,
                delay: *lib.get(b"snd_pcm_delay\0").ok()?,
                recover: *lib.get(b"snd_pcm_recover\0").ok()?,
                drop: *lib.get(b"snd_pcm_drop\0").ok()?,
                close: *lib.get(b"snd_pcm_close\0").ok()?,
                _lib: lib,
            })
        }
    })
    .as_ref()
}

pub struct Pcm {
    a: &'static Alsa,
    h: Handle,
}

// SAFETY: only one thread at a time has it, and the library does not care which.
unsafe impl Send for Pcm {}

impl Pcm {
    fn open(a: &'static Alsa, listens: bool, rate: u32) -> Result<Pcm, String> {
        let wrong = |n: c_int| match -n {
            libc::EACCES | libc::EPERM => "NotAllowedError: Permission denied".to_string(),
            libc::ENOENT | libc::ENODEV | libc::ENXIO => NONE.into(),
            n => format!("NotReadableError: ALSA says {n}."),
        };
        let mut h: Handle = std::ptr::null_mut();
        // SAFETY: the name ends with a zero, and the handle is only used when it was given.
        unsafe {
            let n = (a.open)(&mut h, c"default".as_ptr(), listens as c_int, 0);
            if n < 0 {
                return Err(wrong(n));
            }
            let pcm = Pcm { a, h };
            // 14: floats, 3: one after the other. A fifth of a second ahead.
            let n = (a.params)(h, 14, 3, 1, rate, 1, 200_000);
            if n < 0 { Err(wrong(n)) } else { Ok(pcm) }
        }
    }

    fn fill(&mut self, from: &mut VecDeque<f32>) -> Option<bool> {
        // SAFETY: it is open, and never more is taken than there is.
        unsafe {
            let mut room = (self.a.room)(self.h);
            if room < 0 {
                if (self.a.recover)(self.h, room as c_int, 1) < 0 {
                    return None;
                }
                room = (self.a.room)(self.h);
            }
            let part: Vec<f32> = from.iter().take(room.max(0) as usize).copied().collect();
            if !part.is_empty() {
                let n = (self.a.write)(self.h, part.as_ptr().cast(), part.len() as u64);
                if n < 0 && (self.a.recover)(self.h, n as c_int, 1) < 0 {
                    return None;
                }
                from.drain(..n.max(0) as usize);
            }
            let mut left = 0;
            Some(!from.is_empty() || (self.a.delay)(self.h, &mut left) == 0 && left > 0)
        }
    }
}

impl Drop for Pcm {
    fn drop(&mut self) {
        // SAFETY: it is open until here, and nobody has it anymore.
        unsafe {
            (self.a.drop)(self.h);
            (self.a.close)(self.h);
        }
    }
}

fn hear_alsa(want: &Want, noise: bool, stop: &AtomicBool, to: &mut dyn FnMut(Sound) -> bool) -> Result<(), String> {
    if matches!(want, Want::Spare(_)) {
        return Err(NONE.into());
    }
    let a = alsa().ok_or(NONE)?;
    let pcm = Pcm::open(a, true, 48_000)?;
    let me = plain();
    if !to(Sound::Opened { label: me.name, device: me.id }) {
        return Ok(());
    }
    let (mut clean, mut wanted, mut part) = (Clean::new(noise), true, [0f32; 480]);
    while wanted && !stop.load(Ordering::Relaxed) {
        // SAFETY: there is room for as much as is asked for. It waits until it has all of it.
        let n = unsafe { (a.read)(pcm.h, part.as_mut_ptr().cast(), part.len() as u64) };
        if n < 0 {
            // SAFETY: it is open.
            if unsafe { (a.recover)(pcm.h, n as c_int, 1) } < 0 {
                return Err(GONE.into());
            }
            continue;
        }
        clean.push(&part[..n as usize], |p| wanted &= to(Sound::Piece(p)));
    }
    Ok(())
}

// ---- The voice of the system ----------------------------------------------------------------------------------------

/// Something the voice of the system says. It is silent as soon as this is dropped.
pub struct Voice(Child, bool);

impl Voice {
    pub fn speak(text: &str, rate: f64) -> Option<Self> {
        let run = |name: &str, args: &[&str]| Command::new(name).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok();
        let slower = (((rate.max(0.1) - 1.0) * 100.0).round() as i64).clamp(-100, 100).to_string();
        let words = ((175.0 * rate).round() as i64).clamp(80, 450).to_string();
        let daemon = run("spd-say", &["--wait", "--rate", &slower, "--", text]).map(|c| Voice(c, true));
        daemon.or_else(|| ["espeak-ng", "espeak"].iter().find_map(|n| run(n, &["-s", &words, "--", text])).map(|c| Voice(c, false)))
    }
    pub fn done(&mut self) -> bool {
        !matches!(self.0.try_wait(), Ok(None))
    }
}

impl Drop for Voice {
    fn drop(&mut self) {
        if self.done() {
            return;
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
        if self.1 {
            // The one that speaks is another program, and goes on until it is told.
            let _ = Command::new("spd-say").arg("--stop").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
        }
    }
}
