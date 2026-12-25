//! The page scripts and the whole session logic against a real headless browser. Skipped (with a note) when no
//! Chromium-based browser is found; set CHROMIUM=/path/to/browser to point at one (Brave and Chrome work too).

use hints::actions::Actions;
use hints::cdp::{self, Conn};
use hints::hypr::Window;
use hints::pages::{self, Page};
use hints::state::{Found, Mode, Scan, Source, State};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::time::{Duration, Instant};

fn find_browser() -> Option<String> {
    if let Ok(p) = std::env::var("CHROMIUM") {
        return Some(p);
    }
    [
        "chromium",
        "chromium-browser",
        "brave",
        "google-chrome-stable",
        "google-chrome",
    ]
    .iter()
    .find_map(|c| {
        std::env::var_os("PATH")
            .and_then(|p| {
                std::env::split_paths(&p)
                    .map(|d| d.join(c))
                    .find(|f| f.is_file())
            })
            .map(|f| f.display().to_string())
    })
}

struct Browser {
    child: Child,
    port: u16,
    dir: PathBuf,
}

impl Browser {
    fn launch(bin: &str) -> Browser {
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let dir = std::env::temp_dir().join(format!("hints-browser-{}-{port}", std::process::id()));
        let child = Command::new(bin)
            .args([
                "--headless=new",
                "--no-sandbox",
                "--disable-gpu",
                "--no-first-run",
                "--disable-extensions",
            ])
            .arg(format!("--remote-debugging-port={port}"))
            .arg(format!("--user-data-dir={}", dir.display()))
            .arg("about:blank")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("start the browser");
        let b = Browser { child, port, dir };
        let up = Instant::now();
        while let Err(e) = cdp::http_json(port, "GET", "/json/version") {
            assert!(
                up.elapsed() < Duration::from_secs(20),
                "the browser did not come up on port {port}: {e}"
            );
            std::thread::sleep(Duration::from_millis(100));
        }
        b
    }

    /// A new tab on `url`, sized like the monitor the demo pages were designed for.
    fn tab(&self, url: &str) -> Tab {
        // /json/new decodes its query once, so the page URL is encoded again (a '#' in a data: URL would cut it short)
        let t = cdp::http_json(self.port, "PUT", &format!("/json/new?{}", encode(url))).unwrap();
        let ws = t["webSocketDebuggerUrl"].as_str().unwrap().to_string();
        let mut conn = Conn::connect(&ws).unwrap();
        conn.call(
            "Emulation.setDeviceMetricsOverride",
            json!({"width": 1322, "height": 640, "deviceScaleFactor": 1, "mobile": false}),
        )
        .unwrap();
        conn.call("Page.bringToFront", json!({})).unwrap();
        let up = Instant::now();
        while conn.eval("document.readyState").unwrap() != json!("complete") {
            assert!(up.elapsed() < Duration::from_secs(10), "page did not load");
            std::thread::sleep(Duration::from_millis(50));
        }
        Tab {
            ws,
            conn,
            id: t["id"].as_str().unwrap().to_string(),
            port: self.port,
        }
    }

    fn html(&self, body: &str) -> Tab {
        self.tab(&format!("data:text/html;charset=utf-8,{}", encode(body)))
    }

    fn file(&self, name: &str) -> Tab {
        self.tab(&format!(
            "file://{}/docs/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

struct Tab {
    ws: String,
    conn: Conn,
    id: String,
    port: u16,
}

impl Drop for Tab {
    fn drop(&mut self) {
        let _ = cdp::http_json(self.port, "GET", &format!("/json/close/{}", self.id));
    }
}

impl Tab {
    fn scan(&mut self, kind: &str) -> pages::ScanResult {
        pages::scan_tab(&mut self.conn, kind).unwrap()
    }

    fn texts(&mut self) -> Vec<String> {
        self.scan("blocks")
            .items
            .iter()
            .map(|i| i[4].as_str().unwrap().to_string())
            .collect()
    }

    /// A hint source on this tab: a second connection, like the one a real session keeps open.
    fn page(&self) -> Page {
        Page::new(Conn::connect(&self.ws).unwrap())
    }

    fn key(&mut self, key: &str, code: u32) {
        for kind in ["keyDown", "keyUp"] {
            self.conn
                .call("Input.dispatchKeyEvent", json!({"type": kind, "key": key, "code": key, "windowsVirtualKeyCode": code, "nativeVirtualKeyCode": code}))
                .unwrap();
        }
        std::thread::sleep(Duration::from_millis(500));
    }

    fn num(&mut self, expr: &str) -> f64 {
        self.conn.eval(expr).unwrap().as_f64().unwrap()
    }
}

macro_rules! browser {
    () => {{
        let Some(bin) = find_browser() else {
            eprintln!("skipped: no Chromium-based browser found (set CHROMIUM=/path/to/browser)");
            return;
        };
        Browser::launch(&bin)
    }};
}

// One browser for the whole file: they are slow to start, and the tests only open and close tabs.
static ONCE: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn page_scripts() {
    let _guard = ONCE.lock().unwrap_or_else(|e| e.into_inner());
    let b = browser!();

    // text under a textless overlay link is found; the link's own text too
    let mut t = b.html("<body style='margin:0'><div style='position:relative;height:200px'><h2><a href='#'>Title</a></h2>\
        <p>Plain paragraph here.</p><a href='#y' style='position:absolute;inset:0'></a></div>");
    assert_eq!(t.texts(), ["Title", "Plain paragraph here."]);
    drop(t);

    // screen-reader-only copies are ignored
    let mut t = b.html("<body><p>Visible text</p><a href='#' style='position:absolute;inset:0'>\
        <span style='position:absolute;width:1px;height:1px;overflow:hidden;clip:rect(0 0 0 0)'>Hidden copy</span></a>");
    assert_eq!(t.texts(), ["Visible text"]);
    drop(t);

    // a painted modal hides what is behind it
    let mut t = b.html("<body style='margin:0'><p>behind the modal</p><div style='position:fixed;inset:0;background:#fff'>Modal text</div>");
    assert_eq!(t.texts(), ["Modal text"]);
    drop(t);

    // off-screen, display:none and visibility:hidden text is ignored
    let mut t = b.html("<body style='margin:0'><p>shown</p><p style='display:none'>none</p><p style='visibility:hidden'>hidden</p>\
        <p style='margin-top:3000px'>far below</p>");
    assert_eq!(t.texts(), ["shown"]);
    drop(t);

    // open shadow DOM is scanned
    let mut t = b.html("<body><div id=h></div><script>h.attachShadow({mode:'open'}).innerHTML='<p>inside shadow</p>'</script>");
    assert_eq!(t.texts(), ["inside shadow"]);
    drop(t);

    // block text collapses whitespace but keeps <pre>
    let mut t = b.html("<body><p>a   b\n c</p><pre>x\n  y</pre>");
    assert_eq!(t.texts(), ["a b c", "x\n  y"]);
    drop(t);

    // words, and copying a range of them
    let mut t = b.html("<body style='margin:0'><p>one two three</p><p>four five</p>");
    assert_eq!(t.scan("words").items.len(), 5);
    let mut page = t.page();
    let words = |s: String| s.split_whitespace().map(str::to_string).collect::<Vec<_>>();
    assert_eq!(
        words(page.copy_range(1, 3).unwrap()),
        ["two", "three", "four"]
    );
    assert_eq!(page.copy_range(4, 4).unwrap(), "five");
    drop(t);

    // links skip hidden, pointer-events:none and covered elements
    let mut t = b.html("<body style='margin:0'><a href='#1'>one</a> <button>two</button> <input> \
        <a href='#h' style='display:none'>x</a><a href='#p' style='pointer-events:none'>y</a>\
        <div style='position:fixed;inset:0;top:100px;background:#fff'></div><a href='#c' style='margin-top:300px;display:block'>covered</a>");
    assert_eq!(t.scan("links").items.len(), 3);
}

/// Sections of the scroll demo page: the page itself, the sidebar, the chat panel.
#[test]
fn scroll_sections_clicks_focus_and_keyboard() {
    let _guard = ONCE.lock().unwrap_or_else(|e| e.into_inner());
    let b = browser!();
    let mut t = b.file("scroll-demo.html");
    assert_eq!(t.scan("scroll").items.len(), 3);

    // each pick lands a real (trusted) click inside the right section
    t.conn
        .eval("document.addEventListener('DOMActivate', e => { const n = e.composedPath()[0]; window.__hit = e.isTrusted + ':' + (n.closest('nav') ? 'nav' : n.closest('.chat') ? 'chat' : 'page'); })")
        .unwrap();
    let mut page = t.page();
    for (i, want) in ["page", "nav", "chat"].iter().enumerate() {
        page.select_section(i).unwrap();
        assert_eq!(
            t.conn.eval("window.__hit").unwrap(),
            json!(format!("true:{want}"))
        );
    }

    // focusing a section makes keyboard scrolling act on it, and only on it
    for (i, sel) in [(1, "nav"), (2, ".chat")] {
        page.select_section(i).unwrap();
        t.key("PageDown", 34);
        assert!(
            t.num(&format!("document.querySelector('{sel}').scrollTop")) > 0.0,
            "{sel}"
        );
    }
    assert_eq!(t.num("document.scrollingElement.scrollTop"), 0.0);
}

#[test]
fn nothing_clickable_means_no_safe_point_and_only_focus() {
    let _guard = ONCE.lock().unwrap_or_else(|e| e.into_inner());
    let b = browser!();
    let mut t = b.html("<body style='height:3000px;margin:0'><a href='#' style='position:fixed;inset:0;display:block'>all link</a>");
    t.scan("scroll");
    assert_eq!(
        t.conn
            .eval(&hints::js::render("safe_point", &[("i", "0".into())]))
            .unwrap(),
        Value::Null
    );
    t.page().select_section(0).unwrap(); // still works: it only focuses
}

type Log = (Vec<(f64, f64)>, Vec<String>); // pointer moves, copied texts

struct Rec(Rc<RefCell<Log>>);

impl Actions for Rec {
    fn move_to(&mut self, x: f64, y: f64) {
        self.0.borrow_mut().0.push((x, y));
    }
    fn copy(&mut self, text: &str) {
        self.0.borrow_mut().1.push(text.to_string());
    }
    fn notify(&mut self, _: &str) {}
}

/// A scan the way pages::scan does it, for a tab in the headless browser: the viewport is the window.
fn tab_scan(ws: String) -> Scan<'static> {
    Box::new(move |mode: Mode| -> Option<Found> {
        let mut conn = Conn::connect(&ws).ok()?;
        let res = pages::scan_tab(&mut conn, mode.script()).ok()?;
        let win = Window {
            class: String::new(),
            at: [0, 0],
            size: [res.w as i64, res.h as i64],
        };
        let items = pages::to_screen(&win, res.w, res.h, &res.items, mode.script(), None);
        Some((Box::new(Page::new(conn)) as Box<dyn Source>, items))
    })
}

#[test]
fn whole_sessions_against_a_real_page() {
    let _guard = ONCE.lock().unwrap_or_else(|e| e.into_inner());
    let b = browser!();

    // scroll: pick the sidebar, then the keyboard scrolls the sidebar and not the page
    let mut t = b.file("scroll-demo.html");
    let log = Rc::new(RefCell::new((vec![], vec![])));
    let mut st = State::new(
        Mode::Scroll,
        (1322.0, 640.0),
        tab_scan(t.ws.clone()),
        Box::new(Rec(log.clone())),
    )
    .unwrap();
    let labels: Vec<_> = st
        .targets
        .as_ref()
        .unwrap()
        .iter()
        .map(|x| x.label.clone())
        .collect();
    assert_eq!(labels, ["a", "s", "d"]);
    assert!(st.key("s", Some('s')));
    st.close();
    t.key("PageDown", 34);
    assert!(t.num("document.querySelector('nav').scrollTop") > 0.0);
    assert_eq!(t.num("document.scrollingElement.scrollTop"), 0.0);
    assert_eq!(
        log.borrow().0.len(),
        1,
        "the pointer moves onto the section"
    );
    drop(t);

    // blocks: the second paragraph is copied by its label
    let t = b.html("<body style='margin:0'><p>first</p><p>second paragraph</p>");
    let log = Rc::new(RefCell::new((vec![], vec![])));
    let mut st = State::new(
        Mode::Blocks,
        (1322.0, 640.0),
        tab_scan(t.ws.clone()),
        Box::new(Rec(log.clone())),
    )
    .unwrap();
    assert!(st.key("s", Some('s')));
    assert_eq!(log.borrow().1, ["second paragraph"]);
    st.close();
    drop(t);

    // words: a range from the first to the third word
    let t = b.html("<body style='margin:0'><p>alpha beta gamma delta</p>");
    let log = Rc::new(RefCell::new((vec![], vec![])));
    let mut st = State::new(
        Mode::Words,
        (1322.0, 640.0),
        tab_scan(t.ws.clone()),
        Box::new(Rec(log.clone())),
    )
    .unwrap();
    assert!(!st.key("a", Some('a')));
    assert!(st.key("d", Some('d')));
    assert_eq!(log.borrow().1, ["alpha beta gamma"]);
    st.close();
}

#[test]
fn http_helpers_talk_to_the_debug_port() {
    let _guard = ONCE.lock().unwrap_or_else(|e| e.into_inner());
    let b = browser!();
    let tabs = cdp::list_tabs(b.port).unwrap();
    assert!(tabs.iter().any(|t| t["type"] == "page"));
    assert!(cdp::http_json(b.port, "GET", "/json/definitely-not-here").is_err());
}
