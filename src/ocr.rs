//! Text from the screen with tesseract, for windows that are not a browser page (a terminal, a PDF viewer...).
//!
//! The focused window is captured with grim, turned into dark-on-light grayscale and enlarged (tesseract reads
//! small UI text badly), then tesseract returns every word with its box. Words and blocks come out the same
//! shape as the page scans, so the words and text modes work unchanged.

use crate::config::Config;
use crate::hypr::Window;
use crate::state::{Found, Item, Mode, Source};
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const MIN_CONFIDENCE: f64 = 40.0;
const MAX_ITEMS: usize = 2000;

#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub text: String,
    /// (block, paragraph, line)
    pub line: (i64, i64, i64),
    pub para: (i64, i64),
    pub left: i64,
    pub top: i64,
    pub width: i64,
    pub height: i64,
}

/// The words of one scan, in reading order, as a hint source.
pub struct OcrSource {
    words: Vec<Word>,
}

fn join_words<'a>(words: impl Iterator<Item = &'a Word>) -> String {
    let mut out = String::new();
    let mut last = None;
    for w in words {
        if let Some(l) = last {
            out.push(if w.line != l { '\n' } else { ' ' });
        }
        out.push_str(&w.text);
        last = Some(w.line);
    }
    out
}

impl Source for OcrSource {
    fn copy_range(&mut self, a: usize, b: usize) -> Result<String, String> {
        let end = (b + 1).min(self.words.len());
        Ok(join_words(self.words.get(a..end).unwrap_or(&[]).iter()))
    }

    fn select_section(&mut self, _i: usize) -> Result<(), String> {
        Err("scrolling is not available from the screen text".into())
    }
}

/// Words from tesseract's tsv output.
pub fn parse_tsv(text: &str, min_conf: f64) -> Vec<Word> {
    let mut words = vec![];
    for row in text.lines().skip(1) {
        let f: Vec<&str> = row.splitn(12, '\t').collect();
        if f.len() < 12 || f[0] != "5" {
            continue;
        }
        let (Ok(conf), word) = (f[10].parse::<f64>(), f[11].trim()) else {
            continue;
        };
        let num = |i: usize| f[i].parse::<i64>();
        let (Ok(block), Ok(par), Ok(line), Ok(left), Ok(top), Ok(width), Ok(height)) =
            (num(2), num(3), num(4), num(6), num(7), num(8), num(9))
        else {
            continue;
        };
        if conf < min_conf || word.is_empty() {
            continue;
        }
        words.push(Word {
            text: word.to_string(),
            line: (block, par, line),
            para: (block, par),
            left,
            top,
            width,
            height,
        });
    }
    words
}

/// (source, items) for the words (Mode::Words) or paragraphs (Mode::Blocks), with item rects at `origin` (the
/// screen position of the captured region's top-left) in screen pixels.
pub fn build(mode: Mode, words: Vec<Word>, origin: (f64, f64), scale: f64) -> Found {
    let rect = |l: i64, t: i64, r: i64, b: i64| {
        [
            origin.0 + l as f64 / scale,
            origin.1 + t as f64 / scale,
            (r - l) as f64 / scale,
            (b - t) as f64 / scale,
        ]
    };
    let items: Vec<Item> = if mode == Mode::Words {
        words
            .iter()
            .map(|w| Item {
                rect: rect(w.left, w.top, w.left + w.width, w.top + w.height),
                text: None,
            })
            .collect()
    } else {
        let mut order: Vec<(i64, i64)> = vec![];
        for w in &words {
            if !order.contains(&w.para) {
                order.push(w.para);
            }
        }
        order
            .into_iter()
            .map(|p| {
                let ws: Vec<&Word> = words.iter().filter(|w| w.para == p).collect();
                let left = ws.iter().map(|w| w.left).min().unwrap();
                let top = ws.iter().map(|w| w.top).min().unwrap();
                let right = ws.iter().map(|w| w.left + w.width).max().unwrap();
                let bottom = ws.iter().map(|w| w.top + w.height).max().unwrap();
                Item {
                    rect: rect(left, top, right, bottom),
                    text: Some(join_words(ws.into_iter())),
                }
            })
            .collect()
    };
    (Box::new(OcrSource { words }), items)
}

fn which(cmd: &str) -> bool {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).any(|d| d.join(cmd).is_file()))
        .unwrap_or(false)
}

pub fn available() -> bool {
    ["tesseract", "grim", "magick"].iter().all(|c| which(c))
}

/// Run a command with `input` on its stdin; its stdout, or an error with what it said on stderr.
fn run(cmd: &str, args: &[&str], input: &[u8]) -> Result<Vec<u8>, String> {
    let mut child = Command::new(cmd)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{cmd} failed: {e}"))?;
    let mut stdin = child.stdin.take().unwrap();
    let (mut stdout, mut stderr) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let data = input.to_vec();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&data);
    });
    let out = std::thread::spawn(move || {
        let mut v = vec![];
        let _ = stdout.read_to_end(&mut v);
        v
    });
    let err = std::thread::spawn(move || {
        let mut v = vec![];
        let _ = stderr.read_to_end(&mut v);
        v
    });
    let deadline = Instant::now() + Duration::from_secs(30);
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{cmd} failed: timed out"));
            }
        }
    };
    let _ = writer.join();
    let (out, err) = (
        out.join().unwrap_or_default(),
        err.join().unwrap_or_default(),
    );
    if !status.success() {
        let msg = String::from_utf8_lossy(&err);
        return Err(format!(
            "{cmd} failed: {}",
            msg.trim().chars().take(200).collect::<String>()
        ));
    }
    Ok(out)
}

/// Words in the focused window: capture, prepare, tesseract.
pub fn recognise(win: &Window, lang: &str, scale: u32) -> Result<Vec<Word>, String> {
    let region = format!(
        "{},{} {}x{}",
        win.at[0], win.at[1], win.size[0], win.size[1]
    );
    let shot = run("grim", &["-s", "1", "-g", &region, "-t", "png", "-"], &[])?;
    let mean: f64 = String::from_utf8_lossy(&run(
        "magick",
        &[
            "png:-",
            "-colorspace",
            "Gray",
            "-format",
            "%[fx:mean]",
            "info:",
        ],
        &shot,
    )?)
    .trim()
    .parse()
    .unwrap_or(1.0);
    let percent = format!("{}%", scale * 100);
    let mut prep = vec!["png:-", "-colorspace", "Gray"];
    if mean < 0.5 {
        prep.push("-negate");
    }
    prep.extend(["-resize", &percent, "-normalize", "png:-"]);
    let image = run("magick", &prep, &shot)?;
    let tsv = run(
        "tesseract",
        &["stdin", "stdout", "-l", lang, "--psm", "3", "tsv"],
        &image,
    )?;
    Ok(parse_tsv(&String::from_utf8_lossy(&tsv), MIN_CONFIDENCE))
}

/// (source, items) for the focused window with item rects relative to the monitor at `origin`, or None.
pub fn scan(
    win: &Window,
    mode: Mode,
    cfg: &Config,
    origin: (i64, i64),
    notify: &mut dyn FnMut(&str),
) -> Option<Found> {
    if win.size == [0, 0] || !cfg.ocr {
        return None;
    }
    if !available() {
        notify("hints: install tesseract (and tesseract-data-eng) to copy text from this window");
        return None;
    }
    let words = match recognise(win, &cfg.ocr_lang, cfg.ocr_scale) {
        Ok(w) => w,
        Err(e) => {
            notify(&format!("hints: {e}"));
            return None;
        }
    };
    if words.is_empty() {
        return None;
    }
    let (src, mut items) = build(
        mode,
        words,
        ((win.at[0] - origin.0) as f64, (win.at[1] - origin.1) as f64),
        cfg.ocr_scale as f64,
    );
    items.truncate(MAX_ITEMS);
    Some((src, items))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADER: &str = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext";

    #[allow(clippy::too_many_arguments)] // one argument per tsv column
    fn row(
        level: i32,
        block: i32,
        par: i32,
        line: i32,
        word: i32,
        left: i32,
        top: i32,
        w: i32,
        h: i32,
        conf: f64,
        text: &str,
    ) -> String {
        format!(
            "{level}\t1\t{block}\t{par}\t{line}\t{word}\t{left}\t{top}\t{w}\t{h}\t{conf}\t{text}"
        )
    }

    fn tsv() -> String {
        [
            HEADER.to_string(),
            row(1, 0, 0, 0, 0, 0, 0, 800, 400, -1.0, ""),
            row(5, 1, 1, 1, 1, 20, 30, 100, 20, 96.5, "Hello"),
            row(5, 1, 1, 1, 2, 130, 30, 80, 20, 95.0, "world"),
            row(5, 1, 1, 2, 1, 20, 60, 120, 20, 92.0, "second"),
            row(5, 1, 1, 2, 2, 150, 60, 60, 20, 30.0, "noise"), // too unsure
            row(5, 1, 1, 2, 3, 220, 60, 50, 20, 90.0, "   "),   // blank
            row(5, 2, 1, 1, 1, 20, 200, 60, 20, 90.0, "other"),
        ]
        .join("\n")
    }

    #[test]
    fn keeps_confident_words_only() {
        let words = parse_tsv(&tsv(), MIN_CONFIDENCE);
        assert_eq!(
            words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(),
            ["Hello", "world", "second", "other"]
        );
        assert_eq!(
            (words[0].left, words[0].top, words[0].width, words[0].height),
            (20, 30, 100, 20)
        );
    }

    #[test]
    fn ignores_malformed_rows() {
        assert!(parse_tsv(&format!("{HEADER}\nshort\trow\n5\t1\tx"), MIN_CONFIDENCE).is_empty());
    }

    #[test]
    fn words_are_scaled_back_and_placed_on_the_screen() {
        let (_, items) = build(
            Mode::Words,
            parse_tsv(&tsv(), MIN_CONFIDENCE),
            (100.0, 50.0),
            2.0,
        );
        assert_eq!(items[0].rect, [110.0, 65.0, 50.0, 10.0]);
        assert_eq!(items.len(), 4);
    }

    #[test]
    fn range_copy_keeps_line_breaks() {
        let (mut src, _) = build(
            Mode::Words,
            parse_tsv(&tsv(), MIN_CONFIDENCE),
            (0.0, 0.0),
            2.0,
        );
        assert_eq!(src.copy_range(0, 1).unwrap(), "Hello world");
        assert_eq!(src.copy_range(1, 2).unwrap(), "world\nsecond");
        assert_eq!(src.copy_range(0, 3).unwrap(), "Hello world\nsecond\nother");
        assert_eq!(src.copy_range(3, 3).unwrap(), "other");
        assert_eq!(src.copy_range(3, 99).unwrap(), "other"); // past the end is clamped
    }

    #[test]
    fn blocks_are_paragraphs_with_their_union_rect() {
        let (_, items) = build(
            Mode::Blocks,
            parse_tsv(&tsv(), MIN_CONFIDENCE),
            (0.0, 0.0),
            2.0,
        );
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].rect, [10.0, 15.0, 95.0, 25.0]); // x 20..210, y 30..80, halved
        assert_eq!(items[0].text.as_deref(), Some("Hello world\nsecond"));
        assert_eq!(items[1].text.as_deref(), Some("other"));
    }

    fn win() -> Window {
        Window {
            class: "x".into(),
            at: [22, 22],
            size: [400, 300],
        }
    }

    #[test]
    fn nothing_to_do_when_disabled_or_no_window() {
        let off = Config {
            ocr: false,
            ..Config::default()
        };
        assert!(scan(&win(), Mode::Words, &off, (0, 0), &mut |_| {}).is_none());
        assert!(
            scan(
                &Window::default(),
                Mode::Words,
                &Config::default(),
                (0, 0),
                &mut |_| {}
            )
            .is_none()
        );
    }

    #[test]
    fn run_reports_failures_with_the_tools_own_words() {
        let err = run("sh", &["-c", "echo boom >&2; exit 3"], &[]).unwrap_err();
        assert_eq!(err, "sh failed: boom");
        assert_eq!(run("cat", &[], b"abc").unwrap(), b"abc");
        assert!(
            run("definitely-not-a-command", &[], &[])
                .unwrap_err()
                .contains("failed")
        );
    }

    #[test]
    fn real_tesseract_reads_rendered_text() {
        if !(which("tesseract") && which("magick")) {
            eprintln!("skipped: needs tesseract and imagemagick");
            return;
        }
        let png = run(
            "magick",
            &[
                "-size",
                "900x200",
                "xc:white",
                "-fill",
                "black",
                "-pointsize",
                "48",
                "-gravity",
                "center",
                "-annotate",
                "0",
                "Hello world\nsecond line",
                "png:-",
            ],
            &[],
        )
        .unwrap();
        let tsv = run("tesseract", &["stdin", "stdout", "--psm", "3", "tsv"], &png).unwrap();
        let text = parse_tsv(&String::from_utf8_lossy(&tsv), MIN_CONFIDENCE)
            .iter()
            .map(|w| w.text.to_lowercase())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(text.contains("hello") && text.contains("second"), "{text}");
    }
}
