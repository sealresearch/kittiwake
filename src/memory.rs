//! What Kittiwake knows about this PC, so that Ocellus gets names it can work
//! with: the apps in your Start menu, names you gave things ("web" is Helium),
//! and tags on things without words ("render button" is that icon there).
//!
//! Ocellus turns "open heliuym browser" into a click on something called
//! "heliuym browser". `resolve` looks at that before it's carried out and
//! makes it: open Helium. Names and tags are kept in one file on this PC.

use std::{
    fs,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use gpui::Global;
use serde_json::{Value, json};

use crate::win32;

/// An app as the Start menu knows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppEntry {
    pub name: String,
    /// What Windows starts it by.
    pub id: String,
    /// Its program, if no other app uses the same one.
    pub exe: String,
}

/// `say` is what you call it, `means` what that is.
#[derive(Clone, Debug, PartialEq)]
pub struct Nick {
    pub say: String,
    pub means: String,
}

/// Something typed into the tab to teach Kittiwake, not to have it done.
#[derive(Clone, Debug, PartialEq)]
pub enum Lesson {
    Tag(String),
    Nick(Nick),
    Forget(String),
}

#[derive(Default)]
pub struct Memory {
    pub nicks: Vec<Nick>,
    /// As Ocellus describes them: `say`, `name`, `kind`, how it looks.
    pub tags: Vec<Value>,
    apps: Arc<Mutex<Vec<AppEntry>>>,
    /// The one that opens links, so "open my browser" works right away.
    browser: Arc<Mutex<Option<AppEntry>>>,
    asked: Option<Instant>,
    /// Where it's kept; nowhere in tests.
    file: Option<PathBuf>,
}

impl Global for Memory {}

/// Where Kittiwake keeps its things on this PC. `KITTIWAKE_DIR` puts them
/// somewhere else, for tests.
pub fn data_folder() -> PathBuf {
    match std::env::var_os("KITTIWAKE_DIR") {
        Some(d) => d.into(),
        None => PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Kittiwake"),
    }
}

// -------------------------------------------------------------------- words

/// Say nothing about which one is meant.
const SMALL: [&str; 24] = [
    "the", "a", "an", "my", "this", "that", "on", "in", "of", "to", "for", "with", "at", "and", "please", "up", "me",
    "button", "icon", "app", "application", "program", "window", "taskbar",
];
/// Also true of many apps, so it may be left out of a name or added to it.
const KINDS: [&str; 9] = ["browser", "editor", "launcher", "player", "client", "desktop", "nightly", "beta", "preview"];
/// Sites that are called like their address, and some that aren't.
const SITES: &str = "youtube google facebook instagram twitter reddit amazon netflix linkedin github ebay pinterest tiktok whatsapp dropbox paypal \
    airbnb booking etsy walmart bing yahoo stackoverflow quora medium imdb soundcloud hulu canva figma notion chatgpt";
const ADDRESSES: [(&str, &str); 14] = [
    ("spotify", "open.spotify.com"),
    ("gmail", "mail.google.com"),
    ("google maps", "maps.google.com"),
    ("google drive", "drive.google.com"),
    ("google docs", "docs.google.com"),
    ("google calendar", "calendar.google.com"),
    ("youtube music", "music.youtube.com"),
    ("wikipedia", "wikipedia.org"),
    ("twitch", "twitch.tv"),
    ("hugging face", "huggingface.co"),
    ("outlook", "outlook.live.com"),
    ("claude", "claude.ai"),
    ("discord", "discord.com"),
    ("hacker news", "news.ycombinator.com"),
];
const OPENS: [&str; 10] = ["open", "launch", "start", "run", "switch", "go", "bring", "show", "focus", "use"];
/// Apps whose names are also on many buttons and menus. With "app" behind it
/// the app is meant, otherwise the screen goes first.
const COMMON: [&str; 26] = [
    "settings", "mail", "photos", "calendar", "camera", "clock", "notes", "contacts", "reminders", "pages", "numbers",
    "run", "services", "family", "weather", "terminal", "copilot", "files", "file", "store", "news", "help", "search",
    "home", "code", "recorder",
];

fn words(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

fn core(s: &str) -> Vec<String> {
    let all = words(s);
    let some: Vec<String> = all.iter().filter(|w| !SMALL.contains(&w.as_str())).cloned().collect();
    if some.is_empty() { all } else { some }
}

/// How many letters to add, drop, change or swap to make one word the other.
fn typos(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for i in 0..=a.len() {
        for j in 0..=b.len() {
            d[i][j] = if i == 0 || j == 0 {
                i + j
            } else {
                let same = (a[i - 1] != b[j - 1]) as usize;
                let mut n = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + same);
                if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                    n = n.min(d[i - 2][j - 2] + 1);
                }
                n
            };
        }
    }
    d[a.len()][b.len()]
}

/// 1: the same word. Less: probably meant. 0: another word.
fn alike(a: &str, b: &str) -> f32 {
    if a == b {
        return 1.;
    }
    if a.chars().any(|c| c.is_ascii_digit()) || b.chars().any(|c| c.is_ascii_digit()) {
        return 0.;
    }
    let short = a.chars().count().min(b.chars().count());
    let allowed = match short {
        0..=3 => 0,
        4..=5 => 1,
        _ => 2,
    };
    let n = typos(a, b);
    // a typo is rarely in the first letter, and "mail" isn't a typo of "main"
    if n <= allowed && a.chars().next() == b.chars().next() && (short > 4 || a.chars().count() != b.chars().count()) {
        1. - 0.1 * n as f32
    } else {
        0.
    }
}

/// How well what somebody said fits a name: 1 is just that, 0 something else.
/// Every word that was said has to be in the name; the name may have more.
pub fn fits(said: &str, name: &str) -> f32 {
    let (ask, name) = (core(said), words(name));
    if ask.is_empty() || name.is_empty() {
        return 0.;
    }
    // "note pad", "t3code"
    let one = alike(&ask.concat(), &name.concat());
    if one > 0. {
        return one;
    }
    let (mut sum, mut used, mut n) = (0., vec![false; name.len()], 0.);
    for w in &ask {
        let (k, v) = name
            .iter()
            .enumerate()
            .filter(|(k, _)| !used[*k])
            .map(|(k, x)| (k, alike(w, x)))
            .fold((0, 0.), |a, b| if b.1 > a.1 { b } else { a });
        if v > 0. {
            used[k] = true;
            sum += v;
            n += 1.;
        } else if !KINDS.contains(&w.as_str()) {
            return 0.;
        }
    }
    if n == 0. {
        return 0.;
    }
    // what wasn't said counts by its length; versions and the like don't
    let left = |k: usize, x: &String| {
        !used[k] && !x.chars().any(|c| c.is_ascii_digit()) && !SMALL.contains(&x.as_str()) && !KINDS.contains(&x.as_str())
    };
    let all: usize = name.iter().map(|x| x.chars().count()).sum();
    let extra: usize = name.iter().enumerate().filter(|(k, x)| left(*k, x)).map(|(_, x)| x.chars().count()).sum();
    sum / n * (1. - 0.6 * extra as f32 / all as f32)
}

/// `"helium browser"` in a step of Ocellus, without its quotes.
fn plain(v: &Value) -> String {
    v.as_str().unwrap_or_default().replace('"', "")
}

/// Whether the command says to open this, and not to click it.
fn opens(text: &str, what: &str) -> bool {
    let (t, w) = (words(text), words(what));
    let Some(at) = (!w.is_empty()).then(|| t.windows(w.len()).position(|x| x == w)).flatten() else { return false };
    let verb = t[..at].iter().rev().find(|w| !SMALL.contains(&w.as_str()) && *w != "over" && *w != "back");
    verb.is_some_and(|v| OPENS.contains(&v.as_str()))
}

/// The address of a well-known site, also if its name is heard a bit wrong.
fn site(said: &str) -> Option<String> {
    let said = said.trim();
    if ["com", "org", "net", "io", "dev", "nl"].iter().any(|e| said.strip_suffix(e).is_some_and(|s| s.ends_with('.') && s.len() > 3)) && !said.contains(' ') {
        return Some(said.into());
    }
    let said = core(said).into_iter().filter(|w| !["website", "site", "page"].contains(&w.as_str())).collect::<String>();
    let names = ADDRESSES.iter().map(|(n, a)| (n.replace(' ', ""), a.to_string())).chain(SITES.split_whitespace().map(|n| (n.into(), format!("{n}.com"))));
    let best = names.map(|(n, a)| (alike(&said, &n), a)).max_by(|a, b| a.0.total_cmp(&b.0))?;
    (best.0 >= 0.9).then_some(best.1)
}

/// Names in quotes, or with a full stop behind them.
fn tidy(s: &str) -> String {
    let edge = |c: char| c.is_whitespace() || matches!(c, '"' | '“' | '”' | '‘' | '’' | '\'' | '.' | ',' | ':' | '!');
    s.trim_matches(edge).to_string()
}

/// A lesson, if the words are one: "tag this as render button", "when I say
/// web, open Helium", "web means Helium", "forget web".
pub fn lesson(text: &str) -> Option<Lesson> {
    let text = text.trim();
    let low = text.to_lowercase();
    if low.len() != text.len() || text.contains('\n') {
        return None;
    }
    // what's left of the original after this beginning
    let after = |start: &str| low.starts_with(start).then(|| text[start.len()..].to_string());
    let name = |s: String| Some(tidy(&s)).filter(|s| !core(s).is_empty() && s.chars().count() <= 60);

    for verb in ["tag ", "name ", "call ", "remember ", "add a tag ", "add tag "] {
        let Some(rest) = after(verb) else { continue };
        let l = rest.to_lowercase();
        for it in ["this thing as ", "this icon as ", "this button as ", "this as ", "that as ", "it as ", "this icon ", "this button ", "this ", "as ", "it "] {
            if verb == "remember " && !it.ends_with("as ") {
                continue;
            }
            if l.starts_with(it) {
                // "tag this big button as export"
                let from = if it == "this " { l.find(" as ").map_or(it.len(), |i| i + 4) } else { it.len() };
                return name(rest[from..].to_string()).map(Lesson::Tag);
            }
        }
        if verb.contains("tag") {
            return name(rest).map(Lesson::Tag);
        }
    }
    for start in ["this is called ", "this is the ", "this is my "] {
        if let Some(rest) = after(start) {
            return name(rest).map(Lesson::Tag);
        }
    }
    if let Some(rest) = ["forget about ", "forget the name ", "forget the tag ", "forget "].iter().find_map(|s| after(s)) {
        return name(rest).map(Lesson::Forget);
    }
    let pair = |rest: &str, between: &[&str]| {
        let l = rest.to_lowercase();
        // the first, and the longest one there: ", I mean " and not ", "
        let (at, len) = between.iter().filter_map(|b| l.find(b).map(|i| (i, b.len()))).min_by_key(|b| (b.0, usize::MAX - b.1))?;
        let bare = |s: &str| {
            let s = tidy(s);
            let cut = ["open up ", "open ", "launch ", "start "].iter().find(|v| s.to_lowercase().starts_with(**v)).map_or(0, |v| v.len());
            name(s[cut..].to_string())
        };
        Some(Lesson::Nick(Nick { say: bare(&rest[..at])?, means: bare(&rest[at + len..])? }))
    };
    if let Some(rest) = after("when i say ").or_else(|| after("if i say ")) {
        // "when I say open the web, I mean Helium"
        let rest = ["open the ", "open "].iter().find(|v| rest.to_lowercase().starts_with(**v)).map_or(&rest[..], |v| &rest[v.len()..]);
        const BETWEEN: [&str; 14] = [
            ", i mean ", " i mean ", ", it means ", " it means ", ", that means ", " that means ", ", then open ", ", open ", " open ", " launch ", " start ",
            ", use ", " use ", ", ",
        ];
        return pair(rest, &BETWEEN);
    }
    if let Some(rest) = after("remember that ").or_else(|| after("remember ")) {
        return pair(&rest, &[" means ", " is "]);
    }
    let l = pair(text, &[" means ", " is called "])?;
    // "click the one that means yes" is a command
    const NOT: [&str; 21] = [
        "click", "type", "find", "press", "open", "start", "launch", "show", "play", "go", "select", "search", "delete", "what", "which",
        "who", "how", "why", "where", "if", "there",
    ];
    matches!(&l, Lesson::Nick(n) if words(&n.say).len() <= 4 && !NOT.contains(&words(text)[0].as_str())).then_some(l)
}

// ------------------------------------------------------------------- memory

/// The step that opens this app. `look` is what to click if it won't start.
fn start(a: AppEntry, look: &str) -> Value {
    json!({"do": "open", "app": a.name, "id": a.id, "exe": a.exe, "look": look})
}

enum Known {
    Tag(String),
    App { app: AppEntry, sure: bool },
    Words(String),
}

impl Memory {
    pub fn load() -> Self {
        let file = data_folder().join("memory.json");
        let mut m = Memory { file: Some(file.clone()), ..Default::default() };
        let Ok(text) = fs::read_to_string(&file) else { return m };
        let Ok(v) = serde_json::from_str::<Value>(&text) else {
            // never write over something that can't be read
            let _ = fs::rename(&file, file.with_extension("damaged.json"));
            return m;
        };
        let list = |k: &str| v[k].as_array().cloned().unwrap_or_default();
        m.nicks = list("names")
            .iter()
            .filter_map(|n| Some(Nick { say: n["say"].as_str()?.into(), means: n["means"].as_str()?.into() }))
            .collect();
        m.tags = list("tags").into_iter().filter(|t| t["say"].is_string()).collect();
        m
    }

    fn save(&self) -> Result<(), String> {
        let Some(file) = &self.file else { return Ok(()) };
        let names: Vec<Value> = self.nicks.iter().map(|n| json!({"say": n.say, "means": n.means})).collect();
        let text = serde_json::to_string_pretty(&json!({"names": names, "tags": self.tags})).unwrap_or_default();
        let new = file.with_extension("new");
        file.parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|_| fs::write(&new, text))
            .and_then(|_| fs::rename(&new, file))
            .map_err(|e| format!("I couldn't save that: {e}"))
    }

    /// Read the list of apps again, in the background: one may be new.
    pub fn refresh(&mut self) {
        if self.asked.is_some_and(|t| t.elapsed() < Duration::from_secs(60)) {
            return;
        }
        self.asked = Some(Instant::now());
        let (to, browser) = (self.apps.clone(), self.browser.clone());
        std::thread::spawn(move || {
            let mut l = win32::apps();
            if l.is_empty() {
                return;
            }
            // manuals, websites and uninstallers are in the Start menu too
            l.retain(|a| {
                let (n, i) = (a.name.to_lowercase(), a.id.to_lowercase());
                !i.contains("://") && ![".html", ".url", ".chm", ".txt", ".pdf"].iter().any(|e| i.ends_with(e)) && !n.starts_with("uninstall")
            });
            let usual = win32::default_browser().unwrap_or_default().to_lowercase();
            *browser.lock().unwrap() = l.iter().find(|a| !usual.is_empty() && a.exe.to_lowercase() == usual).cloned();
            let exes: Vec<String> = l.iter().map(|a| a.exe.to_lowercase()).collect();
            for (a, e) in l.iter_mut().zip(&exes) {
                if exes.iter().filter(|x| *x == e).count() > 1 {
                    a.exe.clear();
                }
            }
            *to.lock().unwrap() = l;
        });
    }

    pub fn app_count(&self) -> usize {
        self.apps.lock().unwrap().len()
    }

    /// The app somebody means, and how well it fits.
    fn app(&self, said: &str) -> Option<(AppEntry, f32)> {
        if let ["browser"] | ["web", "browser"] | ["internet"] | ["internet", "browser"] = core(said).iter().map(String::as_str).collect::<Vec<_>>()[..]
            && let Some(b) = self.browser.lock().unwrap().clone()
        {
            return Some((b, 1.));
        }
        let l = self.apps.lock().unwrap();
        let mut all: Vec<(f32, &AppEntry)> = l.iter().map(|a| (fits(said, &a.name), a)).filter(|x| x.0 >= 0.5).collect();
        // of two that fit as well, the one with the shorter name
        all.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.name.len().cmp(&b.1.name.len())));
        all.first().map(|(f, a)| ((*a).clone(), *f))
    }

    fn known(&self, said: &str) -> Option<Known> {
        if let Some(t) = self.tags.iter().filter_map(|t| t["say"].as_str()).find(|s| fits(said, s) >= 0.8) {
            return Some(Known::Tag(t.into()));
        }
        if let Some(n) = self.nicks.iter().find(|n| fits(said, &n.say) >= 0.8) {
            return Some(match self.app(&n.means) {
                Some((app, f)) if f >= 0.7 => Known::App { app, sure: true },
                _ => Known::Words(n.means.clone()),
            });
        }
        self.app(said).map(|(app, f)| {
            let w = core(said);
            let common = w.len() == 1 && COMMON.contains(&w[0].as_str()) && !words(said).iter().any(|w| w == "app");
            Known::App { app, sure: f >= 0.7 && !common }
        })
    }

    /// "Open the browser, go to GitHub and find the newest one": the first two
    /// parts are clear by themselves and do no harm, so they can be done while
    /// you still talk. Gives the steps for them, up to the first other part.
    /// `over`: there's a pause after the last word.
    pub fn clear_parts(&self, text: &str, over: bool) -> Vec<Value> {
        // you may be changing your mind
        const DOUBT: [&str; 17] = [
            "no", "not", "or", "don", "dont", "never", "instead", "unless", "if", "when", "wait", "actually", "sorry", "mean", "before", "without",
            "rather",
        ];
        const JOINTS: [&str; 9] = [", and then ", " and then ", ", then ", ", and ", " then ", " and ", ", ", ". ", " go to "];
        let low = text.to_lowercase();
        let mut steps = Vec::new();
        if words(&low).iter().any(|w| DOUBT.contains(&w.as_str())) {
            return steps;
        }
        let mut rest = low.trim();
        loop {
            // the first joint, and the longest one there
            let joint = JOINTS.iter().filter_map(|j| rest.find(j).map(|at| (at, j.len(), *j))).min_by_key(|j| (j.0, usize::MAX - j.1));
            let (part, tail) = match joint {
                Some((at, _, " go to ")) => (&rest[..at], Some(&rest[at + 1..])),
                Some((at, n, _)) => (&rest[..at], Some(rest[at + n..].trim_start())),
                None => (rest, None),
            };
            // "okay, so open Helium"
            let hello = ["okay", "ok", "so", "hey", "well", "yeah", "yes", "alright", "right", "now", "please", "kittiwake"];
            if let Some(t) = tail.filter(|_| steps.is_empty() && words(part).iter().all(|w| hello.contains(&w.as_str()))) {
                rest = t;
                continue;
            }
            let Some((step, whole)) = self.clear_part(part) else { return steps };
            if !(tail.is_some() || over || whole) {
                return steps;
            }
            steps.push(step);
            match tail {
                Some(t) if !t.is_empty() => rest = t,
                _ => return steps,
            }
        }
    }

    /// The step, and whether the name is whole: nothing else starts like that.
    fn clear_part(&self, part: &str) -> Option<(Value, bool)> {
        let end = |c: char| c.is_whitespace() || ",.!?".contains(c);
        let polite = [
            "please ", "can you ", "could you ", "hey ", "ok ", "okay ", "now ", "just ", "so ", "well ", "yeah ", "yes ", "alright ", "right ", "first ",
            "then ", "also ", "quickly ", "i want you to ", "i want to ", "i wanna ", "let's ", "lets ", "go ahead and ",
        ];
        let mut part = part.trim_matches(end);
        while let Some(p) = polite.iter().find_map(|w| part.strip_prefix(w)) {
            part = p.trim_start_matches(end);
        }
        // "openhelium" is what's heard sometimes
        let (verb, name) = ["open up ", "open ", "launch ", "start ", "switch to ", "go to ", "visit ", "open"].iter().find_map(|v| Some((*v, part.strip_prefix(v)?)))?;
        let to_site = ["go to ", "visit "].contains(&verb);
        if core(name).is_empty() || words(name).len() > 5 {
            return None;
        }
        let letters = |s: &str| core(s).concat();
        let said = letters(name);
        let app = || {
            let named = self.nicks.iter().any(|n| fits(name, &n.say) >= 0.8);
            let Known::App { app, sure: true } = self.known(name)? else { return None };
            let fit = self.app(name).map_or(0., |a| a.1);
            let longer = self.apps.lock().unwrap().iter().any(|a| letters(&a.name).starts_with(&said) && letters(&a.name) != said);
            (named || fit >= 0.9).then(|| (start(app, ""), named || fit == 1. && !longer))
        };
        let web = || site(name).map(|s| (json!({"do": "open", "site": s}), false));
        if to_site { web().or_else(app) } else { app().or_else(web) }
    }

    /// The steps that Ocellus made of a command, with the things in it that
    /// are known here filled in.
    pub fn resolve(&self, text: &str, steps: Vec<Value>) -> Vec<Value> {
        if steps.is_empty() {
            // only a name: "helium"
            let low = text.trim().to_lowercase();
            let name = ["open ", "start ", "launch "].iter().find_map(|v| low.strip_prefix(v)).unwrap_or(text);
            return match self.known(name) {
                Some(Known::Tag(say)) => vec![json!({"do": "click", "what": say})],
                Some(Known::App { app, sure: true }) if words(name).len() <= 4 => vec![start(app, "")],
                _ => steps,
            };
        }
        steps
            .into_iter()
            .map(|mut s| {
                if s["do"] == "open" {
                    if let Some(a) = s["app"].as_str() {
                        if let Some(Known::App { app, .. }) = self.known(a) {
                            return start(app, "");
                        }
                    }
                    // "open spotify" is the app, if you have it; "go to spotify" the website
                    if let Some(site) = s["site"].as_str() {
                        let w = words(text);
                        let on_the_web = ["website", "site", "web", "page", "browser", "tab", "com"].iter().any(|x| w.iter().any(|y| y == x));
                        let host = site.split(['/', '?']).next().unwrap_or_default();
                        for part in host.split('.').filter(|p| !on_the_web && p.len() > 2) {
                            let said = w.windows(2).any(|x| x[1] == part && ["open", "launch", "start"].contains(&x[0].as_str()));
                            if let Some((app, f)) = self.app(part).filter(|_| said) {
                                if f >= 0.95 {
                                    return start(app, "");
                                }
                            }
                        }
                    }
                    return s;
                }
                for k in ["what", "to", "until"] {
                    let said = plain(&s[k]);
                    if said.is_empty() {
                        continue;
                    }
                    match self.known(&said) {
                        Some(Known::Tag(say)) => s[k] = json!(say),
                        Some(Known::App { app, sure }) if k == "what" && s["do"] == "click" && opens(text, &said) => {
                            return start(app, if sure { "" } else { &said });
                        }
                        // "click web": the thing that is called Helium
                        Some(Known::App { app, .. }) if self.nicks.iter().any(|n| fits(&said, &n.say) >= 0.8) => s[k] = json!(app.name),
                        Some(Known::Words(w)) => s[k] = json!(w),
                        // "open GetHub"
                        None if k == "what" && s["do"] == "click" && opens(text, &said) => {
                            if let Some(a) = site(&said) {
                                return json!({"do": "open", "site": a});
                            }
                        }
                        _ => {}
                    }
                }
                s
            })
            .collect()
    }

    /// The same for steps that the AI planned. It has heard of your names
    /// (`briefing`), so only apps and tags are looked up.
    pub fn resolve_planned(&self, steps: Vec<Value>) -> Vec<Value> {
        let tag = |said: &str| self.tags.iter().filter_map(|t| t["say"].as_str()).find(|s| core(s) == core(said));
        steps
            .into_iter()
            .map(|mut s| {
                if let Some(Known::App { app, .. }) = s["app"].as_str().and_then(|a| self.known(a)) {
                    return start(app, "");
                }
                for k in ["what", "to", "until"] {
                    if let Some(say) = tag(&plain(&s[k])) {
                        s[k] = json!(say);
                    }
                }
                s
            })
            .collect()
    }

    /// What the AI should know about this PC before it starts.
    pub fn briefing(&self) -> String {
        let mut l = Vec::new();
        let mut apps: Vec<String> = self.apps.lock().unwrap().iter().map(|a| a.name.clone()).collect();
        apps.sort_by_key(|a| a.to_lowercase());
        apps.truncate(250);
        if !apps.is_empty() {
            l.push(format!("Apps on this PC: {}.", apps.join(", ")));
        }
        if let Some(b) = &*self.browser.lock().unwrap() {
            l.push(format!("The browser is {}, and open_site opens pages in it, so don't open it first and don't press keys for its address bar. If it's in front already, open_site uses the tab that's there; {{\"keys\": \"ctrl+t\"}} before it keeps that page.", b.name));
        }
        for n in &self.nicks {
            l.push(format!("The user calls {} “{}”.", n.means, n.say));
        }
        let tags: Vec<String> = self.tags.iter().filter_map(|t| t["say"].as_str()).map(|s| format!("“{s}”")).collect();
        if !tags.is_empty() {
            l.push(format!("The user pointed these things out to Ocellus, so it knows them by these names: {}.", tags.join(", ")));
        }
        l.join("\n")
    }

    /// Learn a name. Returns what to say about it.
    pub fn learn(&mut self, n: Nick) -> Result<String, String> {
        let app = self.app(&n.means).filter(|a| a.1 >= 0.7).map(|a| a.0.name);
        let n = Nick { means: app.clone().unwrap_or(n.means), ..n };
        self.drop_name(&n.say);
        let said = match app {
            Some(a) => format!("Got it. “{}” is {a}.", n.say),
            None => format!("Got it. “{}” means “{}”.", n.say, n.means),
        };
        self.nicks.push(n);
        self.save().map(|_| said)
    }

    /// Keep a tag as Ocellus described it.
    pub fn tag(&mut self, t: Value) -> Result<String, String> {
        let say = t["say"].as_str().unwrap_or_default().to_string();
        self.drop_name(&say);
        self.tags.push(t);
        self.save().map(|_| format!("Got it. That's “{say}” from now on."))
    }

    fn drop_name(&mut self, say: &str) -> bool {
        let (say, before) = (core(say), self.nicks.len() + self.tags.len());
        self.nicks.retain(|n| core(&n.say) != say);
        self.tags.retain(|t| core(t["say"].as_str().unwrap_or_default()) != say);
        self.nicks.len() + self.tags.len() < before
    }

    pub fn forget(&mut self, say: &str) -> Result<String, String> {
        if !self.drop_name(say) {
            return Ok(format!("I don't have a name or tag “{say}”."));
        }
        self.save().map(|_| format!("Forgotten: “{say}”."))
    }

    pub fn forget_all(&mut self) -> Result<(), String> {
        self.nicks.clear();
        self.tags.clear();
        self.save()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pc() -> Memory {
        let names = [
            "Helium", "Zen", "Zen Private Browsing", "T3 Code (Nightly)", "File Explorer", "Settings", "Mail", "Notepad",
            "Spotify", "Steam", "Genshin Impact", "Blender 5.3", "Calculator", "Calculator Tools 10.0", "Microsoft Edge",
            "Visual Studio Installer", "Python 3.14 (64-bit)", "NVIDIA App", "Custom Mail", "Terminal", "Discord",
        ];
        let m = Memory::default();
        *m.apps.lock().unwrap() =
            names.iter().map(|n| AppEntry { name: n.to_string(), id: format!("id.{n}"), exe: String::new() }).collect();
        m
    }
    fn click(what: &str) -> Vec<Value> {
        vec![json!({"do": "click", "what": what})]
    }
    /// What a command opens, or else what it clicks.
    fn does(m: &Memory, text: &str, steps: Vec<Value>) -> String {
        let s = m.resolve(text, steps);
        let Some(s) = s.first() else { return "nothing".into() };
        let look = if s["look"].as_str().is_some_and(|l| !l.is_empty()) { "look, " } else { "" };
        match s["do"].as_str() {
            Some("open") => format!("{look}open {}", s["app"].as_str().unwrap_or_default()),
            _ => format!("click {}", s["what"].as_str().unwrap_or_default()),
        }
    }

    #[test]
    fn knows_your_apps() {
        let m = pc();
        for (text, what, want) in [
            ("open helium browser", "\"helium browser\"", "open Helium"),
            ("open heliuym browser", "\"heliuym browser\"", "open Helium"),
            ("open hleium", "\"hleium\"", "open Helium"),
            ("switch to t3 code", "\"t3 code\"", "open T3 Code (Nightly)"),
            ("open up my zen browser please", "\"zen\" browser", "open Zen"),
            ("launch blender", "\"blender\"", "open Blender 5.3"),
            ("open calculator", "\"calculator\"", "open Calculator"),
            ("open note pad", "\"note pad\"", "open Notepad"),
            ("open the nvidia app", "the \"nvidia\" app", "open NVIDIA App"),
            ("open genshin", "\"genshin\"", "open Genshin Impact"),
            // words that are on buttons too: the screen goes first
            ("open settings", "\"settings\"", "look, open Settings"),
            ("open the settings app", "the \"settings\" app", "open Settings"),
            ("open file", "\"file\"", "look, open File Explorer"),
            // not an app, or not to be opened
            ("click helium", "\"helium\"", "click \"helium\""),
            ("open the first result", "the first result", "click the first result"),
            ("open work mail", "\"work mail\"", "click \"work mail\""),
            ("open my documents folder", "\"documents\" folder", "click \"documents\" folder"),
            ("click save", "\"save\"", "click \"save\""),
        ] {
            assert_eq!(does(&m, text, click(what)), want, "{text}");
        }
        assert_eq!(does(&m, "helium", vec![]), "open Helium");
        assert_eq!(does(&m, "what is the weather like", vec![]), "nothing");
        assert_eq!(does(&m, "open notepad", vec![json!({"do": "open", "app": "notepad"})]), "open Notepad");
        assert_eq!(does(&m, "open the browser", vec![json!({"do": "open", "app": "browser"})]), "open browser");
        let site = |text: &str, to: &str| m.resolve(text, vec![json!({"do": "open", "site": to})])[0].clone();
        assert_eq!(site("open spotify", "open.spotify.com")["app"], "Spotify");
        assert_eq!(site("open discord and click general", "discord.com")["app"], "Discord");
        for (text, to) in [
            ("go to spotify", "open.spotify.com"),
            ("open the spotify website", "open.spotify.com"),
            ("open spotify.com", "spotify.com"),
            ("open gmail", "mail.google.com"),
            ("open youtube", "youtube.com"),
        ] {
            assert_eq!(site(text, to)["site"], to, "{text}");
        }
    }

    #[test]
    fn starts_with_what_is_clear() {
        let mut m = pc();
        *m.browser.lock().unwrap() = m.app("helium").map(|a| a.0);
        m.nicks.push(Nick { say: "music".into(), means: "Spotify".into() });
        let parts = |t: &str, over: bool| -> String {
            let name = |s: &Value| s["app"].as_str().or(s["site"].as_str()).unwrap().to_string();
            m.clear_parts(t, over).iter().map(name).collect::<Vec<_>>().join(" ")
        };
        // while you're still talking
        for (t, done) in [
            ("Open", ""),
            ("Open the", ""),
            ("Open the bro", ""),
            ("Open the browser", "Helium"),
            ("Open the browser and go to", "Helium"),
            ("Open the browser and go to git", "Helium"),
            ("Open the browser and go to GitHub", "Helium"),
            ("Open the browser and go to GitHub and", "Helium"),
            ("Open the browser and go to GitHub and find", "Helium github.com"),
            ("Open my browser go to get hub, and find", "Helium github.com"),
            ("Openhelium browser, go to GitHub, then find the newest one", "Helium github.com"),
            // there's more that starts like that
            ("open zen", ""),
            ("open zen and", ""),
            ("open zen and go", "Zen"),
            ("go to google", ""),
            ("please open up Spotify, then play my liked songs", "Spotify"),
            ("open music", "Spotify"),
            ("open youtube and look for cats", "youtube.com"),
            ("go to spotify and play", "open.spotify.com"),
            ("open spotify and play", "Spotify"),
            ("open notepad and type hello", "Notepad"),
            ("okay, so can you please open henium browser and search", "Helium"),
        ] {
            assert_eq!(parts(t, false), done, "{t}");
        }
        // at a pause
        for (t, done) in [("open zen", "Zen"), ("open the browser and go to GitHub.", "Helium github.com"), ("go to hacker news", "news.ycombinator.com"), ("open example.com", "example.com")] {
            assert_eq!(parts(t, true), done, "{t}");
        }
        // not clear, or not harmless
        for t in [
            "open Git up and find something fun",
            "open settings and turn on dark mode", // of the app you're in, or of Windows?
            "open Helium, no, Spotify",
            "open Spotify if it isn't open yet, and play something",
            "don't open Helium and find it here",
            "find the cheapest monitor and open Helium",
            "open my last mail and answer it",
            "go to the settings page and turn it off",
            "start a new game and win it",
            "close Helium and go home",
        ] {
            assert_eq!(parts(t, true), "", "{t}");
        }
    }

    #[test]
    fn uses_names_and_tags() {
        let mut m = pc();
        assert_eq!(m.learn(Nick { say: "web".into(), means: "helium browser".into() }).unwrap(), "Got it. “web” is Helium.");
        assert_eq!(m.learn(Nick { say: "my browser".into(), means: "Helium".into() }).unwrap(), "Got it. “my browser” is Helium.");
        assert_eq!(m.learn(Nick { say: "my tunes".into(), means: "the liked songs playlist".into() }).unwrap(), "Got it. “my tunes” means “the liked songs playlist”.");
        m.tag(json!({"say": "render button", "name": "", "at": [5, 5]})).unwrap();
        assert_eq!(does(&m, "open web", click("\"web\"")), "open Helium");
        assert_eq!(does(&m, "web", vec![]), "open Helium");
        assert_eq!(does(&m, "click web", click("\"web\"")), "click Helium");
        assert_eq!(does(&m, "open the browser", vec![json!({"do": "open", "app": "browser"})]), "open Helium");
        assert_eq!(does(&m, "Open the browser", vec![]), "open Helium");
        // without a name of your own, it's the one that opens links
        let n = pc();
        *n.browser.lock().unwrap() = Some(AppEntry { name: "Zen".into(), ..Default::default() });
        for s in ["open browser", "Open my web browser", "start the internet"] {
            assert_eq!(does(&n, s, vec![]), "open Zen", "{s}");
        }
        assert_eq!(does(&n, "open helium browser", click("helium browser")), "open Helium");
        assert_eq!(does(&m, "open my tunes", click("my tunes")), "click the liked songs playlist");
        assert_eq!(does(&m, "click the render button", click("the \"render\" button")), "click render button");
        assert_eq!(does(&m, "render button", vec![]), "click render button");
        let drag = m.resolve("drag the cube to the render button", vec![json!({"do": "drag", "what": "the cube", "to": "the \"render\" button"})]);
        assert_eq!(drag[0]["to"], "render button");
        // a new meaning takes the place of the old one
        m.learn(Nick { say: "Web".into(), means: "zen".into() }).unwrap();
        assert_eq!(does(&m, "open web", click("\"web\"")), "open Zen");
        assert_eq!(m.nicks.len(), 3);
        assert_eq!(m.forget("the render button").unwrap(), "Forgotten: “the render button”.");
        assert_eq!(m.forget("banana").unwrap(), "I don't have a name or tag “banana”.");
        assert!(m.tags.is_empty());
    }

    /// The real list of this PC. Needs Windows.
    #[test]
    #[cfg(target_os = "windows")]
    fn reads_the_start_menu() {
        let (t, l) = (Instant::now(), win32::apps());
        println!("{} apps in {:?}, {} with a program", l.len(), t.elapsed(), l.iter().filter(|a| !a.exe.is_empty()).count());
        l.iter().filter(|a| ["Helium", "Notepad", "Cursor", "Steam", "Spotify", "Discord", "Zen", "T3 Code (Nightly)", "Microsoft Edge", "File Explorer"].contains(&a.name.as_str())).for_each(|a| println!("{a:?}"));
        assert!(l.iter().any(|a| !a.id.is_empty() && !a.name.is_empty()));
    }

    #[test]
    fn hears_lessons() {
        let tag = |s: &str| Some(Lesson::Tag(s.into()));
        let nick = |a: &str, b: &str| Some(Lesson::Nick(Nick { say: a.into(), means: b.into() }));
        for (text, want) in [
            ("tag this as render button", tag("render button")),
            ("Tag this as “Render button”.", tag("Render button")),
            ("tag render button", tag("render button")),
            ("tag this big button as export", tag("export")),
            ("call this my mixer", tag("my mixer")),
            ("this is called big red", tag("big red")),
            ("remember this as export", tag("export")),
            ("when I say web, open Helium", nick("web", "Helium")),
            ("when i say web i mean helium browser", nick("web", "helium browser")),
            ("when I say open the web, I mean Helium", nick("web", "Helium")),
            ("when I say the web, I mean open Helium.", nick("the web", "Helium")),
            ("when I say web, then open Helium", nick("web", "Helium")),
            ("when I say tunes, use Spotify", nick("tunes", "Spotify")),
            ("web means Helium", nick("web", "Helium")),
            ("remember that web is helium", nick("web", "helium")),
            ("forget web", Some(Lesson::Forget("web".into()))),
            ("The browser is called Helium.", nick("The browser", "Helium")),
            ("open helium", None),
            ("open the file that is called notes", None),
            ("what is called a verb", None),
            ("click save", None),
            ("click the one that means yes", None),
            ("call mom", None),
            ("name the file report", None),
            ("type tag this as x", None),
            ("what is the weather like", None),
            ("tag", None),
        ] {
            assert_eq!(lesson(text), want, "{text}");
        }
    }
}
