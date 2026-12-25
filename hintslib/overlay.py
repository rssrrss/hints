"""The layer-shell overlay: draws a State and feeds it keys. Needs python-gobject, GTK 3 and gtk-layer-shell."""
import gi
gi.require_version("Gtk", "3.0")
gi.require_version("GtkLayerShell", "0.1")
from gi.repository import Gtk, Gdk, GtkLayerShell as LS

from .state import COLS, ROWS, SUB

YELLOW = (1, 0.85, 0.2)

def _badge(cr, text, x, y):
    ext = cr.text_extents(text)
    cr.set_source_rgba(0.1, 0.1, 0.1, 0.85)
    cr.rectangle(x, y, ext.width + 8, ext.height + 8)
    cr.fill()
    cr.set_source_rgb(*YELLOW)
    cr.move_to(x + 4 - ext.x_bearing, y + 4 - ext.y_bearing)
    cr.show_text(text)

def _draw_targets(cr, st):
    cr.set_font_size({"words": 11, "scroll": 24}.get(st.mode, 13))
    off = 10 if st.mode == "scroll" else 0  # sections are big: keep their label off the edge
    for i, (lab, (x, y, w, h)) in enumerate(st.targets):
        if i == st.start:
            cr.set_source_rgba(*YELLOW, 0.45)
            cr.rectangle(x, y, w, h)
            cr.fill()
        if lab.startswith(st.typed):
            cr.set_source_rgba(*YELLOW, 0.6)
            cr.set_line_width(1)
            cr.rectangle(x, y, w, h)
            cr.stroke()
            _badge(cr, lab, x + off, y + off)

def _draw_grid(cr, st):
    x0, y0, w, h = st.rect
    if not st.refine:
        cw, ch = w / len(COLS), h / len(ROWS)
        cr.set_font_size(min(cw, ch) * 0.3)
        for i, c in enumerate(COLS):
            for j, r in enumerate(ROWS):
                lab = c + r
                dim = st.typed and not lab.startswith(st.typed)
                x, y = x0 + i * cw, y0 + j * ch
                cr.set_source_rgba(1, 1, 1, 0.12 if dim else 0.5)
                cr.rectangle(x, y, cw, ch)
                cr.stroke()
                if not dim:
                    ext = cr.text_extents(lab)
                    _badge(cr, lab, x + cw / 2 - ext.width / 2 - 4, y + ch / 2 - ext.height / 2 - 4)
        return
    cr.set_source_rgba(*YELLOW, 0.9)
    cr.set_line_width(2)
    cr.rectangle(x0, y0, w, h)
    cr.stroke()
    cr.set_font_size(max(10, min(w, h) / 9))
    for j, row in enumerate(SUB):
        for i, k in enumerate(row):
            ext = cr.text_extents(k)
            cx, cy = x0 + (i + .5) * w / 3, y0 + (j + .5) * h / 3
            cr.set_source_rgba(1, 1, 1, 0.5)
            cr.set_line_width(1)
            cr.rectangle(x0 + i * w / 3, y0 + j * h / 3, w / 3, h / 3)
            cr.stroke()
            cr.set_source_rgb(*YELLOW)
            cr.move_to(cx - ext.width / 2 - ext.x_bearing, cy - ext.height / 2 - ext.y_bearing)
            cr.show_text(k)

def run(state):
    def draw(_, cr):
        cr.set_source_rgba(0, 0, 0, 0.15 if state.targets else 0.25)
        cr.paint()
        cr.select_font_face("monospace", 0, 1)
        (_draw_targets if state.targets else _draw_grid)(cr, state)

    def key(win, ev):
        char = chr(ev.keyval) if 32 < ev.keyval < 127 else ""
        if state.key(Gdk.keyval_name(ev.keyval), char):
            Gtk.main_quit()
        else:
            win.queue_draw()

    win = Gtk.Window()
    win.set_app_paintable(True)
    win.set_visual(win.get_screen().get_rgba_visual())
    LS.init_for_window(win)
    LS.set_layer(win, LS.Layer.OVERLAY)
    LS.set_keyboard_mode(win, LS.KeyboardMode.EXCLUSIVE)
    for edge in (LS.Edge.TOP, LS.Edge.BOTTOM, LS.Edge.LEFT, LS.Edge.RIGHT):
        LS.set_anchor(win, edge, True)
    LS.set_exclusive_zone(win, -1)
    win.connect("draw", draw)
    win.connect("key-press-event", key)
    win.connect("destroy", Gtk.main_quit)
    win.show_all()
    Gtk.main()
