"""What picking a hint does to the outside world: move the pointer, copy, notify."""
import shutil, subprocess, sys
from . import hypr

def notify(message):
    if shutil.which("notify-send"):
        subprocess.run(["notify-send", "-a", "hints", message])
    else:
        print(message, file=sys.stderr)

class Actions:
    def __init__(self, origin=(0, 0)):
        self.origin = origin  # top-left of the monitor the overlay is on

    def move(self, x, y):
        hypr.move_cursor(self.origin[0] + x, self.origin[1] + y)

    def copy(self, text):
        text = "\n".join(l.rstrip() for l in (text or "").strip().splitlines() if l.strip())
        if not text:
            notify("hints: nothing to copy")
        elif not shutil.which("wl-copy"):
            notify("hints: wl-copy not found (install wl-clipboard)")
        else:
            subprocess.run(["wl-copy"], input=text.encode())
            notify("copied: " + (text[:60] + "…" if len(text) > 60 else text).replace("\n", " "))

    def notify(self, message):
        notify(message)
