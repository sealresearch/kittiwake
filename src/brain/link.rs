//! Which AIs can be used on this PC, and signing in. Kittiwake never sees a
//! password: Claude Code and Codex sign you in themselves, in the browser.

use std::{
    path::{Path, PathBuf},
    process::Stdio,
};

use gpui::{App, BorrowAppContext};
use serde_json::Value;

use super::talk::Server;
use crate::{
    fetch::quiet,
    prefs::{Prefs, Subscription},
    win32,
};

/// Whether the AI you chose can be used.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Link {
    /// Nobody looked yet, or there's nothing to look at.
    #[default]
    No,
    Checking,
    /// Its program isn't on this PC, or no local model runs.
    Missing,
    SignedOut,
    /// The sign-in is open.
    SigningIn,
    /// On which plan, or with which model, if it says so.
    Ready(String),
    Failed(String),
}

/// A program by name: where its installer puts it, or on the path.
fn program(name: &str, places: &[(&str, &str)]) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let known = places.iter().filter_map(|(var, rest)| Some(PathBuf::from(std::env::var_os(var)?).join(rest)));
    known.chain(std::env::split_paths(&path).map(|d| d.join(name))).find(|p| p.is_file())
}

pub fn claude() -> Option<PathBuf> {
    program("claude.exe", &[("USERPROFILE", ".local\\bin\\claude.exe")])
}

pub fn codex() -> Option<PathBuf> {
    // npm puts a script on the path; this is the program behind it
    const IN_NPM: &str = "npm\\node_modules\\@openai\\codex\\node_modules\\@openai\\codex-win32-x64\\vendor\\x86_64-pc-windows-msvc\\bin\\codex.exe";
    program("codex.exe", &[("LOCALAPPDATA", "Programs\\OpenAI\\Codex\\bin\\codex.exe"), ("APPDATA", IN_NPM)])
}

/// What a short command says, and whether it went well.
pub fn run(p: &Path, args: &[&str]) -> Option<(bool, String)> {
    let o = quiet(p).args(args).stdin(Stdio::null()).output().ok()?;
    Some((o.status.success(), String::from_utf8_lossy(&o.stdout).into_owned()))
}

/// Look whether it can be used. Takes up to a few seconds.
pub fn check(which: Subscription) -> Link {
    match which {
        Subscription::None | Subscription::Gemini => Link::No,
        Subscription::Claude => {
            let Some((_, said)) = claude().and_then(|p| run(&p, &["auth", "status"])) else { return Link::Missing };
            let v: Value = serde_json::from_str(said.trim()).unwrap_or_default();
            match (v["loggedIn"].as_bool(), v["subscriptionType"].as_str()) {
                (Some(true), Some(plan)) => Link::Ready(format!("{} plan", capital(plan))),
                (Some(true), None) => Link::Ready(String::new()),
                _ => Link::SignedOut,
            }
        }
        Subscription::ChatGpt => match codex().and_then(|p| run(&p, &["login", "status"])) {
            Some((true, _)) => Link::Ready(String::new()),
            Some(_) => Link::SignedOut,
            None => Link::Missing,
        },
        Subscription::ApiKey => match win32::secret() {
            Some(k) => match Server::for_key(&k) {
                Ok(s) => Link::Ready(s.name.into()),
                Err(e) => Link::Failed(e),
            },
            None => Link::SignedOut,
        },
        Subscription::Local => match Server::on_this_pc() {
            Some(s) => Link::Ready(s.model),
            None => Link::Missing,
        },
    }
}

/// Open the sign-in of Claude or ChatGPT, and wait until it's over.
pub fn sign_in(which: Subscription) -> Link {
    let (p, args): (_, &[&str]) = match which {
        Subscription::Claude => (claude(), &["auth", "login"]),
        Subscription::ChatGpt => (codex(), &["login"]),
        _ => return check(which),
    };
    let Some(p) = p else { return Link::Missing };
    let mut c = std::process::Command::new(p);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x10); // CREATE_NEW_CONSOLE
    }
    match c.args(args).spawn().and_then(|mut c| c.wait()) {
        Ok(_) => check(which),
        Err(e) => Link::Failed(format!("Can't open the sign-in: {e}")),
    }
}

/// Do this in the background; `Prefs::link` says how it ends.
fn follow(work: fn(Subscription) -> Link, cx: &mut App) {
    let which = cx.global::<Prefs>().subscription;
    let end = cx.background_executor().spawn(async move { work(which) });
    cx.spawn(async move |cx| {
        let end = end.await;
        cx.update(|cx| {
            let p = cx.global::<Prefs>();
            if p.subscription == which && p.link != end {
                cx.update_global::<Prefs, _>(|p, _| p.link = end)
            }
        })
    })
    .detach();
}

fn set(to: Link, cx: &mut App) {
    cx.update_global::<Prefs, _>(|p, _| p.link = to)
}

/// Look whether the AI that is chosen can be used.
pub fn look(cx: &mut App) {
    if cx.global::<Prefs>().subscription == Subscription::None {
        return set(Link::No, cx);
    }
    set(Link::Checking, cx);
    follow(check, cx);
}

/// You're back at the window: maybe you just got what was missing.
pub fn look_again(cx: &mut App) {
    if matches!(cx.global::<Prefs>().link, Link::Missing | Link::SignedOut | Link::Failed(_)) {
        follow(check, cx);
    }
}

/// The button next to the AI. What it does is in `button`.
pub fn connect(cx: &mut App) {
    let p = cx.global::<Prefs>();
    match (p.subscription, &p.link) {
        (which, Link::Missing) => {
            if let Some(url) = website(which) {
                cx.open_url(url)
            }
        }
        (Subscription::ApiKey, _) => {
            let copied = cx.read_from_clipboard().and_then(|c| c.text()).unwrap_or_default();
            set(keep_key(&copied), cx)
        }
        (Subscription::Claude | Subscription::ChatGpt, _) => {
            set(Link::SigningIn, cx);
            follow(sign_in, cx)
        }
        _ => look(cx),
    }
}

/// The word on that button, if there's something to do.
pub fn button(which: Subscription, link: &Link) -> Option<&'static str> {
    match (which, link) {
        (_, Link::No | Link::Checking | Link::SigningIn) => None,
        (_, Link::Missing) => Some("Get it"),
        (Subscription::ApiKey, Link::Ready(_)) => Some("Replace key"),
        (_, Link::Ready(_)) => None,
        (Subscription::ApiKey, _) => Some("Paste key"),
        (Subscription::Local, _) => Some("Try again"),
        _ => Some("Sign in"),
    }
}

/// Where to get what is missing.
fn website(which: Subscription) -> Option<&'static str> {
    match which {
        Subscription::Claude => Some("https://claude.com/product/claude-code"),
        Subscription::ChatGpt => Some("https://developers.openai.com/codex/cli"),
        Subscription::Local => Some("https://ollama.com/download"),
        _ => None,
    }
}

/// Keep a key that was copied. It goes into Windows' own safe for passwords.
pub fn keep_key(k: &str) -> Link {
    let k = k.trim();
    match Server::for_key(k) {
        Ok(s) if win32::keep_secret(k) => Link::Ready(s.name.into()),
        Ok(_) => Link::Failed("Windows didn't keep the key.".into()),
        Err(e) => Link::Failed(e),
    }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}
