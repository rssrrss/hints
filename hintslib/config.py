"""hints/hints.conf, looked up the XDG way: $XDG_CONFIG_HOME (default ~/.config), then $XDG_CONFIG_DIRS
(default /etc/xdg); the first file found wins.

    # comment
    brave-browser 9222        window class, browser debug port
    set calibrate on          measure where the page sits in the window with the pointer (see README)
    set ocr off               do not read text from the screen with tesseract in windows that are not a browser page
    set ocr-lang eng+ind      tesseract languages (default eng)
    set ocr-scale 3           enlarge the capture this many times before reading it (default 2; more is slower
                              and helps with very small text)
"""
import os

DEFAULT_PORTS = {"brave-browser": 9222, "chromium": 9223}
_ON = ("on", "yes", "true", "1")

class Config:
    def __init__(self, ports=None, calibrate=False, ocr=True, ocr_lang="eng", ocr_scale=2):
        self.ports = dict(DEFAULT_PORTS if ports is None else ports)
        self.calibrate = calibrate
        self.ocr = ocr
        self.ocr_lang = ocr_lang
        self.ocr_scale = ocr_scale

def config_dirs(env=os.environ):
    dirs = [env.get("XDG_CONFIG_HOME") or os.path.expanduser("~/.config")]
    return dirs + (env.get("XDG_CONFIG_DIRS") or "/etc/xdg").split(":")

def parse(text):
    cfg = Config(ports={})
    for line in text.splitlines():
        parts = line.split("#")[0].split()
        if len(parts) == 3 and parts[0] == "set":
            name, value = parts[1], parts[2]
            if name == "calibrate":
                cfg.calibrate = value.lower() in _ON
            elif name == "ocr":
                cfg.ocr = value.lower() in _ON
            elif name == "ocr-lang":
                cfg.ocr_lang = value
            elif name == "ocr-scale" and value.isdigit() and 1 <= int(value) <= 4:
                cfg.ocr_scale = int(value)
        elif len(parts) == 2 and parts[1].isdigit():
            cfg.ports[parts[0]] = int(parts[1])
    return cfg

def load(env=os.environ):
    for d in config_dirs(env):
        try:
            with open(os.path.join(d, "hints", "hints.conf")) as f:
                text = f.read()
        except OSError:
            continue
        cfg = parse(text)
        if not cfg.ports:
            cfg.ports = dict(DEFAULT_PORTS)
        return cfg
    return Config()
