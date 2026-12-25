import unittest
from types import SimpleNamespace
from unittest import mock

from hintslib import hypr

def result(out):
    return SimpleNamespace(stdout=out)

class MoveCursorTest(unittest.TestCase):
    def setUp(self):
        hypr._lua = None

    def test_lua_dispatcher_is_used_when_it_works(self):
        with mock.patch.object(hypr.subprocess, "run", return_value=result("ok\n")) as run:
            hypr.move_cursor(10.7, 20)
            hypr.move_cursor(1, 2)
        self.assertEqual(run.call_args_list[0].args[0][:2], ["hyprctl", "dispatch"])
        self.assertIn("x = 10, y = 20", run.call_args_list[0].args[0][2])
        self.assertEqual(run.call_count, 2)

    def test_falls_back_to_movecursor_on_older_hyprland_and_remembers(self):
        calls = []
        def fake(cmd, **kw):
            calls.append(cmd)
            return result("Invalid dispatcher\n" if cmd[2].startswith("hl.") else "ok\n")
        with mock.patch.object(hypr.subprocess, "run", side_effect=fake):
            hypr.move_cursor(5, 6)
            hypr.move_cursor(7, 8)
        self.assertEqual(calls[1], ["hyprctl", "dispatch", "movecursor", "5", "6"])
        self.assertEqual(calls[2], ["hyprctl", "dispatch", "movecursor", "7", "8"])  # no second Lua attempt

if __name__ == "__main__":
    unittest.main()
