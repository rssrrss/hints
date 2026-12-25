import io, os, sys, unittest
from contextlib import redirect_stderr, redirect_stdout
from unittest import mock

from hintslib import cli, hypr, pages

MONITOR = {"x": 0, "y": 0, "width": 1366, "height": 768, "scale": 1}

def run(args, **patches):
    out, err = io.StringIO(), io.StringIO()
    with redirect_stdout(out), redirect_stderr(err):
        code = cli.main(args)
    return code, out.getvalue(), err.getvalue()

class CliTest(unittest.TestCase):
    def setUp(self):
        p = mock.patch.object(cli.actions, "notify")
        self.notify = p.start()
        self.addCleanup(p.stop)

    def test_help(self):
        code, out, _ = run(["--help"])
        self.assertEqual(code, 0)
        self.assertIn("usage: hints", out)

    def test_unknown_argument(self):
        code, _, err = run(["bogus"])
        self.assertEqual(code, 2)
        self.assertIn("unknown argument 'bogus'", err)

    def test_not_under_hyprland(self):
        env = {k: v for k, v in os.environ.items() if k != "HYPRLAND_INSTANCE_SIGNATURE"}
        with mock.patch.dict(os.environ, env, clear=True), mock.patch.object(hypr.shutil, "which", return_value="/usr/bin/hyprctl"):
            code, _, err = run(["grid"])
        self.assertEqual(code, 1)
        self.assertIn("not running under Hyprland", err)
        self.notify.assert_called_once()

    def test_no_hyprctl(self):
        with mock.patch.object(hypr.shutil, "which", return_value=None):
            code, _, err = run(["grid"])
        self.assertEqual(code, 1)
        self.assertIn("hyprctl not found", err)

    def test_missing_gtk_says_what_to_install(self):
        saved = {k: sys.modules.pop(k) for k in list(sys.modules) if k.startswith("hintslib.overlay")}
        self.addCleanup(sys.modules.update, saved)
        with mock.patch.object(cli.hypr, "check"), mock.patch.object(cli.hypr, "focused_monitor", return_value=MONITOR), \
                mock.patch.dict(sys.modules, {"gi": None}):
            code, _, err = run(["grid"])
        self.assertEqual(code, 1)
        self.assertIn("gtk-layer-shell", err)

    def test_dump_lists_targets_without_gtk(self):
        items = [[10, 20, 30, 40, "text"]]
        with mock.patch.object(cli.hypr, "check"), mock.patch.object(cli.hypr, "focused_monitor", return_value=MONITOR), \
                mock.patch.object(cli.hypr, "active_window", return_value={}), \
                mock.patch.object(cli.pages, "scan", return_value=(mock.Mock(), items)):
            code, out, _ = run(["text", "dump"])
        self.assertEqual(code, 0)
        self.assertEqual(__import__("json").loads(out), [[["a", [10, 20, 30, 40]], "text"]])

    def test_text_in_a_non_browser_window_reads_the_screen(self):
        items = [[1, 2, 3, 4, "from ocr"]]
        with mock.patch.object(cli.hypr, "check"), mock.patch.object(cli.hypr, "focused_monitor", return_value=MONITOR), \
                mock.patch.object(cli.hypr, "active_window", return_value={"class": "Alacritty"}), \
                mock.patch.object(cli.pages, "scan", return_value=None), \
                mock.patch.object(cli.ocr, "scan", return_value=(mock.Mock(), items)) as ocr_scan:
            code, out, _ = run(["text", "dump"])
        self.assertEqual(code, 0)
        ocr_scan.assert_called_once()
        self.assertEqual(__import__("json").loads(out), [[["a", [1, 2, 3, 4]], "from ocr"]])

    def test_links_and_scroll_never_use_ocr(self):
        with mock.patch.object(cli.hypr, "check"), mock.patch.object(cli.hypr, "focused_monitor", return_value=MONITOR), \
                mock.patch.object(cli.hypr, "active_window", return_value={}), mock.patch.object(cli.pages, "scan", return_value=None), \
                mock.patch.object(cli.ocr, "scan") as ocr_scan:
            run(["dump"])
            run(["scroll", "dump"])
        ocr_scan.assert_not_called()

    def test_scroll_with_nothing_to_scroll_exits_quietly(self):
        with mock.patch.object(cli.hypr, "check"), mock.patch.object(cli.hypr, "focused_monitor", return_value=MONITOR), \
                mock.patch.object(cli.hypr, "active_window", return_value={}), mock.patch.object(cli.pages, "scan", return_value=None):
            code, _, _ = run(["scroll"])
        self.assertEqual(code, 0)
        self.notify.assert_called_with("hints: nothing to scroll")

class PagesTest(unittest.TestCase):
    WIN = {"at": [22, 22], "size": [1322, 724]}

    def test_default_mapping_assumes_page_flush_right_and_bottom(self):
        out = pages.to_screen(self.WIN, 1322, 640, [[10, 20, 30, 40, "t"]], "blocks")
        self.assertEqual(out, [[32, 22 + 724 - 640 + 20, 30, 40, "t"]])

    def test_calibration_overrides_origin_and_scale(self):
        out = pages.to_screen(self.WIN, 1000, 600, [[10, 20, 30, 40]], "words", calibration=(300, 100, 2))
        self.assertEqual(out, [[320, 140, 60, 80]])

    def test_links_with_the_same_centre_are_deduplicated(self):
        out = pages.to_screen(self.WIN, 1322, 724, [[0, 0, 10, 10], [1, 1, 8, 8], [50, 50, 10, 10]], "links")
        self.assertEqual(len(out), 2)

    def test_unknown_window_class_is_not_a_browser(self):
        cfg = mock.Mock(ports={"brave-browser": 9222}, calibrate=False)
        self.assertIsNone(pages.scan({"class": "alacritty"}, "links", cfg))

if __name__ == "__main__":
    unittest.main()
