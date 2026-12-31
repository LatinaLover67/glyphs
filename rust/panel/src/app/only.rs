//! That there is only one Glyphs, where the system has files that can be locked and lines that have a name.
use super::news::{News, name_of};
use std::{
    fs::File,
    io::{Read, Write},
    os::{fd::AsRawFd, unix::fs::{DirBuilderExt, MetadataExt}},
    os::unix::net::{UnixListener, UnixStream},
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};

/// Kept until the end: the lock, and the line on which others say what they were started with.
static HELD: Mutex<Option<(File, Option<UnixListener>)>> = Mutex::new(None);

/// A folder that only this user can look into, and that is empty after a restart.
pub fn runtime() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|d| d.is_dir()) {
        return Some(d);
    }
    // SAFETY: it only gives a number.
    let me = unsafe { libc::getuid() };
    let d = std::env::temp_dir().join(format!("glyphs-{me}"));
    let _ = std::fs::DirBuilder::new().mode(0o700).create(&d);
    // Somebody else may have made one of this name.
    std::fs::symlink_metadata(&d).is_ok_and(|m| m.is_dir() && m.uid() == me && m.mode() & 0o077 == 0).then_some(d)
}

/// Whether this is the only one. Another one is told what this one was started with.
pub fn alone(dir: &Path, args: &[String]) -> bool {
    let Some(place) = runtime() else { return true };
    let name = name_of(dir).replace(' ', "-");
    let (lock, line) = (place.join(format!("{name}.lock")), place.join(format!("{name}.sock")));
    let Ok(file) = File::options().create(true).truncate(false).write(true).open(lock) else { return true };
    // SAFETY: a file that is open.
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
        let _ = std::fs::remove_file(&line);
        *HELD.lock().unwrap() = Some((file, UnixListener::bind(line).ok()));
        return true;
    }
    // It may still be starting.
    for _ in 0..50 {
        if let Ok(mut to) = UnixStream::connect(&line) {
            let _ = to.set_write_timeout(Some(Duration::from_secs(5)));
            let _ = to.write_all(serde_json::json!(args).to_string().as_bytes());
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

/// Tells what others were started with, from now on.
pub fn listen(on: impl Fn(News) + Send + 'static) {
    let Some(line) = HELD.lock().unwrap().as_mut().and_then(|h| h.1.take()) else { return };
    std::thread::spawn(move || {
        for who in line.incoming().flatten() {
            let mut said = String::new();
            let _ = who.set_read_timeout(Some(Duration::from_secs(5)));
            if who.take(1 << 16).read_to_string(&mut said).is_ok()
                && let Ok(args) = serde_json::from_str(&said)
            {
                on(News::Again(args));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_one_tells_the_first_and_leaves() {
        let d = std::env::temp_dir().join(format!("glyphs-only-{}", std::process::id()));
        assert!(alone(&d, &[]));
        let (tx, rx) = std::sync::mpsc::channel();
        listen(move |n| tx.send(n).unwrap());
        // Another lock on the same file counts like one of another program.
        assert!(!alone(&d, &["--quit".into(), "ä".into()]));
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), News::Again(vec!["--quit".into(), "ä".into()]));
    }
}
