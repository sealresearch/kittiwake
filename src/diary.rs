//! A short log of what each command did and when, to find out what went wrong
//! or took long: `log.txt` next to the settings. It stays on this PC, and what
//! gets typed for you isn't in it, only how long it was.

use std::{fs, io::Write, time::Instant};

use serde_json::{Value, json};

use crate::memory::data_folder;

/// Start again after this many bytes.
const MOST: u64 = 200_000;

/// The time since the command began, and what happened.
pub fn note(began: Instant, what: &str) {
    write(&format!("{:7.2} s  {what}", began.elapsed().as_secs_f32()));
}

/// The same for something from before the command began.
pub fn before(began: Instant, at: Instant, what: &str) {
    write(&format!("{:7.2} s  {what}", -began.saturating_duration_since(at).as_secs_f32()));
}

/// A new command.
pub fn begin(what: &str) {
    let f = data_folder().join("log.txt");
    if fs::metadata(&f).is_ok_and(|m| m.len() > MOST) {
        let _ = fs::remove_file(&f);
    }
    write(&format!("\n{}: {what}", crate::win32::now()));
}

fn write(line: &str) {
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(data_folder().join("log.txt")) {
        let _ = writeln!(f, "{line}");
    }
}

/// Steps without the text that they type.
pub fn steps(l: &[Value]) -> String {
    let one = |s: &Value| {
        let mut s = s.clone();
        for k in ["text", "type"] {
            if let Some(t) = s[k].as_str() {
                s[k] = json!(format!("{} characters", t.chars().count()));
            }
        }
        if let Some(o) = s.as_object_mut() {
            o.retain(|k, v| !v.is_null() && !["id", "exe"].contains(&k.as_str()));
        }
        s.to_string()
    };
    l.iter().map(one).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_out_what_is_typed() {
        let l = [json!({"do": "open", "app": "Helium", "id": "Helium.X", "exe": "C:\\x\\chrome.exe"}), json!({"do": "type", "text": "dear Maya"})];
        assert_eq!(steps(&l), r#"{"do":"open","app":"Helium"} {"do":"type","text":"9 characters"}"#);
        assert_eq!(steps(&[json!({"type": "dear Maya"})]), r#"{"type":"9 characters"}"#);
    }
}
