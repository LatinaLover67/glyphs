//! How the parts without a window talk to the app: one line of JSON for each thing.
//!
//! In: {"id":1,"t":"grab",…}. Out: {"id":1,"value":…} or {"id":1,"error":"NotFoundError: …"}, and without an id what happens by itself.
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::io::{BufRead, Write};

#[derive(Deserialize)]
pub struct Ask {
    /// 0 when no answer is wanted.
    #[serde(default)]
    pub id: u64,
    pub t: String,
    #[serde(flatten)]
    pub with: Map<String, Value>,
}

impl Ask {
    pub fn text(&self, key: &str) -> String {
        self.with.get(key).and_then(Value::as_str).unwrap_or_default().into()
    }
    pub fn number(&self, key: &str) -> f64 {
        self.with.get(key).and_then(Value::as_f64).unwrap_or(0.0)
    }
    pub fn yes(&self, key: &str) -> bool {
        self.with.get(key).and_then(Value::as_bool).unwrap_or(false)
    }
    pub fn as_a<T: for<'a> Deserialize<'a>>(&self, key: &str) -> Result<T, String> {
        T::deserialize(self.with.get(key).unwrap_or(&Value::Null)).map_err(|e| format!("{key}: {e}"))
    }
}

/// Reads until the app is gone.
pub fn asked(mut each: impl FnMut(Ask) -> bool) {
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        match serde_json::from_str(&line) {
            Ok(ask) => {
                if !each(ask) {
                    return;
                }
            }
            Err(e) => eprintln!("asked: {e}"),
        }
    }
}

pub fn tell(what: &Value) {
    let mut out = std::io::stdout().lock();
    // Without the app there is nobody to talk to, and that is fine.
    let _ = writeln!(out, "{what}");
    let _ = out.flush();
}

pub fn answer(id: u64, what: Result<Value, String>) {
    tell(&match what {
        Ok(value) => json!({ "id": id, "value": value }),
        Err(error) => json!({ "id": id, "error": error }),
    });
}

pub fn base64(from: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::with_capacity(from.len().div_ceil(3) * 4);
    for c in from.chunks(3) {
        let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { SIGNS[(v >> (18 - 6 * i)) as usize & 63] } else { b'=' });
        }
    }
    String::from_utf8(out).unwrap_or_default()
}

/// What is no such sign is left out.
pub fn unbase64(from: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(from.len() / 4 * 3);
    let (mut bits, mut n) = (0u32, 0);
    for b in from.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        (bits, n) = (bits << 6 | v as u32, n + 6);
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_is_written() {
        assert_eq!(base64(b"Glyphs"), "R2x5cGhz");
        assert_eq!(base64(b"Glyph"), "R2x5cGg=");
        assert_eq!(base64(b"Glyp"), "R2x5cA==");
        assert_eq!(base64(b""), "");
        for s in [&b"Glyphs"[..], b"Glyph", b"Glyp", b"", &[0, 255, 254]] {
            assert_eq!(unbase64(&base64(s)), s);
        }
    }

    #[test]
    fn a_question_is_read() {
        let a: Ask = serde_json::from_str(r#"{"id":7,"t":"start","deviceId":"x","noise":true}"#).unwrap();
        assert_eq!((a.id, a.t.as_str(), a.text("deviceId").as_str(), a.yes("noise"), a.yes("captions")), (7, "start", "x", true, false));
        assert!(a.as_a::<Vec<f64>>("region").is_err());
    }
}
