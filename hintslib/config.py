"""hints/hints.conf, looked up the XDG way: $XDG_CONFIG_HOME (default ~/.config), then $XDG_CONFIG_DIRS
(default /etc/xdg); the first file found wins.

    # comment
    brave-browser 9222        window class, browser debug port
    set calibrate on          measure where the page sits in the window with the pointer (see README)
"""
import os

DEFAULT_PORTS = {"brave-browser": 9222, "chromium": 9223}
_ON = ("on", "yes", "true", "1")

class Config:
    def __init__(self, ports=None, calibrate=False):
        self.ports = dict(DEFAULT_PORTS if ports is None else ports)
        self.calibrate = calibrate

def config_dirs(env=os.environ):
    dirs = [env.get("XDG_CONFIG_HOME") or os.path.expanduser("~/.config")]
    return dirs + (env.get("XDG_CONFIG_DIRS") or "/etc/xdg").split(":")

def parse(text):
    cfg = Config(ports={})
    for line in text.splitlines():
        parts = line.split("#")[0].split()
        if len(parts) == 3 and parts[0] == "set" and parts[1] == "calibrate":
            cfg.calibrate = parts[2].lower() in _ON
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
        return cfg if cfg.ports else Config(calibrate=cfg.calibrate)
    return Config()
