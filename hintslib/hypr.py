"""Hyprland, through hyprctl."""
import json, os, shutil, subprocess

class HyprError(RuntimeError):
    pass

def check():
    """Raises HyprError with a plain message when hints cannot work here."""
    if not shutil.which("hyprctl"):
        raise HyprError("hyprctl not found: hints needs Hyprland")
    if not os.environ.get("HYPRLAND_INSTANCE_SIGNATURE"):
        raise HyprError("not running under Hyprland (HYPRLAND_INSTANCE_SIGNATURE is not set)")

def query(*args):
    return json.loads(subprocess.check_output(["hyprctl", *args, "-j"]))

def active_window():
    return query("activewindow") or {}

def focused_monitor():
    return next(m for m in query("monitors") if m["focused"])

def cursor_pos():
    p = query("cursorpos")
    return p["x"], p["y"]

_lua = None

def move_cursor(x, y):
    """Move the pointer to global coordinates. Newer Hyprland takes Lua dispatchers, older takes `movecursor`."""
    global _lua
    x, y = int(x), int(y)
    if _lua is not False:
        out = subprocess.run(["hyprctl", "dispatch", f"hl.dsp.cursor.move({{ x = {x}, y = {y} }})"],
                             capture_output=True, text=True).stdout
        _lua = out.strip().startswith("ok")
        if _lua:
            return
    subprocess.run(["hyprctl", "dispatch", "movecursor", str(x), str(y)], stdout=subprocess.DEVNULL)
