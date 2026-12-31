//! Getting a big file. It goes on where an earlier attempt stopped, and gets its real name only after its fingerprint
//! matched. So one that is there under that name is whole, and is the right one.
use super::{cut::Cut, web::Web};
use sha2::{Digest, Sha256, Sha512};
use std::{
    fmt::Write as _,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::Command,
};

const TRIES: u32 = 6;

/// A file from somewhere else. It is only ever used when it is exactly this one.
#[derive(Clone, Debug, PartialEq)]
pub struct Remote {
    pub name: String,
    pub url: String,
    pub size: u64,
    /// SHA-256 in hex, or SHA-512 in base64 the way npm gives it.
    pub sum: String,
}

/// Words for the user, or none when the user broke it off.
pub type Fault = Option<String>;

pub fn part_of(to: &Path) -> PathBuf {
    let mut p = to.as_os_str().to_owned();
    p.push(".part");
    p.into()
}

/// How much of a file is already here.
pub fn present(f: &Remote, to: &Path) -> u64 {
    if to.exists() { f.size } else { fs::metadata(part_of(to)).map_or(0, |m| m.len().min(f.size)) }
}

enum Sum {
    Short(Sha256),
    Long(Sha512),
}

impl Sum {
    fn new(f: &Remote) -> Sum {
        // In hex there are 64 of them, and in base64 88.
        if f.sum.len() == 64 { Sum::Short(Sha256::new()) } else { Sum::Long(Sha512::new()) }
    }
    fn add(&mut self, b: &[u8]) {
        match self {
            Sum::Short(s) => s.update(b),
            Sum::Long(s) => s.update(b),
        }
    }
    fn is(self, wanted: &str) -> bool {
        match self {
            Sum::Short(s) => s.finalize().iter().fold(String::new(), |mut out, b| {
                let _ = write!(out, "{b:02x}");
                out
            }) == wanted,
            Sum::Long(s) => crate::wire::base64(&s.finalize()) == wanted,
        }
    }
}

enum Off {
    /// Trying again would not help.
    For(String),
    /// The line may be better the next time.
    Line,
    Cut,
}

impl From<io::Error> for Off {
    fn from(e: io::Error) -> Off {
        if e.kind() == io::ErrorKind::StorageFull { Off::For("The disk is full.".into()) } else { Off::Line }
    }
}

/// `on` hears how much there is.
pub fn download(f: &Remote, to: &Path, web: &dyn Web, cut: &Cut, on: &mut dyn FnMut(u64)) -> Result<(), Fault> {
    if to.exists() {
        on(f.size);
        return Ok(());
    }
    let part = part_of(to);
    let mut failures = 0;
    loop {
        let before = present(f, to);
        match attempt(f, &part, web, cut, on) {
            Ok(()) => break,
            Err(Off::For(why)) => return Err(Some(why)),
            Err(Off::Cut) => return Err(None),
            Err(Off::Line) => {}
        }
        // A shaky line is no reason to give up as long as it still brings something.
        failures = if present(f, to) > before { 1 } else { failures + 1 };
        if failures >= TRIES {
            return Err(Some("The download keeps breaking off. Check your connection, then continue.".into()));
        }
        cut.sleep((1000 << failures).min(15_000)).map_err(|_| Fault::None)?;
    }
    fs::rename(&part, to).map_err(|e| Some(e.to_string()))
}

fn attempt(f: &Remote, part: &Path, web: &dyn Web, cut: &Cut, on: &mut dyn FnMut(u64)) -> Result<(), Off> {
    let mut sum = Sum::new(f);
    let mut have = fs::metadata(part).map_or(0, |m| m.len());
    if have > f.size {
        fs::remove_file(part)?;
        have = 0;
    }
    let mut some = vec![0; 1 << 18];
    if have > 0 {
        let mut old = fs::File::open(part)?;
        loop {
            cut.check().map_err(|_| Off::Cut)?;
            match old.read(&mut some)? {
                0 => break,
                n => sum.add(&some[..n]),
            }
        }
    }
    on(have);
    if have < f.size {
        let mut page = web.get(&f.url, have)?;
        match page.status {
            401 | 403 | 404 => return Err(Off::For(format!("{} is no longer offered for download.", f.name))),
            200 | 206 => {}
            _ => return Err(Off::Line),
        }
        if have > 0 && page.status != 206 {
            // The server sent it from the start again.
            (sum, have) = (Sum::new(f), 0);
        }
        let mut out = fs::OpenOptions::new().create(true).write(true).append(have > 0).truncate(have == 0).open(part)?;
        loop {
            cut.check().map_err(|_| Off::Cut)?;
            let n = page.body.read(&mut some)?;
            if n == 0 {
                break;
            }
            have += n as u64;
            if have > f.size {
                break;
            }
            sum.add(&some[..n]);
            out.write_all(&some[..n])?;
            on(have);
        }
        if have < f.size {
            return Err(Off::Line);
        }
    }
    if have != f.size || !sum.is(&f.sum) {
        let _ = fs::remove_file(part);
        return Err(Off::For(format!("{} is not the file it should be, so it was thrown away. Try again.", f.name)));
    }
    Ok(())
}

/// Every system brings a `tar`, and the one of Windows opens .zip as well. By its full path, so that no other program of
/// that name is started.
pub fn unpack(archive: &Path, into: &Path) -> io::Result<()> {
    let tar = if cfg!(windows) { PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into())).join("System32\\tar.exe") } else { "/usr/bin/tar".into() };
    let mut c = Command::new(tar);
    super::session::quiet(&mut c);
    let s = c.arg("-xf").arg(archive).arg("-C").arg(into).output()?;
    if s.status.success() { Ok(()) } else { Err(io::Error::other(String::from_utf8_lossy(&s.stderr).trim().to_string())) }
}

/// The program of this name, somewhere in this folder.
pub fn find(folder: &Path, name: &str) -> Option<PathBuf> {
    let mut all: Vec<PathBuf> = fs::read_dir(folder).ok()?.flatten().map(|e| e.path()).collect();
    all.sort();
    all.iter().find(|p| p.is_file() && p.file_name().is_some_and(|n| n == name)).cloned().or_else(|| all.iter().filter(|p| p.is_dir()).find_map(|p| find(p, name)))
}

/// Free room on the disk of this folder. Unknown is taken for enough.
pub fn room(folder: &Path) -> u64 {
    #[cfg(windows)]
    {
        use windows::{Win32::Storage::FileSystem::GetDiskFreeSpaceExW, core::HSTRING};
        let mut free = 0;
        // SAFETY: it only writes the number.
        if unsafe { GetDiskFreeSpaceExW(&HSTRING::from(folder.as_os_str()), Some(&mut free), None, None) }.is_ok() {
            return free;
        }
    }
    let _ = folder;
    u64::MAX
}

/// Takes a folder away, also when a program in it takes a moment to end.
pub fn clear(folder: &Path) {
    for _ in 0..10 {
        if fs::remove_dir_all(folder).is_ok() || !folder.exists() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::app::web::Page;
    use std::sync::Mutex;

    /// Gives a few bytes each time, then the line breaks.
    pub struct Shaky(pub Vec<u8>, pub usize, pub Mutex<Vec<u64>>);
    impl Web for Shaky {
        fn get(&self, _: &str, from: u64) -> io::Result<Page> {
            self.2.lock().unwrap().push(from);
            let from = from as usize;
            let some = self.0[from..(from + self.1).min(self.0.len())].to_vec();
            Ok(Page { status: if from > 0 { 206 } else { 200 }, body: Box::new(io::Cursor::new(some)) })
        }
    }

    pub fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("glyphs-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn it_goes_on_where_it_stopped_and_checks_what_came() {
        let d = folder("download");
        let to = d.join("a.bin");
        let web = Shaky(b"hello world".to_vec(), 6, Mutex::default());
        let mut f = Remote { name: "It".into(), url: "https://x/y".into(), size: 11, sum: "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9".into() };
        let mut seen = Vec::new();
        download(&f, &to, &web, &Cut::default(), &mut |n| seen.push(n)).unwrap();
        assert_eq!((fs::read(&to).unwrap(), web.2.lock().unwrap().clone(), seen), (b"hello world".to_vec(), vec![0, 6], vec![0, 6, 6, 11]));
        f.sum = f.sum.replace('b', "c");
        let other = d.join("b.bin");
        let web = Shaky(b"hello world".to_vec(), 20, Mutex::default());
        assert!(download(&f, &other, &web, &Cut::default(), &mut |_| {}).unwrap_err().unwrap().contains("not the file"));
        assert!(!other.exists() && !part_of(&other).exists());
        let cut = Cut::default();
        cut.cut();
        assert_eq!(download(&f, &other, &web, &cut, &mut |_| {}), Err(None));
        fs::remove_dir_all(d).unwrap();
    }
}
