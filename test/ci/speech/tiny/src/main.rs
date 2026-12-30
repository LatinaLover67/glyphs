//! Lets TinyASR write down recordings, one line for each: "<language>\t<file>" in, {"text": …} out.
//! tiny <silero_vad.onnx> <pack.tzf> [more packs]
use std::io::{BufRead, Write};
use tinyasr::{Models, Transcription};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let packs: Vec<Models> = args[1..].iter().map(|p| {
        let mut m = Models::load_file(p, &args[0]).unwrap();
        m.set_threads(4);
        m
    }).collect();
    println!("ready");
    for line in std::io::stdin().lock().lines() {
        let line = line.unwrap();
        let (lang, file) = line.split_once('\t').unwrap();
        let wav = std::fs::read(file).unwrap();
        let pcm: Vec<f32> = wav[44..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).collect();
        let models = packs.iter().find(|m| m.langs().contains(&lang)).unwrap();
        let mut t = Transcription::new(models, lang, tinyasr::DEFAULT_BEAM).unwrap();
        t.push(&pcm);
        t.finish();
        let mut text = String::new();
        for words in t { for w in words { if !w.join && !text.is_empty() { text.push(' '); } text.push_str(&w.text); } }
        println!("{{\"text\":\"{}\"}}", text.replace('\\', "\\\\").replace('"', "\\\""));
        std::io::stdout().flush().unwrap();
    }
}
