//! What has to happen to a recording (16 kHz, one channel, 16 bits, WAV) before the speech model may hear it.
const RATE: usize = 16_000;
pub const HEADER: usize = 44;
/// 20 ms, long enough to tell speech from a click.
const PIECE: usize = 320;
/// The model refuses more than 35 s at once.
const MOST: usize = 28 * RATE;
/// How far back from there it looks for a pause.
const SEARCH: usize = 10 * RATE;
const PAUSE: usize = RATE / 5;

fn samples(wav: &[u8]) -> Vec<i16> {
    wav.get(HEADER..).unwrap_or_default().as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect()
}

fn volume(s: &[i16]) -> f64 {
    (s.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / s.len() as f64).sqrt() / 32768.0
}

/// Whether there is no speech in it at all. From silence the model makes up whole sentences, and Glyphs would act on
/// them. Speech is some twenty times louder than this.
pub fn is_quiet(wav: &[u8]) -> bool {
    samples(wav).as_chunks::<PIECE>().0.iter().filter(|p| volume(*p) > 0.004).take(5).count() < 5
}

/// From a loud fan and somebody typing it sometimes makes up a sentence as well, and says it twice. Nobody says so much
/// in so short a time.
pub fn is_made_up(text: &str, wav: &[u8]) -> bool {
    let words: Vec<String> = text.split_whitespace().map(|w| w.to_lowercase().replace(|c: char| !c.is_alphanumeric(), "")).collect();
    let (n, seconds) = (words.len(), samples(wav).len() as f64 / RATE as f64);
    let again = (2..=n / 4).any(|times| n % times == 0 && words.chunks(n / times).all(|c| *c == words[..n / times]));
    again && n as f64 > seconds * 5.0
}

/// Cuts a long recording into parts the model accepts, where the speaker pauses.
pub fn split(wav: &[u8]) -> Vec<Vec<u8>> {
    let s = samples(wav);
    let mut cuts = vec![0];
    let mut from = 0;
    while s.len() - from > MOST {
        let end = from + MOST;
        let mut quietest = f64::INFINITY;
        for i in (end - SEARCH..=end - PAUSE).step_by(PIECE) {
            let v = volume(&s[i..i + PAUSE]);
            if v < quietest {
                (quietest, from) = (v, i + PAUSE / 2);
            }
        }
        cuts.push(from);
    }
    if cuts.len() == 1 {
        return vec![wav.to_vec()];
    }
    cuts.push(s.len());
    cuts.windows(2)
        .map(|c| {
            let mut part = wav[..HEADER].to_vec();
            part.extend_from_slice(&wav[HEADER + c[0] * 2..HEADER + c[1] * 2]);
            let n = part.len() as u32;
            part[4..8].copy_from_slice(&(n - 8).to_le_bytes());
            part[40..44].copy_from_slice(&(n - HEADER as u32).to_le_bytes());
            part
        })
        .collect()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn wav(s: &[i16]) -> Vec<u8> {
        let mut out = vec![0; HEADER];
        out.extend(s.iter().flat_map(|v| v.to_le_bytes()));
        out
    }

    #[test]
    fn silence_is_noticed_and_long_ones_are_cut_in_a_pause() {
        assert!(is_quiet(&wav(&[5; 32_000])) && is_quiet(&[]) && !is_quiet(&wav(&[2000; 3200])));
        let mut s = vec![3000; 40 * RATE];
        s[25 * RATE..26 * RATE].fill(0);
        let p = split(&wav(&s));
        assert_eq!(p.len(), 2);
        let first = (p[0].len() - HEADER) / 2;
        assert!((25 * RATE..26 * RATE).contains(&first), "{first}");
        assert_eq!(first + (p[1].len() - HEADER) / 2, s.len());
        assert_eq!(u32::from_le_bytes(p[1][40..44].try_into().unwrap()) as usize, p[1].len() - HEADER);
        assert_eq!(split(&wav(&[1; 100])).len(), 1);
    }

    #[test]
    fn nobody_speaks_that_fast() {
        let of = |seconds: usize| wav(&vec![900; RATE * seconds / 2]);
        let twice = "I don't know what that looks like. I don't know what that looks like.";
        assert!(is_made_up(twice, &of(5)));
        assert!(!is_made_up(twice, &of(10)), "somebody said it twice");
        assert!(!is_made_up("No. No. No. No.", &of(1)));
        assert!(!is_made_up("Open the last one from the bank and tell me what it says.", &of(4)));
    }
}
