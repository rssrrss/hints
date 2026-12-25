"""Text from the screen with tesseract, for windows that are not a browser page (a terminal, a PDF viewer...).

The focused window is captured with grim, turned into dark-on-light grayscale and enlarged (tesseract reads small
UI text badly), then tesseract returns every word with its box. Words and blocks come out the same shape as the
page scans, so the words and text modes work unchanged."""
import shutil, subprocess

SCALE = 2
MIN_CONFIDENCE = 40

class OcrError(Exception):
    pass

class OcrSource:
    """The words of one scan, in reading order, as a hint source (see pages.Page)."""

    def __init__(self, words):
        self.words = words  # [{"text", "line": (block, par, line), ...}]

    def copy_range(self, a, b):
        out, last = [], None
        for w in self.words[a:b + 1]:
            if last is not None:
                out.append("\n" if w["line"] != last else " ")
            out.append(w["text"])
            last = w["line"]
        return "".join(out)

    def select_section(self, i):
        raise NotImplementedError("scrolling is not available from the screen text")

    def close(self):
        pass

def parse_tsv(text, min_conf=MIN_CONFIDENCE):
    """Words from tesseract's tsv output: dicts with left/top/width/height (image pixels) and the line key."""
    words = []
    for row in text.splitlines()[1:]:
        f = row.split("\t", 11)
        if len(f) < 12 or f[0] != "5":
            continue
        try:
            conf = float(f[10])
        except ValueError:
            continue
        word = f[11].strip()
        if conf < min_conf or not word:
            continue
        words.append({"text": word, "line": (int(f[2]), int(f[3]), int(f[4])), "para": (int(f[2]), int(f[3])),
                      "left": int(f[6]), "top": int(f[7]), "width": int(f[8]), "height": int(f[9])})
    return words

def build(kind, words, origin, scale=SCALE):
    """(source, items) for the words (kind "words") or paragraphs (kind "blocks"), with item rects at `origin`
    (the screen position of the captured region's top-left) in screen pixels."""
    ox, oy = origin
    box = lambda l, t, r, b: [ox + l / scale, oy + t / scale, (r - l) / scale, (b - t) / scale]
    if kind == "words":
        return OcrSource(words), [box(w["left"], w["top"], w["left"] + w["width"], w["top"] + w["height"]) for w in words]
    paras, order = {}, []
    for w in words:
        if w["para"] not in paras:
            paras[w["para"]] = []
            order.append(w["para"])
        paras[w["para"]].append(w)
    items = []
    for key in order:
        ws = paras[key]
        text, last = [], None
        for w in ws:
            if last is not None:
                text.append("\n" if w["line"] != last else " ")
            text.append(w["text"])
            last = w["line"]
        items.append(box(min(w["left"] for w in ws), min(w["top"] for w in ws),
                         max(w["left"] + w["width"] for w in ws), max(w["top"] + w["height"] for w in ws)) + ["".join(text)])
    return OcrSource(words), items

def available():
    return all(shutil.which(c) for c in ("tesseract", "grim", "magick"))

def _run(cmd, data=None):
    try:
        r = subprocess.run(cmd, input=data, capture_output=True, timeout=30)
    except (OSError, subprocess.TimeoutExpired) as e:
        raise OcrError(f"{cmd[0]} failed: {e}")
    if r.returncode:
        raise OcrError(f"{cmd[0]} failed: {r.stderr.decode(errors='replace').strip()[:200]}")
    return r.stdout

def recognise(win, lang="eng", scale=SCALE):
    """Words in the focused window: capture, prepare, tesseract."""
    (x, y), (w, h) = win["at"], win["size"]
    shot = _run(["grim", "-s", "1", "-g", f"{x},{y} {w}x{h}", "-t", "png", "-"])
    mean = float(_run(["magick", "png:-", "-colorspace", "Gray", "-format", "%[fx:mean]", "info:"], shot) or 1)
    prep = ["magick", "png:-", "-colorspace", "Gray"] + (["-negate"] if mean < 0.5 else []) + \
           ["-resize", f"{scale * 100}%", "-normalize", "png:-"]
    image = _run(prep, shot)
    tsv = _run(["tesseract", "stdin", "stdout", "-l", lang, "--psm", "3", "tsv"], image).decode()
    return parse_tsv(tsv)

def scan(win, kind, config, origin=(0, 0), notify=print):
    """(source, items) for the focused window with item rects relative to the monitor at `origin`, or None."""
    if not win.get("at") or not config.ocr:
        return None
    if not available():
        notify("hints: install tesseract (and tesseract-data-eng) to copy text from this window")
        return None
    try:
        words = recognise(win, config.ocr_lang, config.ocr_scale)
    except OcrError as e:
        notify(f"hints: {e}")
        return None
    if not words:
        return None
    source, items = build(kind, words, (win["at"][0] - origin[0], win["at"][1] - origin[1]), config.ocr_scale)
    return source, items[:2000]
