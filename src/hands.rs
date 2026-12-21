//! The eyes and hands: Ocellus, a small model that finds things on the screen
//! and works the mouse and keyboard. https://huggingface.co/Sealresearch/ocellus
//!
//! It is one program, which is part of Kittiwake, and one model file, which
//! setup downloads (`install`). The overlay runs the program as a helper
//! (`Hands`): one JSON line per request goes in, one JSON line per step comes
//! out. Nothing here draws.

use std::{
    io::{BufRead, BufReader, Read, Write},
    path::PathBuf,
    process::{Child, ChildStdin, Stdio},
    sync::mpsc::{Receiver, Sender, channel},
    time::{Duration, Instant},
};

use gpui::App;
use serde_json::{Value, json};

use crate::{
    fetch::{self, File, Files},
    win32,
};

/// The program comes with Kittiwake, so the two always fit together. Its source
/// is the engine of Ocellus; build it anew there and put it here.
const PROGRAM: &[u8] = include_bytes!("../bin/ocellus.exe");
const PROGRAM_NAME: &str = "ocellus.exe";

/// The model is downloaded. One fixed version, so that a file that changes on
/// the server is never used unseen. Update all of these together.
const MODEL_NAME: &str = "model.bin";
static MODEL: Files = Files {
    from: "https://huggingface.co/Sealresearch/ocellus/resolve/f35c07afc14d25b0c64b0fe2d0b1e9ea3b537b19",
    files: &[File {
        name: MODEL_NAME,
        size: 378_846_715,
        sha256: "81bdc0db05ae3fe5e302cecbf3e9c358ba1f30583a31d7dde7250daa619813cb",
    }],
    closed: "Ocellus can't be downloaded right now. Try again later.",
};

/// Gives the graphics card its memory back after this long without a command.
const IDLE: Duration = Duration::from_secs(600);

// ------------------------------------------------------------------ install

/// Where the model is. `OCELLUS_DIR` points at one you already have.
pub fn folder() -> PathBuf {
    match std::env::var_os("OCELLUS_DIR") {
        Some(d) => d.into(),
        None => crate::memory::data_folder().join("ocellus"),
    }
}

pub fn installed() -> bool {
    MODEL.are_in(&folder())
}

/// The program, exactly as it came with Kittiwake.
fn program() -> Result<PathBuf, String> {
    let dir = crate::memory::data_folder().join("ocellus");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Can't write to {}: {e}", dir.display()))?;
    fetch::unpack(PROGRAM, dir.join(PROGRAM_NAME))
}

/// Download what is missing, in the background. `Prefs::ocellus` follows it.
pub fn install(cx: &mut App) {
    fetch::start(&MODEL, folder(), |p| &mut p.ocellus, cx);
}

// ------------------------------------------------------------------ running

/// What Ocellus has to say.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    Ready,
    /// The steps it made of the request.
    Plan(Vec<Value>),
    /// One step is done.
    Step(Done),
    /// The screen, for the AI that plans.
    Shot(Shot),
    /// Where the thing is that was asked about: left, top, right and bottom on
    /// the desktop. Nothing if it isn't on the screen.
    Found(Option<[i32; 4]>),
    /// What is at the place that was asked about, for `Memory::tag`.
    Tagged(Value),
    /// The request is over. An error says why it stopped early.
    Over(Result<(), String>),
    /// The helper ended by itself.
    Gone(String),
}

/// What there is to know about a step that worked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Done {
    /// On the desktop, if it has a place.
    pub at: Option<(i32, i32)>,
    /// 0 to 1: how sure it was that this was the right thing.
    pub sure: Option<f32>,
    /// What the program itself calls that thing, if that is something else.
    pub called: Option<String>,
    /// Whether an app was already open.
    pub was: Option<String>,
}

/// A picture of the screen.
#[derive(Clone, PartialEq)]
pub struct Shot {
    /// As base64, made smaller than the screen if that is large.
    pub jpeg: String,
    /// The screen, not the picture: left, top, width and height on the desktop.
    pub screen: [i32; 4],
    /// How many pixels of the screen go into one of the picture.
    pub scale: f32,
}

impl std::fmt::Debug for Shot {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Shot({} kB of {:?}, 1:{})", self.jpeg.len() * 3 / 4 / 1024, self.screen, self.scale)
    }
}

/// Which request a line is about.
fn about(line: &str) -> Option<u64> {
    serde_json::from_str::<Value>(line).ok()?["id"].as_u64()
}

/// One line of its output. Lines that need no answer give nothing.
pub fn read_line(line: &str) -> Option<Said> {
    let v: Value = serde_json::from_str(line).ok()?;
    if v.get("ready").is_some() {
        return Some(Said::Ready);
    }
    if let Some(p) = v["plan"].as_array() {
        return Some(Said::Plan(p.clone()));
    }
    if v["tag"].is_object() {
        return Some(Said::Tagged(v["tag"].clone()));
    }
    let numbers = |v: &Value| -> Option<[i32; 4]> {
        let l: Vec<i32> = v.as_array()?.iter().filter_map(Value::as_i64).map(|n| n as i32).collect();
        l.try_into().ok()
    };
    if v["shot"].is_object() {
        let s = &v["shot"];
        return Some(Said::Shot(Shot {
            jpeg: s["jpeg"].as_str()?.into(),
            screen: numbers(&s["screen"])?,
            scale: s["scale"].as_f64()? as f32,
        }));
    }
    if v.get("find").is_some() {
        return Some(Said::Found(numbers(&v["box"]).filter(|_| v["there"] == json!(true))));
    }
    if v.get("step").is_some() {
        // a step that failed is followed by the end of the request, with the same error
        return v.get("error").is_none().then(|| {
            let sure = [&v["sure"], &v["to"]["sure"]].iter().filter_map(|s| s.as_f64()).reduce(f64::min);
            Said::Step(Done {
                at: v["x"].as_i64().zip(v["y"].as_i64()).map(|(x, y)| (x as i32, y as i32)),
                sure: sure.map(|s| s as f32),
                called: v["called"].as_str().map(str::to_string),
                was: v["was"].as_str().map(str::to_string),
            })
        });
    }
    match v["done"].as_bool() {
        Some(true) => Some(Said::Over(Ok(()))),
        Some(false) => Some(Said::Over(Err(v["error"].as_str().unwrap_or("something went wrong").into()))),
        None => None,
    }
}

struct Helper {
    child: Child,
    to: ChildStdin,
    said: Receiver<(Option<u64>, Said)>,
    /// Windows ends the helper with us, also when we crash.
    _leash: Option<win32::Leash>,
}

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Default)]
pub struct Hands {
    helper: Option<Helper>,
    used: Option<Instant>,
    looked: Option<Instant>,
    checked: Option<Instant>,
    /// The number of the last request.
    asked: u64,
    /// Things you tagged, so it knows them again.
    tags: Vec<Value>,
    /// Find everything, touch nothing (`--dry`).
    pub dry: bool,
}

impl Hands {
    fn start(&mut self) -> Result<(), String> {
        if self.helper.is_some() {
            return Ok(());
        }
        let mut c = fetch::quiet(&program()?);
        c.arg("--model").arg(folder().join(MODEL_NAME));
        if let Some(n) = win32::primary_screen() {
            c.args(["--screen", &n.to_string()]);
        }
        if self.dry {
            c.arg("--dry");
        }
        let mut child = c
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Can't start Ocellus: {e}"))?;
        let leash = win32::leash(&child);
        let (tx, said) = channel();
        let (to, out, err) = (child.stdin.take().unwrap(), child.stdout.take().unwrap(), child.stderr.take().unwrap());
        std::thread::spawn(move || listen(out, err, tx));
        self.helper = Some(Helper { child, to, said, _leash: leash });
        self.looked = None;
        self.send(json!({"know": self.tags}));
        Ok(())
    }

    fn send(&mut self, v: Value) {
        self.used = Some(Instant::now());
        if let Some(h) = &mut self.helper {
            // if it's gone, `heard` says so
            let _ = writeln!(h.to, "{v}").and_then(|_| h.to.flush());
        }
    }

    /// Somebody is typing: load the model and read the screen already, so the
    /// command itself only takes a short look.
    pub fn warm(&mut self) {
        if self.looked.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
            return;
        }
        if installed() && !win32::guarded_game() && self.start().is_ok() {
            self.send(json!({"look": true}));
        }
        self.looked = Some(Instant::now());
    }

    /// Gives the number that comes with everything it says about this.
    fn ask(&mut self, mut v: Value) -> Result<u64, String> {
        if win32::guarded_game() {
            self.quit();
            return Err("VALORANT is open. I keep my hands off the screen and mouse until you close it.".into());
        }
        self.start()?;
        self.asked += 1;
        v["id"] = json!(self.asked);
        self.send(v);
        Ok(self.asked)
    }

    /// Ask which steps it makes of a command. Does nothing yet.
    pub fn plan(&mut self, text: &str) -> Result<u64, String> {
        self.ask(json!({"plan": text}))
    }

    /// Carry out these steps. It tells about each one as it's done.
    /// `hasty`: an AI can have a look at it if the first thing isn't there, so
    /// don't wait for that to show up. `after`: what was opened just before,
    /// if these steps go on from there. `last`: nobody looks at what comes of
    /// it, so don't wait for that.
    pub fn act(&mut self, steps: &[Value], hasty: bool, after: Option<Value>, last: bool) -> Result<u64, String> {
        self.ask(json!({"do": steps, "hasty": hasty, "after": after, "more": last}))
    }

    /// Open this app or site. More will follow, so it's over at once.
    pub fn open(&mut self, step: &Value, after: Option<Value>) -> Result<u64, String> {
        self.ask(json!({"do": [step], "planned": true, "more": true, "after": after}))
    }

    /// Carry out steps that an AI planned. It sees what went wrong, so this
    /// doesn't wait as long for something that isn't there.
    pub fn act_planned(&mut self, steps: &[Value], after: Option<Value>, last: bool) -> Result<u64, String> {
        self.ask(json!({"do": steps, "planned": true, "after": after, "more": last}))
    }

    /// Ask for the steps of an AI, `{"click": "save"}`, as `act` takes them.
    pub fn read(&mut self, steps: &[Value]) -> Result<u64, String> {
        self.ask(json!({"steps": steps}))
    }

    /// Ask for a picture of the screen.
    pub fn shot(&mut self) -> Result<u64, String> {
        self.ask(json!({"shot": true}))
    }

    /// Ask where this is.
    pub fn find(&mut self, what: &str) -> Result<u64, String> {
        self.ask(json!({"find": what}))
    }

    /// Ask what is at this place on the desktop, to know it again as `say`.
    pub fn tag(&mut self, say: &str, (x, y): (i32, i32)) -> Result<u64, String> {
        self.ask(json!({"tag": say, "at": [x, y]}))
    }

    /// These are the things you tagged.
    pub fn know(&mut self, tags: Vec<Value>) {
        if tags != self.tags {
            self.tags = tags;
            self.send(json!({"know": self.tags}));
        }
    }

    pub fn stop(&mut self) {
        self.send(json!({"stop": true}));
    }

    pub fn quit(&mut self) {
        self.helper = None;
    }

    /// Everything it said since last time, with the number of the request it's
    /// about. Also ends the helper when nobody
    /// has used it for a while, or a game that forbids helpers starts.
    pub fn heard(&mut self) -> Vec<(Option<u64>, Said)> {
        let Some(h) = &self.helper else { return Vec::new() };
        let mut all: Vec<(Option<u64>, Said)> = h.said.try_iter().collect();
        let gone = all.iter().any(|s| matches!(s.1, Said::Gone(_)));
        if self.checked.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            self.checked = Some(Instant::now());
            if !gone && win32::guarded_game() {
                all.push((None, Said::Gone("VALORANT started, so I stopped.".into())));
                self.quit();
            } else if self.used.is_some_and(|t| t.elapsed() > IDLE) {
                self.quit();
            }
        }
        if gone {
            self.quit();
        }
        all
    }
}

fn listen(out: impl Read, err: impl Read + Send + 'static, tx: Sender<(Option<u64>, Said)>) {
    let why = std::thread::spawn(move || BufReader::new(err).lines().map_while(Result::ok).filter(|l| !l.trim().is_empty()).last());
    for l in BufReader::new(out).lines().map_while(Result::ok) {
        if let Some(s) = read_line(&l)
            && tx.send((about(&l), s)).is_err()
        {
            return;
        }
    }
    let why = why.join().ok().flatten().unwrap_or_else(|| "it ended without saying why".into());
    let _ = tx.send((None, Said::Gone(format!("Ocellus stopped: {why}"))));
}

// ------------------------------------------------------------------ words

/// `the "file" menu` and `"save as"` as people would write them.
fn plain(v: &Value) -> String {
    v.as_str().unwrap_or_default().replace('"', "")
}

/// What the tab says during a step.
pub fn label(step: &Value) -> String {
    let what = plain(&step["what"]);
    match step["do"].as_str().unwrap_or_default() {
        "click" => format!("Clicking {what}"),
        "double-click" => format!("Double-clicking {what}"),
        "right-click" => format!("Right-clicking {what}"),
        "hold" => format!("Holding {what}"),
        "hover" => format!("Pointing at {what}"),
        "drag" => format!("Dragging {what}"),
        "scroll" if step["until"].is_string() => format!("Looking for {}", plain(&step["until"])),
        "scroll" => "Scrolling".into(),
        "type" => "Typing".into(),
        "keys" => {
            let keys: Vec<String> = step["keys"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(|k| k.chars().next().map(|c| c.to_uppercase().chain(k.chars().skip(1)).collect()).unwrap_or_default())
                .collect();
            format!("Pressing {}", keys.join(" + "))
        }
        "open" if step["app"].is_string() => format!("Opening {}", plain(&step["app"])),
        "open" => {
            let site = plain(&step["site"]);
            let site = site.trim_start_matches("https://").trim_start_matches("http://").trim_start_matches("www.");
            format!("Opening {}", site.split(['/', '?']).next().unwrap_or_default())
        }
        "wait" => "Waiting".into(),
        _ => "Working".into(),
    }
}

/// Whether the pointer moves in small steps of its own during this step.
pub fn slides(step: &Value) -> bool {
    matches!(step["do"].as_str(), Some("drag"))
}

/// Whether the pointer goes somewhere for this step.
pub fn points(step: &Value) -> bool {
    ["what", "until", "look"].iter().any(|k| step[*k].as_str().is_some_and(|s| !s.is_empty()))
}

/// Whether the pointer ends up pressing something.
pub fn presses(step: &Value) -> bool {
    matches!(step["do"].as_str(), Some("click" | "double-click" | "right-click" | "hold" | "drag"))
}

/// Why a command stopped, for the note under the tab. `done` of `of` steps
/// had worked by then.
pub fn explain(error: &str, done: usize, of: usize) -> String {
    let why = if let Some(what) = error.strip_prefix("cannot see ") {
        let what = what.replace('"', "");
        // a name for the tag, without "the" in front
        let name = ["the ", "a ", "an ", "my "].iter().find_map(|s| what.strip_prefix(s)).unwrap_or(&what);
        let tip = if name.chars().count() <= 30 { format!(" If it's there, type “tag this as {name}”.") } else { String::new() };
        return format!("I can't see {what} on this screen.{}{tip}", if done > 0 && of > 1 { format!(" Finished {done} of {of} steps.") } else { String::new() });
    } else if error == "stopped" {
        "Stopped.".into()
    } else if error.contains("moved by hand") {
        "You moved the mouse, so I stopped.".into()
    } else {
        let mut c = error.chars();
        let e: String = c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default();
        if e.ends_with('.') { e } else { format!("{e}.") }
    };
    if done > 0 && of > 1 { format!("{why} Finished {done} of {of} steps.") } else { why }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_it_says() {
        assert_eq!(read_line(r#"{"ready":true,"gpu":"x","screen":"y"}"#), Some(Said::Ready));
        assert_eq!(read_line(r#"{"look":false}"#), None);
        assert_eq!(read_line("not json"), None);
        let step = r#"{"step":{"do":"click","what":"save"},"x":612,"y":-40,"sure":0.98,"ms":210}"#;
        assert_eq!(read_line(step), Some(Said::Step(Done { at: Some((612, -40)), sure: Some(0.98), ..Done::default() })));
        assert_eq!(read_line(r#"{"step":{"do":"type","text":"hi"},"ms":4}"#), Some(Said::Step(Done::default())));
        let shot = r#"{"shot":{"jpeg":"AAAA","screen":[0,0,1920,1080],"scale":1.224}}"#;
        assert_eq!(read_line(shot), Some(Said::Shot(Shot { jpeg: "AAAA".into(), screen: [0, 0, 1920, 1080], scale: 1.224 })));
        let found = r#"{"find":"save","there":true,"sure":0.9,"box":[10,20,90,50]}"#;
        assert_eq!(read_line(found), Some(Said::Found(Some([10, 20, 90, 50]))));
        assert_eq!(read_line(&found.replace("true", "false")), Some(Said::Found(None)));
        assert_eq!(read_line(r#"{"step":{"do":"click","what":"x"},"error":"cannot see x"}"#), None);
        assert_eq!(read_line(r#"{"done":true,"steps":2}"#), Some(Said::Over(Ok(()))));
        assert_eq!(read_line(r#"{"done":false,"error":"cannot see x"}"#), Some(Said::Over(Err("cannot see x".into()))));
        assert_eq!(read_line(r#"{"plan":[]}"#), Some(Said::Plan(vec![])));
        assert_eq!(read_line(r#"{"tag":{"say":"x"}}"#), Some(Said::Tagged(json!({"say": "x"}))));
        assert_eq!(read_line(r#"{"know":2}"#), None);
        assert_eq!((about(r#"{"plan":[],"id":7}"#), about(r#"{"plan":[]}"#)), (Some(7), None));
    }

    #[test]
    fn says_what_it_does() {
        let l = |s: &str| label(&serde_json::from_str(s).unwrap());
        assert_eq!(l(r#"{"do":"click","what":"the \"file\" menu"}"#), "Clicking the file menu");
        assert_eq!(l(r#"{"do":"keys","keys":["ctrl","s"]}"#), "Pressing Ctrl + S");
        assert_eq!(l(r#"{"do":"scroll","until":"\"contact\"","way":"down"}"#), "Looking for contact");
        assert_eq!(l(r#"{"do":"open","site":"https://www.youtube.com/results?search_query=lofi"}"#), "Opening youtube.com");
        assert_eq!(l(r#"{"do":"open","app":"notepad"}"#), "Opening notepad");
    }

    #[test]
    fn knows_where_the_pointer_goes() {
        assert!(points(&json!({"do": "click", "what": "save"})));
        assert!(points(&json!({"do": "open", "app": "Settings", "id": "x", "look": "settings"})));
        assert!(!points(&json!({"do": "open", "app": "Helium", "id": "x", "look": ""})));
        assert!(!points(&json!({"do": "type", "text": "hi"})));
    }

    #[test]
    fn explains_why_it_stopped() {
        assert_eq!(explain("cannot see \"save as\"", 0, 1), "I can't see save as on this screen. If it's there, type “tag this as save as”.");
        assert_eq!(explain("cannot see the send button", 2, 3), "I can't see the send button on this screen. Finished 2 of 3 steps. If it's there, type “tag this as send button”.");
        assert_eq!(explain("stopped, because the mouse was moved by hand", 0, 2), "You moved the mouse, so I stopped.");
        assert_eq!(explain("Windows refused the action", 0, 1), "Windows refused the action.");
    }
}
