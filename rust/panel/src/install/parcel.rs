//! The app, packed: "GLYPHS02", the length of the list, the list, and each file by itself. It lies inside the installer.
use miniz_oxide::{deflate::compress_to_vec, inflate::decompress_to_vec_with_limit};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

const MAGIC: &[u8] = b"GLYPHS02";
const DAMAGED: &str = "This file is damaged. Download it again.";
/// Nothing in it is nearly this large.
const MOST: u64 = 200 << 20;

pub struct Item {
    pub path: String,
    pub size: u64,
    sha: String,
    from: usize,
    packed: usize,
}

pub struct Parcel {
    pub version: String,
    pub items: Vec<Item>,
    data: &'static [u8],
}

/// Cancelled, or something that can be told to the user.
#[derive(Debug, PartialEq)]
pub enum Trouble {
    Stopped,
    Said(String),
}
impl From<&str> for Trouble {
    fn from(s: &str) -> Self {
        Trouble::Said(s.into())
    }
}
impl From<std::io::Error> for Trouble {
    fn from(e: std::io::Error) -> Self {
        Trouble::Said(match e.kind() {
            std::io::ErrorKind::PermissionDenied => "Windows does not allow Glyphs to be put there. Choose another folder.".into(),
            _ => e.to_string(),
        })
    }
}

fn sha(b: &[u8]) -> String {
    Sha256::digest(b).iter().map(|b| format!("{b:02x}")).collect()
}

/// A path that stays inside the folder.
pub fn safe(path: &str) -> Option<PathBuf> {
    let parts: Vec<&str> = path.split(['/', '\\']).collect();
    let fine = !path.contains(':') && parts.iter().all(|p| !p.trim().is_empty() && *p != "." && *p != "..");
    fine.then(|| parts.iter().collect())
}

impl Parcel {
    pub fn read(data: &'static [u8]) -> Result<Parcel, Trouble> {
        let head = data.strip_prefix(MAGIC).and_then(|d| d.split_first_chunk::<4>()).ok_or(DAMAGED)?;
        let list = head.1.get(..u32::from_le_bytes(*head.0) as usize).ok_or(DAMAGED)?;
        let mut from = MAGIC.len() + 4 + list.len();
        let mut p = Parcel { version: String::new(), items: Vec::new(), data };
        for line in std::str::from_utf8(list).map_err(|_| DAMAGED)?.lines() {
            match line.split('\t').collect::<Vec<_>>()[..] {
                ["version", v] => p.version = v.into(),
                ["file", size, packed, sha, path] => {
                    let (size, packed) = (size.parse().map_err(|_| DAMAGED)?, packed.parse().map_err(|_| DAMAGED)?);
                    if size > MOST || safe(path).is_none() || data.len().saturating_sub(from) < packed {
                        return Err(DAMAGED.into());
                    }
                    p.items.push(Item { path: path.into(), size, sha: sha.into(), from, packed });
                    from += packed;
                }
                _ => return Err(DAMAGED.into()),
            }
        }
        Ok(p)
    }

    pub fn size(&self) -> u64 {
        self.items.iter().map(|i| i.size).sum()
    }

    /// `report` hears how much is done, 0 to 1, and says whether to go on.
    pub fn unpack(&self, folder: &Path, report: &mut dyn FnMut(f64) -> bool) -> Result<(), Trouble> {
        let (all, mut done) = (self.size().max(1) as f64, 0u64);
        for i in &self.items {
            let raw = decompress_to_vec_with_limit(&self.data[i.from..i.from + i.packed], i.size as usize).map_err(|_| DAMAGED)?;
            if raw.len() as u64 != i.size || sha(&raw) != i.sha {
                return Err(DAMAGED.into());
            }
            let to = folder.join(safe(&i.path).ok_or(DAMAGED)?);
            fs::create_dir_all(to.parent().unwrap_or(folder))?;
            let mut f = fs::File::create(to)?;
            for part in raw.chunks(1 << 20) {
                f.write_all(part)?;
                done += part.len() as u64;
                if !report(done as f64 / all) {
                    return Err(Trouble::Stopped);
                }
            }
        }
        Ok(())
    }

    /// How many of the files in the folder are missing, or not what they should be.
    pub fn broken(&self, folder: &Path, report: &mut dyn FnMut(f64) -> bool) -> Result<usize, Trouble> {
        let (all, mut done, mut n) = (self.size().max(1) as f64, 0, 0);
        for i in &self.items {
            n += safe(&i.path).and_then(|p| fs::read(folder.join(p)).ok()).is_none_or(|b| b.len() as u64 != i.size || sha(&b) != i.sha) as usize;
            done += i.size;
            if !report(done as f64 / all) {
                return Err(Trouble::Stopped);
            }
        }
        Ok(n)
    }
}

/// Packs a folder. Only used while the installer is being made.
pub fn pack(folder: &Path, version: &str) -> std::io::Result<Vec<u8>> {
    fn all(at: &Path, to: &mut Vec<PathBuf>) -> std::io::Result<()> {
        for e in fs::read_dir(at)? {
            let e = e?;
            if e.file_type()?.is_dir() { all(&e.path(), to)? } else { to.push(e.path()) }
        }
        Ok(())
    }
    let mut files = Vec::new();
    all(folder, &mut files)?;
    files.sort();
    let (mut list, mut body) = (format!("version\t{version}"), Vec::new());
    for f in files {
        let (raw, name) = (fs::read(&f)?, f.strip_prefix(folder).unwrap_or(&f).to_string_lossy().replace('\\', "/"));
        let packed = compress_to_vec(&raw, 9);
        list += &format!("\nfile\t{}\t{}\t{}\t{name}", raw.len(), packed.len(), sha(&raw));
        body.extend(packed);
    }
    Ok([MAGIC, &(list.len() as u32).to_le_bytes(), list.as_bytes(), &body].concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("glyphs-parcel-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("in/deep")).unwrap();
        fs::write(d.join("in/Glyphs.exe"), vec![7u8; 3 << 20]).unwrap();
        fs::write(d.join("in/deep/empty.txt"), "").unwrap();
        d
    }

    #[test]
    fn it_comes_out_as_it_went_in() {
        let d = folder("whole");
        let data: &'static [u8] = pack(&d.join("in"), "1.2.3").unwrap().leak();
        let p = Parcel::read(data).ok().unwrap();
        assert_eq!((p.version.as_str(), p.items.len(), p.size()), ("1.2.3", 2, 3 << 20));
        assert!(data.len() < 100_000);
        let (out, mut last) = (d.join("out"), 0.0);
        p.unpack(&out, &mut |v| { last = v; true }).unwrap();
        assert_eq!((last, p.broken(&out, &mut |_| true)), (1.0, Ok(0)));
        fs::write(out.join("Glyphs.exe"), "x").unwrap();
        fs::remove_file(out.join("deep/empty.txt")).unwrap();
        assert_eq!(p.broken(&out, &mut |_| true), Ok(2));
        assert_eq!(p.unpack(&out, &mut |_| false), Err(Trouble::Stopped));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_damaged_one_is_not_used() {
        let d = folder("damaged");
        let good = pack(&d.join("in"), "1").unwrap();
        assert!(Parcel::read(b"GLYPHS01").is_err() && Parcel::read(good[..good.len() - 1].to_vec().leak()).is_err());
        let mut bad = good.clone();
        *bad.last_mut().unwrap() ^= 255;
        let p = Parcel::read(bad.leak());
        assert!(p.is_err() || p.ok().unwrap().unpack(&d.join("out"), &mut |_| true).is_err());
        for path in ["../a", "C:/a", "/a", "a//b", "a/..", ""] {
            assert!(safe(path).is_none(), "{path}");
        }
        assert_eq!(safe("a\\b.txt"), Some(Path::new("a").join("b.txt")));
        fs::remove_dir_all(d).unwrap();
    }
}
