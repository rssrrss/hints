"""Command line: parse arguments, check the environment, run a session."""
import json, subprocess, sys
from . import actions, config, hypr, ocr, pages
from .state import NothingToDo, State

USAGE = """usage: hints [links|text|words|scroll|grid] [dump]

  (none)   label links, buttons and inputs on the page; the label moves the pointer there
  text     label blocks of text; the label copies the block
  words    label words; start label then end label copies the range (Enter after the start: one word)
  scroll   label scrollable sections; the label puts the pointer on it and focuses it
  grid     screen grid, two keys then 3x3 keys
  dump     print the targets as JSON instead of showing the overlay (for debugging)

Page modes need a Chromium-based browser focused and started with --remote-debugging-port. In any other window,
text and words read the text on screen with tesseract (if installed); links fall back to the grid, and scroll just
says there is nothing to scroll.
Config: $XDG_CONFIG_HOME/hints/hints.conf (see README)."""

MODES = {"links": "links", "text": "blocks", "words": "words", "scroll": "scroll", "grid": "grid"}

def fail(message):
    print("hints: " + message, file=sys.stderr)
    actions.notify("hints: " + message)
    return 1

def main(argv=None):
    args = sys.argv[1:] if argv is None else argv
    if "-h" in args or "--help" in args:
        print(USAGE)
        return 0
    unknown = [a for a in args if a not in MODES and a != "dump"]
    if unknown:
        print(f"hints: unknown argument {unknown[0]!r}\n\n{USAGE}", file=sys.stderr)
        return 2
    mode = next((MODES[a] for a in args if a in MODES), "links")
    dump = "dump" in args
    try:
        hypr.check()
        mon = hypr.focused_monitor()
    except (hypr.HyprError, subprocess.CalledProcessError, StopIteration) as e:
        return fail(str(e) or "could not query Hyprland")
    origin = (mon["x"], mon["y"])
    size = (int(mon["width"] / mon["scale"]), int(mon["height"] / mon["scale"]))
    cfg = config.load()
    act = actions.Actions(origin)

    def scan(kind):
        win = hypr.active_window()
        found = pages.scan(win, kind, cfg, origin)
        if found or kind not in ("blocks", "words"):
            return found
        return ocr.scan(win, kind, cfg, origin, actions.notify)  # not a browser page: read the screen

    try:
        state = State(mode, size, scan, act)
    except NothingToDo:
        return 0
    try:
        if dump:
            print(json.dumps([(t, state.texts[i][:60] if state.texts else "") for i, t in enumerate(state.targets or [])]))
            return 0
        try:
            from . import overlay
        except (ImportError, ValueError) as e:
            return fail(f"needs python-gobject, GTK 3 and gtk-layer-shell ({e})")
        overlay.run(state)
    finally:
        state.close()
    return 0
