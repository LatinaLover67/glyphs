//! A picture that Windows can show, see-through where ours is.
use std::ffi::c_void;
use tiny_skia::Pixmap;
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, POINT, SIZE},
        Graphics::Gdi::{
            AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, BitBlt, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
            DeleteObject, HBITMAP, HDC, SRCCOPY, SelectObject,
        },
        UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow},
    },
    core::Result,
};

pub struct Sheet {
    dc: HDC,
    map: HBITMAP,
    bits: *mut u8,
    size: SIZE,
}

impl Sheet {
    fn new(size: SIZE) -> Result<Self> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let head = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: size.cx, biHeight: -size.cy, biPlanes: 1, biBitCount: 32, ..Default::default() };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let map = CreateDIBSection(None, &BITMAPINFO { bmiHeader: head, ..Default::default() }, DIB_RGB_COLORS, &mut bits, None, 0).inspect_err(|_| _ = DeleteDC(dc))?;
            SelectObject(dc, map.into());
            Ok(Self { dc, map, bits: bits.cast(), size })
        }
    }

    /// Takes the picture over. One of the same size is written over the old one.
    pub fn take(old: Option<Self>, from: &Pixmap) -> Result<Self> {
        let size = SIZE { cx: from.width() as i32, cy: from.height() as i32 };
        let sheet = match old.filter(|s| s.size == size) {
            Some(s) => s,
            None => Self::new(size)?,
        };
        // Safety: the bitmap was made with exactly this many bytes, and only this thread uses it.
        let to = unsafe { std::slice::from_raw_parts_mut(sheet.bits, from.data().len()) };
        for (t, f) in to.as_chunks_mut::<4>().0.iter_mut().zip(from.data().as_chunks::<4>().0) {
            *t = [f[2], f[1], f[0], f[3]];
        }
        Ok(sheet)
    }

    /// Lays it on a window that has a frame of its own.
    pub fn lay(&self, on: HDC) -> Result<()> {
        unsafe { BitBlt(on, 0, 0, self.size.cx, self.size.cy, Some(self.dc), 0, 0, SRCCOPY) }
    }

    /// Puts it on a window, which gets its size, and its place too when there is one.
    pub fn show(&self, on: HWND, at: Option<POINT>, solid: f32) -> Result<()> {
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: (solid * 255.0).round() as u8, AlphaFormat: AC_SRC_ALPHA as u8 };
        let at = at.as_ref().map(std::ptr::from_ref);
        unsafe { UpdateLayeredWindow(on, None, at, Some(&self.size), Some(self.dc), Some(&POINT::default()), COLORREF(0), Some(&blend), ULW_ALPHA) }
    }
}

impl Drop for Sheet {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.map.into());
        }
    }
}
