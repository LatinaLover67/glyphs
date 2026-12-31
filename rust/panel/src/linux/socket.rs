//! Lines to other programs on the same computer that also hand over open files.
use std::{
    fs::File,
    io::{Error, ErrorKind, Result},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd, RawFd},
        unix::net::UnixStream,
    },
};

/// Room for the files that come with one message.
#[repr(align(8))]
struct Room([u8; 256]);

/// Waits so long until something can be read, or written.
pub fn wait(line: RawFd, ms: u64, writing: bool) -> bool {
    let mut p = libc::pollfd { fd: line, events: if writing { libc::POLLOUT } else { libc::POLLIN }, revents: 0 };
    // SAFETY: one entry, which lives here.
    unsafe { libc::poll(&mut p, 1, ms.min(i32::MAX as u64) as i32) > 0 }
}

/// Bytes, and the open files that came with them. Nothing at all means that the other side has hung up.
pub fn receive(line: &UnixStream, to: &mut [u8], files: &mut Vec<OwnedFd>) -> Result<usize> {
    let mut room = Room([0; 256]);
    // SAFETY: all of it points to what lives here, and says how large that is. Every file in it belongs to us from now on.
    unsafe {
        let mut part = libc::iovec { iov_base: to.as_mut_ptr().cast(), iov_len: to.len() };
        let mut m: libc::msghdr = std::mem::zeroed();
        (m.msg_iov, m.msg_iovlen, m.msg_control, m.msg_controllen) = (&mut part, 1, room.0.as_mut_ptr().cast(), room.0.len() as _);
        let n = loop {
            let n = libc::recvmsg(line.as_raw_fd(), &mut m, libc::MSG_CMSG_CLOEXEC);
            if n >= 0 {
                break n;
            }
            let e = Error::last_os_error();
            if e.kind() != ErrorKind::Interrupted {
                return Err(e);
            }
        };
        let mut c = libc::CMSG_FIRSTHDR(&m);
        while !c.is_null() {
            if (*c).cmsg_level == libc::SOL_SOCKET && (*c).cmsg_type == libc::SCM_RIGHTS {
                let count = ((*c).cmsg_len as usize - libc::CMSG_LEN(0) as usize) / 4;
                let from = libc::CMSG_DATA(c).cast::<i32>();
                files.extend((0..count).map(|i| OwnedFd::from_raw_fd(from.add(i).read_unaligned())));
            }
            c = libc::CMSG_NXTHDR(&m, c);
        }
        Ok(n as usize)
    }
}

/// Everything, with the open files at the first byte.
pub fn send(line: &UnixStream, mut what: &[u8], mut files: &[RawFd]) -> Result<()> {
    while !what.is_empty() {
        let mut room = Room([0; 256]);
        // SAFETY: as above. At most a few files are ever sent, and there is room for more than fifty.
        let n = unsafe {
            let mut part = libc::iovec { iov_base: what.as_ptr().cast_mut().cast(), iov_len: what.len() };
            let mut m: libc::msghdr = std::mem::zeroed();
            (m.msg_iov, m.msg_iovlen) = (&mut part, 1);
            if !files.is_empty() {
                let bytes = size_of_val(files) as u32;
                (m.msg_control, m.msg_controllen) = (room.0.as_mut_ptr().cast(), libc::CMSG_SPACE(bytes) as _);
                let c = libc::CMSG_FIRSTHDR(&m);
                ((*c).cmsg_level, (*c).cmsg_type, (*c).cmsg_len) = (libc::SOL_SOCKET, libc::SCM_RIGHTS, libc::CMSG_LEN(bytes) as _);
                libc::CMSG_DATA(c).copy_from_nonoverlapping(files.as_ptr().cast(), bytes as usize);
            }
            libc::sendmsg(line.as_raw_fd(), &m, libc::MSG_NOSIGNAL)
        };
        if n >= 0 {
            (what, files) = (&what[n as usize..], &[]);
            continue;
        }
        let e = Error::last_os_error();
        match e.kind() {
            ErrorKind::Interrupted => {}
            // Full. The other side needs a moment.
            ErrorKind::WouldBlock if wait(line.as_raw_fd(), 2000, true) => {}
            _ => return Err(e),
        }
    }
    Ok(())
}

/// Memory that another program may be given to look into.
pub fn memory(bytes: usize) -> Result<File> {
    // SAFETY: the name ends with a zero, and the file that comes back belongs to nobody else.
    let file = unsafe {
        let fd = libc::memfd_create(c"glyphs".as_ptr(), libc::MFD_CLOEXEC);
        if fd < 0 {
            return Err(Error::last_os_error());
        }
        File::from_raw_fd(fd)
    };
    file.set_len(bytes as u64)?;
    Ok(file)
}

/// Whether the program at the other end belongs to the same user.
pub fn is_ours(line: &UnixStream) -> bool {
    // SAFETY: it writes one of these, and is told how large it is.
    unsafe {
        let mut who: libc::ucred = std::mem::zeroed();
        let mut n = size_of::<libc::ucred>() as libc::socklen_t;
        libc::getsockopt(line.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, (&raw mut who).cast(), &mut n) == 0 && who.uid == libc::getuid()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Seek, Write};

    #[test]
    fn files_go_along() {
        let (a, b) = UnixStream::pair().unwrap();
        let mut f = memory(0).unwrap();
        f.write_all(b"inside").unwrap();
        send(&a, b"hello", &[f.as_raw_fd()]).unwrap();
        let (mut to, mut files) = ([0; 16], Vec::new());
        assert_eq!((receive(&b, &mut to, &mut files).unwrap(), files.len(), is_ours(&b)), (5, 1, true));
        let mut g = File::from(files.remove(0));
        let mut s = String::new();
        g.rewind().unwrap();
        g.read_to_string(&mut s).unwrap();
        assert_eq!((s.as_str(), &to[..5]), ("inside", &b"hello"[..]));
        b.set_nonblocking(true).unwrap();
        assert_eq!(receive(&b, &mut to, &mut files).unwrap_err().kind(), ErrorKind::WouldBlock);
        drop(a);
        assert_eq!(receive(&b, &mut to, &mut files).unwrap(), 0);
    }
}
