//! What picking a hint does to the outside world: move the pointer, copy, notify.

use crate::hypr;
use std::io::Write;
use std::process::{Command, Stdio};

pub trait Actions {
    /// Move the pointer to monitor-relative coordinates.
    fn move_to(&mut self, x: f64, y: f64);
    fn copy(&mut self, text: &str);
    fn notify(&mut self, message: &str);
}

pub fn notify(message: &str) {
    if Command::new("notify-send")
        .args(["-a", "hints", message])
        .status()
        .is_err()
    {
        eprintln!("{message}");
    }
}

/// The text as it is copied: trailing spaces and blank lines dropped.
pub fn clean(text: &str) -> String {
    text.trim()
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

pub struct Real {
    /// Top-left of the monitor the overlay is on.
    pub origin: (i64, i64),
}

impl Actions for Real {
    fn move_to(&mut self, x: f64, y: f64) {
        hypr::move_cursor(self.origin.0 + x as i64, self.origin.1 + y as i64);
    }

    fn copy(&mut self, text: &str) {
        let text = clean(text);
        if text.is_empty() {
            return notify("hints: nothing to copy");
        }
        let child = Command::new("wl-copy")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        match child {
            Ok(mut c) => {
                if let Some(mut stdin) = c.stdin.take() {
                    let _ = stdin.write_all(text.as_bytes());
                }
                let _ = c.wait();
                let shown: String = text.chars().take(60).collect();
                let more = if text.chars().count() > 60 { "…" } else { "" };
                notify(&format!("copied: {shown}{more}").replace('\n', " "));
            }
            Err(_) => notify("hints: wl-copy not found (install wl-clipboard)"),
        }
    }

    fn notify(&mut self, message: &str) {
        notify(message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_drops_blank_lines_and_trailing_spaces() {
        assert_eq!(clean("  a  \n\n  b \n  \n"), "a\n  b");
        assert_eq!(clean("   \n "), "");
    }
}
