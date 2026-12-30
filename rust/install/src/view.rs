//! What the installer looks like: glass over flowing colour, as in the installer for Windows and on the website.
use crate::{
    paint::{Layer, Rect, Rgba},
    text::{Fit, Style, Type},
};
use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};

pub const W: f32 = 440.0;
pub const H: f32 = 520.0;
const INK: Rgba = Rgba::hex(0x8b3dff);
const CARD: Rect = Rect { x: 14.0, y: 14.0, w: W - 28.0, h: H - 28.0 };
const MAIN: Rect = Rect { x: W / 2.0 - 92.0, y: 392.0, w: 184.0, h: 46.0 };
const CLOSE: Rect = Rect { x: W - 64.0, y: 26.0, w: 36.0, h: 36.0 };
const LEAST: Rect = Rect { x: W - 106.0, y: 26.0, w: 36.0, h: 36.0 };
/// Close, minimise and the tick.
pub const ICONS: [&str; 3] = ["M5.5 5.5l9 9M14.5 5.5l-9 9", "M5 10.5h10", "M5 10.5l3.4 3.4L15 6.8"];

#[derive(Clone, PartialEq, Debug)]
pub enum Page {
    /// Which version there is and how large it is, once that is known.
    Ready { newest: Option<(String, u64)>, password: bool },
    Getting { done: u64, total: u64 },
    Putting { password: bool },
    Done { opens: bool },
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Part {
    Main,
    Close,
    Least,
}

pub fn sample(what: &str) -> Option<Page> {
    Some(match what {
        "ready" => Page::Ready { newest: Some(("1.2.3".into(), 88_700_000)), password: true },
        "getting" => Page::Getting { done: 41_000_000, total: 88_700_000 },
        "putting" => Page::Putting { password: true },
        "done" => Page::Done { opens: true },
        "failed" => Page::Failed("There is no connection to the internet, or something blocks it.".into()),
        _ => return None,
    })
}

struct Look {
    dark: bool,
    base: Rgba,
    glass: Rgba,
    text: Rgba,
    muted: Rgba,
    fill: Rgba,
    solid: Rgba,
    on_solid: Rgba,
    rim: [(f32, Rgba); 4],
}

fn look(dark: bool) -> Look {
    let (white, ink) = (|a: f32| Rgba::grey(255, a), |a: f32| Rgba::hex(0x101822).fade(a));
    if dark {
        Look {
            dark,
            base: Rgba::hex(0x0b0e15),
            glass: Rgba::hex(0x10141c).fade(0.5),
            text: Rgba::hex(0xf5f8fb),
            muted: Rgba::hex(0xd0d6e0),
            fill: white(0.1),
            solid: Rgba::hex(0xffffff),
            on_solid: Rgba::hex(0x10161d),
            rim: [(0.0, white(0.5)), (0.34, white(0.12)), (0.7, white(0.08)), (1.0, white(0.28))],
        }
    } else {
        Look {
            dark,
            base: Rgba::hex(0xe9ecf4),
            glass: white(0.62),
            text: Rgba::hex(0x10161d),
            muted: Rgba::hex(0x3c4654),
            fill: ink(0.08),
            solid: Rgba::hex(0x10161d),
            on_solid: Rgba::hex(0xffffff),
            rim: [(0.0, white(0.95)), (0.34, white(0.5)), (0.7, white(0.4)), (1.0, white(0.8))],
        }
    }
}

const fn style(size: f32, line: f32, weight: u16) -> Style {
    Style { size, line, weight }
}
/// Fast at first and then slower.
fn out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

pub struct View {
    letters: Type,
    logo: Pixmap,
    look: Look,
    system: String,
    page: Page,
    /// When this page came.
    since: f64,
    last: f64,
    /// How far the mouse is over each part, and how far each is pressed.
    over: [f32; 3],
    down: [f32; 3],
    pub mouse: Option<Part>,
    pub pressed: Option<Part>,
    /// What the line shows, which runs after what is true.
    line: f32,
    layer: Layer,
}

impl View {
    pub fn new(k: f32, dark: bool, system: &str, now: f64) -> Self {
        let logo = Pixmap::decode_png(include_bytes!("../icon.png")).expect("our own picture");
        Self {
            letters: Type::new(k),
            logo,
            look: look(dark),
            system: system.to_owned(),
            page: Page::Ready { newest: None, password: true },
            since: now,
            last: now,
            over: [0.0; 3],
            down: [0.0; 3],
            mouse: None,
            pressed: None,
            line: 0.0,
            layer: Layer::new(W, H, k),
        }
    }

    pub fn scale(&mut self, k: f32) {
        self.letters.scale(k);
        self.layer = Layer::new(W, H, k);
    }

    pub fn base(&self) -> Rgba {
        self.look.base
    }

    pub fn picture(&self) -> &Pixmap {
        &self.layer.px
    }

    pub fn page(&self) -> &Page {
        &self.page
    }

    pub fn show(&mut self, page: Page, now: f64) {
        // Numbers that change are not a new page.
        if std::mem::discriminant(&page) != std::mem::discriminant(&self.page) {
            self.since = now;
            if matches!(page, Page::Getting { .. }) {
                self.line = 0.0;
            }
        }
        self.page = page;
    }

    pub fn can(&self, part: Part) -> bool {
        match part {
            Part::Main => !matches!(self.page, Page::Getting { .. } | Page::Putting { .. }),
            // Nothing may be cut off while the system installs.
            Part::Close => !matches!(self.page, Page::Putting { .. }),
            Part::Least => true,
        }
    }

    pub fn at(&self, x: f32, y: f32) -> Option<Part> {
        [(Part::Main, MAIN), (Part::Close, CLOSE), (Part::Least, LEAST)].into_iter().find(|(p, r)| r.holds(x, y) && self.can(*p)).map(|(p, _)| p)
    }

    fn words(&self) -> (&str, String, &str) {
        let mb = |n: u64| n.div_ceil(1_000_000);
        match &self.page {
            Page::Ready { .. } => ("Glyphs", "It sees your screen and does things for you, with your own mouse and keyboard.".into(), "Install"),
            Page::Getting { done, total } => ("Installing", format!("{} of {} MB", mb(*done).min(mb(*total)), mb(*total)), ""),
            Page::Putting { password: true } => ("Installing", "Your system may ask for your password.".into(), ""),
            Page::Putting { password: false } => ("Installing", "Putting everything in its place.".into(), ""),
            Page::Done { opens: true } => ("Glyphs is ready", "It opens now. From then on, you find it among your apps.".into(), "Open Glyphs"),
            Page::Done { opens: false } => ("Glyphs is ready", "You find it among your apps.".into(), "Close"),
            Page::Failed(why) => ("That did not work", why.clone(), "Try again"),
        }
    }

    /// Colours that drift around behind the glass. They are drawn small and made larger, which also makes them soft.
    fn backdrop(&mut self, t: f32) {
        const S: u32 = 10;
        let (w, h) = (W as u32 / S, H as u32 / S);
        let strong = if self.look.dark { 0.85 } else { 0.55 };
        let clouds = [
            (0.22 + 0.10 * (t * 0.31).sin(), 0.14 + 0.08 * (t * 0.23).cos(), 0.46, INK, strong),
            (0.86 + 0.08 * (t * 0.27 + 2.0).sin(), 0.42 + 0.12 * (t * 0.19).sin(), 0.38, INK.turn(38.0, 1.0, 0.04), strong * 0.7),
            (0.34 + 0.14 * (t * 0.21 + 4.0).cos(), 0.94 + 0.06 * (t * 0.29).sin(), 0.44, INK.turn(-42.0, 0.9, 0.06), strong * 0.8),
        ];
        let mut small = Pixmap::new(w, h).expect("a size above zero");
        for (i, px) in small.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = ((i as u32 % w) as f32 / (w - 1) as f32, (i as u32 / w) as f32 / (h - 1) as f32);
            let mut c = self.look.base;
            for (cx, cy, r, ink, much) in clouds {
                let far = ((x - cx).powi(2) + ((y - cy) * H / W).powi(2)) / (r * r);
                c = c.mix(ink, (-far * 1.6).exp() * much);
            }
            *px = [(c.0 * 255.0) as u8, (c.1 * 255.0) as u8, (c.2 * 255.0) as u8, 255];
        }
        self.layer.px.fill(tiny_skia::Color::from_rgba(self.look.base.0, self.look.base.1, self.look.base.2, 1.0).unwrap_or(tiny_skia::Color::BLACK));
        let paint = PixmapPaint { quality: FilterQuality::Bicubic, ..Default::default() };
        // A little larger than the window, so that its own soft edge stays outside.
        let (sx, sy) = (self.layer.px.width() as f32 / (w - 2) as f32, self.layer.px.height() as f32 / (h - 2) as f32);
        self.layer.px.draw_pixmap(0, 0, small.as_ref(), &paint, Transform::from_scale(sx, sy).post_translate(-sx, -sy), None);
    }

    fn centred(&mut self, to: &mut Layer, words: &str, s: Style, width: f32, y: f32, c: Rgba) -> f32 {
        let (mut lines, mut line): (Vec<String>, String) = (Vec::new(), String::new());
        for w in words.split_whitespace() {
            let longer = if line.is_empty() { w.to_owned() } else { format!("{line} {w}") };
            if !line.is_empty() && self.letters.block(&longer, s, 4000.0, Fit::Wrap).w > width {
                lines.push(std::mem::replace(&mut line, w.to_owned()));
            } else {
                line = longer;
            }
        }
        lines.push(line);
        for (i, l) in lines.iter().enumerate() {
            let b = self.letters.block(l, s, width, Fit::End);
            self.letters.draw(to, &b, (W - b.w) / 2.0, y + i as f32 * s.line, c);
        }
        lines.len() as f32 * s.line
    }

    pub fn frame(&mut self, now: f64) -> &Pixmap {
        let step = ((now - self.last) as f32).clamp(0.0, 0.1);
        self.last = now;
        self.letters.tidy();
        let near = |v: &mut f32, to: f32, speed: f32| *v += (to - *v) * (1.0 - (-step * speed).exp());
        for (i, p) in [Part::Main, Part::Close, Part::Least].into_iter().enumerate() {
            let over = self.mouse == Some(p) && self.can(p);
            let down = over && self.pressed == Some(p);
            near(&mut self.over[i], over as u8 as f32, 16.0);
            near(&mut self.down[i], down as u8 as f32, 24.0);
        }
        let (age, t) = ((now - self.since) as f32, now as f32);
        self.backdrop(t);
        let k = self.layer.k;
        let mut to = std::mem::replace(&mut self.layer, Layer { px: Pixmap::new(1, 1).expect("one"), k });
        let (text, muted, fill, solid, on_solid) = (self.look.text, self.look.muted, self.look.fill, self.look.solid, self.look.on_solid);

        // ---- The glass
        to.round(CARD, 28.0, self.look.glass);
        let sheen = if self.look.dark { 0.09 } else { 0.4 };
        to.round_gradient(Rect { h: 110.0, ..CARD }, 28.0, (0.0, CARD.y), (0.0, CARD.y + 110.0), &[(0.0, Rgba::grey(255, sheen)), (1.0, Rgba::grey(255, 0.0))]);
        to.rim(CARD, 28.0, 1.0, &self.look.rim);

        // ---- Close and minimise
        for (i, r, d, p) in [(1, CLOSE, ICONS[0], Part::Close), (2, LEAST, ICONS[1], Part::Least)] {
            let r = r.inset(self.down[i] * 1.6);
            to.round(r, r.w / 2.0, fill.fade(0.6 + self.over[i]));
            to.icon(d, r.x + r.w / 2.0 - 9.0, r.y + r.h / 2.0 - 9.0, 18.0, text.fade(if self.can(p) { 1.0 } else { 0.35 }));
        }

        // ---- The icon, which floats, and sends out rings while something is going on
        let (cx, cy) = (W / 2.0, 138.0 + (t * 1.3).sin() * 3.0);
        let busy = matches!(self.page, Page::Getting { .. } | Page::Putting { .. });
        if busy {
            for i in 0..3 {
                let far = (t * 0.45 + i as f32 / 3.0).fract();
                to.ring(cx, cy, 46.0 + far * 40.0, 1.6, INK.mix(text, 0.35).fade((1.0 - far) * 0.6 * out(age * 2.0)));
            }
        }
        to.put_scaled(&self.logo, cx, cy, 104.0 * k / self.logo.width() as f32 * (0.9 + 0.1 * out(t * 1.8)), out(t * 3.0));
        if matches!(self.page, Page::Done { .. }) {
            let pop = out((age - 0.15) * 3.0);
            if pop > 0.0 {
                let (x, y) = (cx + 38.0, cy + 36.0);
                to.dot(x, y, 17.0 * pop, Rgba::hex(0x35c98f));
                to.icon(ICONS[2], x - 11.0 * pop, y - 11.0 * pop, 22.0 * pop, Rgba::hex(0x06281b));
            }
        }

        // ---- What it says. Each page comes from a little below.
        let mut say = Layer::new(W, H, k);
        let (title, words, button) = self.words();
        let (title, button) = (title.to_owned(), button.to_owned());
        self.centred(&mut say, &title, style(28.0, 36.0, 650), 360.0, 214.0, text);
        let high = self.centred(&mut say, &words, style(15.0, 22.0, 400), 320.0, 256.0, muted);
        match self.page.clone() {
            Page::Ready { newest, password } => {
                let label = format!("You're on {}", self.system);
                let b = self.letters.block(&label, style(14.5, 20.0, 600), 300.0, Fit::End);
                let chip = Rect { x: (W - b.w - 50.0) / 2.0, y: 256.0 + high + 22.0, w: b.w + 50.0, h: 38.0 };
                say.round(chip, 19.0, fill);
                say.dot(chip.x + 20.0, chip.y + 19.0, 4.5, INK.mix(Rgba::hex(0xffffff), if self.look.dark { 0.3 } else { 0.0 }));
                self.letters.draw(&mut say, &b, chip.x + 33.0, chip.y + 9.0, text);
                let foot = match (newest, password) {
                    (Some((v, n)), true) => format!("Version {v}, {} MB. Your system asks for your password.", n.div_ceil(1_000_000)),
                    (Some((v, n)), false) => format!("Version {v}, {} MB. No password needed.", n.div_ceil(1_000_000)),
                    (None, _) => String::new(),
                };
                self.centred(&mut say, &foot, style(13.0, 18.0, 400), 360.0, 456.0, muted);
            }
            Page::Getting { .. } | Page::Putting { .. } => {
                let part = if let Page::Getting { done, total } = self.page { done as f32 / total.max(1) as f32 } else { 1.0 };
                near(&mut self.line, part, 9.0);
                let track = Rect { x: W / 2.0 - 140.0, y: 256.0 + high + 30.0, w: 280.0, h: 8.0 };
                say.round(track, 4.0, fill);
                let ends = [(0.0, INK.turn(-30.0, 1.0, 0.06)), (1.0, INK.turn(20.0, 1.0, 0.1))];
                let there = Rect { w: (track.w * self.line).max(8.0), ..track };
                say.round_gradient(there, 4.0, (track.x, 0.0), (track.x + track.w, 0.0), &ends);
                if matches!(self.page, Page::Putting { .. }) {
                    // How long the system takes is not known, so a light runs along instead.
                    let x = track.x + (t * 0.7).fract() * (track.w + 80.0) - 80.0;
                    let (from, till) = (x.max(track.x), (x + 80.0).min(track.x + track.w));
                    if till - from > 8.0 {
                        let (none, light) = (Rgba::grey(255, 0.0), Rgba::grey(255, 0.65));
                        say.round_gradient(Rect { x: from, w: till - from, ..track }, 4.0, (x, 0.0), (x + 80.0, 0.0), &[(0.0, none), (0.5, light), (1.0, none)]);
                    }
                }
            }
            _ => {}
        }
        if !button.is_empty() {
            let r = MAIN.inset(self.down[0] * 1.8);
            say.round(r, r.h / 2.0, solid.mix(INK, self.over[0] * 0.22));
            let b = self.letters.block(&button, style(16.0, 22.0, 600), MAIN.w, Fit::End);
            self.letters.draw(&mut say, &b, (W - b.w) / 2.0, MAIN.y + 11.5, on_solid);
        }
        let come = out(age * 2.6);
        to.put(&say.px, 0.0, (1.0 - come) * 10.0, come);
        self.layer = to;
        &self.layer.px
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_can_be_drawn_and_pressed() {
        for dark in [true, false] {
            let mut v = View::new(1.0, dark, "openSUSE Tumbleweed with a very long name of 40", 0.0);
            for (i, what) in ["ready", "getting", "putting", "done", "failed"].into_iter().enumerate() {
                v.show(sample(what).unwrap(), i as f64);
                assert_eq!(v.frame(i as f64 + 0.8).data()[3], 255);
                let busy = matches!(what, "getting" | "putting");
                assert_eq!(v.at(W / 2.0, 410.0), (!busy).then_some(Part::Main));
                assert_eq!(v.at(W - 46.0, 44.0), (what != "putting").then_some(Part::Close));
                assert_eq!(v.at(W - 88.0, 44.0), Some(Part::Least));
                assert_eq!(v.at(100.0, 300.0), None);
            }
        }
    }
}
