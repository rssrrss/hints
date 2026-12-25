import unittest
from hintslib import cdp
from hintslib.state import NothingToDo, State

class FakePage:
    def __init__(self, values=None):
        self.values, self.evals, self.calls, self.closed = values or {}, [], [], False

    def eval(self, expr):
        self.evals.append(expr)
        for needle, value in self.values.items():
            if needle in expr:
                return value
        return None

    def call(self, method, params=None):
        self.calls.append((method, params))

    def close(self):
        self.closed = True

class FakeActions:
    def __init__(self):
        self.moves, self.copied, self.notes = [], [], []

    def move(self, x, y):
        self.moves.append((x, y))

    def copy(self, text):
        self.copied.append(text)

    def notify(self, msg):
        self.notes.append(msg)

def session(mode, items, page=None, size=(1000, 800)):
    page = page or FakePage()
    scans = []
    def scan(kind):
        scans.append(kind)
        return (page, items) if items else None
    act = FakeActions()
    return State(mode, size, scan, act), act, page, scans

def type_keys(st, text):
    return [st.key(c, c) for c in text][-1]

ITEMS = [[10, 10, 100, 20, "one"], [10, 50, 100, 20, "two"], [10, 90, 100, 20, "three"]]

class LinksTest(unittest.TestCase):
    def test_label_moves_pointer_to_target_centre_and_closes(self):
        st, act, _, _ = session("links", [[10, 10, 100, 20], [200, 50, 40, 40]])
        self.assertEqual([l for l, _ in st.targets], ["a", "s"])
        self.assertTrue(type_keys(st, "s"))
        self.assertEqual(act.moves, [(220, 70)])

    def test_wrong_letter_resets_and_backspace_edits(self):
        st, act, _, _ = session("links", [[0, 0, 10, 10]] * 25)  # two-letter labels
        self.assertEqual(st.targets[0][0], "aa")
        st.key("z", "z")
        self.assertEqual(st.typed, "")
        st.key("a", "a")
        self.assertEqual(st.typed, "a")
        st.key("BackSpace", "")
        self.assertEqual(st.typed, "")
        self.assertFalse(act.moves)

    def test_escape_and_space_close(self):
        for name in ("Escape", "space", "Return"):
            self.assertTrue(session("links", ITEMS)[0].key(name, ""))

    def test_falls_back_to_grid_when_nothing_found_and_tab_goes_to_grid(self):
        st, *_ = session("links", None)
        self.assertEqual((st.mode, st.targets), ("grid", None))
        st, *_ = session("links", ITEMS)
        st.key("Tab", "")
        self.assertEqual((st.mode, st.targets), ("grid", None))

class BlocksAndWordsTest(unittest.TestCase):
    def test_block_label_copies_its_text(self):
        st, act, *_ = session("blocks", ITEMS)
        self.assertTrue(type_keys(st, "s"))
        self.assertEqual(act.copied, ["two"])

    def test_word_range_uses_start_and_end_in_either_order(self):
        for first, second in (("a", "d"), ("d", "a")):
            st, act, page, _ = session("words", ITEMS)
            page.values = {"getSelection": "picked text"}
            self.assertFalse(type_keys(st, first))
            self.assertEqual(st.start, "asd".index(first))
            self.assertTrue(type_keys(st, second))
            self.assertEqual(act.copied, ["picked text"])
            self.assertIn("a = w[0], b = w[2]", page.evals[-1])

    def test_enter_after_start_copies_single_word(self):
        st, act, page, _ = session("words", ITEMS)
        page.values = {"getSelection": "word"}
        type_keys(st, "s")
        self.assertTrue(st.key("Return", ""))
        self.assertEqual(act.copied, ["word"])
        self.assertIn("a = w[1], b = w[1]", page.evals[-1])

    def test_tab_switches_between_blocks_and_words_and_reloads(self):
        st, _, _, scans = session("blocks", ITEMS)
        st.key("Tab", "")
        st.key("Tab", "")
        self.assertEqual(scans, ["blocks", "words", "blocks"])

    def test_cdp_failure_is_reported_not_raised(self):
        st, act, page, _ = session("words", ITEMS)
        def boom(expr):
            raise cdp.CDPError("gone")
        page.eval = boom
        type_keys(st, "a")
        type_keys(st, "s")
        self.assertEqual(act.notes, ["hints: gone"])

class ScrollTest(unittest.TestCase):
    def test_pick_clicks_a_safe_point_then_focuses_then_moves(self):
        st, act, page, _ = session("scroll", [[0, 0, 500, 400], [0, 0, 100, 400]])
        page.values = {"const set = new Set": [30, 40]}
        self.assertTrue(type_keys(st, "s"))
        self.assertEqual([c[0] for c in page.calls], ["Input.dispatchMouseEvent"] * 2)
        self.assertEqual([c[1]["type"] for c in page.calls], ["mousePressed", "mouseReleased"])
        self.assertEqual((page.calls[0][1]["x"], page.calls[0][1]["y"]), (30, 40))
        self.assertIn("focus(", page.evals[-1])
        self.assertIn("els[1]", page.evals[0])
        self.assertEqual(act.moves, [(50, 200)])

    def test_no_safe_point_still_focuses_without_clicking(self):
        st, act, page, _ = session("scroll", [[0, 0, 500, 400]])
        type_keys(st, "a")
        self.assertEqual(page.calls, [])
        self.assertIn("focus(", page.evals[-1])

    def test_nothing_to_scroll_raises(self):
        with self.assertRaises(NothingToDo):
            session("scroll", None)

class GridTest(unittest.TestCase):
    def test_two_keys_then_ninths(self):
        st, act, *_ = session("grid", None, size=(1400, 800))
        self.assertFalse(type_keys(st, "au"))
        self.assertTrue(st.refine)
        self.assertEqual(act.moves[-1], (50, 50))        # cell (0,0) of 14x8 is 100x100
        st.key("e", "e")                                   # top right ninth
        self.assertAlmostEqual(act.moves[-1][0], 100 * 2 / 3 + 100 / 6)
        self.assertAlmostEqual(act.moves[-1][1], 100 / 6)

    def test_unknown_first_key_is_dropped_and_modifiers_do_nothing(self):
        st, act, *_ = session("grid", None)
        st.key("z", "z")
        self.assertEqual(st.typed, "")
        type_keys(st, "au")
        st.key("Shift_L", "")                              # no printable key: must not refine
        self.assertEqual(len(act.moves), 1)

if __name__ == "__main__":
    unittest.main()
