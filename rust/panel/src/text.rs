//! Text: which letters go where, and how they look.
use crate::paint::{Layer, Rgba};
use cosmic_text::{
    Attrs, Buffer, CacheKey, Ellipsize, EllipsizeHeightLimit, Family, FontSystem, Metrics, Shaping, SwashCache, SwashContent, Weight, Wrap, fontdb,
};
use std::{collections::HashMap, rc::Rc, sync::Arc};

pub const FONT: &str = "Instrument Sans";
static FILE: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/font.ttf"));

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fit {
    Wrap,
    /// One line that ends in "…"
    End,
    /// One line that starts with "…", so that the newest words are always there.
    Start,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Style {
    pub size: f32,
    pub line: f32,
    pub weight: u16,
}

struct Letter {
    key: CacheKey,
    x: i32,
    y: i32,
    word: usize,
}

/// Text that knows where its letters go. All numbers but `w` and `h` are pixels.
pub struct Block {
    pub w: f32,
    pub h: f32,
    letters: Vec<Letter>,
    /// For each place between two letters: the byte, and where the caret stands.
    stops: Vec<(usize, f32, f32)>,
}

impl Block {
    /// Where the caret stands before this byte.
    pub fn caret(&self, byte: usize) -> (f32, f32) {
        self.stops.iter().rev().find(|s| s.0 <= byte).map_or((0.0, 0.0), |s| (s.1, s.2))
    }
    /// What lies behind the text from one byte to another: left, top and right of each line.
    pub fn marks(&self, from: usize, till: usize) -> Vec<(f32, f32, f32)> {
        let mut rows: Vec<(f32, f32, f32)> = Vec::new();
        for &(_, x, y) in self.stops.iter().filter(|s| s.0 >= from && s.0 <= till) {
            match rows.last_mut() {
                Some(r) if r.1 == y => (r.0, r.2) = (r.0.min(x), r.2.max(x)),
                _ => rows.push((x, y, x)),
            }
        }
        rows.retain(|r| r.2 - r.0 > 0.4);
        rows
    }
    /// The byte nearest to a place.
    pub fn byte(&self, x: f32, y: f32, line: f32) -> usize {
        let row = (y / line).floor().max(0.0) * line;
        let last = self.stops.last().map_or(0.0, |s| s.2);
        let row = row.min(last);
        self.stops.iter().filter(|s| (s.2 - row).abs() < 1.0).min_by(|a, b| (a.1 - x).abs().total_cmp(&(b.1 - x).abs())).map_or(0, |s| s.0)
    }
}

type Key = (String, u32, u32, u16, i32, u8);

pub struct Type {
    fonts: FontSystem,
    shapes: SwashCache,
    /// The fonts of the system are only looked at once a letter turns up that ours does not have.
    all: bool,
    known: HashMap<Key, (Rc<Block>, u32)>,
    turn: u32,
    pub k: f32,
}

impl Type {
    pub fn new(k: f32) -> Self {
        let mut db = fontdb::Database::new();
        db.load_font_source(fontdb::Source::Binary(Arc::new(FILE)));
        db.set_sans_serif_family(FONT);
        Self { fonts: FontSystem::new_with_locale_and_db("en-US".into(), db), shapes: SwashCache::new(), all: false, known: HashMap::new(), turn: 0, k }
    }

    pub fn scale(&mut self, k: f32) {
        if self.k != k {
            self.k = k;
            self.known.clear();
            self.shapes = SwashCache::new();
        }
    }

    /// Forgets what was not needed for a while.
    pub fn tidy(&mut self) {
        self.turn += 1;
        let turn = self.turn;
        self.known.retain(|_, v| turn - v.1 < 240);
        if self.shapes.image_cache.len() > 1500 {
            self.shapes = SwashCache::new();
        }
    }

    pub fn block(&mut self, text: &str, s: Style, width: f32, fit: Fit) -> Rc<Block> {
        let key = (text.to_owned(), s.size.to_bits(), s.line.to_bits(), s.weight, (width * 4.0) as i32, fit as u8);
        let turn = self.turn;
        if let Some(b) = self.known.get_mut(&key) {
            b.1 = turn;
            return b.0.clone();
        }
        let mut block = self.shape(text, s, width, fit);
        if !self.all && block.letters.iter().any(|l| l.key.glyph_id == 0) {
            self.all = true;
            self.fonts.db_mut().load_system_fonts();
            block = self.shape(text, s, width, fit);
        }
        let block = Rc::new(block);
        self.known.insert(key, (block.clone(), turn));
        block
    }

    fn shape(&mut self, text: &str, s: Style, width: f32, fit: Fit) -> Block {
        let k = self.k;
        let mut b = Buffer::new(&mut self.fonts, Metrics::new(s.size * k, s.line * k));
        b.set_wrap(if fit == Fit::Wrap { Wrap::WordOrGlyph } else { Wrap::None });
        b.set_ellipsize(match fit {
            Fit::Wrap => Ellipsize::None,
            Fit::End => Ellipsize::End(EllipsizeHeightLimit::Lines(1)),
            Fit::Start => Ellipsize::Start(EllipsizeHeightLimit::Lines(1)),
        });
        // Rounding must never push the last word of a line that fits onto the next one.
        b.set_size(Some((width * k).ceil() + 0.5), None);
        let attrs = Attrs::new().family(Family::Name(FONT)).weight(Weight(s.weight));
        let shown = if fit == Fit::Wrap { text.to_owned() } else { text.replace(['\n', '\r'], " ") };
        b.set_text(&shown, &attrs, Shaping::Advanced, None);
        b.shape_until_scroll(&mut self.fonts, false);
        let starts: Vec<usize> = std::iter::once(0).chain(shown.match_indices('\n').map(|(i, _)| i + 1)).collect();
        let (mut letters, mut stops) = (Vec::new(), Vec::new());
        let (mut w, mut h) = (0f32, 0f32);
        // Words are counted over the whole text, so that new ones can come in one after the other.
        let mut word_at = vec![0usize; shown.len() + 1];
        let (mut n, mut inside) = (0, false);
        for (i, c) in shown.char_indices() {
            if c.is_whitespace() {
                inside = false;
            } else if !inside {
                inside = true;
                n += 1;
            }
            word_at[i..i + c.len_utf8()].fill(n.max(1) - 1);
        }
        for run in b.layout_runs() {
            let base = starts.get(run.line_i).copied().unwrap_or(0);
            w = w.max(run.line_w);
            h = h.max(run.line_top + s.line * k);
            stops.push((base + run.glyphs.first().map_or(0, |g| g.start), 0.0, run.line_top / k));
            for g in run.glyphs {
                let p = g.physical((0.0, run.line_y), 1.0);
                letters.push(Letter { key: p.cache_key, x: p.x, y: p.y, word: word_at.get(base + g.start).copied().unwrap_or(0) });
                stops.push((base + g.end, (g.x + g.w) / k, run.line_top / k));
            }
        }
        Block { w: w / k, h: (h / k).max(s.line), letters, stops }
    }

    pub fn draw(&mut self, to: &mut Layer, b: &Block, x: f32, y: f32, c: Rgba) {
        self.draw_by(to, b, x, y, |_| c, |_| (1.0, 0.0));
    }

    /// The colour may depend on the place across (in units), and how solid and how low a word is on the word.
    pub fn draw_by(&mut self, to: &mut Layer, b: &Block, x: f32, y: f32, colour: impl Fn(f32) -> Rgba, word: impl Fn(usize) -> (f32, f32)) {
        let k = self.k;
        let (ox, oy) = ((x * k).round() as i32, (y * k).round() as i32);
        for l in &b.letters {
            let (solid, low) = word(l.word);
            if solid <= 0.0 {
                continue;
            }
            let Some(image) = self.shapes.get_image(&mut self.fonts, l.key) else { continue };
            let (w, h) = (image.placement.width as i32, image.placement.height as i32);
            let (px, py) = (ox + l.x + image.placement.left, oy + l.y - image.placement.top + (low * k).round() as i32);
            match image.content {
                SwashContent::Mask => to.stamp(&image.data, w, h, px, py, |at| colour(at as f32 / k).fade(solid)),
                SwashContent::Color => to.stamp_colours(&image.data, w, h, px, py, solid),
                SwashContent::SubpixelMask => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const S: Style = Style { size: 14.0, line: 20.0, weight: 400 };

    #[test]
    fn text_wraps_and_shortens() {
        let mut t = Type::new(1.0);
        let one = t.block("Hello there", S, 400.0, Fit::Wrap);
        assert!(one.w > 60.0 && one.w < 90.0 && one.h == 20.0 && one.letters.last().unwrap().word == 1, "{} {}", one.w, one.h);
        assert_eq!(t.block("Hello there", S, one.w, Fit::Wrap).h, 20.0);
        assert_eq!(t.block("Hello there", S, 50.0, Fit::Wrap).h, 40.0);
        let short = t.block("A very long line that does not fit in here", S, 90.0, Fit::End);
        assert!(short.h == 20.0 && short.w <= 91.0, "{}", short.w);
        assert!(!t.all, "our own font has all of these letters");
    }

    #[test]
    fn heavier_text_is_wider() {
        let mut t = Type::new(2.0);
        let (thin, thick) = (t.block("Write the message", S, 400.0, Fit::Wrap).w, t.block("Write the message", Style { weight: 700, ..S }, 400.0, Fit::Wrap).w);
        assert!(thick > thin * 1.02, "{thin} {thick}");
    }

    #[test]
    fn the_caret_finds_its_place() {
        let mut t = Type::new(1.0);
        let b = t.block("one two\nthree", S, 400.0, Fit::Wrap);
        assert_eq!(b.caret(0), (0.0, 0.0));
        assert!(b.caret(3).0 > 15.0);
        assert_eq!(b.caret(8), (0.0, 20.0));
        assert_eq!(b.byte(b.caret(5).0 + 1.0, 5.0, 20.0), 5);
        assert_eq!(b.byte(500.0, 30.0, 20.0), 13);
        let m = b.marks(4, 13);
        assert!(m.len() == 2 && m[0].0 == b.caret(4).0 && m[1].0 == 0.0 && m[1].1 == 20.0, "{m:?}");
    }
}
