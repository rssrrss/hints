"""Finding hint targets in the visible tab of the focused Brave/Chromium window."""
import threading, time
from . import cdp, hypr, js

MAX_TARGETS = 2000
CLICK_EVENTS = ("mousePressed", "mouseReleased")

class Page:
    """A browser tab as a hint source: what picking a hint needs from it."""

    def __init__(self, conn):
        self.conn = conn

    def copy_range(self, a, b):
        """Text from word a to word b of the last words scan, with the page's own line breaks."""
        return self.conn.eval(js.render("copy_range", a=a, b=b))

    def select_section(self, i):
        """Make scroll section i the one scrolling acts on: a real click on a plain spot in it (Vimium takes its
        scroll target from the last real click and ignores focus), then focus, which the click would have moved."""
        point = self.conn.eval(js.render("safe_point", i=i))
        if point:
            for kind in CLICK_EVENTS:
                self.conn.call("Input.dispatchMouseEvent",
                               {"type": kind, "x": point[0], "y": point[1], "button": "left", "clickCount": 1})
        self.conn.eval(js.render("scroll_focus", i=i))

    def close(self):
        self.conn.close()

def _calibrate(conn, win):
    """(x, y, scale) of the page's top-left corner on screen, measured by moving the pointer over the page
    and reading where the page saw it. Needs the page to receive pointer events; None when it does not."""
    wx, wy = win["at"]
    ww, wh = win["size"]
    y = wy + wh - 30
    saved = hypr.cursor_pos()
    try:
        conn.eval(js.render("calib_install"))
        seen = []
        for frac in (0.35, 0.65):
            x = wx + int(ww * frac)
            hypr.move_cursor(x, y)
            time.sleep(0.12)
            hm = conn.eval(js.render("calib_read"))
            if not hm:
                return None
            seen.append((x, hm))
    finally:
        hypr.move_cursor(*saved)
    (x1, h1), (x2, h2) = seen
    if h2[0] == h1[0]:
        return None
    scale = (x2 - x1) / (h2[0] - h1[0])
    return x1 - h1[0] * scale, y - h2[1] * scale, scale

def to_screen(win, view_w, view_h, items, kind, calibration=None):
    """Page-space rects [x, y, w, h, *extra] to global screen rects. Without a calibration the page is assumed to
    fill the window to its right and bottom edges, with the browser's own UI above it."""
    wx, wy = win["at"]
    ww, wh = win["size"]
    if calibration:
        ox, oy, sc = calibration
    else:
        sc = ww / view_w
        ox, oy = wx, wy + wh - view_h * sc
    out = []
    for x, y, w, h, *extra in items:
        r = [ox + x * sc, oy + y * sc, w * sc, h * sc, *extra]
        if kind == "links" and any(abs(r[0] + r[2] / 2 - o[0] - o[2] / 2) < 3
                                   and abs(r[1] + r[3] / 2 - o[1] - o[3] / 2) < 3 for o in out):
            continue
        out.append(r)
    return out[:MAX_TARGETS]

def scan(win, kind, config, origin=(0, 0)):
    """(Page, items) with item rects relative to the monitor at `origin`, or None.
    The tab connection stays open: the caller uses it to copy text, click and focus, and must close the Page."""
    port = config.ports.get(win.get("class"))
    if not port:
        return None
    try:
        tabs = cdp.list_tabs(port)
    except OSError:
        return None
    expression = js.scan(kind)
    found = []
    def one(tab):
        try:
            conn = cdp.Conn(tab["webSocketDebuggerUrl"])
        except (OSError, KeyError):
            return
        try:
            res = conn.eval(expression)
        except OSError:
            res = None
        if res and res.get("items"):
            found.append((conn, res))
        else:
            conn.close()
    threads = [threading.Thread(target=one, args=(t,)) for t in tabs if t.get("type") == "page"]
    [t.start() for t in threads]
    [t.join() for t in threads]
    if not found:
        return None
    conn, res = max(found, key=lambda f: f[1]["focus"])
    for other, _ in found:
        if other is not conn:
            other.close()
    calibration = None
    if config.calibrate and kind != "scroll":
        try:
            calibration = _calibrate(conn, win)
        except OSError:
            pass
    items = to_screen(win, res["w"], res["h"], res["items"], kind, calibration)
    return Page(conn), [[it[0] - origin[0], it[1] - origin[1], *it[2:]] for it in items]
