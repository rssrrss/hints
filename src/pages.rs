//! Finding hint targets in the visible tab of the focused Brave/Chromium window.

use crate::cdp::{self, Conn};
use crate::config::Config;
use crate::hypr::{self, Window};
use crate::js;
use crate::state::{Found, Item, Mode, Source};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Mutex;
use std::time::Duration;

pub const MAX_TARGETS: usize = 2000;

/// A browser tab as a hint source: what picking a hint needs from it.
pub struct Page {
    conn: Conn,
}

impl Page {
    pub fn new(conn: Conn) -> Page {
        Page { conn }
    }
}

impl Source for Page {
    fn copy_range(&mut self, a: usize, b: usize) -> Result<String, String> {
        let v = self
            .conn
            .eval(&js::render(
                "copy_range",
                &[("a", a.to_string()), ("b", b.to_string())],
            ))
            .map_err(|e| e.to_string())?;
        Ok(v.as_str().unwrap_or("").to_string())
    }

    /// Make scroll section `i` the one scrolling acts on: a real click on a plain spot in it (Vimium takes its
    /// scroll target from the last real click and ignores focus), then focus, which the click would have moved.
    fn select_section(&mut self, i: usize) -> Result<(), String> {
        let point = self
            .conn
            .eval(&js::render("safe_point", &[("i", i.to_string())]))
            .map_err(|e| e.to_string())?;
        if let (Some(x), Some(y)) = (
            point.get(0).and_then(Value::as_f64),
            point.get(1).and_then(Value::as_f64),
        ) {
            for kind in ["mousePressed", "mouseReleased"] {
                self.conn
                    .call(
                        "Input.dispatchMouseEvent",
                        json!({"type": kind, "x": x, "y": y, "button": "left", "clickCount": 1}),
                    )
                    .map_err(|e| e.to_string())?;
            }
        }
        self.conn
            .eval(&js::render("scroll_focus", &[("i", i.to_string())]))
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn close(&mut self) {
        self.conn.close();
    }
}

/// What a page scan script returns.
#[derive(Debug, Default, Deserialize)]
pub struct ScanResult {
    #[serde(default)]
    pub focus: bool,
    #[serde(default)]
    pub w: f64,
    #[serde(default)]
    pub h: f64,
    /// [x, y, w, h] in page pixels, plus the text for blocks.
    #[serde(default)]
    pub items: Vec<Vec<Value>>,
}

/// Run a scan script in one tab.
pub fn scan_tab(conn: &mut Conn, kind: &str) -> cdp::Result<ScanResult> {
    let v = conn.eval(&js::scan(kind))?;
    serde_json::from_value(v).map_err(|e| cdp::CdpError(format!("unexpected scan result: {e}")))
}

/// (x, y, scale) of the page's top-left corner on screen, measured by moving the pointer over the page and
/// reading where the page saw it. None when the page does not receive pointer events.
fn calibrate(conn: &mut Conn, win: &Window) -> Option<(f64, f64, f64)> {
    let (wx, wy) = (win.at[0], win.at[1]);
    let (ww, wh) = (win.size[0], win.size[1]);
    let y = wy + wh - 30;
    let saved = hypr::cursor_pos().ok()?;
    let mut seen = vec![];
    let result = (|| {
        conn.eval(&js::render("calib_install", &[])).ok()?;
        for frac in [0.35, 0.65] {
            let x = wx + (ww as f64 * frac) as i64;
            hypr::move_cursor(x, y);
            std::thread::sleep(Duration::from_millis(120));
            let hm = conn.eval(&js::render("calib_read", &[])).ok()?;
            seen.push((x as f64, hm.get(0)?.as_f64()?, hm.get(1)?.as_f64()?));
        }
        Some(())
    })();
    hypr::move_cursor(saved.0, saved.1);
    result?;
    let ((x1, hx1, _), (x2, hx2, hy2)) = (seen[0], seen[1]);
    if hx2 == hx1 {
        return None;
    }
    let scale = (x2 - x1) / (hx2 - hx1);
    Some((x1 - hx1 * scale, y as f64 - hy2 * scale, scale))
}

fn rect_of(raw: &[Value]) -> Option<[f64; 4]> {
    Some([
        raw.first()?.as_f64()?,
        raw.get(1)?.as_f64()?,
        raw.get(2)?.as_f64()?,
        raw.get(3)?.as_f64()?,
    ])
}

/// Page-space items to global screen rects. Without a calibration the page is assumed to fill the window to its
/// right and bottom edges, with the browser's own UI above it.
pub fn to_screen(
    win: &Window,
    view_w: f64,
    view_h: f64,
    items: &[Vec<Value>],
    kind: &str,
    calibration: Option<(f64, f64, f64)>,
) -> Vec<Item> {
    let (wx, wy) = (win.at[0] as f64, win.at[1] as f64);
    let (ww, wh) = (win.size[0] as f64, win.size[1] as f64);
    let (ox, oy, sc) = calibration.unwrap_or_else(|| {
        let sc = ww / view_w;
        (wx, wy + wh - view_h * sc, sc)
    });
    let mut out: Vec<Item> = vec![];
    for raw in items {
        let Some([x, y, w, h]) = rect_of(raw) else {
            continue;
        };
        let r = [ox + x * sc, oy + y * sc, w * sc, h * sc];
        if kind == "links"
            && out.iter().any(|o| {
                (r[0] + r[2] / 2.0 - o.rect[0] - o.rect[2] / 2.0).abs() < 3.0
                    && (r[1] + r[3] / 2.0 - o.rect[1] - o.rect[3] / 2.0).abs() < 3.0
            })
        {
            continue;
        }
        out.push(Item {
            rect: r,
            text: raw.get(4).and_then(Value::as_str).map(str::to_string),
        });
    }
    out.truncate(MAX_TARGETS);
    out
}

/// Targets in the visible tab of the focused browser window, with rects relative to the monitor at `origin`.
/// The tab connection stays open inside the returned source; closing the source closes it.
pub fn scan(win: &Window, mode: Mode, cfg: &Config, origin: (i64, i64)) -> Option<Found> {
    let port = *cfg.ports.get(&win.class)?;
    let tabs = cdp::list_tabs(port).ok()?;
    let kind = mode.script();
    let found: Mutex<Vec<(Conn, ScanResult)>> = Mutex::new(vec![]);
    std::thread::scope(|s| {
        for tab in tabs.iter().filter(|t| t["type"] == "page") {
            let Some(url) = tab["webSocketDebuggerUrl"].as_str() else {
                continue;
            };
            let found = &found;
            s.spawn(move || {
                let t0 = std::time::Instant::now();
                if let Ok(mut conn) = Conn::connect(url) {
                    let t1 = t0.elapsed();
                    let res = scan_tab(&mut conn, kind);
                    if std::env::var_os("HINTS_DEBUG").is_some() {
                        eprintln!(
                            "tab {}: connect {:?}, scan {:?}, items {:?}",
                            &url[url.len().saturating_sub(8)..],
                            t1,
                            t0.elapsed() - t1,
                            res.as_ref().map(|r| r.items.len())
                        );
                    }
                    if let Ok(res) = res
                        && !res.items.is_empty()
                    {
                        found.lock().unwrap().push((conn, res));
                    }
                }
            });
        }
    });
    let mut found = found.into_inner().unwrap();
    if found.is_empty() {
        return None;
    }
    let best = found.iter().position(|(_, r)| r.focus).unwrap_or(0);
    let (mut conn, res) = found.swap_remove(best);
    drop(found); // the other tabs' connections close here
    let calibration = if cfg.calibrate && mode != Mode::Scroll {
        calibrate(&mut conn, win)
    } else {
        None
    };
    let mut items = to_screen(win, res.w, res.h, &res.items, kind, calibration);
    for it in &mut items {
        it.rect[0] -= origin.0 as f64;
        it.rect[1] -= origin.1 as f64;
    }
    Some((Box::new(Page::new(conn)), items))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win() -> Window {
        Window {
            class: "brave-browser".into(),
            at: [22, 22],
            size: [1322, 724],
        }
    }

    fn raw(items: &[&[f64]]) -> Vec<Vec<Value>> {
        items
            .iter()
            .map(|i| i.iter().map(|v| json!(v)).collect())
            .collect()
    }

    #[test]
    fn default_mapping_assumes_page_flush_right_and_bottom() {
        let mut items = raw(&[&[10.0, 20.0, 30.0, 40.0]]);
        items[0].push(json!("t"));
        let out = to_screen(&win(), 1322.0, 640.0, &items, "blocks", None);
        assert_eq!(
            out,
            vec![Item {
                rect: [32.0, (22 + 724 - 640 + 20) as f64, 30.0, 40.0],
                text: Some("t".into())
            }]
        );
    }

    #[test]
    fn calibration_overrides_origin_and_scale() {
        let out = to_screen(
            &win(),
            1000.0,
            600.0,
            &raw(&[&[10.0, 20.0, 30.0, 40.0]]),
            "words",
            Some((300.0, 100.0, 2.0)),
        );
        assert_eq!(out[0].rect, [320.0, 140.0, 60.0, 80.0]);
    }

    #[test]
    fn links_with_the_same_centre_are_deduplicated() {
        let items = raw(&[
            &[0.0, 0.0, 10.0, 10.0],
            &[1.0, 1.0, 8.0, 8.0],
            &[50.0, 50.0, 10.0, 10.0],
        ]);
        assert_eq!(
            to_screen(&win(), 1322.0, 724.0, &items, "links", None).len(),
            2
        );
        assert_eq!(
            to_screen(&win(), 1322.0, 724.0, &items, "words", None).len(),
            3
        ); // only links are deduplicated
    }

    #[test]
    fn unknown_window_class_is_not_a_browser() {
        let cfg = Config::default();
        let w = Window {
            class: "alacritty".into(),
            ..win()
        };
        assert!(scan(&w, Mode::Links, &cfg, (0, 0)).is_none());
    }

    #[test]
    fn scan_result_tolerates_a_hidden_tab() {
        let r: ScanResult =
            serde_json::from_value(json!({"vis": "hidden", "focus": false})).unwrap();
        assert!(r.items.is_empty());
    }
}
