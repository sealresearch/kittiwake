//! User choices shown in setup and settings, plus the PC-spec
//! recommendation logic. They're kept in `settings.json` on this PC.
//!
//! Architecture the UI reflects:
//! - **Ocellus** (required, on device): the "eyes and hands", see `hands.rs`. It
//!   follows direct commands and finds where to click. It never writes text.
//! - **AI subscription** (optional): the "brain", see `brain.rs`. It plans
//!   multi-step work and writes replies. Without one, Kittiwake follows direct
//!   commands.
//! - **Voice** (optional): Cheep turns speech into text on device, see `ears.rs`.

use std::path::PathBuf;

use gpui::{App, Global, SharedString};
use serde_json::{Value, json};

use crate::{brain::Link, fetch::Install, memory::data_folder, specs::Specs};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subscription {
    None,
    ChatGpt,
    Claude,
    Gemini,
    ApiKey,
    Local,
}

impl Subscription {
    pub const ALL: [Subscription; 6] = [
        Subscription::None,
        Subscription::ChatGpt,
        Subscription::Claude,
        Subscription::Gemini,
        Subscription::ApiKey,
        Subscription::Local,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Subscription::None => "None",
            Subscription::ChatGpt => "ChatGPT",
            Subscription::Claude => "Claude",
            Subscription::Gemini => "Gemini",
            Subscription::ApiKey => "API key",
            Subscription::Local => "Local model",
        }
    }
    pub fn detail(self) -> &'static str {
        match self {
            Subscription::None => "Direct commands only, like “click Save”",
            Subscription::ChatGpt => "Your Plus or Pro plan",
            Subscription::Claude => "Your Pro or Max plan",
            Subscription::Gemini => "Your Google AI plan",
            Subscription::ApiKey => "From OpenRouter, OpenAI or Gemini",
            Subscription::Local => "Ollama or LM Studio on this PC",
        }
    }
    /// Why it can't be chosen yet.
    pub fn unavailable(self) -> Option<&'static str> {
        (self == Subscription::Gemini).then_some("Not yet, but a Gemini API key works")
    }
    /// What's needed on this PC, when that isn't there.
    pub fn needs(self) -> &'static str {
        match self {
            Subscription::ChatGpt => "Runs through Codex, OpenAI's own program. Get that first.",
            Subscription::Claude => "Runs through Claude Code, Anthropic's own program. Get that first.",
            Subscription::Local => "Start Ollama or LM Studio first.",
            _ => "",
        }
    }
    fn key(self) -> &'static str {
        match self {
            Subscription::None => "none",
            Subscription::ChatGpt => "chatgpt",
            Subscription::Claude => "claude",
            Subscription::Gemini => "gemini",
            Subscription::ApiKey => "api-key",
            Subscription::Local => "local",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Voice {
    Cheep,
    CheepGpu,
    WindowsSpeech,
    SubscriptionVoice,
    TypingOnly,
}

impl Voice {
    pub const ALL: [Voice; 5] =
        [Voice::Cheep, Voice::CheepGpu, Voice::WindowsSpeech, Voice::SubscriptionVoice, Voice::TypingOnly];
    pub fn label(self) -> &'static str {
        match self {
            Voice::Cheep => "Cheep",
            Voice::CheepGpu => "Cheep on GPU",
            Voice::WindowsSpeech => "Windows speech",
            Voice::SubscriptionVoice => "Your AI plan's voice",
            Voice::TypingOnly => "Off, typing only",
        }
    }
    pub fn detail(self) -> &'static str {
        match self {
            Voice::Cheep => "On this PC; your voice never leaves it",
            Voice::CheepGpu => "On your graphics card",
            Voice::WindowsSpeech => "Built into Windows",
            Voice::SubscriptionVoice => "Transcribed in the cloud",
            Voice::TypingOnly => "The mic stays off",
        }
    }
    /// Why an option can't be used, if it can't.
    pub fn unavailable(self, specs: &Specs) -> Option<&'static str> {
        match self {
            Voice::Cheep if !specs.cheep_ok() => Some("Needs an AVX-512 processor (Zen 4 or newer)"),
            Voice::CheepGpu | Voice::WindowsSpeech | Voice::SubscriptionVoice => Some("Not built in yet"),
            _ => None,
        }
    }
    fn key(self) -> &'static str {
        if self == Voice::TypingOnly { "off" } else { "cheep" }
    }
}

pub const SHORTCUTS: [&str; 4] = ["Ctrl + Space", "Ctrl + Shift + Space", "Alt + Space", "Ctrl + Alt + Space"];

/// How long the AI thinks, and how often it looks back at what came of it.
pub const SPEEDS: [(&str, &str); 3] = [
    ("Careful", "Thinks longer and checks every result"),
    ("Balanced", "The AI checks what it wasn't sure about"),
    ("Fast", "The AI checks as little as it can"),
];

pub struct Prefs {
    pub specs: Specs,
    pub subscription: Subscription,
    pub link: Link,
    pub share_screenshots: bool,
    pub voice: Voice,
    pub cheep: Install,
    pub ocellus: Install,
    pub shortcut: usize,
    /// Another program already uses that shortcut.
    pub shortcut_taken: bool,
    pub speed: usize,
}

impl Global for Prefs {}

fn file() -> PathBuf {
    data_folder().join("settings.json")
}

impl Prefs {
    pub fn new(specs: Specs) -> Self {
        let rec = Recommendation::for_specs(&specs);
        Self {
            specs,
            subscription: Subscription::None,
            link: Link::No,
            share_screenshots: true,
            voice: rec.voice,
            cheep: Install::No,
            ocellus: Install::No,
            // Ctrl + Space alone would take autocomplete away from editors
            shortcut: 1,
            shortcut_taken: false,
            speed: 1,
        }
    }

    /// Take the choices from last time, and keep every change from now on.
    /// Returns whether there were any.
    pub fn load(specs: Specs, cx: &mut App) -> bool {
        let mut p = Self::new(specs);
        let last = std::fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
        if let Some(v) = &last {
            p.restore(v);
        }
        let mut before = p.kept();
        cx.set_global(p);
        cx.observe_global::<Self>(move |cx| {
            let p = cx.global::<Self>();
            let now = p.kept();
            if now != before {
                before = now;
                p.save();
            }
        })
        .detach();
        last.is_some()
    }

    pub fn save(&self) {
        let (file, text) = (file(), serde_json::to_string_pretty(&self.kept()).unwrap_or_default());
        let new = file.with_extension("new");
        let done = std::fs::create_dir_all(data_folder())
            .and_then(|_| std::fs::write(&new, text))
            .and_then(|_| std::fs::rename(&new, &file));
        if let Err(e) = done {
            eprintln!("can't keep the settings: {e}");
        }
    }

    /// The choices, as they're kept on the disk.
    fn kept(&self) -> Value {
        json!({
            "ai": self.subscription.key(),
            "screenshots": self.share_screenshots,
            "voice": self.voice.key(),
            "shortcut": SHORTCUTS[self.shortcut],
            "speed": SPEEDS[self.speed].0,
        })
    }

    /// Take over what was kept. What isn't known any more stays as it is.
    fn restore(&mut self, v: &Value) {
        if let Some(s) = Subscription::ALL.iter().find(|s| v["ai"] == s.key() && s.unavailable().is_none()) {
            self.subscription = *s;
        }
        if let Some(on) = v["screenshots"].as_bool() {
            self.share_screenshots = on;
        }
        if let Some(k) = [Voice::Cheep, Voice::TypingOnly].iter().find(|k| v["voice"] == k.key() && k.unavailable(&self.specs).is_none()) {
            self.voice = *k;
        }
        if let Some(k) = SHORTCUTS.iter().position(|s| v["shortcut"] == *s) {
            self.shortcut = k;
        }
        if let Some(k) = SPEEDS.iter().position(|s| v["speed"] == s.0) {
            self.speed = k;
        }
    }

    /// The AI that can be asked right now.
    pub fn ai(&self) -> Option<Subscription> {
        matches!(self.link, Link::Ready(_)).then_some(self.subscription)
    }

    pub fn recommendation(&self) -> Recommendation {
        Recommendation::for_specs(&self.specs)
    }

    /// What Ocellus runs on here, or why it can't.
    pub fn ocellus_runs_on(&self) -> SharedString {
        match self.specs.nvidia().map(|g| g.name.replace("NVIDIA ", "").replace("GeForce ", "")) {
            Some(name) if self.specs.ocellus_ok() => format!("Runs on your {name}").into(),
            Some(name) => format!("Needs an RTX 30 series card or newer; yours is a {name}").into(),
            None => "Needs an NVIDIA RTX 30 series card or newer".into(),
        }
    }

    /// One plain line about this machine, for the bottom of settings.
    pub fn pc_summary(&self) -> String {
        let s = &self.specs;
        let mut parts = vec![s.short_cpu()];
        if let (Some(name), Some(g)) = (s.short_gpu(), s.best_gpu()) {
            parts.push(format!("{name} ({:.0} GB)", g.vram_gb));
        }
        parts.push(format!("{:.0} GB RAM", s.ram_gb));
        format!("This PC: {}", parts.join(", "))
    }
}

pub struct Recommendation {
    pub voice: Voice,
    /// Short reason shown under the voice choice.
    pub voice_why: String,
}

impl Recommendation {
    pub fn for_specs(s: &Specs) -> Self {
        let (voice, voice_why) = if s.cheep_ok() {
            (Voice::Cheep, "On this PC; your voice never leaves it".into())
        } else {
            (Voice::TypingOnly, "Cheep needs an AVX-512 processor (Zen 4 or newer)".into())
        };
        Self { voice, voice_why }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pc(avx512: bool) -> Specs {
        Specs { cpu: "Test".into(), avx512_vnni: avx512, avx512_bf16: avx512, ram_gb: 32., gpus: Vec::new() }
    }

    #[test]
    fn keeps_choices() {
        let mut p = Prefs::new(pc(true));
        (p.subscription, p.voice, p.shortcut, p.speed, p.share_screenshots) = (Subscription::Claude, Voice::TypingOnly, 3, 2, false);
        let mut q = Prefs::new(pc(true));
        q.restore(&p.kept());
        assert_eq!(q.kept(), p.kept());
        assert_ne!(q.kept(), Prefs::new(pc(true)).kept());
        // something from another version, or nothing at all
        let before = q.kept();
        q.restore(&json!({"ai": "gemini", "voice": "x", "shortcut": 7, "speed": null}));
        q.restore(&Value::Null);
        assert_eq!(q.kept(), before);
    }

    #[test]
    fn picks_a_voice_that_works_here() {
        assert_eq!(Prefs::new(pc(true)).voice, Voice::Cheep);
        let mut p = Prefs::new(pc(false));
        assert_eq!(p.voice, Voice::TypingOnly);
        p.restore(&json!({"voice": "cheep"}));
        assert_eq!(p.voice, Voice::TypingOnly);
    }
}
