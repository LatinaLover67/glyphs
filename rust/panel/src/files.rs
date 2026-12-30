//! Files and pictures the user hands over: dropped, pasted or chosen.
//!
//! They are only copied here and handed on. What is in them is read by a page that is locked away from the rest of the
//! computer (src/renderer/read/), because a file can come from anywhere. Where it lies on the disk is told to nobody.
use crate::window::{offered, say};
use serde_json::json;
use std::{
    io::Read,
    path::PathBuf,
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
};
use windows::{
    Win32::{
        Foundation::{HWND, POINTL},
        System::{
            Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, FORMATETC, IDataObject, IStream},
            DataExchange::RegisterClipboardFormatW,
            Memory::{GlobalLock, GlobalSize, GlobalUnlock},
            Ole::{DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget, IDropTarget_Impl, OleGetClipboard, ReleaseStgMedium},
            SystemServices::MODIFIERKEYS_FLAGS,
        },
        UI::{
            Input::KeyboardAndMouse::EnableWindow,
            Shell::{DragQueryFileW, FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FileOpenDialog, HDROP, IFileOpenDialog, SIGDN_FILESYSPATH},
            WindowsAndMessaging::AllowSetForegroundWindow,
        },
    },
    core::{PCWSTR, Ref, Result, implement, w},
};

/// The same limits as in src/shared/files.ts.
const COUNT: usize = 8;
const MOST: usize = 25_000_000;
const HDROP_FORMAT: u16 = 15;
const DIB_FORMAT: u16 = 8;
const IN_MEMORY: u32 = 1;
const AS_STREAM: u32 = 4;

pub enum Given {
    Path(PathBuf),
    Bytes(String, Vec<u8>),
}

fn format(name: PCWSTR) -> u16 {
    unsafe { RegisterClipboardFormatW(name) as u16 }
}
fn ask(f: u16, index: i32, how: u32) -> FORMATETC {
    FORMATETC { cfFormat: f, ptd: std::ptr::null_mut(), dwAspect: 1, lindex: index, tymed: how }
}
fn has(from: &IDataObject, f: u16) -> bool {
    unsafe { from.QueryGetData(&ask(f, -1, IN_MEMORY)).0 == 0 }
}

fn read_all(s: &IStream) -> Vec<u8> {
    let (mut all, mut part) = (Vec::new(), vec![0u8; 1 << 16]);
    // One byte more than is allowed is enough to know that it is too much.
    while all.len() <= MOST {
        let mut n = 0u32;
        let done = unsafe { s.Read(part.as_mut_ptr().cast(), part.len() as u32, Some(&mut n)) };
        if done.is_err() || n == 0 {
            break;
        }
        all.extend_from_slice(&part[..n as usize]);
    }
    all
}

fn bytes(from: &IDataObject, f: u16, index: i32) -> Option<Vec<u8>> {
    unsafe {
        let mut m = from.GetData(&ask(f, index, IN_MEMORY | AS_STREAM)).ok()?;
        let out = match m.tymed {
            IN_MEMORY => {
                let h = m.u.hGlobal;
                let p = GlobalLock(h).cast::<u8>();
                (!p.is_null()).then(|| {
                    let all = std::slice::from_raw_parts(p, GlobalSize(h).min(MOST + 1)).to_vec();
                    let _ = GlobalUnlock(h);
                    all
                })
            }
            AS_STREAM => (*m.u.pstm).as_ref().map(read_all),
            _ => None,
        };
        ReleaseStgMedium(&mut m);
        out
    }
}

fn paths(from: &IDataObject) -> Vec<Given> {
    unsafe {
        let Ok(mut m) = from.GetData(&ask(HDROP_FORMAT, -1, IN_MEMORY)) else { return Vec::new() };
        let drop = HDROP(m.u.hGlobal.0);
        let all = (0..DragQueryFileW(drop, u32::MAX, None))
            .map(|i| {
                let mut name = vec![0u16; DragQueryFileW(drop, i, None) as usize + 1];
                let n = DragQueryFileW(drop, i, Some(&mut name)) as usize;
                Given::Path(String::from_utf16_lossy(&name[..n]).into())
            })
            .collect();
        ReleaseStgMedium(&mut m);
        all
    }
}

/// A picture out of a browser or an attachment out of a mail program is no file yet.
fn promised(from: &IDataObject) -> Vec<Given> {
    // The layout of FILEGROUPDESCRIPTORW: how many there are, and for each one 72 bytes about it and then its name.
    const EACH: usize = 592;
    let Some(list) = bytes(from, format(w!("FileGroupDescriptorW")), -1) else { return Vec::new() };
    let contents = format(w!("FileContents"));
    let count = list.first_chunk::<4>().map_or(0, |n| u32::from_le_bytes(*n) as usize).min(list.len() / EACH);
    (0..count.min(COUNT + 1))
        .filter_map(|i| {
            let name: Vec<u16> = list.get(4 + i * EACH + 72..4 + (i + 1) * EACH)?.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).take_while(|&u| u != 0).collect();
            let name = String::from_utf16_lossy(&name);
            let name = name.rsplit(['\\', '/']).next().unwrap_or("File").to_owned();
            Some(Given::Bytes(name, bytes(from, contents, i as i32)?))
        })
        .collect()
}

/// A bitmap from the clipboard is a file of that kind without its first 14 bytes.
fn with_head(dib: Vec<u8>) -> Option<Vec<u8>> {
    let long = |at: usize| dib.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let (head, bits, packing, used) = (long(0)?, long(12)? >> 16, long(16)?, long(32)?);
    let colours = if used > 0 { used } else if bits <= 8 { 1 << bits } else { 0 };
    let masks = if packing == 3 && head == 40 { 12 } else { 0 };
    let start = head.checked_add(14 + masks)?.checked_add(colours.checked_mul(4)?)?;
    let mut out = Vec::with_capacity(dib.len() + 14);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&((dib.len() + 14) as u32).to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&(start as u32).to_le_bytes());
    out.extend_from_slice(&dib);
    Some(out)
}

fn holds(from: &IDataObject) -> bool {
    has(from, HDROP_FORMAT) || has(from, format(w!("FileGroupDescriptorW")))
}

fn take(from: &IDataObject) -> Vec<Given> {
    let mut all = paths(from);
    if all.is_empty() {
        all = promised(from);
    }
    all
}

/// Files, or a picture such as one of the screen.
pub fn pasted() -> Vec<Given> {
    let Ok(from) = (unsafe { OleGetClipboard() }) else { return Vec::new() };
    let all = take(&from);
    if !all.is_empty() {
        return all;
    }
    let png = format(w!("PNG"));
    if has(&from, png) && let Some(p) = bytes(&from, png, -1) {
        return vec![Given::Bytes("Picture.png".into(), p)];
    }
    has(&from, DIB_FORMAT).then(|| bytes(&from, DIB_FORMAT, -1).and_then(with_head)).flatten().map(|b| Given::Bytes("Picture.bmp".into(), b)).into_iter().collect()
}

fn base64(from: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::with_capacity(from.len().div_ceil(3) * 4);
    for c in from.chunks(3) {
        let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { SIGNS[(v >> (18 - 6 * i)) as usize & 63] } else { b'=' });
        }
    }
    String::from_utf8(out).unwrap_or_default()
}

/// Hands them on, one after the other.
pub fn give(all: Vec<Given>) {
    if all.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        let count = all.len();
        for g in all.into_iter().take(COUNT) {
            let (name, data) = match g {
                Given::Bytes(name, b) => (name, Some(b)),
                Given::Path(p) => {
                    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    // One byte more than is allowed is enough to know that it is too much.
                    let read = || {
                        let mut b = Vec::new();
                        std::fs::File::open(&p)?.take(MOST as u64 + 1).read_to_end(&mut b).map(|_| b)
                    };
                    (name, read().ok())
                }
            };
            match data {
                Some(b) if b.len() > MOST => say("files:raw", json!([name, "big"])),
                Some(b) => say("files:raw", json!([name, "here", base64(&b)])),
                None => say("files:raw", json!([name, "gone"])),
            }
        }
        say("files:end", json!([count]));
    });
}

#[implement(IDropTarget)]
pub struct Target {
    fits: AtomicBool,
}

impl Target {
    pub fn offer() -> IDropTarget {
        Self { fits: AtomicBool::new(false) }.into()
    }
    fn say(&self, effect: *mut DROPEFFECT) {
        // Safety: the system hands over a place for the answer.
        unsafe { *effect = if self.fits.load(Ordering::Relaxed) { DROPEFFECT_COPY } else { DROPEFFECT_NONE } };
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let fits = data.as_ref().is_some_and(holds);
        self.fits.store(fits, Ordering::Relaxed);
        offered(fits);
        self.say(effect);
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.say(effect);
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        offered(false);
        Ok(())
    }
    fn Drop(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        offered(false);
        self.say(effect);
        if self.fits.load(Ordering::Relaxed) && let Some(d) = data.as_ref() {
            give(take(d));
        }
        Ok(())
    }
}

/// The window for choosing files brings half of the Explorer with it, so it runs in a program of its own that ends right after.
pub fn choose(win: HWND) {
    static OPEN: AtomicBool = AtomicBool::new(false);
    if OPEN.swap(true, Ordering::SeqCst) {
        return;
    }
    let owner = win.0 as isize;
    std::thread::spawn(move || {
        let run = || -> std::io::Result<Vec<String>> {
            // Its way in stays open for as long as we are there, and so does the window.
            let mut c = Command::new(std::env::current_exe()?).args(["choose", &owner.to_string()]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
            let _ = unsafe { AllowSetForegroundWindow(c.id()) };
            let _in = c.stdin.take();
            let mut said = String::new();
            c.stdout.take().expect("asked for above").read_to_string(&mut said)?;
            c.wait()?;
            Ok(serde_json::from_str(&said).unwrap_or_default())
        };
        let chosen = run().unwrap_or_else(|e| {
            eprintln!("choose: {e}");
            Vec::new()
        });
        // Had it ended badly, nobody else would do this.
        let _ = unsafe { EnableWindow(HWND(owner as *mut _), true) };
        OPEN.store(false, Ordering::SeqCst);
        give(chosen.into_iter().map(|p| Given::Path(p.into())).collect());
    });
}

/// What that program does.
pub fn dialog(owner: isize) -> Result<()> {
    std::thread::spawn(|| {
        let _ = std::io::stdin().read_to_end(&mut Vec::new());
        std::process::exit(0);
    });
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        d.SetOptions(d.GetOptions()? | FOS_ALLOWMULTISELECT | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST)?;
        d.SetTitle(w!("Give Glyphs files or pictures"))?;
        // Closing it without a choice counts as an error there.
        if d.Show(Some(HWND(owner as *mut _))).is_err() {
            return Ok(());
        }
        let list = d.GetResults()?;
        let mut all = Vec::new();
        for i in 0..list.GetCount()? {
            let name = list.GetItemAt(i)?.GetDisplayName(SIGDN_FILESYSPATH)?;
            all.push(name.to_string().unwrap_or_default());
            windows::Win32::System::Com::CoTaskMemFree(Some(name.0.cast()));
        }
        println!("{}", json!(all));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_is_written() {
        assert_eq!(base64(b"Glyphs"), "R2x5cGhz");
        assert_eq!(base64(b"Glyph"), "R2x5cGg=");
        assert_eq!(base64(b"Glyp"), "R2x5cA==");
        assert_eq!(base64(b""), "");
    }

    #[test]
    fn a_bitmap_gets_its_head() {
        let mut dib = vec![0u8; 40 + 16];
        dib[0] = 40;
        dib[14] = 32;
        let b = with_head(dib).unwrap();
        assert_eq!((&b[..2], b.len(), b[10]), (&b"BM"[..], 70, 54));
        assert!(with_head(vec![1, 2]).is_none());
    }
}
