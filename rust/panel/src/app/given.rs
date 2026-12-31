//! Reads what the user hands over. A file can come from anywhere, so a program of its own does it that may write nowhere,
//! starts nothing and ends right after (`glyphs-panel read`).
use crate::{
    mind::{
        js::{first, len, re},
        story::Given,
    },
    wire::{base64, unbase64},
};
use std::{borrow::Cow, collections::BTreeMap, fmt::Write};

/// `TEXT` is counted in letters, the others in bytes.
const MOST: usize = 25_000_000;
const PDF: usize = 10_000_000;
const TEXT: usize = 100_000;
/// A few kilobytes can unpack to gigabytes.
const UNPACKED: usize = 30_000_000;
const CUT: &str = "\n[The file goes on, but this is all there was room for.]";

pub fn too_big(name: &str) -> String {
    format!("“{name}” is too big. {} MB is the most.", MOST / 1_000_000)
}
pub fn not_opened(name: &str) -> String {
    format!("“{name}” could not be opened. If it is a folder, give Glyphs the files in it.")
}

// ---- Plain text -----------------------------------------------------------------------------------------------------

/// The signs that Windows has where others have none.
const WINDOWS: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

/// Text in whatever encoding it was saved. None when it is something else.
pub fn decode(b: &[u8]) -> Option<String> {
    let wide = |of: fn([u8; 2]) -> u16| {
        let odd = (b.len() % 2 == 1).then_some('\u{fffd}');
        char::decode_utf16(b[2..].as_chunks::<2>().0.iter().map(|p| of(*p))).map(|c| c.unwrap_or('\u{fffd}')).chain(odd).collect::<String>()
    };
    let text = match b {
        [0xff, 0xfe, ..] => wide(u16::from_le_bytes),
        [0xfe, 0xff, ..] => wide(u16::from_be_bytes),
        _ => match std::str::from_utf8(b) {
            Ok(t) => t.trim_start_matches('\u{feff}').to_owned(),
            Err(_) => b.iter().map(|&c| if (0x80..0xa0).contains(&c) { WINDOWS[c as usize - 0x80] } else { c as char }).collect(),
        },
    };
    // Colour codes in logs begin with 1b, and those are fine.
    let odd = text.chars().filter(|c| matches!(c, '\0'..='\x08' | '\x0e'..='\x1a' | '\x1c'..='\x1f' | '\u{fffd}')).count();
    (odd <= len(&text) / 200).then_some(text)
}

// ---- Office files: a zip with XML in it -------------------------------------------------------------------------------

struct Zip<'a>(&'a [u8], BTreeMap<String, (u16, usize, usize)>);

impl<'a> Zip<'a> {
    fn n<const N: usize>(b: &[u8], at: usize) -> Option<usize> {
        b.get(at..at.checked_add(N)?).map(|b| b.iter().rev().fold(0, |n, &x| n << 8 | x as usize))
    }

    fn open(b: &'a [u8]) -> Option<Zip<'a>> {
        let end = (0..=b.len().checked_sub(22)?).rev().find(|&i| b[i..].starts_with(b"PK\x05\x06"))?;
        let (mut at, mut all) = (Self::n::<4>(b, end + 16)?, BTreeMap::new());
        for _ in 0..Self::n::<2>(b, end + 10)? {
            if !b.get(at..)?.starts_with(b"PK\x01\x02") {
                break;
            }
            let [name, extra, about] = [28, 30, 32].map(|i| Self::n::<2>(b, at + i));
            let name = name?;
            let what = (Self::n::<2>(b, at + 10)? as u16, Self::n::<4>(b, at + 20)?, Self::n::<4>(b, at + 42)?);
            all.insert(String::from_utf8_lossy(b.get(at + 46..at + 46 + name)?).into_owned(), what);
            at += 46 + name + extra? + about?;
        }
        Some(Zip(b, all))
    }

    /// None when it cannot be unpacked. What is not there is empty.
    fn read(&self, name: &str) -> Option<String> {
        let Some(&(how, size, start)) = self.1.get(name) else { return Some(String::new()) };
        let from = start + 30 + Self::n::<2>(self.0, start + 26)? + Self::n::<2>(self.0, start + 28)?;
        let data = self.0.get(from..from.checked_add(size)?)?;
        let data = if how == 0 { Cow::Borrowed(data) } else { miniz_oxide::inflate::decompress_to_vec_with_limit(data, UNPACKED).ok()?.into() };
        Some(String::from_utf8_lossy(&data).into_owned())
    }

    /// slide2 comes before slide10.
    fn numbered(&self, begin: &str) -> Vec<&str> {
        let n = |k: &str| k.strip_prefix(begin)?.strip_suffix(".xml")?.parse::<u32>().ok();
        let mut all: Vec<(u32, &str)> = self.1.keys().filter_map(|k| Some((n(k)?, k.as_str()))).collect();
        all.sort_unstable();
        all.into_iter().map(|k| k.1).collect()
    }
}

/// The text of some XML, without its marks.
fn plain(xml: &str) -> String {
    let bare = re!(r"<[^>]*>").put_all(xml, "");
    re!(r"&(?:#x[\da-f]{1,6}|#\d{1,7}|\w+);", "gi").put_each(&bare, |all| {
        let name = &all[1..all.len() - 1];
        let code = match name.strip_prefix('#') {
            Some(n) => n.strip_prefix(['x', 'X']).map_or_else(|| n.parse(), |n| u32::from_str_radix(n, 16)),
            None => {
                let known = [("amp", "&"), ("lt", "<"), ("gt", ">"), ("quot", "\""), ("apos", "'")];
                return known.iter().find(|k| k.0 == name).map_or(all, |k| k.1).into();
            }
        };
        code.ok().and_then(char::from_u32).map_or(String::new(), Into::into)
    })
}

/// Without line breaks of its own, XML only has those we put in for the ends of paragraphs.
fn paragraphs(xml: &str) -> String {
    let x = xml.replace(['\r', '\n'], "");
    let x = re!(r"<w:(delText|instrText)\b[^>]*>[^<]*<\/w:\1>").put_all(&x, "");
    let x = re!(r"<(?:w:tab|text:tab)\/>").put_all(&x, "\t");
    let x = re!(r"<(?:w:br|a:br|text:line-break)\b[^>]*>|<\/(?:w:p|a:p|text:p|text:h)>").put_all(&x, "\n");
    plain(&x).trim().into()
}

/// Which column "C12" is in, from 0.
fn column(cell: &str) -> Option<usize> {
    let letters = cell.trim_end_matches(|c: char| c.is_ascii_digit());
    ((1..=3).contains(&letters.len()) && letters.len() < cell.len()).then(|| letters.bytes().fold(0, |n, c| n * 26 + (c.saturating_sub(64)) as usize) - 1)
}

/// The insides of every `<tag …>…</tag>`, with what its head says. These files can be long, so nothing is looked at twice.
fn each<'a>(xml: &'a str, tag: &str) -> Vec<(&'a str, &'a str)> {
    let (open, close, mut out, mut at) = (format!("<{tag}"), format!("</{tag}>"), Vec::new(), 0);
    while let Some(i) = xml[at..].find(&open) {
        let from = at + i + open.len();
        let Some(head) = xml[from..].find('>') else { break };
        at = from + head + 1;
        let about = &xml[from..from + head];
        if !about.is_empty() && !about.starts_with([' ', '/']) {
            continue;
        }
        if let Some(about) = about.strip_suffix('/') {
            out.push((about, ""));
            continue;
        }
        let Some(end) = xml[at..].find(&close) else { break };
        out.push((about, &xml[at..at + end]));
        at += end + close.len();
    }
    out
}

fn sheet(xml: &str, shared: &[String]) -> String {
    let row = |row: &str| {
        let mut cells: Vec<String> = Vec::new();
        for (about, inside) in each(row, "c") {
            let value = plain(["v", "is"].iter().find_map(|t| each(inside, t).first().map(|e| e.1)).unwrap_or_default());
            let of = |key: &str| about.split_once(&format!(" {key}=\"")).and_then(|(_, r)| r.split('"').next()).unwrap_or_default();
            let at = column(of("r")).filter(|c| *c < 20_000).unwrap_or(cells.len());
            if cells.len() <= at {
                cells.resize(at + 1, String::new());
            }
            cells[at] = if of("t") == "s" { value.parse().ok().and_then(|i: usize| shared.get(i).cloned()).unwrap_or_default() } else { value };
        }
        cells.join("\t")
    };
    each(xml, "row").into_iter().map(|r| row(r.1)).collect::<Vec<_>>().join("\n")
}

fn office(b: &[u8]) -> Option<String> {
    let z = Zip::open(b)?;
    let has = |n: &str| z.1.contains_key(n);
    let all = |word: &str, begin: &str, how: &dyn Fn(&str) -> String| {
        let mut out = String::new();
        for (i, n) in z.numbered(begin).into_iter().enumerate() {
            let _ = write!(out, "{}{word} {}\n{}", if i > 0 { "\n\n" } else { "" }, i + 1, how(&z.read(n)?));
        }
        Some(out)
    };
    if has("word/document.xml") {
        return z.read("word/document.xml").map(|x| paragraphs(&x));
    }
    if has("ppt/presentation.xml") {
        return all("Slide", "ppt/slides/slide", &paragraphs);
    }
    if has("xl/workbook.xml") {
        let shared: Vec<String> = each(&z.read("xl/sharedStrings.xml")?, "si").into_iter().map(|s| plain(s.1)).collect();
        return all("Sheet", "xl/worksheets/sheet", &|x| sheet(x, &shared));
    }
    if has("mimetype") && has("content.xml") { z.read("content.xml").map(|x| paragraphs(&x)) } else { None }
}

/// The words in a file, if it has any.
fn words(name: &str, b: &[u8]) -> Result<String, String> {
    let text = if b.starts_with(b"PK") { office(b) } else { decode(b) };
    let text = text.ok_or_else(|| format!("Glyphs cannot read “{name}”. Text, Word, Excel, PowerPoint, PDF and pictures work."))?;
    if text.trim().is_empty() {
        return Err(format!("There is no text in “{name}”."));
    }
    Ok(if len(&text) > TEXT { format!("{}{CUT}", first(&text, TEXT)) } else { text })
}

// ---- All of it ------------------------------------------------------------------------------------------------------

/// A picture so large that none of its sides is longer than this, as a JPEG on white.
pub type Painter = dyn Fn(&[u8], u32, u8) -> Option<Vec<u8>>;

const PICTURES: &str = r"\.(png|jpe?g|jfif|gif|webp|bmp|ico|avif|tiff?|hei[cf])$";

pub fn read(name: &str, b: &[u8], paint: &Painter) -> Result<Given, String> {
    if b.len() > MOST {
        return Err(too_big(name));
    }
    if re!(PICTURES, "i").is(name) {
        let of = |most, quality| paint(b, most, quality).map(|j| format!("data:image/jpeg;base64,{}", base64(&j)));
        let (Some(image), Some(thumb)) = (of(1920, 90), of(96, 80)) else {
            return Err(format!("Glyphs cannot open the picture “{name}”. Save it as JPG or PNG and try again."));
        };
        return Ok(Given::Image { name: name.into(), image, thumb });
    }
    if b.is_empty() {
        return Err(format!("“{name}” is empty."));
    }
    if !b.starts_with(b"%PDF-") {
        return Ok(Given::Text { name: name.into(), text: words(name, b)? });
    }
    if b.len() > PDF {
        return Err(format!("“{name}” is too big. {} MB is the most for a PDF.", PDF / 1_000_000));
    }
    if b.windows(8).any(|w| w == b"/Encrypt") {
        return Err(format!("“{name}” is protected, so Glyphs cannot read it."));
    }
    Ok(Given::Pdf { name: name.into(), pdf: base64(b) })
}

/// What `glyphs-panel read` does: the name on one line and the file on the next, and then what is in it, or why not.
pub fn run(paint: &Painter) -> Result<(), String> {
    let mut lines = std::io::stdin().lines().map_while(Result::ok);
    let (name, data) = (lines.next().unwrap_or_default(), lines.next().unwrap_or_default());
    println!("{}", match read(&name, &unbase64(&data), paint) {
        Ok(g) => serde_json::json!({ "given": g }),
        Err(why) => serde_json::json!({ "error": why }),
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A zip as Office writes it, half packed and half stored.
    fn zip(files: &[(&str, &str)]) -> Vec<u8> {
        let (mut out, mut list) = (Vec::new(), Vec::new());
        for (i, (name, text)) in files.iter().enumerate() {
            let data = if i % 2 == 0 { miniz_oxide::deflate::compress_to_vec(text.as_bytes(), 6) } else { text.as_bytes().to_vec() };
            let (mut head, mut entry) = (vec![0; 30], vec![0; 46]);
            head[..4].copy_from_slice(b"PK\x03\x04");
            head[26] = name.len() as u8;
            entry[..4].copy_from_slice(b"PK\x01\x02");
            entry[10] = if i % 2 == 0 { 8 } else { 0 };
            entry[20..24].copy_from_slice(&(data.len() as u32).to_le_bytes());
            entry[28] = name.len() as u8;
            entry[42..46].copy_from_slice(&(out.len() as u32).to_le_bytes());
            out.extend([&head, name.as_bytes(), &data].concat());
            list.extend([&entry, name.as_bytes()].concat());
        }
        let mut end = vec![0; 22];
        end[..4].copy_from_slice(b"PK\x05\x06");
        end[10] = files.len() as u8;
        end[16..20].copy_from_slice(&(out.len() as u32).to_le_bytes());
        [out, list, end].concat()
    }

    fn no(_: &[u8], _: u32, _: u8) -> Option<Vec<u8>> {
        None
    }

    #[test]
    fn text_is_read_in_every_usual_encoding() {
        for (b, want) in [
            ("Käse, 12 €".as_bytes(), "Käse, 12 €"),
            (&[0xef, 0xbb, 0xbf, 0x61], "a"),
            (&[0xff, 0xfe, 0x61, 0, 0xe4, 0], "aä"),
            (&[0xfe, 0xff, 0, 0x61], "a"),
            (&[0x4b, 0xe4, 0x73, 0x65, 0x80], "Käse€"),
            (b"\x1b[31mred\x1b[0m", "\x1b[31mred\x1b[0m"),
        ] {
            assert_eq!(decode(b).as_deref(), Some(want));
        }
        assert!(words("long.txt", "x".repeat(TEXT + 5).as_bytes()).unwrap().contains("x\n[The file goes on"));
    }

    #[test]
    fn what_cannot_be_read_is_refused_in_plain_words() {
        let noise: Vec<u8> = (0..4000usize).map(|i| ((i * 7919 + (i >> 3)) % 256) as u8).collect();
        let bomb = zip(&[("word/document.xml", &" ".repeat(60_000_000))]);
        for (name, b, says) in [
            ("song.mp3", &noise[..], "cannot read “song.mp3”"),
            ("blank.txt", b" \n ", "no text"),
            ("none.txt", b"", "is empty"),
            ("stuff.zip", &zip(&[("a.txt", "hello")]), "cannot read"),
            ("broken.docx", b"PK\x03\x04 but nothing more", "cannot read"),
            ("bomb.docx", &bomb, "cannot read"),
            ("cat.png", b"no picture", "cannot open the picture"),
            ("a.pdf", b"%PDF-1.7 /Encrypt 5 0 R", "is protected"),
        ] {
            assert!(read(name, b, &no).unwrap_err().contains(says), "{name}");
        }
        assert_eq!(read("a.pdf", b"%PDF-1.7", &no), Ok(Given::Pdf { name: "a.pdf".into(), pdf: base64(b"%PDF-1.7") }));
        assert!(matches!(read("a.JPG", b"x", &|_, most, _| Some(vec![most as u8])), Ok(Given::Image { .. })));
    }

    #[test]
    fn office_files_give_their_words() {
        let docx = zip(&[
            ("word/styles.xml", "<x/>"),
            ("word/document.xml", "<w:p><w:tabs><w:tab w:val=\"left\"/></w:tabs><w:t>Tom &amp; Jerry&#8217;s</w:t><w:tab/><w:t>list</w:t><w:delText>gone</w:delText></w:p>\n<w:p><w:t>milk</w:t><w:br/><w:t>eggs</w:t></w:p>"),
        ]);
        assert_eq!(words("a.docx", &docx).unwrap(), "Tom & Jerry’s\tlist\nmilk\neggs");
        let slide = |t: &str| format!("<p:sld><a:p><a:t>{t}</a:t></a:p></p:sld>");
        let pptx = zip(&[("ppt/presentation.xml", ""), ("ppt/slides/slide10.xml", &slide("last")), ("ppt/slides/slide2.xml", &slide("second")), ("ppt/slides/slide1.xml", &slide("first"))]);
        assert_eq!(words("a.pptx", &pptx).unwrap(), "Slide 1\nfirst\n\nSlide 2\nsecond\n\nSlide 3\nlast");
        let xlsx = zip(&[
            ("xl/workbook.xml", ""),
            ("xl/sharedStrings.xml", "<sst><si><t>Name</t></si><si><r><t>An</t></r><r><t>na</t></r></si></sst>"),
            ("xl/worksheets/sheet1.xml", "<cols><col/></cols><row r=\"1\"><c r=\"A1\" t=\"s\"><v>0</v></c><c r=\"B1\"/><c r=\"C1\"><f>1</f><v>12.5</v></c></row><row r=\"2\"><c r=\"A2\" t=\"s\"><v>1</v></c><c r=\"C2\" t=\"inlineStr\"><is><t>x</t></is></c></row>"),
        ]);
        assert_eq!(words("a.xlsx", &xlsx).unwrap(), "Sheet 1\nName\t\t12.5\nAnna\t\tx");
        let odt = zip(&[("mimetype", "x"), ("content.xml", "<text:h>Title</text:h><text:p>One<text:tab/>two</text:p>")]);
        assert_eq!(words("a.odt", &odt).unwrap(), "Title\nOne\ttwo");
    }
}
