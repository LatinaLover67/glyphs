//! Fetching a file from the internet. Windows does it, with whatever proxy the user has set there.
use std::io::{self, Read};

pub struct Page {
    pub status: u16,
    pub body: Box<dyn Read + Send>,
}

pub trait Web: Send + Sync {
    /// The file, or the rest of it behind the first `from` bytes.
    fn get(&self, url: &str, from: u64) -> io::Result<Page>;
    /// Whether there is any connection at all.
    fn online(&self) -> bool {
        true
    }
}

#[cfg(windows)]
#[allow(unused_imports)]
pub use windows_::Windows;

#[cfg(windows)]
mod windows_ {
    use super::{Page, Read, Web, io};
    use std::ffi::c_void;
    use windows::{
        Win32::Networking::WinHttp::*,
        core::{HSTRING, PCWSTR, w},
    };

    /// Closed when it is not needed anymore.
    struct Handle(*mut c_void);
    // SAFETY: WinHTTP allows its handles to be used from any thread, and only one uses each of them at a time.
    unsafe impl Send for Handle {}
    impl Handle {
        fn of(h: *mut c_void) -> io::Result<Handle> {
            if h.is_null() { Err(io::Error::last_os_error()) } else { Ok(Handle(h)) }
        }
    }
    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: it came from WinHTTP and is closed once.
            let _ = unsafe { WinHttpCloseHandle(self.0) };
        }
    }

    pub struct Windows;

    /// Silence for this long means that the line is dead.
    const STALL_MS: i32 = 45_000;

    impl Web for Windows {
        fn get(&self, url: &str, from: u64) -> io::Result<Page> {
            let bad = || io::Error::new(io::ErrorKind::InvalidInput, "not an address");
            let (host, path) = url.strip_prefix("https://").ok_or_else(bad)?.split_once('/').ok_or_else(bad)?;
            // SAFETY: every handle lives as long as those made from it, and all text ends with a zero.
            unsafe {
                let session = Handle::of(WinHttpOpen(w!("Glyphs"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
                WinHttpSetTimeouts(session.0, 15_000, 15_000, 20_000, STALL_MS)?;
                let connection = Handle::of(WinHttpConnect(session.0, &HSTRING::from(host), INTERNET_DEFAULT_HTTPS_PORT, 0))?;
                let request = Handle::of(WinHttpOpenRequest(
                    connection.0, w!("GET"), &HSTRING::from(format!("/{path}")), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE | WINHTTP_FLAG_REFRESH,
                ))?;
                let head: Vec<u16> = if from > 0 { format!("Range: bytes={from}-").encode_utf16().collect() } else { Vec::new() };
                WinHttpSendRequest(request.0, (!head.is_empty()).then_some(&head[..]), None, 0, 0, 0)?;
                WinHttpReceiveResponse(request.0, std::ptr::null_mut())?;
                let (mut status, mut size) = (0u32, 4u32);
                WinHttpQueryHeaders(
                    request.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(std::ptr::from_mut(&mut status).cast()), &mut size, std::ptr::null_mut(),
                )?;
                // The first one is dropped first.
                Ok(Page { status: status as u16, body: Box::new(Body { request, _connection: connection, _session: session }) })
            }
        }

        fn online(&self) -> bool {
            use windows::Win32::NetworkManagement::IpHelper::GetBestInterface;
            // The way to some address on the internet. Nothing is sent there.
            let mut n = 0;
            // SAFETY: it only writes the number.
            unsafe { GetBestInterface(u32::from_le_bytes([1, 1, 1, 1]), &mut n) == 0 }
        }
    }

    struct Body {
        request: Handle,
        _connection: Handle,
        _session: Handle,
    }

    impl Read for Body {
        fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
            let mut n = 0u32;
            // SAFETY: at most as much is written as there is room for.
            unsafe { WinHttpReadData(self.request.0, into.as_mut_ptr().cast(), into.len().min(1 << 20) as u32, &mut n)? };
            Ok(n as usize)
        }
    }
}
