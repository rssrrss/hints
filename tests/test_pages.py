import unittest

from hintslib import pages

class FakeConn:
    def __init__(self, point):
        self.point, self.evals, self.calls = point, [], []

    def eval(self, expression):
        self.evals.append(expression)
        return self.point if "const set = new Set" in expression else None

    def call(self, method, params=None):
        self.calls.append((method, params))

class PageTest(unittest.TestCase):
    def test_select_section_clicks_a_safe_point_then_focuses(self):
        conn = FakeConn([30, 40])
        pages.Page(conn).select_section(1)
        self.assertEqual([c[1]["type"] for c in conn.calls], ["mousePressed", "mouseReleased"])
        self.assertEqual({c[0] for c in conn.calls}, {"Input.dispatchMouseEvent"})
        self.assertEqual((conn.calls[0][1]["x"], conn.calls[0][1]["y"]), (30, 40))
        self.assertIn("els[1]", conn.evals[0])
        self.assertIn("focus(", conn.evals[-1])   # after the click, which would have moved the focus away
        self.assertIn("e = els[1]", conn.evals[-1].replace("window.__hs", "els"))

    def test_without_a_safe_point_it_only_focuses(self):
        conn = FakeConn(None)
        pages.Page(conn).select_section(0)
        self.assertEqual(conn.calls, [])
        self.assertIn("focus(", conn.evals[-1])

    def test_copy_range_renders_both_ends(self):
        conn = FakeConn(None)
        pages.Page(conn).copy_range(3, 7)
        self.assertIn("a = w[3], b = w[7]", conn.evals[0])

if __name__ == "__main__":
    unittest.main()
