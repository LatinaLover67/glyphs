//! "18 times 240", "15% of 80", "(3 + 4) / 2".
use super::js::{re, squeeze};

struct Sum<'t> {
    parts: Vec<&'t str>,
    i: usize,
}

impl<'t> Sum<'t> {
    fn next(&mut self) -> Option<&'t str> {
        self.i += 1;
        self.parts.get(self.i - 1).copied()
    }
    fn value(&mut self) -> f64 {
        match self.next() {
            Some("-") => -self.power(),
            Some("(") => {
                let v = self.added();
                if self.next() == Some(")") { v } else { f64::NAN }
            }
            Some(p) => p.parse().unwrap_or(f64::NAN),
            None => f64::NAN,
        }
    }
    fn power(&mut self) -> f64 {
        let v = self.value();
        if self.parts.get(self.i) == Some(&"^") {
            self.i += 1;
            return v.powf(self.power());
        }
        v
    }
    fn row(&mut self, next: fn(&mut Self) -> f64, signs: &str) -> f64 {
        let mut v = next(self);
        while let Some(sign) = self.parts.get(self.i).copied().filter(|s| signs.contains(s)) {
            self.i += 1;
            let w = next(self);
            v = match sign {
                "*" => v * w,
                "/" => v / w,
                "+" => v + w,
                _ => v - w,
            };
        }
        v
    }
    fn added(&mut self) -> f64 {
        self.row(|s| s.row(Self::power, "*/"), "+-")
    }
}

/// None for everything that is not plainly a sum.
pub fn sum(text: &str) -> Option<f64> {
    let t = re!(r"(\d),(?=\d{3}(?!\d))", "g").put_all(&text.to_lowercase(), "$1");
    let t = re!(r"\bpercent\b", "g").put_all(&t, "%");
    let t = re!(r"\bmultiplied by\b|\btimes\b|×|(?<=\d\s*)x(?=\s*\d)", "g").put_all(&t, "*");
    let t = re!(r"\bdivided by\b|\bover\b|÷", "g").put_all(&t, "/");
    let t = re!(r"\bplus\b", "g").put_all(&t, "+");
    let t = re!(r"\bminus\b|−|–", "g").put_all(&t, "-");
    let t = squeeze(&re!(r"(\d+(?:\.\d+)?)\s*%\s*of\b", "g").put_all(&t, "$1/100*"));
    // A bare number is no question, and "24/12/2026" is a day.
    if !re!(r"^[\d\s.()+*/^-]{3,120}$").is(&t) || !re!(r"\d\s*[+*/^-]\s*[-(\d.]").is(&t) || re!(r"\d \d").is(&t) || re!(r"^\d{1,4}([/-])\d{1,2}\1\d{1,4}$|^\d{3}-\d{4}$").is(&t) {
        return None;
    }
    let parts: Vec<&str> = re!(r"\d+(?:\.\d+)?|\.\d+|[()+*/^-]", "g").all(&t).iter().map(|h| h.all()).collect();
    if parts.concat() != t.replace(' ', "") {
        return None;
    }
    let mut s = Sum { parts, i: 0 };
    let v = s.added();
    (s.i == s.parts.len() && v.is_finite() && v.abs() < 1e15).then(|| format!("{v:.11e}").parse::<f64>().unwrap_or(v) + 0.0)
}

/// "1,234.5", with eight places at most.
pub fn written(v: f64) -> String {
    let all = format!("{}", v.abs());
    let (whole, part) = all.split_once('.').unwrap_or((&all, ""));
    let mut digits: Vec<u8> = whole.bytes().chain(part.bytes().take(8)).map(|b| b - b'0').collect();
    let mut places = part.len().min(8);
    let mut up = part.as_bytes().get(8).is_some_and(|b| *b >= b'5');
    for d in digits.iter_mut().rev() {
        if !up {
            break;
        }
        (*d, up) = if *d == 9 { (0, true) } else { (*d + 1, false) };
    }
    if up {
        digits.insert(0, 1);
    }
    while places > 0 && digits.last() == Some(&0) {
        digits.pop();
        places -= 1;
    }
    let whole = digits.len() - places;
    let mut out = if v < 0.0 { "-".to_string() } else { String::new() };
    for (i, d) in digits.iter().enumerate() {
        if i == whole {
            out.push('.');
        } else if i > 0 && i < whole && (whole - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push((b'0' + d) as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_and_what_is_none() {
        let s = |t| sum(t).map(written);
        assert_eq!(s("18 times 240").as_deref(), Some("4,320"));
        assert_eq!(s("15% of 80").as_deref(), Some("12"));
        assert_eq!(s("(3 + 4) / 2").as_deref(), Some("3.5"));
        assert_eq!(s("2^3^2 - 1").as_deref(), Some("511"));
        assert_eq!(s("10/3").as_deref(), Some("3.33333333"));
        assert_eq!((s("24/12/2026"), s("42"), s("1/0"), s("555-1234")), (None, None, None, None));
    }
}
