"""The state of one hints session and what each key does. No GTK in here, so it can be tested."""
from . import cdp, js, labels

COLS = "asdfghjklqwert"
ROWS = "uiopzxcv"
SUB = ["qwe", "asd", "zxc"]
CLICK_EVENTS = ("mousePressed", "mouseReleased")

class NothingToDo(Exception):
    """The mode has no targets and no fallback (scroll mode on a page with nothing to scroll)."""

class State:
    def __init__(self, mode, size, scan, actions):
        self.W, self.H = size
        self.scan = scan          # kind -> (page connection, items) or None; items are monitor-relative rects
        self.act = actions
        self.mode = mode
        self.targets = None       # [(label, [x, y, w, h])]
        self.texts = []           # blocks mode: the text behind each target
        self.page = None          # connection to the tab the targets came from
        self.typed = ""
        self.start = None         # words mode: index of the first picked word
        self.rect = [0, 0, self.W, self.H]  # grid mode
        self.refine = False
        if mode != "grid":
            self.load(mode)

    def close(self):
        if self.page:
            self.page.close()

    def load(self, kind):
        self.typed, self.start = "", None
        found = self.scan(kind)
        if not found:
            if kind == "scroll":
                self.act.notify("hints: nothing to scroll")
                raise NothingToDo
            self.targets, self.mode = None, "grid"
            return
        self.close()
        self.mode = kind
        self.page, items = found
        labs = labels.make(len(items))
        self.targets = [(labs[i], it[:4]) for i, it in enumerate(items)]
        self.texts = [it[4] if len(it) > 4 else "" for it in items]

    # keys ------------------------------------------------------------------------------------

    def key(self, name, char):
        """Handle one key press; True when the overlay should close."""
        if name in ("Escape", "space"):
            return True
        if name == "Return":
            if self.mode == "words" and self.start is not None:
                self._copy_range(self.start, self.start)
            return True
        if name == "BackSpace":
            self.typed = self.typed[:-1]
        elif name == "Tab":
            if self.mode == "links":
                self.targets, self.typed, self.mode = None, "", "grid"
            elif self.mode in ("blocks", "words"):
                self.load("words" if self.mode == "blocks" else "blocks")
        elif self.targets and char:
            return self._type_label(char)
        elif not self.targets and not self.refine and char:
            self._grid_cell(char)
        elif self.refine:
            self._grid_refine(char)
        return False

    def _type_label(self, char):
        self.typed += char
        if not any(lab.startswith(self.typed) for lab, _ in self.targets):
            self.typed = ""
        elif len(self.typed) == len(self.targets[0][0]):
            return self._pick(next(i for i, (lab, _) in enumerate(self.targets) if lab == self.typed))
        return False

    def _pick(self, i):
        """Act on target i; True when the mode is finished."""
        x, y, w, h = self.targets[i][1]
        try:
            if self.mode == "scroll":
                self._select_section(i)
                self.act.move(x + w / 2, y + h / 2)
            elif self.mode == "links":
                self.act.move(x + w / 2, y + h / 2)
            elif self.mode == "blocks":
                self.act.copy(self.texts[i])
            elif self.start is None:
                self.start, self.typed = i, ""
                return False
            else:
                self._copy_range(*sorted((self.start, i)))
        except cdp.CDPError as e:
            self.act.notify(f"hints: {e}")
        return True

    def _copy_range(self, a, b):
        try:
            self.act.copy(self.page.eval(js.render("copy_range", a=a, b=b)))
        except cdp.CDPError as e:
            self.act.notify(f"hints: {e}")

    def _select_section(self, i):
        """Make section i the one scrolling acts on: a real click on a plain spot in it (Vimium takes its scroll
        target from the last real click and ignores focus), then focus, which the click would have moved."""
        point = self.page.eval(js.render("safe_point", i=i))
        if point:
            for kind in CLICK_EVENTS:
                self.page.call("Input.dispatchMouseEvent",
                               {"type": kind, "x": point[0], "y": point[1], "button": "left", "clickCount": 1})
        self.page.eval(js.render("scroll_focus", i=i))

    def _grid_cell(self, char):
        self.typed += char
        if len(self.typed) == 1 and self.typed not in COLS:
            self.typed = ""
        elif len(self.typed) == 2:
            if self.typed[1] in ROWS:
                i, j = COLS.index(self.typed[0]), ROWS.index(self.typed[1])
                cw, ch = self.W / len(COLS), self.H / len(ROWS)
                self.rect = [i * cw, j * ch, cw, ch]
                self.act.move(self.rect[0] + cw / 2, self.rect[1] + ch / 2)
                self.refine = True
            self.typed = ""

    def _grid_refine(self, char):
        for j, row in enumerate(SUB):
            if char and char in row:
                i = row.index(char)
                x0, y0, w, h = self.rect
                self.rect = [x0 + i * w / 3, y0 + j * h / 3, w / 3, h / 3]
                self.act.move(self.rect[0] + self.rect[2] / 2, self.rect[1] + self.rect[3] / 2)
