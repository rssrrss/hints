import shutil, subprocess, tempfile, unittest
from types import SimpleNamespace
from unittest import mock

from hintslib import ocr

HEADER = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext"

def row(level, block, par, line, word, left, top, w, h, conf, text):  # page number is always 1
    return "\t".join(map(str, (level, 1, block, par, line, word, left, top, w, h, conf, text)))

TSV = "\n".join([
    HEADER,
    row(1, 0, 0, 0, 0, 0, 0, 800, 400, -1, ""),
    row(5, 1, 1, 1, 1, 20, 30, 100, 20, 96.5, "Hello"),
    row(5, 1, 1, 1, 2, 130, 30, 80, 20, 95, "world"),
    row(5, 1, 1, 2, 1, 20, 60, 120, 20, 92, "second"),
    row(5, 1, 1, 2, 2, 150, 60, 60, 20, 30.0, "noise"),   # too unsure
    row(5, 1, 1, 2, 3, 220, 60, 50, 20, 90, "   "),       # blank
    row(5, 2, 1, 1, 1, 20, 200, 60, 20, 90, "other"),
])

class ParseTest(unittest.TestCase):
    def test_keeps_confident_words_only(self):
        words = ocr.parse_tsv(TSV)
        self.assertEqual([w["text"] for w in words], ["Hello", "world", "second", "other"])
        self.assertEqual((words[0]["left"], words[0]["top"], words[0]["width"], words[0]["height"]), (20, 30, 100, 20))

    def test_ignores_malformed_rows(self):
        self.assertEqual(ocr.parse_tsv(HEADER + "\nshort\trow\n5\t1\tx"), [])

class BuildTest(unittest.TestCase):
    def setUp(self):
        self.words = ocr.parse_tsv(TSV)

    def test_words_are_scaled_back_and_placed_on_the_screen(self):
        source, items = ocr.build("words", self.words, (100, 50), scale=2)
        self.assertEqual(items[0], [110, 65, 50, 10])
        self.assertEqual(len(items), 4)

    def test_range_copy_keeps_line_breaks(self):
        source, _ = ocr.build("words", self.words, (0, 0))
        self.assertEqual(source.copy_range(0, 1), "Hello world")
        self.assertEqual(source.copy_range(1, 2), "world\nsecond")
        self.assertEqual(source.copy_range(0, 3), "Hello world\nsecond\nother")
        self.assertEqual(source.copy_range(3, 3), "other")

    def test_blocks_are_paragraphs_with_their_union_rect(self):
        _, items = ocr.build("blocks", self.words, (0, 0), scale=2)
        self.assertEqual(len(items), 2)
        self.assertEqual(items[0], [10, 15, 95, 25, "Hello world\nsecond"])  # x 20..210, y 30..80, halved
        self.assertEqual(items[1][4], "other")

class ScanTest(unittest.TestCase):
    WIN = {"at": [22, 22], "size": [400, 300]}

    def cfg(self, **kw):
        return SimpleNamespace(**{"ocr": True, "ocr_lang": "eng", "ocr_scale": 2, **kw})

    def test_nothing_to_do_when_disabled_or_no_window(self):
        self.assertIsNone(ocr.scan(self.WIN, "words", self.cfg(ocr=False)))
        self.assertIsNone(ocr.scan({}, "words", self.cfg()))

    def test_missing_tools_are_reported_once_and_fall_back(self):
        notes = []
        with mock.patch.object(ocr, "available", return_value=False):
            self.assertIsNone(ocr.scan(self.WIN, "words", self.cfg(), notify=notes.append))
        self.assertEqual(len(notes), 1)
        self.assertIn("install tesseract", notes[0])

    def test_failure_is_reported(self):
        notes = []
        with mock.patch.object(ocr, "available", return_value=True), \
                mock.patch.object(ocr, "recognise", side_effect=ocr.OcrError("tesseract failed: boom")):
            self.assertIsNone(ocr.scan(self.WIN, "words", self.cfg(), notify=notes.append))
        self.assertEqual(notes, ["hints: tesseract failed: boom"])

    def test_items_are_relative_to_the_monitor(self):
        with mock.patch.object(ocr, "available", return_value=True), \
                mock.patch.object(ocr, "recognise", return_value=ocr.parse_tsv(TSV)):
            source, items = ocr.scan(self.WIN, "words", self.cfg(), origin=(2, 2))
        self.assertEqual(items[0][:2], [20 + 10, 20 + 15])     # window at 22,22 on a monitor at 2,2

    def test_empty_screen_text_gives_nothing(self):
        with mock.patch.object(ocr, "available", return_value=True), mock.patch.object(ocr, "recognise", return_value=[]):
            self.assertIsNone(ocr.scan(self.WIN, "words", self.cfg()))

class RecogniseTest(unittest.TestCase):
    def run_pipeline(self, mean):
        calls = []
        def fake(cmd, data=None):
            calls.append(cmd)
            return {"grim": b"PNG", "magick": (str(mean).encode() if "info:" in cmd else b"PREP"), "tesseract": TSV.encode()}[cmd[0]]
        with mock.patch.object(ocr, "_run", side_effect=fake):
            words = ocr.recognise({"at": [10, 20], "size": [300, 200]}, lang="eng+ind")
        return calls, words

    def test_captures_the_window_at_logical_size_and_reads_it(self):
        calls, words = self.run_pipeline(0.9)
        self.assertEqual(calls[0], ["grim", "-s", "1", "-g", "10,20 300x200", "-t", "png", "-"])
        self.assertEqual(calls[-1][:6], ["tesseract", "stdin", "stdout", "-l", "eng+ind", "--psm"])
        self.assertEqual(len(words), 4)
        self.assertNotIn("-negate", calls[2])

    def test_dark_windows_are_inverted(self):
        calls, _ = self.run_pipeline(0.1)
        self.assertIn("-negate", calls[2])

@unittest.skipUnless(shutil.which("tesseract") and shutil.which("magick"), "needs tesseract and imagemagick")
class RealTesseractTest(unittest.TestCase):
    def test_reads_rendered_text(self):
        with tempfile.TemporaryDirectory() as d:
            png = f"{d}/t.png"
            subprocess.run(["magick", "-size", "900x200", "xc:white", "-fill", "black", "-pointsize", "48",
                            "-gravity", "center", "-annotate", "0", "Hello world\nsecond line", png], check=True)
            tsv = subprocess.run(["tesseract", png, "stdout", "--psm", "3", "tsv"], capture_output=True, text=True).stdout
        text = " ".join(w["text"] for w in ocr.parse_tsv(tsv)).lower()
        self.assertIn("hello", text)
        self.assertIn("second", text)

if __name__ == "__main__":
    unittest.main()
