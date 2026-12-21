//! The ears: Cheep, a small speech-to-text model that runs on the processor of
//! this PC. https://huggingface.co/Sealresearch/cheep
//!
//! Like Ocellus it is one program, which is part of Kittiwake (`cheep/`), and
//! model files in a folder of their own. `Ears` opens the microphone when you
//! ask for it, lets Cheep read what came in so far a few times a second, so
//! the words appear while you talk, and notices when you're done. The sound
//! stays in memory until then and is never saved or sent. Nothing here draws.

use std::{
    collections::VecDeque,
    io::{BufRead, BufReader, Read, Write},
    path::PathBuf,
    process::{Child, ChildStdin, Stdio},
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    time::Duration,
};

use gpui::App;
use serde_json::Value;

use crate::{
    fetch::{self, File, Files},
    mic::{self, RATE, Source},
    win32,
};

const PROGRAM: &[u8] = include_bytes!("../bin/cheep.exe");
const PROGRAM_NAME: &str = "cheep.exe";

static MODEL: Files = Files {
    from: "https://huggingface.co/Sealresearch/cheep/resolve/0bc7078564276ea069660688e06b62c081bc6ea6",
    files: &[
        File { name: "config.json", size: 12_988, sha256: "503c653b2e3bb788adbcb04f5abdee532d958686564081baeed133ff10143f6e" },
        File { name: "tokenizer.json", size: 1_159_960, sha256: "bd321b096832a3f270bd3b2a88823957920f1a5c5ada71114a26ea729d0cbe91" },
        File { name: "model.safetensors", size: 150_980_168, sha256: "317b58e4e289dcdf121dea1ce61e739f8f15d4c7e2735a5f9cd936ea7880c7de" },
    ],
    closed: "Cheep isn't public yet, so it can't be downloaded here.",
};

/// Gives the memory back after this long without a word.
const IDLE: Duration = Duration::from_secs(600);

/// Where the model is. `CHEEP_DIR` points at one you already have.
pub fn folder() -> PathBuf {
    match std::env::var_os("CHEEP_DIR") {
        Some(d) => d.into(),
        None => crate::memory::data_folder().join("cheep"),
    }
}

pub fn installed() -> bool {
    MODEL.are_in(&folder())
}

/// Download what is missing, in the background. `Prefs::cheep` follows it.
pub fn install(cx: &mut App) {
    fetch::start(&MODEL, folder(), |p| &mut p.cheep, cx);
}

// ------------------------------------------------------------------ the helper

struct Helper {
    child: Child,
    to: ChildStdin,
    /// What it read, in the order it was asked. The first one is empty and
    /// says that it's ready.
    texts: Receiver<Result<String, String>>,
    ready: bool,
    _leash: Option<win32::Leash>,
}

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Helper {
    fn start() -> Result<Self, String> {
        let dir = crate::memory::data_folder().join("cheep");
        std::fs::create_dir_all(&dir).map_err(|e| format!("Can't write to {}: {e}", dir.display()))?;
        let mut child = fetch::quiet(&fetch::unpack(PROGRAM, dir.join(PROGRAM_NAME))?)
            .arg(folder())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Can't start Cheep: {e}"))?;
        let leash = win32::leash(&child);
        let (tx, texts) = channel();
        let (to, out, mut err) = (child.stdin.take().unwrap(), child.stdout.take().unwrap(), child.stderr.take().unwrap());
        std::thread::spawn(move || {
            for l in BufReader::new(out).lines().map_while(Result::ok) {
                let v: Value = serde_json::from_str(&l).unwrap_or_default();
                let text = match v["error"].as_str() {
                    Some(e) => Err(format!("Cheep couldn't read that: {e}")),
                    None => Ok(v["text"].as_str().unwrap_or_default().to_string()),
                };
                if tx.send(text).is_err() {
                    return;
                }
            }
            let mut why = String::new();
            let _ = err.read_to_string(&mut why);
            let why = why.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("it ended without saying why");
            let _ = tx.send(Err(format!("Cheep stopped: {why}")));
        });
        Ok(Self { child, to, texts, ready: false, _leash: leash })
    }

    fn send(&mut self, sound: &[i16]) -> Result<(), String> {
        let mut b = Vec::with_capacity(4 + sound.len() * 2);
        b.extend((sound.len() as u32).to_le_bytes());
        b.extend(sound.iter().flat_map(|s| s.to_le_bytes()));
        self.to.write_all(&b).and_then(|_| self.to.flush()).map_err(|_| "Cheep stopped.".into())
    }
}

// ------------------------------------------------------------------ when you talk

/// Tells speech from quiet by how loud it is, next to how loud the room is.
/// Counts in frames of 20 ms.
struct Level {
    rest: Vec<i16>,
    /// Loudness of the room in dB, from what the quiet moments sound like.
    room: f32,
    recent: VecDeque<bool>,
    frames: usize,
    /// The first and the last frame with speech.
    first: Option<usize>,
    last: usize,
    /// 0 to 1, for the bars in the tab.
    shown: f32,
}

const FRAME: usize = RATE / 50;

impl Level {
    fn new() -> Self {
        Self { rest: Vec::new(), room: -50., recent: VecDeque::new(), frames: 0, first: None, last: 0, shown: 0. }
    }

    fn hear(&mut self, piece: &[i16]) {
        self.rest.extend(piece);
        let all = std::mem::take(&mut self.rest);
        let (frames, rest) = all.as_chunks::<FRAME>();
        for f in frames {
            let power = f.iter().map(|s| (*s as f32 / 32768.).powi(2)).sum::<f32>() / FRAME as f32;
            let db = 10. * (power + 1e-10).log10();
            // quickly down to the quietest, slowly up again
            self.room = if db < self.room { db.max(-75.) } else { (self.room + 0.06).min(db) };
            let loud = db > (self.room + 9.).max(-58.);
            self.recent.push_back(loud);
            if self.recent.len() > 10 {
                self.recent.pop_front();
            }
            // a click of the mouse is loud too, but short
            if loud && self.recent.iter().filter(|l| **l).count() >= 5 {
                self.first.get_or_insert(self.frames.saturating_sub(self.recent.len()));
                self.last = self.frames;
            }
            let to = ((db - self.room - 4.) / 32.).clamp(0., 1.);
            self.shown += (to - self.shown) * if to > self.shown { 0.5 } else { 0.15 };
            self.frames += 1;
        }
        self.rest = rest.to_vec();
    }

    /// Seconds since the last speech.
    fn quiet(&self) -> f32 {
        (self.frames - self.last) as f32 / 50.
    }

    /// That was no speech after all.
    fn forget(&mut self) {
        self.first = None;
        self.recent.clear();
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    /// How loud it is, 0 to 1.
    Level(f32),
    /// What you said so far.
    Words(String),
    /// A short pause after this. You may be done, or only taking a breath.
    Pause(String),
    /// You're done, and this is what you said. The last word was so many
    /// seconds ago.
    Said(String, f32),
    /// Nobody said anything.
    Nothing,
    Failed(String),
}

enum Order {
    Listen(Source),
    Finish,
    Cancel,
}

/// Quiet for this long means you're done.
const PAUSE: f32 = 0.8;
/// After this much quiet it's worth it to start thinking about what you said.
const BREATH: f32 = 0.2;
/// Or, where it's never quiet, after the words have stayed the same for this long.
const SAME_BREATH: f32 = 0.6;
/// In a noisy room it never gets quiet. Then you're done when no new words
/// have come for this long.
const SAME: f32 = 1.4;
/// Waits this long for the first word.
const PATIENCE: f32 = 6.;
const MOST: f32 = 30.;
/// Time between two readings, so the processor rests in between.
const EVERY: usize = RATE / 5;

#[derive(Default)]
pub struct Ears {
    to: Option<Sender<Order>>,
    heard: Option<Receiver<Heard>>,
    listening: bool,
}

impl Ears {
    fn order(&mut self, o: Order) {
        let o = match &self.to {
            Some(to) => match to.send(o) {
                Ok(()) => return,
                // it rested for too long and ended
                Err(e) => e.0,
            },
            None => o,
        };
        let (to, orders) = channel();
        let (tell, heard) = channel();
        std::thread::spawn(move || work(orders, tell));
        let _ = to.send(o);
        (self.to, self.heard) = (Some(to), Some(heard));
    }

    pub fn listen(&mut self, from: Source) {
        self.listening = true;
        self.order(Order::Listen(from));
    }

    /// That was it: don't wait for quiet.
    pub fn finish(&mut self) {
        self.order(Order::Finish);
    }

    pub fn cancel(&mut self) {
        if self.listening {
            self.listening = false;
            self.order(Order::Cancel);
        }
    }

    pub fn listening(&self) -> bool {
        self.listening
    }

    /// Everything since last time.
    pub fn heard(&mut self) -> Vec<Heard> {
        let Some(h) = &self.heard else { return Vec::new() };
        let mut all: Vec<Heard> = h.try_iter().collect();
        if !self.listening {
            // what it still said when it was told to stop
            return Vec::new();
        }
        if let Some(end) = all.iter().position(|h| matches!(h, Heard::Said(..) | Heard::Nothing | Heard::Failed(_))) {
            all.truncate(end + 1);
            self.listening = false;
        }
        all
    }
}

fn work(orders: Receiver<Order>, tell: Sender<Heard>) {
    let mut helper = None;
    // gone after a while without orders, or when Kittiwake is
    while let Ok(o) = orders.recv_timeout(IDLE) {
        let end = match o {
            Order::Listen(from) => listen(from, &mut helper, &orders, &tell),
            Order::Finish | Order::Cancel => Ok(None),
        };
        let end = end.unwrap_or_else(|e| {
            helper = None;
            Some(Heard::Failed(e))
        });
        if let Some(h) = end {
            let _ = tell.send(h);
        }
    }
}

fn start(helper: &mut Option<Helper>) -> Result<&mut Helper, String> {
    if helper.as_mut().is_some_and(|h| h.child.try_wait().is_ok_and(|s| s.is_some())) {
        *helper = None;
    }
    if helper.is_none() {
        *helper = Some(Helper::start()?);
    }
    Ok(helper.as_mut().unwrap())
}

/// From the first sound to the last word. Gives nothing if it was cancelled.
fn listen(from: Source, helper: &mut Option<Helper>, orders: &Receiver<Order>, tell: &Sender<Heard>) -> Result<Option<Heard>, String> {
    // the microphone first, so no word is lost while Cheep starts
    let sound = mic::open(from);
    let cheep = start(helper)?;
    let (mut all, mut level): (Vec<i16>, _) = (Vec::new(), Level::new());
    // what Cheep is busy with: the sound up to here
    let (mut busy, mut read): (Option<usize>, usize) = (None, 0);
    let (mut words, mut since) = (String::new(), 0);
    let mut hinted = String::new();
    let mut finish = false;
    let secs = |samples: usize| samples as f32 / RATE as f32;
    loop {
        match orders.try_recv() {
            Ok(Order::Finish) => finish = true,
            Ok(Order::Cancel) => {
                // its last answer mustn't be taken for a new one
                while busy.is_some() {
                    let _ = cheep.texts.recv_timeout(Duration::from_secs(10)).map_err(|_| "Cheep doesn't answer.")?;
                    busy = None;
                }
                return Ok(None);
            }
            _ => {}
        }
        match sound.pieces.recv_timeout(Duration::from_millis(10)) {
            Ok(piece) => {
                let mut piece = piece?;
                for p in sound.pieces.try_iter() {
                    piece.extend(p?);
                }
                level.hear(&piece);
                all.extend(piece);
                let _ = tell.send(Heard::Level(level.shown));
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Err("The microphone stopped.".into()),
        }
        while let Ok(text) = cheep.texts.try_recv() {
            let text = text?;
            if !cheep.ready {
                cheep.ready = true;
                continue;
            }
            read = busy.take().unwrap_or(read);
            if text != words {
                words = text;
                since = all.len();
                let _ = tell.send(Heard::Words(words.clone()));
            }
        }
        let now = all.len();
        let spoke = level.first.map(|f| (f * FRAME).saturating_sub(RATE / 5));
        let long = secs(now) > MOST;
        // everything with speech in it has been read
        let heard_all = spoke.is_none() || read >= ((level.last + 4) * FRAME).min(now);
        let breath = spoke.is_some() && level.quiet() > BREATH;
        let paused = breath && heard_all && busy.is_none() || secs(now - since) > SAME_BREATH;
        if paused && !words.is_empty() && words != hinted {
            hinted = words.clone();
            let _ = tell.send(Heard::Pause(words.clone()));
        }
        let done = finish || long || spoke.is_some() && level.quiet() > PAUSE || !words.is_empty() && secs(now - since) > SAME;
        if done && busy.is_none() && cheep.ready {
            if heard_all {
                if !words.is_empty() {
                    return Ok(Some(Heard::Said(words, level.quiet())));
                }
                if finish || long {
                    return Ok(Some(Heard::Nothing));
                }
                // a cough or a door
                level.forget();
                continue;
            }
        }
        if secs(now) > PATIENCE + if cheep.ready { 0. } else { 10. } && spoke.is_none() && words.is_empty() {
            return Ok(Some(Heard::Nothing));
        }
        if let Some(from) = spoke
            && cheep.ready
            && busy.is_none()
            && (now >= read + EVERY || done || breath && !heard_all)
        {
            cheep.send(&all[from.min(now)..])?;
            busy = Some(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// `secs` of noise this loud, in dB.
    fn noise(secs: f32, db: f32) -> Vec<i16> {
        let mut x = 7u32;
        let top = 10f32.powf(db / 20.) * 32768. * 3f32.sqrt();
        (0..(secs * RATE as f32) as usize)
            .map(|_| {
                x = x.wrapping_mul(1664525).wrapping_add(1013904223);
                ((x >> 8) as f32 / (1 << 23) as f32 - 1.).mul_add(top, 0.) as i16
            })
            .collect()
    }

    #[test]
    fn tells_speech_from_quiet() {
        for room in [-80., -60., -45.] {
            let mut l = Level::new();
            // in pieces of any size
            noise(1., room).chunks(137).for_each(|p| l.hear(p));
            assert_eq!(l.first, None, "a quiet room at {room}");
            l.hear(&noise(0.04, -20.));
            noise(0.3, room).chunks(700).for_each(|p| l.hear(p));
            assert_eq!(l.first, None, "a click at {room}");
            l.hear(&noise(1.5, -25.));
            assert!(l.first.is_some_and(|f| (57..=68).contains(&f)), "speech at {room}: {:?}", l.first);
            assert!(l.quiet() < 0.1 && l.shown > 0.4);
            l.hear(&noise(1., room));
            assert!((0.8..1.05).contains(&l.quiet()), "quiet again at {room}: {}", l.quiet());
        }
    }

    /// Cheep itself, with recordings in place of the microphone:
    /// `HEAR="a.wav;b.wav" cargo test hears -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn hears_recordings() {
        let mut ears = Ears::default();
        for f in std::env::var("HEAR").expect("HEAR").split(';') {
            let (t, mut first, mut pauses) = (Instant::now(), None, Vec::new());
            ears.listen(Source::File(f.into()));
            let end = loop {
                std::thread::sleep(Duration::from_millis(5));
                let mut all = ears.heard();
                if all.iter().any(|h| matches!(h, Heard::Words(_))) {
                    first.get_or_insert(t.elapsed());
                }
                pauses.extend(all.iter().filter_map(|h| if let Heard::Pause(w) = h { Some((t.elapsed(), w.clone())) } else { None }));
                if !ears.listening() {
                    break all.pop().unwrap();
                }
            };
            println!("{f}: first words after {first:?}, pauses {pauses:?}, done after {:?}: {end:?}", t.elapsed());
        }
        // told to stop, and then asked again
        let f: PathBuf = std::env::var("HEAR").unwrap().split(';').next().unwrap().into();
        ears.listen(Source::File(f.clone()));
        std::thread::sleep(Duration::from_millis(900));
        ears.cancel();
        assert!(!ears.listening() && ears.heard().is_empty());
        ears.listen(Source::File(f));
        std::thread::sleep(Duration::from_millis(1500));
        ears.finish();
        let t = Instant::now();
        while ears.listening() {
            if let Some(h) = ears.heard().pop() {
                println!("cut short: {h:?}");
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        println!("ended {:?} after the shortcut", t.elapsed());
    }
}
