//! hints/hints.conf, looked up the XDG way: $XDG_CONFIG_HOME (default ~/.config), then $XDG_CONFIG_DIRS
//! (default /etc/xdg); the first file found wins.
//!
//! ```text
//! # comment
//! brave-browser 9222        window class, browser debug port
//! set calibrate on          measure where the page sits in the window with the pointer (see README)
//! set ocr off               do not read text from the screen with tesseract in windows that are not a browser page
//! set ocr-lang eng+ind      tesseract languages (default eng)
//! set ocr-scale 3           enlarge the capture this many times before reading it (default 2; more is slower
//!                           and helps with very small text)
//! ```

use std::collections::HashMap;
use std::path::PathBuf;

pub fn default_ports() -> HashMap<String, u16> {
    HashMap::from([
        ("brave-browser".to_string(), 9222),
        ("chromium".to_string(), 9223),
    ])
}

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub ports: HashMap<String, u16>,
    pub calibrate: bool,
    pub ocr: bool,
    pub ocr_lang: String,
    pub ocr_scale: u32,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            ports: default_ports(),
            calibrate: false,
            ocr: true,
            ocr_lang: "eng".into(),
            ocr_scale: 2,
        }
    }
}

fn is_on(value: &str) -> bool {
    matches!(value.to_lowercase().as_str(), "on" | "yes" | "true" | "1")
}

/// Parse a config file. `ports` stays empty when the file lists none (the caller decides about defaults).
pub fn parse(text: &str) -> Config {
    let mut cfg = Config {
        ports: HashMap::new(),
        ..Config::default()
    };
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("");
        let parts: Vec<&str> = line.split_whitespace().collect();
        match parts.as_slice() {
            ["set", name, value] => match *name {
                "calibrate" => cfg.calibrate = is_on(value),
                "ocr" => cfg.ocr = is_on(value),
                "ocr-lang" => cfg.ocr_lang = value.to_string(),
                "ocr-scale" => {
                    if let Ok(n) = value.parse::<u32>()
                        && (1..=4).contains(&n)
                    {
                        cfg.ocr_scale = n;
                    }
                }
                _ => {}
            },
            [class, port] => {
                if let Ok(p) = port.parse::<u16>() {
                    cfg.ports.insert(class.to_string(), p);
                }
            }
            _ => {}
        }
    }
    cfg
}

pub fn config_dirs(env: &dyn Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    let nonempty = |k: &str| env(k).filter(|v| !v.is_empty());
    let home = nonempty("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| nonempty("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from(".config"));
    let mut dirs = vec![home];
    dirs.extend(
        nonempty("XDG_CONFIG_DIRS")
            .unwrap_or_else(|| "/etc/xdg".into())
            .split(':')
            .map(PathBuf::from),
    );
    dirs
}

pub fn load(env: &dyn Fn(&str) -> Option<String>) -> Config {
    for dir in config_dirs(env) {
        if let Ok(text) = std::fs::read_to_string(dir.join("hints").join("hints.conf")) {
            let mut cfg = parse(&text);
            if cfg.ports.is_empty() {
                cfg.ports = default_ports();
            }
            return cfg;
        }
    }
    Config::default()
}

pub fn load_from_env() -> Config {
    load(&|k| std::env::var(k).ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn ports_and_options() {
        let cfg = parse(
            "# c\nbrave-browser 9222  # main\nchromium 9300\nset calibrate on\nbad line here\nfoo notaport\n",
        );
        assert_eq!(
            cfg.ports,
            HashMap::from([("brave-browser".into(), 9222), ("chromium".into(), 9300)])
        );
        assert!(cfg.calibrate);
    }

    #[test]
    fn calibrate_defaults_off() {
        assert!(!parse("brave-browser 9222").calibrate);
    }

    #[test]
    fn ocr_options() {
        let cfg = parse("set ocr off\nset ocr-lang eng+ind\nset ocr-scale 3\n");
        assert_eq!(
            (cfg.ocr, cfg.ocr_lang.as_str(), cfg.ocr_scale),
            (false, "eng+ind", 3)
        );
        assert!(cfg.ports.is_empty());
        let cfg = parse("brave-browser 9222");
        assert_eq!(
            (cfg.ocr, cfg.ocr_lang.as_str(), cfg.ocr_scale),
            (true, "eng", 2)
        );
        assert_eq!(parse("set ocr-scale 9\nset ocr-scale x").ocr_scale, 2); // out of range or not a number
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("hints-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn write(dir: &std::path::Path, text: &str) {
        fs::create_dir_all(dir.join("hints")).unwrap();
        fs::write(dir.join("hints").join("hints.conf"), text).unwrap();
    }

    #[test]
    fn lookup_order() {
        let (home, etc) = (tmp("home"), tmp("etc"));
        write(&home, "brave-browser 1111\n");
        write(&etc, "brave-browser 2222\n");
        let (h, e) = (home.display().to_string(), etc.display().to_string());
        let env = move |k: &str| match k {
            "XDG_CONFIG_HOME" => Some(h.clone()),
            "XDG_CONFIG_DIRS" => Some(e.clone()),
            _ => None,
        };
        assert_eq!(
            load(&env).ports,
            HashMap::from([("brave-browser".into(), 1111)])
        );
        fs::remove_file(home.join("hints/hints.conf")).unwrap();
        assert_eq!(
            load(&env).ports,
            HashMap::from([("brave-browser".into(), 2222)])
        );
        fs::remove_file(etc.join("hints/hints.conf")).unwrap();
        assert_eq!(load(&env).ports, default_ports());
    }

    #[test]
    fn old_flat_location_is_ignored() {
        let home = tmp("flat");
        fs::write(home.join("hints.conf"), "brave-browser 9999\n").unwrap();
        let h = home.display().to_string();
        let env = move |k: &str| match k {
            "XDG_CONFIG_HOME" | "XDG_CONFIG_DIRS" => Some(h.clone()),
            _ => None,
        };
        assert_eq!(load(&env).ports, default_ports());
    }

    #[test]
    fn options_without_ports_keep_the_default_ports() {
        let home = tmp("opts");
        write(&home, "set ocr off\n");
        let h = home.display().to_string();
        let env = move |k: &str| match k {
            "XDG_CONFIG_HOME" | "XDG_CONFIG_DIRS" => Some(h.clone()),
            _ => None,
        };
        let cfg = load(&env);
        assert_eq!(cfg.ports, default_ports());
        assert!(!cfg.ocr);
    }
}
