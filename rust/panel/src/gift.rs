//! Files and pictures the user hands over: dropped, pasted or chosen. How a system gives them is in `files`.
//!
//! They are only copied here and handed on. What is in them is read by a part that is locked away from the rest of the
//! computer, because a file can come from anywhere. Where it lies on the disk is told to nobody.
use crate::{stage::say, wire::base64};
use serde_json::json;
use std::{io::Read, path::PathBuf};

/// So many at once, and so many bytes each.
pub const COUNT: usize = 8;
pub const MOST: usize = 25_000_000;
pub enum Given {
    Path(PathBuf),
    Bytes(String, Vec<u8>),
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
