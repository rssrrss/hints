//! Command line: parse arguments, check the environment, run a session.

use crate::actions::{self, Actions};
use crate::config;
use crate::hypr;
use crate::ocr;
use crate::overlay;
use crate::pages;
use crate::state::{Mode, NothingToDo, Scan, State};
use serde_json::json;

pub const USAGE: &str = "usage: hints [links|text|words|scroll|grid] [dump]

  (none)   label links, buttons and inputs on the page; the label moves the pointer there
  text     label blocks of text; the label copies the block
  words    label words; start label then end label copies the range (Enter after the start: one word)
  scroll   label scrollable sections; the label puts the pointer on it and focuses it
  grid     screen grid, two keys then 3x3 keys
  dump     print the targets as JSON instead of showing the overlay (for debugging)

Page modes need a Chromium-based browser focused and started with --remote-debugging-port. In any other window,
text and words read the text on screen with tesseract (if installed); links fall back to the grid, and scroll just
says there is nothing to scroll.
Config: $XDG_CONFIG_HOME/hints/hints.conf (see README).";

/// What the command line asks for.
#[derive(Debug, PartialEq)]
pub enum Cmd {
    Help,
    Run { mode: Mode, dump: bool },
}

pub fn parse_args(args: &[String]) -> Result<Cmd, String> {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        return Ok(Cmd::Help);
    }
    let mut mode = None;
    let mut dump = false;
    for a in args {
        match a.as_str() {
            "dump" => dump = true,
            "links" => mode = mode.or(Some(Mode::Links)),
            "text" => mode = mode.or(Some(Mode::Blocks)),
            "words" => mode = mode.or(Some(Mode::Words)),
            "scroll" => mode = mode.or(Some(Mode::Scroll)),
            "grid" => mode = mode.or(Some(Mode::Grid)),
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    Ok(Cmd::Run {
        mode: mode.unwrap_or(Mode::Links),
        dump,
    })
}

fn fail(message: &str) -> i32 {
    eprintln!("hints: {message}");
    actions::notify(&format!("hints: {message}"));
    1
}

/// The targets of a session as JSON, the way `dump` prints them.
pub fn dump_json(st: &State) -> serde_json::Value {
    let rows: Vec<_> = st
        .targets
        .iter()
        .flatten()
        .enumerate()
        .map(|(i, t)| {
            let text: String = st
                .texts
                .get(i)
                .map(|s| s.chars().take(60).collect())
                .unwrap_or_default();
            json!([[t.label, t.rect], text])
        })
        .collect();
    json!(rows)
}

pub fn main(args: Vec<String>) -> i32 {
    let (mode, dump) = match parse_args(&args) {
        Ok(Cmd::Help) => {
            println!("{USAGE}");
            return 0;
        }
        Ok(Cmd::Run { mode, dump }) => (mode, dump),
        Err(e) => {
            eprintln!("hints: {e}\n\n{USAGE}");
            return 2;
        }
    };
    if let Err(e) = hypr::check() {
        return fail(&e.to_string());
    }
    let mon = match hypr::focused_monitor() {
        Ok(m) => m,
        Err(e) => return fail(&e.to_string()),
    };
    let origin = (mon.x, mon.y);
    let size = (mon.width as f64 / mon.scale, mon.height as f64 / mon.scale);
    let cfg = config::load_from_env();

    let scan: Scan<'static> = Box::new(move |mode| {
        let win = hypr::active_window();
        if let Some(found) = pages::scan(&win, mode, &cfg, origin) {
            return Some(found);
        }
        if matches!(mode, Mode::Blocks | Mode::Words) {
            return ocr::scan(&win, mode, &cfg, origin, &mut |m| actions::notify(m)); // not a browser page: read the screen
        }
        None
    });
    let act: Box<dyn Actions> = Box::new(actions::Real { origin });
    let mut state = match State::new(mode, size, scan, act) {
        Ok(s) => s,
        Err(NothingToDo) => return 0,
    };
    if dump {
        println!("{}", dump_json(&state));
        state.close();
        return 0;
    }
    match overlay::run(state) {
        Ok(()) => 0,
        Err(e) => fail(&e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn modes_and_dump() {
        assert_eq!(
            parse_args(&args(&[])),
            Ok(Cmd::Run {
                mode: Mode::Links,
                dump: false
            })
        );
        assert_eq!(
            parse_args(&args(&["text", "dump"])),
            Ok(Cmd::Run {
                mode: Mode::Blocks,
                dump: true
            })
        );
        assert_eq!(
            parse_args(&args(&["dump", "scroll"])),
            Ok(Cmd::Run {
                mode: Mode::Scroll,
                dump: true
            })
        );
        assert_eq!(
            parse_args(&args(&["words"])),
            Ok(Cmd::Run {
                mode: Mode::Words,
                dump: false
            })
        );
        assert_eq!(
            parse_args(&args(&["grid"])),
            Ok(Cmd::Run {
                mode: Mode::Grid,
                dump: false
            })
        );
    }

    #[test]
    fn help_wins_and_unknown_arguments_are_rejected() {
        assert_eq!(parse_args(&args(&["text", "--help"])), Ok(Cmd::Help));
        assert_eq!(parse_args(&args(&["-h"])), Ok(Cmd::Help));
        assert_eq!(
            parse_args(&args(&["bogus"])),
            Err("unknown argument \"bogus\"".into())
        );
    }

    #[test]
    fn dump_has_the_same_shape_as_the_python_version() {
        use crate::state::Item;
        use crate::state::tests::session;
        let (st, _) = session(
            Mode::Blocks,
            Some(vec![Item {
                rect: [10.0, 20.0, 30.0, 40.0],
                text: Some("text".into()),
            }]),
            "",
        );
        assert_eq!(
            dump_json(&st),
            json!([[["a", [10.0, 20.0, 30.0, 40.0]], "text"]])
        );
    }
}
