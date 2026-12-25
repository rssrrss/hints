//! Hyprland, through hyprctl.

use serde::Deserialize;
use serde_json::Value;
use std::process::Command;
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Debug)]
pub struct HyprError(pub String);

impl std::fmt::Display for HyprError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for HyprError {}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Window {
    #[serde(default)]
    pub class: String,
    #[serde(default)]
    pub at: [i64; 2],
    #[serde(default)]
    pub size: [i64; 2],
}

#[derive(Debug, Clone, Deserialize)]
pub struct Monitor {
    pub x: i64,
    pub y: i64,
    pub width: i64,
    pub height: i64,
    #[serde(default = "one")]
    pub scale: f64,
    #[serde(default)]
    pub focused: bool,
}

fn one() -> f64 {
    1.0
}

fn which(cmd: &str) -> bool {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).any(|d| d.join(cmd).is_file()))
        .unwrap_or(false)
}

/// Errors with a plain message when hints cannot work here.
pub fn check() -> Result<(), HyprError> {
    check_with(
        which("hyprctl"),
        std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some(),
    )
}

fn check_with(has_hyprctl: bool, has_signature: bool) -> Result<(), HyprError> {
    if !has_hyprctl {
        return Err(HyprError("hyprctl not found: hints needs Hyprland".into()));
    }
    if !has_signature {
        return Err(HyprError(
            "not running under Hyprland (HYPRLAND_INSTANCE_SIGNATURE is not set)".into(),
        ));
    }
    Ok(())
}

fn query(args: &[&str]) -> Result<Value, HyprError> {
    let out = Command::new("hyprctl")
        .args(args)
        .arg("-j")
        .output()
        .map_err(|e| HyprError(format!("could not run hyprctl: {e}")))?;
    if !out.status.success() {
        return Err(HyprError(format!("hyprctl {} failed", args.join(" "))));
    }
    serde_json::from_slice(&out.stdout).map_err(|e| HyprError(format!("bad hyprctl output: {e}")))
}

pub fn active_window() -> Window {
    query(&["activewindow"])
        .ok()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}

pub fn focused_monitor() -> Result<Monitor, HyprError> {
    let monitors: Vec<Monitor> = serde_json::from_value(query(&["monitors"])?)
        .map_err(|e| HyprError(format!("bad monitor list: {e}")))?;
    monitors
        .into_iter()
        .find(|m| m.focused)
        .ok_or_else(|| HyprError("no focused monitor".into()))
}

pub fn cursor_pos() -> Result<(i64, i64), HyprError> {
    let v = query(&["cursorpos"])?;
    Ok((v["x"].as_i64().unwrap_or(0), v["y"].as_i64().unwrap_or(0)))
}

// 0 = not tried yet, 1 = the Lua dispatcher works, 2 = it does not, use `movecursor`
static LUA: AtomicU8 = AtomicU8::new(0);

fn hyprctl_stdout(args: &[String]) -> String {
    Command::new("hyprctl")
        .args(args)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default()
}

/// Move the pointer to global coordinates. Newer Hyprland takes Lua dispatchers, older takes `movecursor`.
pub fn move_cursor(x: i64, y: i64) {
    move_cursor_with(&LUA, &mut hyprctl_stdout, x, y);
}

/// `run` executes hyprctl with the given arguments and returns what it printed.
fn move_cursor_with(lua: &AtomicU8, run: &mut dyn FnMut(&[String]) -> String, x: i64, y: i64) {
    if lua.load(Ordering::Relaxed) != 2 {
        let out = run(&[
            "dispatch".into(),
            format!("hl.dsp.cursor.move({{ x = {x}, y = {y} }})"),
        ]);
        let ok = out.trim().starts_with("ok");
        lua.store(if ok { 1 } else { 2 }, Ordering::Relaxed);
        if ok {
            return;
        }
    }
    run(&[
        "dispatch".into(),
        "movecursor".into(),
        x.to_string(),
        y.to_string(),
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_parses_hyprctl_json_and_tolerates_missing_fields() {
        let w: Window = serde_json::from_str(
            r#"{"class":"brave-browser","at":[22,22],"size":[1322,724],"title":"x"}"#,
        )
        .unwrap();
        assert_eq!(
            w,
            Window {
                class: "brave-browser".into(),
                at: [22, 22],
                size: [1322, 724]
            }
        );
        let none: Window = serde_json::from_str("{}").unwrap();
        assert_eq!(none, Window::default());
    }

    #[test]
    fn monitor_defaults_scale_to_one() {
        let m: Monitor =
            serde_json::from_str(r#"{"x":0,"y":0,"width":1366,"height":768,"focused":true}"#)
                .unwrap();
        assert_eq!(m.scale, 1.0);
        assert!(m.focused);
    }

    #[test]
    fn check_says_what_is_missing() {
        assert!(check_with(true, true).is_ok());
        assert!(
            check_with(false, true)
                .unwrap_err()
                .to_string()
                .contains("hyprctl not found")
        );
        assert!(
            check_with(true, false)
                .unwrap_err()
                .to_string()
                .contains("not running under Hyprland")
        );
    }

    #[test]
    fn lua_dispatcher_is_used_when_it_works() {
        let (lua, mut calls) = (AtomicU8::new(0), Vec::<Vec<String>>::new());
        let mut run = |a: &[String]| {
            calls.push(a.to_vec());
            "ok\n".to_string()
        };
        move_cursor_with(&lua, &mut run, 10, 20);
        move_cursor_with(&lua, &mut run, 1, 2);
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0][0], "dispatch");
        assert!(calls[0][1].contains("x = 10, y = 20"));
        assert_eq!(lua.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn falls_back_to_movecursor_on_older_hyprland_and_remembers() {
        let (lua, mut calls) = (AtomicU8::new(0), Vec::<Vec<String>>::new());
        let mut run = |a: &[String]| {
            calls.push(a.to_vec());
            if a[1].starts_with("hl.") {
                "Invalid dispatcher\n"
            } else {
                "ok\n"
            }
            .to_string()
        };
        move_cursor_with(&lua, &mut run, 5, 6);
        move_cursor_with(&lua, &mut run, 7, 8);
        assert_eq!(calls[1], ["dispatch", "movecursor", "5", "6"]);
        assert_eq!(calls[2], ["dispatch", "movecursor", "7", "8"]); // no second Lua attempt
        assert_eq!(calls.len(), 3);
    }
}
