//! Speech to text as a helper program, so that Kittiwake itself stays small and
//! a crash here never takes it down.
//!
//! In: frames of `u32` number of samples, then that many `i16` samples, mono at
//! 16 kHz, all little-endian. Out: one line of JSON per frame, in order:
//! `{"text":"open notepad","ms":31}`. The first line is `{"ready":true}`.

use anyhow::{Context, Result};
use redux::engine::Transcriber;
use serde_json::json;
use std::{
    io::{self, Read, Write},
    path::Path,
    time::Instant,
};

fn main() {
    if let Err(e) = run() {
        eprintln!("{e:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let folder = args.next().context("cheep <folder of the model> [threads]")?;
    // Half the processor is nearly as quick as all of it, and leaves room for
    // the app you're talking about.
    let threads = match args.next() {
        Some(n) => n.parse().context("threads is a number")?,
        None => redux::cpu::physical_cores().clamp(1, 8),
    };
    redux::cpu::set_worker_threads(threads);
    let (mut ears, how) = Transcriber::open(Path::new(&folder), "cpu")?;
    // the first time is slower, so get that over with
    let hum: Vec<f32> = (0..16_000).map(|i| (i as f32 * 0.08).sin() * 0.05).collect();
    ears.transcribe(&hum, false)?;
    let mut out = io::stdout().lock();
    writeln!(out, "{}", json!({"ready": true, "how": how}))?;
    out.flush()?;

    let mut from = io::stdin().lock();
    let mut head = [0u8; 4];
    let mut bytes = Vec::new();
    while from.read_exact(&mut head).is_ok() {
        bytes.resize(u32::from_le_bytes(head) as usize * 2, 0);
        from.read_exact(&mut bytes)?;
        let pcm: Vec<f32> = bytes.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b) as f32 / 32768.).collect();
        let t = Instant::now();
        let said = match ears.transcribe(&pcm, false) {
            Ok(t) => json!({"text": t.text.trim()}),
            Err(e) => json!({"text": "", "error": format!("{e:#}")}),
        };
        let mut said = said;
        said["ms"] = json!((t.elapsed().as_secs_f64() * 1e3).round());
        writeln!(out, "{said}")?;
        out.flush()?;
    }
    Ok(())
}
