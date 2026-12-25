"""The page scripts, run in headless Chromium. Skipped when Playwright or a Chromium binary is missing
(set CHROMIUM=/path/to/browser to point at one; Brave and Chrome work too)."""
import os, shutil, unittest
from pathlib import Path

try:
    from playwright.sync_api import sync_playwright
except ImportError:  # pragma: no cover
    sync_playwright = None

from hintslib import js, pages
from hintslib.state import State

CHROMIUM = (os.environ.get("CHROMIUM") or shutil.which("chromium") or shutil.which("chromium-browser")
            or shutil.which("brave") or shutil.which("google-chrome-stable"))
DOCS = Path(__file__).resolve().parent.parent / "docs"

def scan(page, kind):
    return page.evaluate(js.scan(kind).replace("document.hasFocus()", "true"))

class PlaywrightPage:
    """The interface State needs (eval, call), over Playwright's CDP session."""
    def __init__(self, page):
        self.page, self.session = page, page.context.new_cdp_session(page)

    def eval(self, expression):
        r = self.session.send("Runtime.evaluate", {"expression": expression, "returnByValue": True})
        return r.get("result", {}).get("value")

    def call(self, method, params=None):
        return self.session.send(method, params or {})

    def close(self):
        pass

class Actions:
    def __init__(self):
        self.moves, self.copied, self.notes = [], [], []
    def move(self, x, y): self.moves.append((x, y))
    def copy(self, text): self.copied.append(text)
    def notify(self, msg): self.notes.append(msg)

@unittest.skipUnless(sync_playwright and CHROMIUM, "needs playwright and a chromium binary")
class PageScriptsTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.pw = sync_playwright().start()
        cls.browser = cls.pw.chromium.launch(executable_path=CHROMIUM, args=["--no-sandbox"])

    @classmethod
    def tearDownClass(cls):
        cls.browser.close()
        cls.pw.stop()

    def page(self, html=None, url=None, width=1000, height=600):
        pg = self.browser.new_page(viewport={"width": width, "height": height})
        self.addCleanup(pg.close)
        pg.goto(url) if url else pg.set_content(html)
        return pg

    def texts(self, pg, kind="blocks"):
        return [i[4] for i in scan(pg, kind)["items"]]

    # blocks and words ------------------------------------------------------------------------

    def test_text_under_a_textless_overlay_link_is_found(self):
        pg = self.page("<body style='margin:0'><div style='position:relative;height:200px'><h2><a href='#'>Title</a></h2>"
                       "<p>Plain paragraph here.</p><a href='#y' style='position:absolute;inset:0'></a></div>")
        self.assertEqual(self.texts(pg), ["Title", "Plain paragraph here."])

    def test_screen_reader_only_copy_is_ignored(self):
        pg = self.page("<body><p>Visible text</p><a href='#' style='position:absolute;inset:0'>"
                       "<span style='position:absolute;width:1px;height:1px;overflow:hidden;clip:rect(0 0 0 0)'>Hidden copy</span></a>")
        self.assertEqual(self.texts(pg), ["Visible text"])

    def test_a_painted_modal_hides_what_is_behind_it(self):
        pg = self.page("<body style='margin:0'><p>behind the modal</p>"
                       "<div style='position:fixed;inset:0;background:#fff'>Modal text</div>")
        self.assertEqual(self.texts(pg), ["Modal text"])

    def test_off_screen_and_display_none_text_is_ignored(self):
        pg = self.page("<body style='margin:0'><p>shown</p><p style='display:none'>none</p>"
                       "<p style='visibility:hidden'>hidden</p><p style='margin-top:3000px'>far below</p>")
        self.assertEqual(self.texts(pg), ["shown"])

    def test_open_shadow_dom_is_scanned(self):
        pg = self.page("<body><div id=h></div><script>h.attachShadow({mode:'open'}).innerHTML='<p>inside shadow</p>'</script>")
        self.assertEqual(self.texts(pg), ["inside shadow"])

    def test_block_text_collapses_whitespace_but_keeps_pre(self):
        pg = self.page("<body><p>a   b\n c</p><pre>x\n  y</pre>")
        self.assertEqual(self.texts(pg), ["a b c", "x\n  y"])

    def test_words_and_range_copy(self):
        pg = self.page("<body style='margin:0'><p>one two three</p><p>four five</p>")
        self.assertEqual(len(scan(pg, "words")["items"]), 5)
        page = PlaywrightPage(pg)
        self.assertEqual(page.eval(js.render("copy_range", a=1, b=3)).split(), ["two", "three", "four"])
        self.assertEqual(page.eval(js.render("copy_range", a=4, b=4)), "five")

    # links -----------------------------------------------------------------------------------

    def test_links_skip_covered_and_hidden_elements(self):
        pg = self.page("<body style='margin:0'><a href='#1'>one</a> <button>two</button> <input> "
                       "<a href='#h' style='display:none'>x</a><a href='#p' style='pointer-events:none'>y</a>"
                       "<div style='position:fixed;inset:0;top:100px;background:#fff'></div><a href='#c' style='margin-top:300px;display:block'>covered</a>")
        self.assertEqual(len(scan(pg, "links")["items"]), 3)

    # scroll ----------------------------------------------------------------------------------

    def test_scroll_sections_and_safe_points(self):
        pg = self.page(url=(DOCS / "scroll-demo.html").as_uri(), width=1322, height=640)
        sections = scan(pg, "scroll")["items"]
        self.assertEqual(len(sections), 3)  # the page, the sidebar, the chat panel
        page = PlaywrightPage(pg)
        seen = []
        pg.evaluate("document.addEventListener('DOMActivate', e => window.__hit = e.composedPath()[0].closest('nav') ? 'nav' : "
                    "e.composedPath()[0].closest('.chat') ? 'chat' : 'page')")
        for i, want in enumerate(("page", "nav", "chat")):
            point = page.eval(js.render("safe_point", i=i))
            self.assertIsNotNone(point, want)
            for kind in ("mousePressed", "mouseReleased"):
                page.call("Input.dispatchMouseEvent", {"type": kind, "x": point[0], "y": point[1], "button": "left", "clickCount": 1})
            seen.append(pg.evaluate("window.__hit"))
        self.assertEqual(seen, ["page", "nav", "chat"])

    def test_scroll_focus_makes_keyboard_scroll_that_section(self):
        pg = self.page(url=(DOCS / "scroll-demo.html").as_uri(), width=1322, height=640)
        scan(pg, "scroll")
        page = PlaywrightPage(pg)
        for i, sel in ((1, "nav"), (2, ".chat")):
            page.eval(js.render("scroll_focus", i=i))
            pg.keyboard.press("PageDown")
            pg.wait_for_timeout(400)
            self.assertGreater(pg.evaluate(f"document.querySelector('{sel}').scrollTop"), 0, sel)
        self.assertEqual(pg.evaluate("document.scrollingElement.scrollTop"), 0)

    def test_no_safe_point_when_everything_is_interactive(self):
        pg = self.page("<body style='height:3000px;margin:0'><a href='#' style='position:fixed;inset:0;display:block'>all link</a>")
        scan(pg, "scroll")
        self.assertIsNone(PlaywrightPage(pg).eval(js.render("safe_point", i=0)))

    # a whole session, State driving a real page ---------------------------------------------------

    def test_state_scroll_pick_end_to_end(self):
        pg = self.page(url=(DOCS / "scroll-demo.html").as_uri(), width=1322, height=640)
        page = pages.Page(PlaywrightPage(pg))
        def find(kind):
            r = scan(pg, kind)
            return page, [it for it in r["items"]]
        act = Actions()
        st = State("scroll", (1322, 640), find, act)
        self.assertEqual([l for l, _ in st.targets], ["a", "s", "d"])
        self.assertTrue(st.key("s", "s"))
        pg.keyboard.press("PageDown")
        pg.wait_for_timeout(400)
        self.assertGreater(pg.evaluate("document.querySelector('nav').scrollTop"), 0)
        self.assertEqual(pg.evaluate("document.scrollingElement.scrollTop"), 0)

    def test_state_blocks_copy_end_to_end(self):
        pg = self.page("<body style='margin:0'><p>first</p><p>second paragraph</p>")
        page = pages.Page(PlaywrightPage(pg))
        act = Actions()
        st = State("blocks", (1000, 600), lambda kind: (page, scan(pg, kind)["items"]), act)
        self.assertTrue(st.key("s", "s"))
        self.assertEqual(act.copied, ["second paragraph"])

if __name__ == "__main__":
    unittest.main()
