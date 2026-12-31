//! The line to the Glyphs that was just installed. Connecting Claude and getting the voice is done by the app itself, see
//! app/setup.rs. This only passes on how it goes and what the user chooses. Only programs of this user can open the line,
//! and its name is new each time.
use std::{
    fs::File,
    io::{Read, Write},
    os::windows::io::{AsRawHandle, FromRawHandle},
    process::Command,
    sync::mpsc::{Receiver, Sender, TryRecvError, channel},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_PIPE_CONNECTED, GetLastError, HANDLE, HLOCAL, LocalFree},
        Security::{
            Authorization::{ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW},
            Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom},
            GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
        },
        Storage::FileSystem::PIPE_ACCESS_DUPLEX,
        System::{
            Pipes::{ConnectNamedPipe, CreateNamedPipeW, PIPE_NOWAIT, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT, PeekNamedPipe, SetNamedPipeHandleState},
            Threading::{GetCurrentProcess, OpenProcessToken},
        },
    },
    core::{HSTRING, PWSTR},
};

pub enum News {
    Heard(String),
    Lost,
}

/// Ends when it is dropped. What is said before Glyphs is there reaches it as soon as it is.
pub struct Line(Sender<String>);

impl Line {
    pub fn say(&self, what: &str) {
        let _ = self.0.send(what.to_owned() + "\n");
    }

    /// Starts Glyphs, which then calls back.
    pub fn open(mut start: Command, on: impl Fn(News) + Send + 'static) -> Line {
        let (to, say) = channel();
        std::thread::spawn(move || {
            if let Err(e) = talk(&mut start, &say, &on) {
                eprintln!("line: {e}");
            }
            on(News::Lost);
        });
        Line(to)
    }
}

/// Another one each time.
pub fn name() -> String {
    let mut b = [0u8; 16];
    // SAFETY: it fills these bytes.
    let _ = unsafe { BCryptGenRandom(None, &mut b, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    b.iter().fold("Glyphs.Setup.".into(), |s, b| format!("{s}{b:02x}"))
}

/// The number that Windows knows this user by.
fn user() -> windows::core::Result<String> {
    // SAFETY: the room is as large as stated and aligned, and what Windows gives is freed.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        let (mut b, mut n) = ([0u64; 32], 0);
        let got = GetTokenInformation(token, TokenUser, Some(b.as_mut_ptr().cast()), size_of_val(&b) as u32, &mut n);
        let _ = CloseHandle(token);
        got?;
        let mut s = PWSTR::null();
        ConvertSidToStringSidW((*b.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut s)?;
        let text = s.to_string().unwrap_or_default();
        LocalFree(Some(HLOCAL(s.0.cast())));
        Ok(text)
    }
}

fn pipe(name: &str) -> windows::core::Result<File> {
    let mine = HSTRING::from(format!("D:P(A;;GA;;;{})", user()?));
    // SAFETY: the descriptor lives until the pipe is made, and the file is the only one that has the handle.
    unsafe {
        let mut who = PSECURITY_DESCRIPTOR::default();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(&mine, 1, &mut who, None)?;
        let only = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: who.0, bInheritHandle: false.into() };
        // It does not wait for anybody, so that one thread can look after both directions.
        let how = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS;
        let h = CreateNamedPipeW(&HSTRING::from(format!(r"\\.\pipe\{name}")), PIPE_ACCESS_DUPLEX, how, 1, 4096, 4096, 0, Some(&only));
        let failed = GetLastError();
        LocalFree(Some(HLOCAL(who.0)));
        if h.is_invalid() { Err(failed.to_hresult().into()) } else { Ok(File::from_raw_handle(h.0)) }
    }
}

fn talk(start: &mut Command, say: &Receiver<String>, on: &impl Fn(News)) -> std::io::Result<()> {
    let name = name();
    let mut f = pipe(&name)?;
    start.arg(format!("{}{name}", crate::app::setup::SETUP)).spawn()?;
    let (h, since) = (HANDLE(f.as_raw_handle()), Instant::now());
    // SAFETY: the file outlives all of these calls, which only write that number.
    unsafe {
        while ConnectNamedPipe(h, None).is_ok() || GetLastError() != ERROR_PIPE_CONNECTED {
            if since.elapsed() > Duration::from_secs(45) {
                return Err(std::io::ErrorKind::TimedOut.into());
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        SetNamedPipeHandleState(h, Some(&(PIPE_READMODE_BYTE | PIPE_WAIT)), None, None)?;
    }
    let (mut b, mut line) = ([0u8; 4096], Vec::new());
    loop {
        match say.try_recv() {
            Ok(s) => f.write_all(s.as_bytes())?,
            // The window has closed. What was said last has to be read first.
            Err(TryRecvError::Disconnected) => return f.sync_all(),
            Err(TryRecvError::Empty) => {
                let mut there = 0;
                // SAFETY: as above.
                unsafe { PeekNamedPipe(h, None, 0, None, Some(&mut there), None) }?;
                if there == 0 {
                    std::thread::sleep(Duration::from_millis(20));
                    continue;
                }
                let n = f.read(&mut b)?;
                line.extend_from_slice(&b[..n]);
                while let Some(end) = line.iter().position(|&c| c == b'\n') {
                    let one: Vec<u8> = line.drain(..=end).collect();
                    on(News::Heard(String::from_utf8_lossy(&one).trim_end().into()));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_line_of_this_user() {
        let user = user().unwrap();
        assert!(user.starts_with("S-1-"), "{user}");
        let name = name();
        assert_eq!(crate::app::setup::line_in(&[format!("--setup={name}")]), Some(format!(r"\\.\pipe\{name}")));
        let mut here = pipe(&name).unwrap();
        // There is only one end to it.
        assert!(pipe(&name).is_err());
        let mut there = std::fs::OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\{name}")).unwrap();
        there.write_all(b"hi").unwrap();
        let mut b = [0; 2];
        here.read_exact(&mut b).unwrap();
        assert_eq!(&b, b"hi");
    }
}
