//! Talking to each AI.
//!
//! - Claude and ChatGPT run on the plan you already have, through the programs
//!   that come with them (Claude Code and Codex) and the login in there. Both
//!   are started without any tools, plug-ins or settings of their own.
//! - An API key or a model on this PC gets the same over HTTP.

use std::{
    io::{BufRead, BufReader, Read, Write},
    path::PathBuf,
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{Receiver, RecvTimeoutError, channel},
    time::{Duration, Instant},
};

use serde_json::{Map, Value, json};

use super::link::{claude, codex, run};
use crate::{
    fetch::{curl, quiet},
    memory::data_folder,
    prefs::Subscription,
    win32,
};

/// How it has to answer.
const GUIDE: &str = include_str!("guide.md");
/// Longest silence in the middle of an answer.
const SILENCE: Duration = Duration::from_secs(90);
const STOPPED: &str = "stopped";

/// One message to it.
#[derive(Clone, Default)]
pub struct Turn {
    pub text: String,
    /// What it should know at the start of a conversation.
    pub first: String,
    /// The screen, a JPEG as base64.
    pub picture: Option<String>,
}

impl Turn {
    fn words(&self, new: &mut bool) -> String {
        let first = std::mem::replace(new, false) && !self.first.is_empty();
        if first { format!("{}\n\n{}", self.first, self.text) } else { self.text.clone() }
    }
}

/// One way to reach one AI. Remembers the conversation.
pub trait Talk {
    /// Waits for the whole answer, or until `over` says that nobody wants it.
    fn ask(&mut self, t: &Turn, over: &dyn Fn() -> bool) -> Result<String, String>;
    /// Whether the conversation can go on after this.
    fn alive(&mut self) -> bool;
}

/// `speed` as in `prefs::SPEEDS`: 0 thinks longest.
pub fn begin(which: Subscription, speed: usize) -> Result<Box<dyn Talk>, String> {
    let effort = if speed == 0 { "medium" } else { "low" };
    let http = |at: Server, key: Option<String>| Box::new(Http { at, key, talk: Vec::new(), effort });
    match which {
        Subscription::Claude => Ok(Box::new(Claude::start(effort)?)),
        Subscription::ChatGpt => Ok(Box::new(ChatGpt::start(speed, effort)?)),
        Subscription::ApiKey => {
            let key = win32::secret().ok_or("There's no API key yet. Add it in Settings.")?;
            Ok(http(Server::for_key(&key)?, Some(key)))
        }
        Subscription::Local => Ok(http(Server::on_this_pc().ok_or("No local model is running. Start Ollama or LM Studio first.")?, None)),
        Subscription::None | Subscription::Gemini => Err("No AI is linked yet.".into()),
    }
}

/// The first line of what a program or server complains about.
fn short(s: &str) -> String {
    let l = s.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
    let mut o: String = l.chars().take(220).collect();
    if o.len() < l.len() {
        o.push('…');
    }
    o
}

// ------------------------------------------------------------------ a program on this PC

/// A program that gets and gives lines of JSON.
struct Lines {
    name: &'static str,
    child: Child,
    to: ChildStdin,
    from: Receiver<Value>,
    _leash: Option<win32::Leash>,
}

impl Drop for Lines {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Lines {
    fn start(name: &'static str, mut c: Command) -> Result<Self, String> {
        // an empty folder, so it finds no project to read
        let dir = data_folder().join("ai").join("empty");
        std::fs::create_dir_all(&dir).map_err(|e| format!("Can't write to {}: {e}", dir.display()))?;
        let mut child = c
            .current_dir(dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Can't start {name}: {e}"))?;
        let leash = win32::leash(&child);
        let (tx, from) = channel();
        let (to, out, err) = (child.stdin.take().unwrap(), child.stdout.take().unwrap(), child.stderr.take().unwrap());
        std::thread::spawn(move || {
            let why = std::thread::spawn(move || BufReader::new(err).lines().map_while(Result::ok).filter(|l| !l.trim().is_empty()).last());
            for l in BufReader::new(out).lines().map_while(Result::ok) {
                if let Ok(v) = serde_json::from_str(&l)
                    && tx.send(v).is_err()
                {
                    return;
                }
            }
            let _ = tx.send(json!({"gone": why.join().ok().flatten()}));
        });
        Ok(Self { name, child, to, from, _leash: leash })
    }

    fn send(&mut self, v: &Value) {
        // if it's gone, `until` says so
        let _ = writeln!(self.to, "{v}").and_then(|_| self.to.flush());
    }

    /// Read on until `wanted` makes something of a line. Once `over` is true it
    /// sends `hush`, and gives up two seconds later.
    fn until<T>(&mut self, over: &dyn Fn() -> bool, hush: &Value, mut wanted: impl FnMut(&Value) -> Option<T>) -> Result<T, String> {
        let (mut last, mut hushed) = (Instant::now(), None);
        loop {
            match self.from.recv_timeout(Duration::from_millis(20)) {
                Ok(v) if v.get("gone").is_some() => {
                    let why = v["gone"].as_str().map(|w| format!(": {}", short(w))).unwrap_or(".".into());
                    return Err(format!("{} stopped{why}", self.name));
                }
                Ok(v) => {
                    last = Instant::now();
                    if let Some(t) = wanted(&v) {
                        return Ok(t);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(format!("{} stopped.", self.name)),
            }
            if hushed.is_none() && over() {
                self.send(hush);
                hushed = Some(Instant::now());
            }
            let stuck = hushed.is_some_and(|t| t.elapsed() > Duration::from_secs(2));
            if stuck || last.elapsed() > SILENCE {
                let _ = self.child.kill();
                let _ = self.child.wait();
                return Err(if stuck { STOPPED.into() } else { format!("{} doesn't answer.", self.name) });
            }
        }
    }

    fn alive(&mut self) -> bool {
        self.child.try_wait().is_ok_and(|s| s.is_none())
    }
}

// --- Claude, through Claude Code

struct Claude {
    lines: Lines,
    new: bool,
}

impl Claude {
    fn start(effort: &str) -> Result<Self, String> {
        let p = claude().ok_or("Claude Code isn't on this PC. You can get it through Settings.")?;
        let mut c = quiet(&p);
        c.args(["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose"])
            // only our own words, and nothing it could do by itself
            .args(["--system-prompt", GUIDE, "--tools", "", "--strict-mcp-config", "--mcp-config", r#"{"mcpServers":{}}"#])
            .args(["--setting-sources", "", "--disable-slash-commands", "--no-session-persistence"])
            .args(["--model", "claude-opus-5-5", "--effort", effort]);
        Ok(Self { lines: Lines::start("Claude", c)?, new: true })
    }
}

impl Talk for Claude {
    fn ask(&mut self, t: &Turn, over: &dyn Fn() -> bool) -> Result<String, String> {
        let mut content = Vec::new();
        if let Some(p) = &t.picture {
            content.push(json!({"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": p}}));
        }
        content.push(json!({"type": "text", "text": t.words(&mut self.new)}));
        self.lines.send(&json!({"type": "user", "message": {"role": "user", "content": content}}));
        let hush = json!({"type": "control_request", "request_id": "stop", "request": {"subtype": "interrupt"}});
        let end = self.lines.until(over, &hush, |v| (v["type"] == "result").then(|| v.clone()))?;
        if over() {
            return Err(STOPPED.into());
        }
        let text = end["result"].as_str().unwrap_or_default();
        if end["subtype"] == "success" && end["is_error"] != json!(true) {
            return Ok(text.into());
        }
        Err(match short(text) {
            s if s.is_empty() => "Claude couldn't answer.".into(),
            s if s.contains("/login") => "Claude isn't signed in any more. You can sign in again in Settings.".into(),
            s => format!("Claude says: {s}"),
        })
    }

    fn alive(&mut self) -> bool {
        self.lines.alive()
    }
}

// --- ChatGPT, through Codex

struct ChatGpt {
    lines: Lines,
    asked: u64,
    thread: String,
    effort: &'static str,
    new: bool,
}

/// Parts of Codex that Kittiwake has no use for.
const OFF: &str = "shell_tool unified_exec multi_agent apps plugins goals image_generation sleep_tool computer_use browser_use \
    in_app_browser tool_suggest hooks view_image shell_snapshot workspace_dependencies remote_plugin";
const SETTINGS: [&str; 8] = [
    "agents.enabled=false",
    "project_doc_max_bytes=0",
    "include_permissions_instructions=false",
    "include_apps_instructions=false",
    "include_environment_context=false",
    "include_collaboration_mode_instructions=false",
    "skills.include_instructions=false",
    "web_search=\"disabled\"",
];

/// Where Codex keeps its login and its list of models.
fn codex_home() -> PathBuf {
    match std::env::var_os("CODEX_HOME") {
        Some(d) => d.into(),
        None => PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(".codex"),
    }
}

/// The model to use, from Codex's own list: the first of ours that your plan
/// has, or else the one it puts first. With it comes a list of only that one,
/// in which the model has no tools.
fn pick_model(list: &Value, speed: usize) -> Option<(String, Value)> {
    let ours = if speed == 0 { ["gpt-6.2-sol", "gpt-6.1-sol", "gpt-6.1-terra"] } else { ["gpt-6.1-terra", "gpt-6.2-sol", "gpt-6.1-sol"] };
    let all = list["models"].as_array()?;
    let first = || all.iter().filter(|m| m["visibility"] != "hide").min_by_key(|m| m["priority"].as_i64().unwrap_or(i64::MAX));
    let mut m = ours.iter().find_map(|n| all.iter().find(|m| m["slug"] == *n)).or_else(first)?.clone();
    for (k, v) in [
        ("tool_mode", json!("direct")),
        ("multi_agent_version", json!("v1")),
        ("experimental_supported_tools", json!([])),
        ("supports_search_tool", json!(false)),
        ("apply_patch_tool_type", Value::Null),
        ("shell_type", json!("disabled")),
    ] {
        m[k] = v;
    }
    Some((m["slug"].as_str()?.into(), json!({"models": [m]})))
}

impl ChatGpt {
    fn start(speed: usize, effort: &'static str) -> Result<Self, String> {
        let p = codex().ok_or("Codex isn't on this PC. You can get it through Settings.")?;
        let mut c = quiet(&p);
        c.arg("app-server");
        c.args(OFF.split_whitespace().flat_map(|f| ["--disable", f]));
        c.args(SETTINGS.iter().flat_map(|s| ["-c", *s]));
        let list = std::fs::read_to_string(codex_home().join("models_cache.json")).ok();
        let picked = list.and_then(|l| pick_model(&serde_json::from_str(&l).ok()?, speed));
        if let Some((name, only)) = &picked {
            let dir = data_folder().join("ai");
            let file = dir.join(format!("{name}.json"));
            if std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&file, only.to_string())).is_ok() {
                c.args(["-c", &format!("model_catalog_json='{}'", file.display())]);
            }
        }
        let mut me = Self { lines: Lines::start("ChatGPT", c)?, asked: 0, thread: String::new(), effort, new: true };
        me.call("initialize", json!({"clientInfo": {"name": "kittiwake", "title": "Kittiwake", "version": env!("CARGO_PKG_VERSION")}}))?;
        me.lines.send(&json!({"method": "initialized", "params": {}}));
        // what you added to Codex yourself stays out of this
        let config = me.call("config/read", json!({"includeLayers": false}))?;
        let yours = config["config"]["mcp_servers"].as_object().into_iter().flatten();
        let off: Map<String, Value> = yours.map(|(k, _)| (k.clone(), json!({"enabled": false}))).collect();
        let mut how = json!({
            "ephemeral": true,
            "sandbox": "read-only",
            "approvalPolicy": "never",
            "baseInstructions": GUIDE,
            "config": {"mcp_servers": off},
        });
        if let Some((name, _)) = picked {
            how["model"] = json!(name);
        }
        if speed == 2 {
            // answers sooner, and counts for more of the plan
            how["serviceTier"] = json!("priority");
        }
        me.thread = me.call("thread/start", how)?["thread"]["id"].as_str().ok_or("ChatGPT didn't start.")?.into();
        Ok(me)
    }

    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.asked += 1;
        let id = json!(self.asked);
        self.lines.send(&json!({"id": id, "method": method, "params": params}));
        let v = self.lines.until(&|| false, &Value::Null, |v| (v["id"] == id && v.get("method").is_none()).then(|| v.clone()))?;
        match v["error"]["message"].as_str() {
            Some(e) => Err(gpt_says(e)),
            None => Ok(v["result"].clone()),
        }
    }
}

fn gpt_says(e: &str) -> String {
    let (e, low) = (short(e), e.to_lowercase());
    if ["not logged in", "401", "sign in again", "log in again"].iter().any(|s| low.contains(s)) {
        "ChatGPT isn't signed in any more. You can sign in again in Settings.".into()
    } else {
        format!("ChatGPT says: {e}")
    }
}

impl Talk for ChatGpt {
    fn ask(&mut self, t: &Turn, over: &dyn Fn() -> bool) -> Result<String, String> {
        let mut input = Vec::new();
        if let Some(p) = &t.picture {
            input.push(json!({"type": "image", "url": format!("data:image/jpeg;base64,{p}")}));
        }
        input.push(json!({"type": "text", "text": t.words(&mut self.new)}));
        let turn = self.call("turn/start", json!({"threadId": self.thread, "input": input, "effort": self.effort}))?["turn"]["id"].clone();
        self.asked += 1;
        let hush = json!({"id": self.asked, "method": "turn/interrupt", "params": {"threadId": self.thread, "turnId": turn}});
        let (mut said, mut wrong) = (String::new(), None);
        let status = self.lines.until(over, &hush, |v| {
            let p = &v["params"];
            match v["method"].as_str()? {
                "item/completed" if p["item"]["type"] == "agentMessage" => said = p["item"]["text"].as_str().unwrap_or_default().into(),
                "error" if p["willRetry"] != json!(true) => wrong = p["error"]["message"].as_str().map(gpt_says),
                "turn/completed" if p["turn"]["id"] == turn => return Some(p["turn"]["status"].clone()),
                _ => {}
            }
            None
        })?;
        if over() {
            return Err(STOPPED.into());
        }
        match wrong {
            Some(e) => Err(e),
            None if status == "completed" => Ok(said),
            None => Err("ChatGPT couldn't answer.".into()),
        }
    }

    fn alive(&mut self) -> bool {
        self.lines.alive()
    }
}

// ------------------------------------------------------------------ an API key, or a model on this PC

/// A server that speaks OpenAI's chat format.
#[derive(Clone, Debug, PartialEq)]
pub struct Server {
    pub name: &'static str,
    url: String,
    pub model: String,
    /// How it wants to hear how long to think.
    effort: Option<&'static str>,
}

impl Server {
    /// `KITTIWAKE_API_URL` and `KITTIWAKE_API_MODEL` choose another server or model.
    fn new(name: &'static str, url: &str, model: &str, effort: Option<&'static str>) -> Self {
        let var = |k: &str, or: &str| std::env::var(k).ok().filter(|s| !s.is_empty()).unwrap_or(or.into());
        Self { name, url: var("KITTIWAKE_API_URL", url).trim_end_matches('/').into(), model: var("KITTIWAKE_API_MODEL", model), effort }
    }

    /// Whose key this is shows from how it starts.
    pub fn for_key(k: &str) -> Result<Self, String> {
        if !(16..=400).contains(&k.len()) || !k.chars().all(|c| c.is_ascii_graphic()) {
            return Err("That's not a key. Copy your key first, then press Paste key.".into());
        }
        let of = |start: &str| k.starts_with(start);
        Ok(if std::env::var_os("KITTIWAKE_API_URL").is_some() {
            Self::new("Your server", "", "", None)
        } else if of("sk-or-") {
            Self::new("OpenRouter", "https://openrouter.ai/api/v1", "anthropic/claude-opus-5.5", Some("reasoning"))
        } else if of("sk-ant-") {
            return Err("That's a Claude key. Choose Claude instead, or paste a key from OpenRouter or OpenAI.".into());
        } else if of("sk-") {
            Self::new("OpenAI", "https://api.openai.com/v1", "gpt-6.1-terra", Some("reasoning_effort"))
        } else if of("AIza") {
            Self::new("Gemini", "https://generativelanguage.googleapis.com/v1beta/openai", "gemini-3.8-flash", Some("reasoning_effort"))
        } else {
            return Err("I don't know whose key that is. Keys from OpenRouter, OpenAI and Gemini work.".into());
        })
    }

    /// Ollama or LM Studio, whichever runs, with the first model it has.
    pub fn on_this_pc() -> Option<Self> {
        let own = std::env::var("KITTIWAKE_API_URL").ok();
        let places = match &own {
            Some(u) => vec![("Your server", u.trim_end_matches('/'))],
            None => vec![("Ollama", "http://127.0.0.1:11434/v1"), ("LM Studio", "http://127.0.0.1:1234/v1")],
        };
        places.into_iter().find_map(|(name, url)| {
            let (ok, said) = run(&curl(), &["--silent", "--fail", "--max-time", "2", &format!("{url}/models")])?;
            let v: Value = serde_json::from_str(&said).ok().filter(|_| ok)?;
            let model = v["data"].as_array()?.iter().filter_map(|m| m["id"].as_str()).find(|m| !m.contains("embed"))?;
            Some(Self::new(name, url, model, None))
        })
    }
}

struct Http {
    at: Server,
    key: Option<String>,
    talk: Vec<Value>,
    effort: &'static str,
}

impl Talk for Http {
    fn ask(&mut self, t: &Turn, over: &dyn Fn() -> bool) -> Result<String, String> {
        // only the newest picture; the others would be paid for again every time
        for m in &mut self.talk {
            if let Some(l) = m["content"].as_array_mut() {
                l.retain(|c| c["type"] != "image_url");
            }
        }
        if self.talk.is_empty() {
            self.talk.push(json!({"role": "system", "content": GUIDE}));
        }
        // also when the first message was taken back
        let mut new = self.talk.len() == 1;
        let mut content = vec![json!({"type": "text", "text": t.words(&mut new)})];
        if let Some(p) = &t.picture {
            content.push(json!({"type": "image_url", "image_url": {"url": format!("data:image/jpeg;base64,{p}")}}));
        }
        self.talk.push(json!({"role": "user", "content": content}));
        let mut body = json!({"model": self.at.model, "messages": self.talk});
        match self.at.effort {
            Some("reasoning") => body["reasoning"] = json!({"effort": self.effort}),
            Some(k) => body[k] = json!(self.effort),
            None => {}
        }
        let end = self.send(body.to_string(), over);
        match &end {
            Ok(a) => self.talk.push(json!({"role": "assistant", "content": a})),
            Err(_) => drop(self.talk.pop()),
        }
        end
    }

    fn alive(&mut self) -> bool {
        self.talk.len() < 100
    }
}

impl Http {
    fn send(&self, body: String, over: &dyn Fn() -> bool) -> Result<String, String> {
        let name = self.at.name;
        let mut c = quiet(&curl());
        c.args(["--silent", "--show-error", "--max-time", "180", "--header", "Content-Type: application/json", "--data-binary", "@-"]);
        if let Some(k) = &self.key {
            // through a variable, because other programs can read the arguments
            c.env("KITTIWAKE_KEY", k).args(["--variable", "%KITTIWAKE_KEY", "--expand-header", "Authorization: Bearer {{KITTIWAKE_KEY}}"]);
        }
        let mut c = c
            .arg(format!("{}/chat/completions", self.at.url))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Can't reach {name}: {e}"))?;
        let (mut to, mut out, mut err) = (c.stdin.take().unwrap(), c.stdout.take().unwrap(), c.stderr.take().unwrap());
        std::thread::spawn(move || to.write_all(body.as_bytes()));
        let reader = std::thread::spawn(move || {
            let mut s = Vec::new();
            let _ = out.read_to_end(&mut s);
            s
        });
        while !reader.is_finished() {
            if over() {
                let _ = c.kill();
                let _ = c.wait();
                return Err(STOPPED.into());
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        let _ = c.wait();
        let v: Value = serde_json::from_slice(&reader.join().unwrap_or_default()).unwrap_or_default();
        // some send a list with the error in it
        let error = if v.is_array() { &v[0]["error"] } else { &v["error"] };
        if let Some(e) = error["message"].as_str().or(error.as_str()) {
            return Err(format!("{name} says: {}", short(e)));
        }
        if let Some(a) = v["choices"][0]["message"]["content"].as_str() {
            return Ok(a.into());
        }
        let mut why = String::new();
        let _ = err.read_to_string(&mut why);
        let why = if why.trim().is_empty() { "there was no answer".into() } else { short(&why) };
        Err(format!("Can't reach {name}: {why}"))
    }
}

#[cfg(test)]
pub fn base64(b: &[u8]) -> String {
    const L: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::new();
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        (0..4).for_each(|k| o.push(if k <= c.len() { L[(n >> (18 - 6 * k) & 63) as usize] as char } else { '=' }));
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_whose_key_it_is() {
        let name = |k: &str| Server::for_key(k).map(|s| s.name);
        assert_eq!(name("sk-or-v1-0123456789abcdef"), Ok("OpenRouter"));
        assert_eq!(name("sk-proj-0123456789abcdef"), Ok("OpenAI"));
        assert_eq!(name("AIzaSy0123456789abcdef"), Ok("Gemini"));
        assert!(name("sk-ant-0123456789abcdef").is_err());
        assert!(name("the text that was copied last").is_err() && name("").is_err());
    }

    #[test]
    fn picks_a_model_without_tools() {
        let list = json!({"models": [
            {"slug": "other", "priority": 1, "tool_mode": "code_mode_only"},
            {"slug": "hidden", "priority": 0, "visibility": "hide"},
            {"slug": "gpt-6.2-sol", "priority": 5, "shell_type": "unified_exec"},
        ]});
        let (name, only) = pick_model(&list, 1).unwrap();
        assert_eq!((name.as_str(), only["models"].as_array().unwrap().len()), ("gpt-6.2-sol", 1));
        assert_eq!(only["models"][0]["shell_type"], "disabled");
        let fewer = json!({"models": [list["models"][0], list["models"][1]]});
        assert_eq!(pick_model(&fewer, 1).unwrap().0, "other");
        assert_eq!(pick_model(&json!({}), 1), None);
    }

    #[test]
    fn writes_base64() {
        assert_eq!([base64(b"a"), base64(b"ab"), base64(b"abc")], ["YQ==", "YWI=", "YWJj"]);
    }
}
