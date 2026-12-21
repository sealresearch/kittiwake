//! The brain: the AI you linked, for what Ocellus can't plan by itself.
//!
//! It only thinks. It gets what you said and a picture of the screen, and
//! answers with one JSON object (`brain/guide.md` tells it how): steps for
//! Ocellus, a question, something to show or something to say. Kittiwake
//! carries that out, so Stop, your names and tags, and asking before something
//! risky work the same whoever does the thinking.
//!
//! `brain/link.rs` finds out which AIs can be used and signs you in,
//! `brain/talk.rs` talks to each of them. Nothing here draws.

mod link;
mod talk;

use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering::SeqCst},
        mpsc::{Receiver, Sender, channel},
    },
    path::PathBuf,
    time::Duration,
};

use serde_json::{Value, json};

pub use link::{Link, button, connect, look, look_again};
pub use talk::Turn;

use crate::{hands::Done, memory::data_folder, prefs::Subscription};

/// Forgets the conversation after this long without a word.
const IDLE: Duration = Duration::from_secs(600);

// ------------------------------------------------------------------ what it says

/// Something to agree to first.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub title: String,
    pub why: String,
    pub yes: String,
}

/// One answer, taken apart.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Answer {
    /// As the AI writes them, `{"click": "save"}`.
    pub steps: Vec<Value>,
    /// Nothing is left to do when these have worked.
    pub done: bool,
    pub ask: Option<Ask>,
    pub show: Option<String>,
    pub say: Option<String>,
}

impl Answer {
    /// It should be JSON and nothing else. If it isn't, it's something to read.
    pub fn read(text: &str) -> Self {
        let text = text.trim();
        let object = || {
            // the first whole object, also between words or in a code block
            let from = text.find('{')?;
            let v = serde_json::Deserializer::from_str(&text[from..]).into_iter::<Value>().next()?.ok()?;
            ["do", "say", "show", "done", "ask"].iter().any(|k| v.get(k).is_some()).then_some(v)
        };
        let Some(v) = object() else {
            return Self { say: (!text.is_empty()).then(|| text.to_string()), done: true, ..Self::default() };
        };
        let word = |v: &Value| v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        let steps = match &v["do"] {
            Value::Array(l) => l.clone(),
            one @ Value::Object(_) => vec![one.clone()],
            _ => Vec::new(),
        };
        Self {
            ask: v["ask"].is_object().then(|| Ask {
                title: word(&v["ask"]["title"]).unwrap_or("Go ahead?".into()),
                why: word(&v["ask"]["why"]).unwrap_or_default(),
                yes: word(&v["ask"]["yes"]).unwrap_or("Yes".into()),
            }),
            done: v["done"] == json!(true),
            show: word(&v["show"]).filter(|_| steps.is_empty()),
            say: word(&v["say"]),
            steps,
        }
    }
}

/// The places in a step are in the picture; Ocellus wants them on the desktop.
pub fn to_desktop(steps: &mut [Value], screen: [i32; 4], scale: f32) {
    for s in steps {
        let Some(o) = s.as_object_mut() else { continue };
        for (k, v) in o.iter_mut() {
            if ["type", "keys", "open_app", "open_site"].contains(&k.as_str()) {
                continue;
            }
            let place = || {
                let (x, y) = v.as_str()?.trim().trim_matches(['(', ')', '[', ']']).split_once(',')?;
                Some((x.trim().parse::<f32>().ok()?, y.trim().parse::<f32>().ok()?))
            };
            if let Some((x, y)) = place() {
                *v = json!(format!("{},{}", screen[0] + (x * scale).round() as i32, screen[1] + (y * scale).round() as i32));
            }
        }
    }
}

/// Below this, Ocellus may have taken the wrong thing.
pub const SURE: f32 = 0.6;

/// What came of the steps, for the AI to read.
pub fn report(steps: &[Value], done: &[Done], end: &Result<(), String>) -> String {
    let mut lines = Vec::new();
    for (k, s) in steps.iter().enumerate() {
        let words = |k: &str| s[k].as_str().map(|t| format!("“{}”", t.replace('"', "").chars().take(80).collect::<String>()));
        let mut what = vec![s["do"].as_str().unwrap_or_default().to_string()];
        what.extend(["app", "site", "what", "text"].iter().find_map(|k| words(k)));
        what.extend(s["keys"].as_array().map(|l| l.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("+")));
        what.extend(words("to").map(|t| format!("to {t}")));
        what.extend(words("until").map(|t| format!("until {t}")));
        let mut line = format!("{}. {}: ", k + 1, what.join(" "));
        match (done.get(k), end) {
            (Some(d), _) => {
                line += "done";
                if let Some(s) = d.sure.filter(|s| *s < SURE) {
                    line += &format!(", but only {:.0}% sure that this was the right thing", s * 100.);
                }
                if let Some(c) = &d.called {
                    line += &format!(" (the program calls it “{c}”)");
                }
                lines.push(line);
            }
            (None, Err(why)) => {
                lines.push(line + "NOT DONE, " + why);
                match steps.len() - k - 1 {
                    0 => {}
                    1 => lines.push(format!("Step {} was not tried.", k + 2)),
                    _ => lines.push(format!("Steps {} to {} were not tried.", k + 2, steps.len())),
                }
                break;
            }
            (None, Ok(())) => lines.push(line + "done"),
        }
    }
    lines.join("\n")
}

/// What you want the AI to know or do every time, in a file of your own.
fn instructions_file() -> PathBuf {
    data_folder().join("instructions.txt")
}

pub fn instructions() -> Option<String> {
    let t: String = std::fs::read_to_string(instructions_file()).ok()?.trim().chars().take(4000).collect();
    (!t.is_empty()).then_some(t)
}

pub fn edit_instructions() {
    let f = instructions_file();
    if !f.exists() {
        let _ = std::fs::create_dir_all(data_folder()).and_then(|_| std::fs::write(&f, ""));
    }
    let _ = std::process::Command::new("notepad.exe").arg(f).spawn();
}

// ------------------------------------------------------------------ keeping an eye on it

/// What buttons that do something you can't take back begin with, and the
/// question for it. From `COSTS` on it's about money, and then it's asked even
/// if you said that word yourself.
const RISKY: [(&str, &str); 29] = [
    ("send", "Send"),
    ("verstuur", "Send"),
    ("verzend", "Send"),
    ("post", "Post"),
    ("tweet", "Post"),
    ("publish", "Publish"),
    ("publiceer", "Publish"),
    ("delete", "Delete"),
    ("verwijder", "Delete"),
    ("uninstall", "Uninstall"),
    ("sign", "Sign"),
    ("pay", "Pay"),
    ("betaal", "Pay"),
    ("buy", "Buy"),
    ("koop", "Buy"),
    ("purchase", "Buy"),
    ("complete purchase", "Buy"),
    ("confirm purchase", "Buy"),
    ("confirm payment", "Pay"),
    ("order", "Order"),
    ("place order", "Order"),
    ("place your order", "Order"),
    ("submit order", "Order"),
    ("confirm order", "Order"),
    ("bestel", "Order"),
    ("plaats bestelling", "Order"),
    ("subscribe", "Subscribe"),
    ("transfer", "Transfer"),
    ("donate", "Donate"),
];
const COSTS: usize = 11;

fn words(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

fn has(list: &[&str], w: &str) -> bool {
    list.contains(&w)
}

/// The AI should ask by itself before it does something risky. This looks over
/// its shoulder: a button that starts with such a word, while you said nothing
/// of the kind.
pub fn forgot_to_ask(steps: &[Value], said: &str) -> Option<Ask> {
    // "the sign in button", "the order history" and "the post from Maya" are fine
    const HARMLESS: [&str; 22] = [
        "in", "up", "out", "history", "status", "from", "by", "about", "titled", "field", "box", "menu", "tab", "folder", "list", "row",
        "link", "of", "with", "number", "details", "summary",
    ];
    const SMALL: [&str; 7] = ["the", "a", "an", "blue", "red", "green", "big"];
    let said = words(said);
    for s in steps {
        if !has(&["click", "double-click"], s["do"].as_str().unwrap_or_default()) {
            continue;
        }
        let what = s["what"].as_str().unwrap_or_default();
        let name: Vec<String> = words(what).into_iter().skip_while(|w| has(&SMALL, w)).collect();
        for (k, (risk, yes)) in RISKY.iter().enumerate() {
            let risk = words(risk);
            if !name.starts_with(&risk) || name.get(risk.len()).is_some_and(|n| has(&HARMLESS, n)) {
                continue;
            }
            let start: String = risk[0].chars().take(5).collect();
            if k < COSTS && said.iter().any(|w| w.starts_with(&start)) {
                continue;
            }
            return Some(Ask {
                title: format!("{yes} now?"),
                why: format!("The next step is a click on {}. Check the screen first.", what.replace('"', "")),
                yes: yes.to_string(),
            });
        }
    }
    None
}

/// Whether Ocellus can be trusted with a command by itself. It plans "click
/// save and type hello" at once and for free, but takes "play my liked songs"
/// for the name of a button. In doubt the AI gets it.
pub fn plain_enough(text: &str, steps: &[Value]) -> bool {
    const VERBS: [&str; 42] = [
        "click", "press", "tap", "hit", "push", "double", "right", "open", "launch", "start", "go", "switch", "type", "enter", "scroll",
        "drag", "hover", "point", "hold", "wait", "close", "select", "focus", "bring", "zoom", "undo", "redo", "copy", "paste", "cut",
        "save", "refresh", "reload", "minimize", "maximize", "back", "forward", "next", "previous", "search", "google", "visit",
    ];
    const POLITE: [&str; 11] = ["please", "can", "could", "you", "now", "ok", "okay", "hey", "just", "also", "quickly"];
    // what Ocellus would have to read, remember or work out
    const VAGUE: [&str; 32] = [
        "it", "them", "everything", "each", "every", "all", "any", "cheapest", "best", "latest", "newest", "biggest", "which", "what",
        "why", "how", "where", "who", "when", "if", "unless", "same", "other", "again", "instead", "details", "something", "someone",
        "explain", "summarize", "for", "about",
    ];
    let low = text.to_lowercase().replace("select all", "select").replace("search for ", "google ");
    if steps.is_empty() || low.trim_end().ends_with('?') {
        return false;
    }
    // what is typed may be anything, so that doesn't count
    let mut low = low;
    for t in steps.iter().filter_map(|s| s["text"].as_str()).map(|t| t.trim().to_lowercase()).filter(|t| !t.is_empty()) {
        low = low.replacen(&t, " ", 1);
    }
    for joint in [" and then ", " then ", " and ", ", "] {
        low = low.replace(joint, "\n");
    }
    let parts: Vec<Vec<String>> = low.lines().map(words).filter(|p| !p.is_empty()).collect();
    let direct = parts.iter().all(|p| p.iter().find(|w| !has(&POLITE, w)).is_some_and(|w| has(&VERBS, w)));
    let vague = parts.iter().flatten().any(|w| has(&VAGUE, w));
    let names = steps.iter().all(|s| {
        ["what", "to", "until"].iter().filter_map(|k| s[*k].as_str()).all(|n| !n.starts_with("to ") && n.split_whitespace().count() <= 7)
    });
    direct && !vague && names && steps.len() >= parts.len()
}

/// Whether this may be all of what you're saying. "Click the" isn't.
pub fn whole(text: &str) -> bool {
    // "make sure it's" and "Tom's"
    const MORE: [&str; 45] = [
        "s",
        "the", "a", "an", "and", "or", "then", "to", "of", "in", "on", "at", "for", "from", "with", "by", "into", "my", "your", "is", "are",
        "that", "which", "because", "so", "but", "if", "uh", "um", "uhm", "eh", "hmm", "like", "click", "open", "go", "find", "de", "het", "een",
        "en", "van", "naar", "op", "met",
    ];
    let w = words(text);
    w.len() > 1 && !has(&MORE, &w[w.len() - 1])
}

/// The words, with every number as digits: first you hear "one, three and
/// five" and a moment later "1, 3 and 5".
fn spoken(s: &str) -> Vec<String> {
    const NUMBERS: [&str; 13] =
        ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
    let digits = |w: String| NUMBERS.iter().position(|n| *n == w).map_or(w, |n| n.to_string());
    words(s).into_iter().map(digits).collect()
}

/// The same words, whatever the commas and capitals.
pub fn same(a: &str, b: &str) -> bool {
    spoken(a) == spoken(b)
}

/// The same command, only heard a little better: "my like songs" and "my liked
/// songs". Only endings and little words may differ, because any other word can
/// change what has to happen: "the second one" and "the third one". And nothing
/// may differ if there are words to type or to look for.
pub fn near(a: &str, b: &str) -> bool {
    const EXACT: [&str; 22] = [
        "type", "write", "say", "says", "saying", "ask", "reply", "answer", "tell", "send", "message", "post", "comment", "enter", "search", "google",
        "look", "called", "named", "name", "rename", "email",
    ];
    const LITTLE: [&str; 6] = ["a", "an", "the", "and", "just", "please"];
    const ENDINGS: [&str; 4] = ["s", "d", "ed", "es"];
    let (a, b) = (spoken(a), spoken(b));
    if a == b {
        return true;
    }
    if a.iter().chain(&b).any(|w| has(&EXACT, w)) {
        return false;
    }
    let ending = |long: &str, short: &str| short.len() > 2 && long.strip_prefix(short).is_some_and(|end| ENDINGS.contains(&end));
    let core = |all: &[String]| all.iter().filter(|w| !has(&LITTLE, w)).cloned().collect::<Vec<_>>();
    let (a, b) = (core(&a), core(&b));
    a.len() == b.len() && a.iter().zip(&b).all(|(x, y)| x == y || ending(x, y) || ending(y, x))
}

// ------------------------------------------------------------------ the conversation

/// Number 0 only starts it.
type Order = (u64, Turn);

struct Open {
    which: (Subscription, usize),
    to: Sender<Order>,
    heard: Receiver<(u64, Result<String, String>)>,
    /// The question that still matters. An older one is given up.
    wanted: Arc<AtomicU64>,
}

impl Drop for Open {
    fn drop(&mut self) {
        self.wanted.store(u64::MAX, SeqCst);
    }
}

#[derive(Default)]
pub struct Brain {
    open: Option<Open>,
    asked: u64,
    waiting: bool,
}

impl Brain {
    fn send(&mut self, which: (Subscription, usize), o: Order) {
        let o = match &self.open {
            Some(b) if b.which == which => match b.to.send(o) {
                Ok(()) => return,
                // it waited for too long and ended
                Err(e) => e.0,
            },
            _ => o,
        };
        let (to, orders) = channel::<Order>();
        let (tell, heard) = channel();
        let wanted = Arc::new(AtomicU64::new(self.asked));
        let w = wanted.clone();
        std::thread::spawn(move || {
            let mut talk: Option<Box<dyn talk::Talk>> = None;
            while let Ok((id, turn)) = orders.recv_timeout(IDLE) {
                if talk.as_mut().is_none_or(|t| !t.alive()) {
                    talk = None;
                }
                let begun = match &talk {
                    Some(_) => Ok(()),
                    None => talk::begin(which.0, which.1).map(|t| talk = Some(t)),
                };
                if id == 0 {
                    continue;
                }
                let end = begun.and_then(|_| talk.as_mut().unwrap().ask(&turn, &|| w.load(SeqCst) != id));
                if tell.send((id, end)).is_err() {
                    return;
                }
            }
        });
        let _ = to.send(o);
        self.open = Some(Open { which, to, heard, wanted });
    }

    /// Start it, because a question may follow.
    pub fn warm(&mut self, which: Subscription, speed: usize) {
        if !self.waiting && self.open.as_ref().is_none_or(|b| b.which != (which, speed)) {
            self.send((which, speed), (0, Turn::default()));
        }
    }

    pub fn ask(&mut self, which: Subscription, speed: usize, t: Turn) {
        self.asked += 1;
        self.waiting = true;
        if let Some(b) = &self.open {
            b.wanted.store(self.asked, SeqCst);
        }
        self.send((which, speed), (self.asked, t));
    }

    /// Give up the question that it's thinking about.
    pub fn stop(&mut self) {
        self.waiting = false;
        self.asked += 1;
        if let Some(b) = &self.open {
            b.wanted.store(self.asked, SeqCst);
        }
    }

    /// The answer, once it's there.
    pub fn heard(&mut self) -> Option<Result<Answer, String>> {
        let b = self.open.as_ref()?;
        let end = b.heard.try_iter().filter(|(id, _)| *id == self.asked).last()?.1;
        self.waiting = false;
        Some(end.map(|t| Answer::read(&t)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn takes_answers_apart() {
        let a = Answer::read(r#"{"do":[{"click":"Send"}],"done":true,"ask":{"title":"Send this?","why":"To Maya","yes":"Send"}}"#);
        assert_eq!((a.steps.len(), a.done), (1, true));
        assert_eq!(a.ask.unwrap().title, "Send this?");
        let a = Answer::read("Sure!\n```json\n{\"say\": \"Port 3000 is {taken}\", \"show\": \"the terminal\"}\n```");
        assert_eq!((a.say.as_deref(), a.show.as_deref(), a.done), (Some("Port 3000 is {taken}"), Some("the terminal"), false));
        // no JSON at all, or something else with braces
        for t in ["I can't do that.", "use {a} here"] {
            assert_eq!(Answer::read(t), Answer { say: Some(t.into()), done: true, ..Default::default() });
        }
        assert_eq!(Answer::read(r#"{"do":{"keys":"enter"}}"#).steps, [json!({"keys": "enter"})]);
    }

    #[test]
    fn puts_places_on_the_desktop() {
        let mut s = vec![json!({"click": "100, 50"}), json!({"type": "1,2"}), json!({"click": "the 2nd, 3rd"}), json!({"drag": "(0,0)", "to": "10,10"})];
        to_desktop(&mut s, [1920, 0, 1920, 1080], 2.);
        assert_eq!(s, [json!({"click": "2120,100"}), json!({"type": "1,2"}), json!({"click": "the 2nd, 3rd"}), json!({"drag": "1920,0", "to": "1940,20"})]);
    }

    #[test]
    fn knows_half_a_sentence() {
        for t in ["open Helium and", "click the", "go to", "Open", "find the cheapest one, uh..."] {
            assert!(!whole(t), "{t}");
        }
        assert!(whole("open Helium and find me something fun") && whole("zoom in, please"));
        assert!(same("Open Helium, and go.", "open helium and go") && !same("open helium", "open helium and"));
    }

    #[test]
    fn knows_what_was_only_heard_better() {
        for (a, b) in [
            ("open Spotify and play my like songs", "Open Spotify and play my liked songs."),
            ("go to the settings and turn on dark mode", "go to settings and turn on the dark mode"),
            ("play", "Play."),
            ("tell it to do things one, three and five", "Tell it to do things 1, 3 and 5."),
        ] {
            assert!(near(a, b) && near(b, a), "{a}");
        }
        for (a, b) in [
            ("open Spotify and play", "open Spotify and play my liked songs"),
            ("close the first tab", "close the last tab"),
            ("go to the list on the left and then delete the second one", "go to the list on the left and then delete the third one"),
            ("open the chat with Tom and close all the other windows", "open the chat with Tim and close all the other windows"),
            ("close all the windows that are open right now", "do not close all the windows that are open right now"),
            ("open the first one and close it", "open the first one and close it now"),
            ("find it in there and type hello my friend", "find it in there and type hallo my friend"),
            ("close tab 3 of the window on the left", "close tab 4 of the window on the left"),
        ] {
            assert!(!near(a, b) && !near(b, a), "{a}");
        }
    }

    #[test]
    fn tells_what_came_of_it() {
        let steps = [
            json!({"do": "open", "app": "Mail"}),
            json!({"do": "click", "what": "the \"Reply\" button"}),
            json!({"do": "keys", "keys": ["ctrl", "a"]}),
            json!({"do": "type", "text": "Hi"}),
            json!({"do": "drag", "what": "the photo", "to": "the Trash"}),
        ];
        let done = [Done::default(), Done { sure: Some(0.41), called: Some("Reply all".into()), ..Done::default() }];
        assert_eq!(
            report(&steps, &done, &Err("cannot see it".into())),
            "1. open “Mail”: done\n2. click “the Reply button”: done, but only 41% sure that this was the right thing (the program calls it “Reply all”)\n\
             3. keys ctrl+a: NOT DONE, cannot see it\nSteps 4 to 5 were not tried."
        );
        assert!(report(&steps[4..], &[Done::default()], &Ok(())).ends_with("1. drag “the photo” to “the Trash”: done"));
    }

    #[test]
    fn asks_before_something_risky() {
        let ask = |what: &str, said: &str| forgot_to_ask(&[json!({"do": "click", "what": what})], said).map(|a| a.yes);
        assert_eq!(ask("the \"Send\" button", "answer this mail").as_deref(), Some("Send"));
        assert_eq!(ask("the Delete button below the mail", "clean up my inbox").as_deref(), Some("Delete"));
        assert_eq!(ask("Place order", "order the Boreal 32").as_deref(), Some("Order"));
        assert_eq!(ask("Buy now", "buy it").as_deref(), Some("Buy"));
        // you asked for it, or it's something else
        assert_eq!(ask("the Delete button", "delete all the newsletters"), None);
        assert_eq!(ask("Send", "send Maya a mail"), None);
        for what in ["the Sign in button", "Order history", "the post from Maya", "the Add to cart button", "the Sent folder", "Sort by: Popular"] {
            assert_eq!(ask(what, "look around"), None, "{what}");
        }
    }

    #[test]
    fn knows_what_ocellus_can_do() {
        let one = |what: &str| vec![json!({"do": "click", "what": what})];
        let two = || vec![json!({"do": "open", "app": "notepad"}), json!({"do": "type", "text": "x"})];
        let typed = |t: &[&str]| [vec![json!({"do": "open", "app": "Helium"})], t.iter().map(|t| json!({"do": "type", "text": t})).collect()].concat();
        for (text, steps) in [
            ("Click Save.", one("save")),
            ("Open Helium browser.", one("Helium browser")),
            ("open notepad and type hello, what a day for all of us", typed(&["hello, what a day for all of us"])),
            ("open my browser and search for cookies and then search for GitHub", typed(&["cookies", "GitHub", ""])),
            ("click the first result and scroll down to pricing", two()),
            ("please press ctrl s", one("x")),
            ("select all and copy", two()),
            ("search for the best monitor", typed(&["the best monitor"])),
            ("double click the holiday folder", one("the holiday folder")),
        ] {
            assert!(plain_enough(text, &steps), "{text}");
        }
        for (text, steps) in [
            ("open spotify and play my liked songs", one("the spotify and play my liked songs")),
            ("open my mail and delete all the newsletters", vec![json!({"do": "click", "what": "my mail"}), json!({"do": "click", "what": "to delete all the newsletters"})]),
            ("wait for the download to finish and then open it", two()),
            (
                "Open my browser and search for cookies, and then search for GitHub and find the most recent repository",
                typed(&["cookies", "GitHub", "the most recent repository"]),
            ),
            ("find the cheapest monitor on this page", two()),
            ("fill in this form with my details", two()),
            ("show me where the export button is", one("where the export button is")),
            ("rename this file to holiday", one("to rename this file")),
            ("what does this error mean?", one("x")),
            ("click the cheapest one", one("the cheapest one")),
            ("answer the last message with a thumbs up", two()),
            ("click save", vec![]),
        ] {
            assert!(!plain_enough(text, &steps), "{text}");
        }
    }

    /// Keeps a made-up key in Windows' safe, and sends it along to the server in
    /// `KITTIWAKE_API_URL`. Takes the key out again.
    #[test]
    #[ignore]
    fn keeps_a_key() {
        use crate::win32::{drop_secret, keep_secret, secret};
        assert_eq!(secret(), None, "there's a real key on this PC");
        assert!(matches!(link::check(Subscription::ApiKey), Link::SignedOut));
        assert!(keep_secret("sk-or-made-up-0123456789"));
        let kept = secret();
        let link = link::check(Subscription::ApiKey);
        let mut b = Brain::default();
        b.ask(Subscription::ApiKey, 1, Turn { text: "The user says: hi".into(), ..Turn::default() });
        let said = loop {
            if let Some(a) = b.heard() {
                break a;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        assert!(drop_secret());
        println!("{link:?} {said:?}");
        assert_eq!((kept.as_deref(), secret()), (Some("sk-or-made-up-0123456789"), None));
        assert!(said.is_ok());
    }

    /// A real conversation, about pictures of your choice:
    /// `AI=claude PICS="shop.jpg;mail.jpg" cargo test talks -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn talks() {
        let which = match std::env::var("AI").as_deref() {
            Ok("claude") => Subscription::Claude,
            Ok("chatgpt") => Subscription::ChatGpt,
            Ok("key") => Subscription::ApiKey,
            _ => Subscription::Local,
        };
        let speed = std::env::var("SPEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
        let pics: Vec<String> = std::env::var("PICS").unwrap_or_default().split(';').filter(|s| !s.is_empty()).map(Into::into).collect();
        println!("{:?}", link::check(which));
        let mut b = Brain::default();
        let wait = |b: &mut Brain| loop {
            if let Some(a) = b.heard() {
                break a;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        b.warm(which, speed);
        std::thread::sleep(Duration::from_secs(2));
        for (k, q) in ["add the cheapest one to my cart", "which of them is the largest?", "where do I sort these?"].iter().enumerate() {
            let t = Instant::now();
            let picture = pics.get(k).or(pics.last()).map(|p| talk::base64(&std::fs::read(p).unwrap()));
            b.ask(which, speed, Turn { text: format!("The user says: {q}"), first: "It is Friday.".into(), picture });
            println!("{q}\n   {:?} after {:.2} s", wait(&mut b), t.elapsed().as_secs_f32());
        }
        // told to stop halfway, and then it still knows what this is about
        b.ask(which, speed, Turn { text: "The user says: tell me a very long story".into(), ..Turn::default() });
        std::thread::sleep(Duration::from_millis(700));
        b.stop();
        let t = Instant::now();
        b.ask(which, speed, Turn { text: "The user says: what was my very first question, in their own words? And what day is it?".into(), ..Turn::default() });
        println!("after a stop: {:?} after {:.2} s", wait(&mut b), t.elapsed().as_secs_f32());
    }
}
