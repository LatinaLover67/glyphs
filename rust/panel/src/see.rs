//! Looks at a screen, for as long as a task goes on. Only single pictures that somebody asks for leave this process.
//!
//! The graphics card tells when something has changed and keeps the last picture, so there is always one ready. Where it
//! cannot, as in a remote session, Windows is asked for a picture again and again.
use crate::{
    still::{self, Box2, Part, Settling},
    wire::{self, Ask, answer, asked, base64},
};
use serde_json::{Value, json};
use std::{
    sync::mpsc::{self, RecvTimeoutError},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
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

fn day() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

trait Source {
    /// True when there is a new picture.
    fn look(&mut self) -> Result<bool>;
    fn size(&self) -> (i32, i32);
    /// The whole screen, much smaller or as it is: enough to compare.
    fn glance(&mut self) -> Result<(Vec<u8>, usize, usize)>;
    /// A piece of the last picture, or of the one that was kept.
    fn read(&mut self, part: Box2, kept: bool) -> Result<Vec<u8>>;
    fn keep(&mut self) -> Result<()>;
    /// Since when it has not been able to look at all.
    fn blind(&self) -> Option<Instant> {
        None
    }
}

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

impl Source for Card {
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

impl Source for Plain {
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

// ---- What is asked ------------------------------------------------------------------------------------

struct Eyes {
    area: Box2,
    from: Box<dyn Source>,
    squares: Vec<u8>,
    /// Times of day.
    change: f64,
    big: f64,
    remembers: bool,
    slow: bool,
}

impl Eyes {
    fn open(area: Box2) -> std::result::Result<Self, String> {
        let mut why = String::new();
        for slow in [false, true] {
            // For the tests, where only one of them would ever be tried.
            if !slow && std::env::var("GLYPHS_EYES").is_ok_and(|e| e == "plain") {
                continue;
            }
            let from: Result<Box<dyn Source>> = if slow { Plain::open(area).map(|p| Box::new(p) as _) } else { Card::open(area).map(|c| Box::new(c) as _) };
            let mut eyes = match from {
                Ok(from) => Self { area, from, squares: Vec::new(), change: 0.0, big: 0.0, remembers: false, slow },
                Err(e) => {
                    why = format!("{why} {}", e.message());
                    continue;
                }
            };
            // Some give an empty picture first. A screen on which there is truly nothing is rare enough to look twice.
            for _ in 0..40 {
                eyes.look();
                if eyes.squares.iter().any(|&s| s > 0) {
                    eprintln!("see: {}", if slow { "without the graphics card" } else { "with the graphics card" });
                    return Ok(eyes);
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            why = format!("{why} It only gave black.");
        }
        Err(format!("No picture of the screen.{why}"))
    }

    fn look(&mut self) {
        if !self.from.look().unwrap_or(false) {
            // An old picture must not be taken for the screen of now. The card may have let go of it for good.
            let gone = self.from.blind().is_some_and(|t| t.elapsed() > Duration::from_millis(1500));
            let Some(mut other) = gone.then(|| Plain::open(self.area).ok()).flatten().filter(|_| !self.slow) else { return };
            if !other.look().unwrap_or(false) || other.all().iter().all(|&b| b == 0) {
                return;
            }
            eprintln!("see: from now on without the graphics card");
            (self.from, self.slow, self.remembers) = (Box::new(other), true, false);
        }
        let Ok((data, w, h)) = self.from.glance() else { return };
        let (next, now) = (still::squares(&data, w, h), day());
        let n = if self.squares.is_empty() { usize::MAX } else { still::changed(&self.squares, &next) };
        if n > 3 {
            self.change = now;
        }
        if n > still::BIG {
            self.big = now;
        }
        self.squares = next;
    }

    fn grab(&mut self, ask: &Ask) -> std::result::Result<Value, String> {
        let t = Instant::now();
        let (region, frame, hide): (Part, Part, Vec<Part>) = (ask.as_a("region")?, ask.as_a::<Size>("frame")?.into(), ask.as_a("hide")?);
        self.look();
        let (sw, sh) = self.from.size();
        let on = |v: f64, all: i32| (v * all as f64).round() as i32;
        let r = Box2 { x: on(region.x, sw), y: on(region.y, sh), w: on(region.width, sw).max(8), h: on(region.height, sh).max(8) };
        let (w, h) = (frame.width as usize, frame.height as usize);
        if !(8..=8192).contains(&w) || !(8..=8192).contains(&h) {
            return Err("a picture of that size cannot be made".into());
        }
        let there = r.within(sw, sh);
        let data = self.from.read(there, false).map_err(|e| e.message())?;
        let mut out = still::frame(&data, there, r, w, h);
        for part in hide {
            still::paint_over(&mut out, w, h, r, part, sw, sh);
        }
        if !ask.yes("passing") {
            self.from.keep().map_err(|e| e.message())?;
            self.remembers = true;
        }
        let jpeg = still::jpeg(&out, w, h, ask.number("quality"))?;
        Ok(json!({ "jpeg": base64(&jpeg), "width": w, "height": h, "tookMs": t.elapsed().as_secs_f64() * 1000.0 }))
    }

    fn drift(&mut self, fx: f64, fy: f64) -> std::result::Result<f64, String> {
        if !self.remembers {
            return Ok(0.0);
        }
        self.look();
        let (w, h) = self.from.size();
        let size = (w / 640).max(1);
        let spot = Box2 { x: (fx * w as f64) as i32 - 9 * size, y: (fy * h as f64) as i32 - 9 * size, w: 19 * size, h: 19 * size }.within(w, h);
        let (then, now) = (self.from.read(spot, true).map_err(|e| e.message())?, self.from.read(spot, false).map_err(|e| e.message())?);
        Ok(still::drift(&then, &now, spot.w as usize, spot.h as usize, size as usize))
    }
}

#[derive(serde::Deserialize)]
struct Size {
    width: f64,
    height: f64,
}
impl From<Size> for Part {
    fn from(s: Size) -> Self {
        Self { x: 0.0, y: 0.0, width: s.width, height: s.height }
    }
}

pub fn run() {
    let (to, from) = mpsc::channel::<Ask>();
    std::thread::spawn(move || asked(|a| to.send(a).is_ok()));
    wire::tell(&json!({ "t": "ready" }));
    let mut eyes: Option<Eyes> = None;
    let mut waiting: Vec<(u64, Settling, f64)> = Vec::new();
    loop {
        let ask = match &eyes {
            None => from.recv().map_err(|_| RecvTimeoutError::Disconnected),
            // Without a graphics card every look costs something.
            Some(e) => from.recv_timeout(Duration::from_millis(match (waiting.is_empty(), e.slow) {
                (false, false) => 12,
                (false, true) => 30,
                (true, false) => 40,
                (true, true) => 150,
            })),
        };
        match ask {
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
            Ok(ask) => match (ask.t.as_str(), &mut eyes) {
                ("start", _) => {
                    eyes = None;
                    let done = ask.as_a::<Part>("area").and_then(|a| Eyes::open(Box2 { x: a.x.round() as i32, y: a.y.round() as i32, w: a.width.round() as i32, h: a.height.round() as i32 }));
                    answer(ask.id, done.map(|e| eyes = Some(e)).map(|()| Value::Null));
                }
                ("stop", _) => {
                    eyes = None;
                    answer(ask.id, Ok(Value::Null));
                }
                (_, None) => answer(ask.id, Err("Screen capture is not running.".into())),
                ("grab", Some(e)) => answer(ask.id, e.grab(&ask)),
                ("drift", Some(e)) => answer(ask.id, e.drift(ask.number("fx"), ask.number("fy")).map(Value::from)),
                ("settle", Some(_)) => match serde_json::from_value(Value::Object(ask.with)) {
                    Ok(o) => waiting.push((ask.id, o, day())),
                    Err(e) => answer(ask.id, Err(e.to_string())),
                },
                (t, _) => answer(ask.id, Err(format!("there is no {t}"))),
            },
        }
        let Some(e) = &mut eyes else {
            for (id, ..) in waiting.drain(..) {
                answer(id, Ok(Value::Bool(false)));
            }
            continue;
        };
        e.look();
        waiting.retain(|(id, o, begun)| match still::at_rest(o, *begun, day(), e.change, e.big) {
            Some(over) => {
                answer(*id, Ok(Value::Bool(over)));
                false
            }
            None => true,
        });
    }
}
