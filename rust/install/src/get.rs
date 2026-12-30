//! Finds the newest version and downloads the file for this system.
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

const REPO: &str = match option_env!("GLYPHS_REPO") {
    Some(r) => r,
    None => "LatinaLover67/glyphs",
};

#[derive(Clone, Debug)]
pub enum Source {
    Web(String),
    Folder(PathBuf),
}

#[derive(Clone, Debug)]
pub struct Package {
    pub version: String,
    pub name: String,
    pub size: u64,
    pub sha256: String,
}

impl Source {
    pub fn newest() -> Self {
        Self::Web(format!("https://github.com/{REPO}/releases/latest/download"))
    }

    fn open(&self, name: &str) -> Result<Box<dyn Read>, String> {
        match self {
            Self::Folder(dir) => File::open(dir.join(name)).map(|f| Box::new(f) as Box<dyn Read>).map_err(|e| format!("{name}: {e}")),
            Self::Web(base) => {
                let agent: ureq::Agent = ureq::Agent::config_builder()
                    .https_only(true)
                    .timeout_connect(Some(Duration::from_secs(20)))
                    .timeout_recv_response(Some(Duration::from_secs(30)))
                    .user_agent("glyphs-install")
                    .build()
                    .into();
                match agent.get(format!("{base}/{name}")).call() {
                    Ok(r) => Ok(Box::new(r.into_body().into_reader())),
                    Err(ureq::Error::StatusCode(404)) => Err("There is no version of Glyphs for this system right now.".into()),
                    Err(ureq::Error::StatusCode(n)) => Err(format!("The download page answered with error {n}. Try again in a minute.")),
                    Err(_) => Err("There is no connection to the internet, or something blocks it.".into()),
                }
            }
        }
    }

    pub fn find(&self, key: &str) -> Result<Package, String> {
        let mut text = String::new();
        self.open("latest.json")?.take(1 << 20).read_to_string(&mut text).map_err(|_| "The list of versions did not arrive.")?;
        read(&text, key)
    }

    /// Downloads it into a folder and checks its fingerprint.
    pub fn get(&self, p: &Package, into: &Path, tell: &mut dyn FnMut(u64) -> bool) -> Result<PathBuf, String> {
        let to = into.join(&p.name);
        let mut file = File::create(&to).map_err(|e| format!("The download could not be saved: {e}"))?;
        let (mut from, mut sum, mut done, mut part) = (self.open(&p.name)?, Sha256::new(), 0u64, vec![0u8; 1 << 16]);
        loop {
            let n = from.read(&mut part).map_err(|_| "The download was cut off.")?;
            if n == 0 {
                break;
            }
            done += n as u64;
            if done > p.size {
                break;
            }
            sum.update(&part[..n]);
            file.write_all(&part[..n]).map_err(|e| format!("The download could not be saved: {e}"))?;
            if !tell(done) {
                return Err("It was given up.".into());
            }
        }
        let is: String = sum.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if done != p.size || is != p.sha256 {
            std::fs::remove_file(&to).ok();
            return Err("What arrived is not the file it should be, so it was not installed.".into());
        }
        Ok(to)
    }
}

fn read(text: &str, key: &str) -> Result<Package, String> {
    let all: serde_json::Value = serde_json::from_str(text).map_err(|_| "The list of versions cannot be read.")?;
    let f = &all["files"][key];
    let words = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_owned();
    let p = Package { version: words(&all["version"]), name: words(&f["name"]), size: f["size"].as_u64().unwrap_or(0), sha256: words(&f["sha256"]) };
    // It becomes a file name and part of a command, so it may only be made of harmless letters.
    let plain = p.name.starts_with("Glyphs-linux-") && p.name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
    if !plain || p.sha256.len() != 64 || !p.sha256.bytes().all(|b| b.is_ascii_hexdigit()) || !(1..1 << 30).contains(&p.size) {
        return Err("There is no version of Glyphs for this system right now.".into());
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_right_file_is_taken() {
        let dir = std::env::temp_dir().join(format!("glyphs-get-{}", std::process::id()));
        let into = dir.join("into");
        std::fs::create_dir_all(&into).unwrap();
        std::fs::write(dir.join("Glyphs-linux-x64.deb"), "hello").unwrap();
        let list = |sha: &str, name: &str| format!(r#"{{"version":"1.2.3","files":{{"linux-x64-deb":{{"name":"{name}","size":5,"sha256":"{sha}"}}}}}}"#);
        let right = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
        let from = Source::Folder(dir.clone());
        std::fs::write(dir.join("latest.json"), list(right, "Glyphs-linux-x64.deb")).unwrap();
        let p = from.find("linux-x64-deb").unwrap();
        assert_eq!(p.version, "1.2.3");
        let mut seen = 0;
        assert_eq!(std::fs::read(from.get(&p, &into, &mut |n| { seen = n; true }).unwrap()).unwrap(), b"hello");
        assert_eq!(seen, 5);
        assert!(from.find("linux-x64-rpm").is_err());
        let other = Package { sha256: "0".repeat(64), ..p.clone() };
        assert!(from.get(&other, &into, &mut |_| true).is_err() && !into.join("Glyphs-linux-x64.deb").exists());
        let longer = Package { size: 4, ..p };
        assert!(from.get(&longer, &into, &mut |_| true).is_err());
        for name in ["../x", "Glyphs-linux-;rm", "/etc/passwd", ""] {
            assert!(read(&list(right, name), "linux-x64-deb").is_err(), "{name}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
