//! Drawing in the panel's own units. One unit is `k` pixels.
use kurbo::{BezPath, PathEl};
use tiny_skia::{
    Color, FillRule, FilterQuality, GradientStop, LineCap, LineJoin, LinearGradient, Paint, Path, PathBuilder, Pattern, Pixmap, PixmapPaint, Point,
    Rect as SkRect, Shader, SpreadMode, Stroke, Transform,
};

/// Red, green, blue and how solid, each from 0 to 1. Not multiplied.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rgba(pub f32, pub f32, pub f32, pub f32);

impl Rgba {
    pub const fn hex(v: u32) -> Self {
        Self(((v >> 16) & 255) as f32 / 255.0, ((v >> 8) & 255) as f32 / 255.0, (v & 255) as f32 / 255.0, 1.0)
    }
    pub const fn grey(v: u8, a: f32) -> Self {
        Self(v as f32 / 255.0, v as f32 / 255.0, v as f32 / 255.0, a)
    }
    /// "#8b3dff"
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.strip_prefix('#')?;
        (s.len() == 6).then(|| u32::from_str_radix(s, 16).ok().map(Self::hex))?
    }
    /// Dark or light lettering on it, whichever reads better.
    pub fn lettering(self) -> Self {
        let bright = 0.2126 * self.0.powf(2.2) + 0.7152 * self.1.powf(2.2) + 0.0722 * self.2.powf(2.2);
        Self::hex(if bright > 0.18 { 0x1c0b02 } else { 0xffffff })
    }
    pub fn fade(self, by: f32) -> Self {
        Self(self.0, self.1, self.2, self.3 * by)
    }
    pub fn mix(self, to: Self, t: f32) -> Self {
        let m = |a: f32, b: f32| a + (b - a) * t;
        Self(m(self.0, to.0), m(self.1, to.1), m(self.2, to.2), m(self.3, to.3))
    }
    /// Turned on the colour wheel, in OKLCH, the way eyes see it.
    pub fn turn(self, degrees: f32, chroma: f32, lighter: f32) -> Self {
        let lin = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
        let (r, g, b) = (lin(self.0), lin(self.1), lin(self.2));
        let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
        let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
        let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
        let light = 0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s + lighter;
        let (a, b) = (1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s, 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s);
        let (sin, cos) = degrees.to_radians().sin_cos();
        let (a, b) = ((a * cos - b * sin) * chroma, (a * sin + b * cos) * chroma);
        let l = (light + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
        let m = (light - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
        let s = (light - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
        let out = |c: f32| (if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.max(0.0).powf(1.0 / 2.4) - 0.055 }).clamp(0.0, 1.0);
        Self(
            out(4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s),
            out(-1.268_438 * l + 2.609_757_4 * m - 0.341_319_4 * s),
            out(-0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s),
            self.3,
        )
    }
    fn sk(self) -> Color {
        Color::from_rgba(self.0.clamp(0.0, 1.0), self.1.clamp(0.0, 1.0), self.2.clamp(0.0, 1.0), self.3.clamp(0.0, 1.0)).unwrap_or(Color::TRANSPARENT)
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn holds(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
    pub fn inset(&self, by: f32) -> Self {
        Self::new(self.x + by, self.y + by, (self.w - 2.0 * by).max(0.0), (self.h - 2.0 * by).max(0.0))
    }
    pub fn moved(&self, dx: f32, dy: f32) -> Self {
        Self::new(self.x + dx, self.y + dy, self.w, self.h)
    }
}

/// A rounded rectangle whose corners may differ: top left, top right, bottom right, bottom left.
pub fn rounded(r: Rect, c: [f32; 4]) -> Option<Path> {
    if r.w <= 0.0 || r.h <= 0.0 {
        return None;
    }
    let max = r.w.min(r.h) / 2.0;
    let [a, b, d, e] = c.map(|v| v.min(max));
    const K: f32 = 0.447_715_25; // what is left of a corner after the handle of its curve
    let (x, y, x2, y2) = (r.x, r.y, r.x + r.w, r.y + r.h);
    let mut p = PathBuilder::new();
    p.move_to(x + a, y);
    p.line_to(x2 - b, y);
    p.cubic_to(x2 - b * K, y, x2, y + b * K, x2, y + b);
    p.line_to(x2, y2 - d);
    p.cubic_to(x2, y2 - d * K, x2 - d * K, y2, x2 - d, y2);
    p.line_to(x + e, y2);
    p.cubic_to(x + e * K, y2, x, y2 - e * K, x, y2 - e);
    p.line_to(x, y + a);
    p.cubic_to(x, y + a * K, x + a * K, y, x + a, y);
    p.close();
    p.finish()
}

pub struct Layer {
    pub px: Pixmap,
    pub k: f32,
}

impl Layer {
    pub fn new(w: f32, h: f32, k: f32) -> Self {
        let size = |v: f32| ((v * k).ceil() as u32).max(1);
        Self { px: Pixmap::new(size(w), size(h)).expect("a size above zero"), k }
    }

    fn at(&self) -> Transform {
        Transform::from_scale(self.k, self.k)
    }

    pub fn path(&mut self, p: &Path, c: Rgba) {
        let paint = Paint { shader: Shader::SolidColor(c.sk()), anti_alias: true, ..Paint::default() };
        let at = self.at();
        self.px.fill_path(p, &paint, FillRule::Winding, at, None);
    }

    pub fn round(&mut self, r: Rect, radius: f32, c: Rgba) {
        self.round_each(r, [radius; 4], c);
    }

    pub fn round_each(&mut self, r: Rect, corners: [f32; 4], c: Rgba) {
        if let Some(p) = rounded(r, corners) {
            self.path(&p, c);
        }
    }

    pub fn dot(&mut self, x: f32, y: f32, radius: f32, c: Rgba) {
        self.round(Rect::new(x - radius, y - radius, radius * 2.0, radius * 2.0), radius, c);
    }

    fn gradient(from: (f32, f32), to: (f32, f32), stops: &[(f32, Rgba)]) -> Option<Shader<'static>> {
        let stops = stops.iter().map(|&(at, c)| GradientStop::new(at, c.sk())).collect();
        LinearGradient::new(Point::from_xy(from.0, from.1), Point::from_xy(to.0, to.1), stops, SpreadMode::Pad, Transform::identity())
    }

    pub fn round_gradient(&mut self, r: Rect, radius: f32, from: (f32, f32), to: (f32, f32), stops: &[(f32, Rgba)]) {
        if let Some(p) = rounded(r, [radius; 4]) {
            self.path_gradient(&p, from, to, stops);
        }
    }

    pub fn path_gradient(&mut self, p: &Path, from: (f32, f32), to: (f32, f32), stops: &[(f32, Rgba)]) {
        if let Some(shader) = Self::gradient(from, to, stops) {
            let at = self.at();
            self.px.fill_path(p, &Paint { shader, anti_alias: true, ..Paint::default() }, FillRule::Winding, at, None);
        }
    }

    pub fn line_gradient(&mut self, p: &Path, width: f32, from: (f32, f32), to: (f32, f32), stops: &[(f32, Rgba)]) {
        if let Some(shader) = Self::gradient(from, to, stops) {
            let at = self.at();
            self.px.stroke_path(p, &Paint { shader, anti_alias: true, ..Paint::default() }, &Stroke { width, ..Stroke::default() }, at, None);
        }
    }

    /// A hairline along the inside of the edge.
    pub fn rim(&mut self, r: Rect, radius: f32, width: f32, stops: &[(f32, Rgba)]) {
        // CSS measures 160 degrees clockwise from "up", through the middle, until it reaches the corners.
        let (sin, cos) = 160f32.to_radians().sin_cos();
        let half = (r.w * sin.abs() + r.h * cos.abs()) / 2.0;
        let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        let line = r.inset(width / 2.0);
        if let (Some(p), Some(shader)) =
            (rounded(line, [radius - width / 2.0; 4]), Self::gradient((cx - sin * half, cy + cos * half), (cx + sin * half, cy - cos * half), stops))
        {
            let at = self.at();
            self.px.stroke_path(&p, &Paint { shader, anti_alias: true, ..Paint::default() }, &Stroke { width, ..Stroke::default() }, at, None);
        }
    }

    pub fn ring(&mut self, x: f32, y: f32, radius: f32, width: f32, c: Rgba) {
        if let Some(p) = PathBuilder::from_circle(x, y, radius) {
            self.line(&p, width, c, Transform::identity());
        }
    }

    pub fn line(&mut self, p: &Path, width: f32, c: Rgba, place: Transform) {
        let paint = Paint { shader: Shader::SolidColor(c.sk()), anti_alias: true, ..Paint::default() };
        let stroke = Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() };
        self.px.stroke_path(p, &paint, &stroke, place.post_concat(self.at()), None);
    }

    /// One of the app's icons, drawn on a grid of 20.
    pub fn icon(&mut self, d: &str, x: f32, y: f32, size: f32, c: Rgba) {
        if let Some(p) = icon(d) {
            let s = size / 20.0;
            self.line(&p, 1.6, c, Transform::from_scale(s, s).post_translate(x, y));
        }
    }

    /// The same, turned around its middle.
    pub fn icon_turned(&mut self, d: &str, x: f32, y: f32, size: f32, degrees: f32, c: Rgba) {
        if let Some(p) = icon(d) {
            let s = size / 20.0;
            self.line(&p, 1.6, c, Transform::from_rotate_at(degrees, 10.0, 10.0).post_scale(s, s).post_translate(x, y));
        }
    }

    /// Makes a hole with round corners.
    pub fn erase(&mut self, r: Rect, radius: f32) {
        if let Some(p) = rounded(r, [radius; 4]) {
            let paint = Paint { blend_mode: tiny_skia::BlendMode::DestinationOut, anti_alias: true, ..Paint::default() };
            let at = self.at();
            self.px.fill_path(&p, &paint, FillRule::Winding, at, None);
        }
    }

    /// A part of it, as a picture of its own.
    pub fn part(&self, r: Rect) -> Layer {
        let mut out = Layer::new(r.w, r.h, self.k);
        out.put(&self.px, -r.x, -r.y, 1.0);
        out
    }

    pub fn wipe(&mut self, r: Rect) {
        let k = self.k;
        if let Some(r) = SkRect::from_xywh(r.x * k, r.y * k, r.w * k, r.h * k) {
            let paint = Paint { blend_mode: tiny_skia::BlendMode::Clear, ..Paint::default() };
            self.px.fill_rect(r, &paint, Transform::identity(), None);
        }
    }

    /// Lays another one on top. The place is in units and is rounded to whole pixels, so that text stays sharp.
    pub fn put(&mut self, other: &Pixmap, x: f32, y: f32, opacity: f32) {
        let much = (opacity.clamp(0.0, 1.0) * 256.0) as u32;
        let (x, y) = ((x * self.k).round() as i32, (y * self.k).round() as i32);
        let (tw, th, w, h) = (self.px.width() as i32, self.px.height() as i32, other.width() as i32, other.height() as i32);
        let (from, till) = ((-x).clamp(0, w), (tw - x).clamp(0, w));
        if much == 0 || from >= till {
            return;
        }
        let (to, data) = (self.px.data_mut(), other.data());
        for j in (-y).clamp(0, h)..(th - y).clamp(0, h) {
            let cut = |stride: i32, row: i32, at: i32| ((row * stride + at) * 4) as usize..((row * stride + at + till - from) * 4) as usize;
            let into = to[cut(tw, y + j, x + from)].as_chunks_mut::<4>().0;
            for (t, f) in into.iter_mut().zip(data[cut(w, j, from)].as_chunks::<4>().0) {
                let a = f[3] as u32 * much / 256;
                if a == 255 {
                    *t = *f;
                } else if a > 0 {
                    for n in 0..4 {
                        t[n] = ((f[n] as u32 * much / 256) + (t[n] as u32 * (255 - a) + 127) / 255).min(255) as u8;
                    }
                }
            }
        }
    }

    /// The same, but larger or smaller, around a place given in units.
    pub fn put_scaled(&mut self, other: &Pixmap, cx: f32, cy: f32, scale: f32, opacity: f32) {
        let (w, h) = (other.width() as f32, other.height() as f32);
        let place = Transform::from_translate(-w / 2.0, -h / 2.0).post_scale(scale, scale).post_translate(cx * self.k, cy * self.k);
        let paint = PixmapPaint { opacity: opacity.clamp(0.0, 1.0), quality: FilterQuality::Bilinear, ..Default::default() };
        self.px.draw_pixmap(0, 0, other.as_ref(), &paint, place, None);
    }

    /// A photo that fills a rounded box, cut where it is too long.
    pub fn photo(&mut self, p: &Pixmap, r: Rect, radius: f32) {
        let (w, h) = (p.width() as f32, p.height() as f32);
        let s = (r.w / w).max(r.h / h);
        let place = Transform::from_scale(s, s).post_translate(r.x + (r.w - w * s) / 2.0, r.y + (r.h - h * s) / 2.0);
        if let Some(path) = rounded(r, [radius; 4]) {
            let shader = Pattern::new(p.as_ref(), SpreadMode::Pad, FilterQuality::Bicubic, 1.0, place);
            let at = self.at();
            self.px.fill_path(&path, &Paint { shader, anti_alias: true, ..Paint::default() }, FillRule::Winding, at, None);
        }
    }

    /// Part of a circle, from the top and clockwise. Both ends are turns.
    pub fn arc(&mut self, (x, y): (f32, f32), radius: f32, width: f32, (from, till): (f32, f32), c: Rgba) {
        let steps = ((till - from).abs() * 48.0).ceil().max(1.0) as usize;
        let mut p = PathBuilder::new();
        for i in 0..=steps {
            let (sin, cos) = ((from + (till - from) * i as f32 / steps as f32) * std::f32::consts::TAU).sin_cos();
            if i == 0 { p.move_to(x + sin * radius, y - cos * radius) } else { p.line_to(x + sin * radius, y - cos * radius) }
        }
        if let Some(p) = p.finish() {
            self.line(&p, width, c, Transform::identity());
        }
    }

    /// A line around a rounded box.
    pub fn frame(&mut self, r: Rect, radius: f32, width: f32, c: Rgba) {
        if let Some(p) = rounded(r, [radius; 4]) {
            self.line(&p, width, c, Transform::identity());
        }
    }

    /// Text and the like, given as how much of each pixel is covered.
    pub fn stamp(&mut self, cover: &[u8], w: i32, h: i32, x: i32, y: i32, c: impl Fn(i32) -> Rgba) {
        let (tw, th) = (self.px.width() as i32, self.px.height() as i32);
        let to = self.px.data_mut();
        for i in 0..w {
            let tx = x + i;
            if tx < 0 || tx >= tw {
                continue;
            }
            let c = c(tx);
            let (r, g, b) = (c.0 * 255.0, c.1 * 255.0, c.2 * 255.0);
            for j in 0..h {
                let (ty, a) = (y + j, cover[(j * w + i) as usize]);
                if a == 0 || ty < 0 || ty >= th {
                    continue;
                }
                let (a, at) = (c.3 * a as f32 / 255.0, ((ty * tw + tx) * 4) as usize);
                let left = 1.0 - a;
                for (n, v) in [r, g, b, 255.0].into_iter().enumerate() {
                    to[at + n] = (v * a + to[at + n] as f32 * left + 0.5) as u8;
                }
            }
        }
    }

    /// The same for pictures, such as emoji: four bytes for each pixel, not multiplied.
    pub fn stamp_colours(&mut self, from: &[u8], w: i32, h: i32, x: i32, y: i32, opacity: f32) {
        let (tw, th) = (self.px.width() as i32, self.px.height() as i32);
        let to = self.px.data_mut();
        for j in 0..h {
            for i in 0..w {
                let (tx, ty, f) = (x + i, y + j, ((j * w + i) * 4) as usize);
                if tx < 0 || ty < 0 || tx >= tw || ty >= th || from[f + 3] == 0 {
                    continue;
                }
                let (a, at) = (from[f + 3] as f32 / 255.0 * opacity, ((ty * tw + tx) * 4) as usize);
                for n in 0..4 {
                    let v = if n == 3 { 255.0 } else { from[f + n] as f32 };
                    to[at + n] = (v * a + to[at + n] as f32 * (1.0 - a) + 0.5) as u8;
                }
            }
        }
    }

    /// Fades out towards the top.
    pub fn fade_top(&mut self, over: f32) {
        let (w, rows) = (self.px.width() as usize * 4, (over * self.k) as usize);
        let h = self.px.height() as usize;
        for (y, row) in self.px.data_mut().chunks_exact_mut(w).take(rows.min(h)).enumerate() {
            let a = (y * 256 / rows) as u32;
            row.iter_mut().for_each(|v| *v = (*v as u32 * a / 256) as u8);
        }
    }

    pub fn blurred(&self, radius: f32) -> Pixmap {
        let (w, h) = (self.px.width() as usize, self.px.height() as usize);
        let mut data = self.px.data().to_vec();
        blur(&mut data, w, h, 4, radius * self.k);
        let mut out = self.px.clone();
        out.data_mut().copy_from_slice(&data);
        out
    }
}

/// A small photo from a data URL. None when it is something else.
pub fn photo(url: &str) -> Option<Pixmap> {
    let bytes = from_base64(url.strip_prefix("data:image/jpeg;base64,")?)?;
    let mut d = zune_jpeg::JpegDecoder::new(std::io::Cursor::new(bytes));
    d.decode_headers().ok()?;
    let (w, h) = d.dimensions()?;
    if w > 512 || h > 512 {
        return None;
    }
    let from = d.decode().ok()?;
    let channels = from.len() / (w * h).max(1);
    let mut p = Pixmap::new(w as u32, h as u32)?;
    for (to, f) in p.data_mut().as_chunks_mut::<4>().0.iter_mut().zip(from.chunks_exact(channels.max(1))) {
        *to = if channels == 3 { [f[0], f[1], f[2], 255] } else { [f[0], f[0], f[0], 255] };
    }
    Some(p)
}

pub fn from_base64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut bits, mut n) = (0u32, 0);
    for c in s.bytes().take_while(|&c| c != b'=') {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | v as u32;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    Some(out)
}

pub fn icon(d: &str) -> Option<Path> {
    let mut p = PathBuilder::new();
    for e in BezPath::from_svg(d).ok()?.elements() {
        match *e {
            PathEl::MoveTo(a) => p.move_to(a.x as f32, a.y as f32),
            PathEl::LineTo(a) => p.line_to(a.x as f32, a.y as f32),
            PathEl::QuadTo(a, b) => p.quad_to(a.x as f32, a.y as f32, b.x as f32, b.y as f32),
            PathEl::CurveTo(a, b, c) => p.cubic_to(a.x as f32, a.y as f32, b.x as f32, b.y as f32, c.x as f32, c.y as f32),
            PathEl::ClosePath => p.close(),
        }
    }
    p.finish()
}

/// Three soft boxes one after the other look like the blur of a browser. `sigma` in pixels.
pub fn blur(data: &mut [u8], w: usize, h: usize, channels: usize, sigma: f32) {
    let r = ((sigma * sigma * 4.0 + 1.0).sqrt() / 2.0 - 0.5).round() as usize;
    if r == 0 || w == 0 || h == 0 {
        return;
    }
    let mut line = vec![0u8; w.max(h)];
    let mut run = |data: &mut [u8], start: usize, step: usize, n: usize| {
        for _ in 0..3 {
            for (i, v) in line[..n].iter_mut().enumerate() {
                *v = data[start + i * step];
            }
            let at = |i: isize| if i < 0 || i >= n as isize { 0 } else { line[i as usize] as u32 };
            let r = r as isize;
            let size = (2 * r + 1) as u32;
            let mut sum: u32 = (-r..=r).map(at).sum();
            for i in 0..n as isize {
                data[start + i as usize * step] = ((sum + size / 2) / size) as u8;
                sum = sum + at(i + r + 1) - at(i - r);
            }
        }
    };
    for c in 0..channels {
        for y in 0..h {
            run(data, y * w * channels + c, channels, w);
        }
        for x in 0..w {
            run(data, x * channels + c, w * channels, h);
        }
    }
}

/// How much of each pixel a rounded rectangle covers, on a sheet of `w` by `h` pixels.
pub fn cover(w: u32, h: u32, r: Rect, radius: f32, k: f32) -> Vec<u8> {
    let mut m = tiny_skia::Mask::new(w, h).expect("a size above zero");
    if let Some(p) = rounded(r, [radius; 4]) {
        m.fill_path(&p, FillRule::Winding, true, Transform::from_scale(k, k));
    }
    m.take()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blur_keeps_what_there_is() {
        let mut d = vec![0u8; 61 * 61];
        for y in 20..41 {
            d[y * 61 + 20..y * 61 + 41].fill(200);
        }
        let before: u32 = d.iter().map(|&v| v as u32).sum();
        blur(&mut d, 61, 61, 1, 4.0);
        let after: u32 = d.iter().map(|&v| v as u32).sum();
        assert!(before.abs_diff(after) < before / 25, "{before} {after}");
        assert!(d[30 * 61 + 30] > 150 && d[30 * 61 + 14] > 0 && d[0] == 0);
    }

    #[test]
    fn colours_turn_and_come_back() {
        let ink = Rgba::parse("#8b3dff").unwrap();
        let same = ink.turn(360.0, 1.0, 0.0);
        assert!((ink.0 - same.0).abs() < 0.01 && (ink.1 - same.1).abs() < 0.01 && (ink.2 - same.2).abs() < 0.01);
        assert!(ink.turn(-48.0, 1.0, 0.0).2 > ink.turn(120.0, 1.0, 0.0).2);
        assert!(Rgba::parse("purple").is_none());
    }

    #[test]
    fn base64_is_read() {
        assert_eq!(from_base64("R2x5cGhz").unwrap(), b"Glyphs");
        assert_eq!(from_base64("R2x5cGg=").unwrap(), b"Glyph");
        assert!(from_base64("R2 x").is_none() && photo("data:image/jpeg;base64,R2x5cGhz").is_none() && photo("https://example.com").is_none());
    }

    #[test]
    fn letters_on_a_colour_can_be_read() {
        assert_eq!(Rgba::hex(0x8b3dff).lettering(), Rgba::hex(0xffffff));
        assert_eq!(Rgba::hex(0xffd400).lettering(), Rgba::hex(0x1c0b02));
    }

    #[test]
    fn every_icon_can_be_drawn() {
        for d in crate::look::ICONS {
            assert!(icon(d).is_some(), "{d}");
        }
    }
}
