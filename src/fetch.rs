//! Downloads for setup: model files from one fixed version on Hugging Face,
//! checked against a checksum before they're used. Also how helper programs
//! are started. Nothing here draws.

use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    time::Duration,
};

use gpui::{App, BorrowAppContext};
use sha2::{Digest, Sha256};

use crate::prefs::Prefs;

#[derive(Clone, Debug, PartialEq)]
pub enum Install {
    No,
    /// 0 to 1.
    Downloading(f32),
    Checking,
    Ready,
    Failed(String),
}

pub struct File {
    pub name: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

/// What belongs together in one folder.
pub struct Files {
    /// The address without the file's name.
    pub from: &'static str,
    pub files: &'static [File],
    /// Said when the server doesn't let just anyone have it.
    pub closed: &'static str,
}

impl Files {
    /// Everything is there. It was checked when it came in, so a look at the
    /// sizes is enough.
    pub fn are_in(&self, dir: &Path) -> bool {
        self.files.iter().all(|f| size(&dir.join(f.name)) == f.size)
    }
}

fn size(p: &Path) -> u64 {
    fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

fn sha256(p: &Path) -> std::io::Result<String> {
    let (mut f, mut h, mut buf) = (fs::File::open(p)?, Sha256::new(), vec![0u8; 1 << 20]);
    loop {
        match f.read(&mut buf)? {
            0 => break,
            n => h.update(&buf[..n]),
        }
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Download what is missing, in the background. `slot` says which of the
/// choices follows it.
pub fn start(files: &'static Files, dir: PathBuf, slot: fn(&mut Prefs) -> &mut Install, cx: &mut App) {
    let set = move |cx: &mut App, to: Install| {
        cx.update_global::<Prefs, _>(|p, _| {
            if *slot(p) != to {
                *slot(p) = to;
            }
        })
    };
    if matches!(slot(cx.global_mut::<Prefs>()), Install::Downloading(_) | Install::Checking | Install::Ready) {
        return;
    }
    if files.are_in(&dir) {
        return set(cx, Install::Ready);
    }
    let state = Arc::new(Mutex::new(Install::Downloading(0.)));
    set(cx, Install::Downloading(0.));
    let s = state.clone();
    std::thread::spawn(move || {
        let end = match download(files, &dir, &s) {
            Ok(()) => Install::Ready,
            Err(e) => Install::Failed(e),
        };
        *s.lock().unwrap() = end;
    });
    cx.spawn(async move |cx| {
        let mut last = Install::Downloading(0.);
        loop {
            cx.background_executor().timer(Duration::from_millis(80)).await;
            let now = state.lock().unwrap().clone();
            let over = matches!(now, Install::Ready | Install::Failed(_));
            if now != last {
                last = now.clone();
                cx.update(|cx| set(cx, now));
            }
            if over {
                break;
            }
        }
    })
    .detach();
}

fn download(files: &Files, dir: &Path, state: &Mutex<Install>) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("Can't write to {}: {e}", dir.display()))?;
    let total: u64 = files.files.iter().map(|f| f.size).sum();
    let mut before = 0;
    for f in files.files {
        let to = dir.join(f.name);
        if size(&to) != f.size {
            one(files, f, dir, &|here| {
                *state.lock().unwrap() = match here {
                    Some(n) => Install::Downloading((before + n) as f32 / total as f32),
                    None => Install::Checking,
                }
            })?;
        }
        before += f.size;
    }
    Ok(())
}

/// `tell` hears how many bytes are in, and nothing while they're checked.
fn one(files: &Files, f: &File, dir: &Path, tell: &dyn Fn(Option<u64>)) -> Result<(), String> {
    let part = dir.join(format!("{}.part", f.name));
    if size(&part) > f.size {
        let _ = fs::remove_file(&part);
    }
    if size(&part) < f.size {
        // It carries on where an earlier download stopped.
        let mut c = quiet(&curl())
            .args(["--location", "--fail", "--silent", "--show-error", "--retry", "3", "--connect-timeout", "20"])
            .args(["--continue-at", "-", "--output"])
            .arg(&part)
            .arg(format!("{}/{}", files.from, f.name))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Can't start the download: {e}"))?;
        let ok = loop {
            if let Some(s) = c.try_wait().map_err(|e| e.to_string())? {
                break s.success();
            }
            tell(Some(size(&part)));
            std::thread::sleep(Duration::from_millis(80));
        };
        if !ok {
            let mut why = String::new();
            if let Some(mut e) = c.stderr.take() {
                let _ = e.read_to_string(&mut why);
            }
            eprintln!("download of {}: {}", f.name, why.trim());
            let closed = ["401", "403", "404"].iter().any(|n| why.contains(n));
            return Err(if closed { files.closed.into() } else { "The download stopped. Check your connection.".into() });
        }
    }
    tell(None);
    if sha256(&part).map_err(|e| e.to_string())? != f.sha256 {
        let _ = fs::remove_file(&part);
        return Err("The download was damaged.".into());
    }
    fs::rename(&part, dir.join(f.name)).map_err(|e| format!("Can't save {}: {e}", f.name))
}

/// Windows' own curl.
pub fn curl() -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into())).join("System32\\curl.exe")
}

/// A command without a console window flashing up.
pub fn quiet(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

/// A program that is part of Kittiwake, put on the disk exactly as it came.
pub fn unpack(bytes: &[u8], to: PathBuf) -> Result<PathBuf, String> {
    if fs::read(&to).ok().as_deref() != Some(bytes) {
        let new = to.with_extension("new");
        fs::write(&new, bytes)
            .and_then(|_| fs::rename(&new, &to))
            .map_err(|e| format!("Can't write {}: {e}", to.display()))?;
    }
    Ok(to)
}
