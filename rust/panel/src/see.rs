//! Pictures of the screen on Windows.
//!
//! The graphics card tells when something has changed and keeps the last picture, so there is always one ready. Where it
//! cannot, as in a remote session, Windows is asked for a picture again and again.
use crate::{
    still::Box2,
    watch::{Seen, Source, Way},
};
use std::time::{Duration, Instant};
use windows::{
    Win32::{
        Foundation::{HMODULE, POINT, RECT},
        Graphics::{
            Direct3D::{D3D_DRIVER_TYPE_UNKNOWN, D3D_SRV_DIMENSION_TEXTURE2D},
            Direct3D11::*,
            Dxgi::{Common::*, *},
            Gdi::{
                BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetDC, HBITMAP, HDC, ReleaseDC, SRCCOPY,
                SelectObject,
            },
        },
    },
    core::{Error, Interface, Result},
};

pub const WAYS: &[Way] = &[("with the graphics card", |a| Ok(Box::new(Card::open(a)?))), ("without the graphics card", |a| Ok(Box::new(Plain::open(a)?)))];

macro_rules! source {
    ($t:ty) => {
        impl Source for $t {
            fn look(&mut self) -> Seen<bool> {
                Ok(<$t>::look(self)?)
            }
            fn size(&self) -> (i32, i32) {
                <$t>::size(self)
            }
            fn glance(&mut self) -> Seen<(Vec<u8>, usize, usize)> {
                Ok(<$t>::glance(self)?)
            }
            fn read(&mut self, part: Box2, kept: bool) -> Seen<Vec<u8>> {
                Ok(<$t>::read(self, part, kept)?)
            }
            fn keep(&mut self) -> Seen<()> {
                Ok(<$t>::keep(self)?)
            }
            fn blind(&self) -> Option<Instant> {
                <$t>::blind(self)
            }
        }
    };
}
source!(Card);
source!(Plain);

// ---- The graphics card -----------------------------------------------------------------------------

struct Card {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    output: IDXGIOutput1,
    twin: Option<IDXGIOutputDuplication>,
    turned: DXGI_MODE_ROTATION,
    /// The picture as the card has it, which may be turned.
    now: Option<Shown>,
    kept: Option<ID3D11Texture2D>,
    tried: Instant,
    blind: Option<Instant>,
}
struct Shown {
    all: ID3D11Texture2D,
    view: ID3D11ShaderResourceView,
    w: u32,
    h: u32,
    /// Which of its smaller copies is compared.
    level: u32,
}

fn covers(r: &RECT, p: POINT) -> bool {
    p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
}

impl Card {
    fn open(area: Box2) -> Result<Self> {
        unsafe {
            let middle = POINT { x: area.x + area.w / 2, y: area.y + area.h / 2 };
            let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
            for a in (0..).map_while(|i| factory.EnumAdapters1(i).ok()) {
                for o in (0..).map_while(|i| a.EnumOutputs(i).ok()) {
                    if !o.GetDesc().is_ok_and(|d| d.AttachedToDesktop.as_bool() && covers(&d.DesktopCoordinates, middle)) {
                        continue;
                    }
                    let (mut device, mut context) = (None, None);
                    D3D11CreateDevice(&a, D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context))?;
                    let (Some(device), Some(context)) = (device, context) else { return Err(Error::from_hresult(DXGI_ERROR_UNSUPPORTED)) };
                    let mut card = Self {
                        device,
                        context,
                        output: o.cast()?,
                        twin: None,
                        turned: DXGI_MODE_ROTATION_IDENTITY,
                        now: None,
                        kept: None,
                        tried: Instant::now(),
                        blind: None,
                    };
                    card.join()?;
                    return Ok(card);
                }
            }
            Err(Error::from_hresult(DXGI_ERROR_NOT_FOUND))
        }
    }

    fn join(&mut self) -> Result<()> {
        self.tried = Instant::now();
        unsafe {
            let twin = self.output.DuplicateOutput(&self.device)?;
            self.turned = twin.GetDesc().Rotation;
            self.twin = Some(twin);
        }
        self.blind = None;
        Ok(())
    }

    fn texture(&self, w: u32, h: u32, how: impl FnOnce(&mut D3D11_TEXTURE2D_DESC)) -> Result<ID3D11Texture2D> {
        let mut d = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            ..Default::default()
        };
        how(&mut d);
        let mut t = None;
        unsafe { self.device.CreateTexture2D(&d, None, Some(&mut t))? };
        t.ok_or_else(|| Error::from_hresult(DXGI_ERROR_UNSUPPORTED))
    }

    fn take(&mut self, from: &ID3D11Texture2D) -> Result<()> {
        let mut d = D3D11_TEXTURE2D_DESC::default();
        unsafe { from.GetDesc(&mut d) };
        if d.Format != DXGI_FORMAT_B8G8R8A8_UNORM {
            return Err(Error::from_hresult(DXGI_ERROR_UNSUPPORTED));
        }
        if self.now.as_ref().is_none_or(|n| (n.w, n.h) != (d.Width, d.Height)) {
            // The size has changed, so nothing of before can be compared.
            self.kept = None;
            let all = self.texture(d.Width, d.Height, |t| {
                t.MipLevels = 0;
                t.BindFlags = (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32;
                t.MiscFlags = D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32;
            })?;
            let mut view = None;
            let how = D3D11_SHADER_RESOURCE_VIEW_DESC {
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                ViewDimension: D3D_SRV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_SRV { MostDetailedMip: 0, MipLevels: u32::MAX } },
            };
            unsafe { self.device.CreateShaderResourceView(&all, Some(&how), Some(&mut view))? };
            let level = (0..5).find(|l| d.Width.max(d.Height) >> l <= 512).unwrap_or(5);
            let view = view.ok_or_else(|| Error::from_hresult(DXGI_ERROR_UNSUPPORTED))?;
            self.now = Some(Shown { all, view, w: d.Width, h: d.Height, level });
        }
        if let Some(n) = &self.now {
            unsafe {
                self.context.CopySubresourceRegion(&n.all, 0, 0, 0, 0, from, 0, None);
                self.context.GenerateMips(&n.view);
            }
        }
        Ok(())
    }

    /// Out of the memory of the card, without the gaps at the end of each line.
    fn fetch(&self, from: &ID3D11Texture2D, level: u32, b: Box2) -> Result<Vec<u8>> {
        let (w, h) = (b.w.max(0) as usize, b.h.max(0) as usize);
        let mut out = Vec::with_capacity(w * h * 4);
        if w == 0 || h == 0 {
            return Ok(out);
        }
        let near = self.texture(w as u32, h as u32, |t| {
            t.Usage = D3D11_USAGE_STAGING;
            t.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        })?;
        let part = D3D11_BOX { left: b.x as u32, top: b.y as u32, front: 0, right: (b.x + b.w) as u32, bottom: (b.y + b.h) as u32, back: 1 };
        unsafe {
            self.context.CopySubresourceRegion(&near, 0, 0, 0, 0, from, level, Some(&part));
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.context.Map(&near, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            for y in 0..h {
                out.extend_from_slice(std::slice::from_raw_parts(m.pData.cast::<u8>().add(y * m.RowPitch as usize), w * 4));
            }
            self.context.Unmap(&near, 0);
        }
        Ok(out)
    }

    /// A screen that stands upright is a turned picture for the card: where something is in it, and back again.
    fn turn(&self, b: Box2, w: i32, h: i32) -> Box2 {
        match self.turned {
            DXGI_MODE_ROTATION_ROTATE90 => Box2 { x: b.y, y: h - b.x - b.w, w: b.h, h: b.w },
            DXGI_MODE_ROTATION_ROTATE180 => Box2 { x: w - b.x - b.w, y: h - b.y - b.h, w: b.w, h: b.h },
            DXGI_MODE_ROTATION_ROTATE270 => Box2 { x: w - b.y - b.h, y: b.x, w: b.h, h: b.w },
            _ => b,
        }
    }
    fn straight(&self, data: Vec<u8>, w: usize, h: usize) -> Vec<u8> {
        // `w` and `h` are what it should be.
        let from: fn(usize, usize, usize, usize) -> usize = match self.turned {
            DXGI_MODE_ROTATION_ROTATE90 => |x, y, w, h| (w - 1 - x) * h + y,
            DXGI_MODE_ROTATION_ROTATE180 => |x, y, w, h| (h - 1 - y) * w + (w - 1 - x),
            DXGI_MODE_ROTATION_ROTATE270 => |x, y, _, h| x * h + (h - 1 - y),
            _ => return data,
        };
        let mut out = Vec::with_capacity(data.len());
        for y in 0..h {
            for x in 0..w {
                out.extend_from_slice(&data[from(x, y, w, h) * 4..][..4]);
            }
        }
        out
    }
}

impl Card {
    fn look(&mut self) -> Result<bool> {
        if self.twin.is_none() {
            // While Windows asks for permission, nobody may look. It comes back afterwards.
            if self.tried.elapsed() < Duration::from_millis(120) || self.join().is_err() {
                return Ok(false);
            }
        }
        let Some(twin) = self.twin.clone() else { return Ok(false) };
        let (mut info, mut got) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
        match unsafe { twin.AcquireNextFrame(0, &mut info, &mut got) } {
            Ok(()) => {}
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(false),
            // Another size, a game that takes the whole screen, a question from Windows: it has to be opened anew.
            Err(_) => {
                self.twin = None;
                self.blind = Some(Instant::now());
                return Ok(false);
            }
        }
        // Without a time only the mouse has moved.
        let done = match got.map(|g| g.cast::<ID3D11Texture2D>()) {
            Some(t) if info.LastPresentTime != 0 || self.now.is_none() => t.and_then(|t| self.take(&t)).map(|()| true),
            _ => Ok(false),
        };
        let _ = unsafe { twin.ReleaseFrame() };
        done
    }

    fn size(&self) -> (i32, i32) {
        let (w, h) = self.now.as_ref().map_or((0, 0), |n| (n.w as i32, n.h as i32));
        if matches!(self.turned, DXGI_MODE_ROTATION_ROTATE90 | DXGI_MODE_ROTATION_ROTATE270) { (h, w) } else { (w, h) }
    }

    fn glance(&mut self) -> Result<(Vec<u8>, usize, usize)> {
        let Some(n) = &self.now else { return Err(Error::from_hresult(DXGI_ERROR_NOT_FOUND)) };
        let (w, h) = ((n.w >> n.level).max(1), (n.h >> n.level).max(1));
        // Whether it is turned makes no difference to whether something has changed.
        Ok((self.fetch(&n.all, n.level, Box2 { x: 0, y: 0, w: w as i32, h: h as i32 })?, w as usize, h as usize))
    }

    fn read(&mut self, part: Box2, kept: bool) -> Result<Vec<u8>> {
        let Some(n) = &self.now else { return Err(Error::from_hresult(DXGI_ERROR_NOT_FOUND)) };
        let from = if kept { self.kept.as_ref().unwrap_or(&n.all) } else { &n.all };
        let there = self.turn(part, n.w as i32, n.h as i32);
        Ok(self.straight(self.fetch(from, 0, there)?, part.w.max(0) as usize, part.h.max(0) as usize))
    }

    fn keep(&mut self) -> Result<()> {
        let Some(n) = &self.now else { return Ok(()) };
        if self.kept.is_none() {
            self.kept = Some(self.texture(n.w, n.h, |_| {})?);
        }
        if let (Some(to), Some(n)) = (&self.kept, &self.now) {
            unsafe { self.context.CopySubresourceRegion(to, 0, 0, 0, 0, &n.all, 0, None) };
        }
        Ok(())
    }

    fn blind(&self) -> Option<Instant> {
        self.blind
    }
}

// ---- Without one ------------------------------------------------------------------------------------

/// Slower, and it works everywhere.
struct Plain {
    area: Box2,
    dc: HDC,
    bitmap: HBITMAP,
    bits: *mut u8,
    kept: Vec<u8>,
}

impl Plain {
    fn open(area: Box2) -> Result<Self> {
        let head = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: area.w, biHeight: -area.h, biPlanes: 1, biBitCount: 32, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        unsafe {
            let dc = CreateCompatibleDC(None);
            let bitmap = match CreateDIBSection(Some(dc), &BITMAPINFO { bmiHeader: head, ..Default::default() }, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(b) => b,
                Err(e) => {
                    let _ = DeleteDC(dc);
                    return Err(e);
                }
            };
            SelectObject(dc, bitmap.into());
            Ok(Self { area, dc, bitmap, bits: bits.cast(), kept: Vec::new() })
        }
    }
    fn all(&self) -> &[u8] {
        // Safety: as large as it was made, and nobody draws into it while it is read.
        unsafe { std::slice::from_raw_parts(self.bits, (self.area.w * self.area.h * 4) as usize) }
    }
}

impl Drop for Plain {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.bitmap.into());
        }
    }
}

impl Plain {
    fn blind(&self) -> Option<Instant> {
        None
    }
    fn look(&mut self) -> Result<bool> {
        let a = self.area;
        unsafe {
            let screen = GetDC(None);
            let done = BitBlt(self.dc, 0, 0, a.w, a.h, Some(screen), a.x, a.y, SRCCOPY);
            let _ = GdiFlush();
            ReleaseDC(None, screen);
            // While Windows asks for permission, nobody may look. The last picture stays.
            Ok(done.is_ok())
        }
    }
    fn size(&self) -> (i32, i32) {
        (self.area.w, self.area.h)
    }
    fn glance(&mut self) -> Result<(Vec<u8>, usize, usize)> {
        Ok((self.all().to_vec(), self.area.w as usize, self.area.h as usize))
    }
    fn read(&mut self, part: Box2, kept: bool) -> Result<Vec<u8>> {
        let from = if kept && !self.kept.is_empty() { &self.kept[..] } else { self.all() };
        Ok((part.y..part.y + part.h).flat_map(|y| &from[((y * self.area.w + part.x) * 4) as usize..][..(part.w * 4) as usize]).copied().collect())
    }
    fn keep(&mut self) -> Result<()> {
        self.kept = self.all().to_vec();
        Ok(())
    }
}
