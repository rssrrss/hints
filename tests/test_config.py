import unittest
from hintslib import config

class ConfigTest(unittest.TestCase):
    def test_ports_and_options(self):
        cfg = config.parse("# c\nbrave-browser 9222  # main\nchromium 9300\nset calibrate on\nbad line here\nfoo notaport\n")
        self.assertEqual(cfg.ports, {"brave-browser": 9222, "chromium": 9300})
        self.assertTrue(cfg.calibrate)

    def test_calibrate_defaults_off(self):
        self.assertFalse(config.parse("brave-browser 9222").calibrate)

    def test_ocr_options(self):
        cfg = config.parse("set ocr off\nset ocr-lang eng+ind\nset ocr-scale 3\n")
        self.assertEqual((cfg.ocr, cfg.ocr_lang, cfg.ocr_scale), (False, "eng+ind", 3))
        self.assertEqual(config.parse("set ocr-scale 9\nset ocr-scale x").ocr_scale, 2)  # out of range or not a number
        self.assertEqual(cfg.ports, {})
        cfg = config.parse("brave-browser 9222")
        self.assertEqual((cfg.ocr, cfg.ocr_lang), (True, "eng"))

    def test_options_without_ports_keep_the_default_ports(self):
        import os, tempfile
        with tempfile.TemporaryDirectory() as home:
            os.makedirs(os.path.join(home, "hints"))
            with open(os.path.join(home, "hints", "hints.conf"), "w") as f:
                f.write("set ocr off\n")
            cfg = config.load({"XDG_CONFIG_HOME": home, "XDG_CONFIG_DIRS": home})
        self.assertEqual(cfg.ports, config.DEFAULT_PORTS)
        self.assertFalse(cfg.ocr)

    def test_lookup_order(self, ):
        import os, tempfile
        with tempfile.TemporaryDirectory() as home, tempfile.TemporaryDirectory() as etc:
            for d, port in ((home, 1111), (etc, 2222)):
                os.makedirs(os.path.join(d, "hints"))
                with open(os.path.join(d, "hints", "hints.conf"), "w") as f:
                    f.write(f"brave-browser {port}\n")
            env = {"XDG_CONFIG_HOME": home, "XDG_CONFIG_DIRS": etc}
            self.assertEqual(config.load(env).ports, {"brave-browser": 1111})
            os.remove(os.path.join(home, "hints", "hints.conf"))
            self.assertEqual(config.load(env).ports, {"brave-browser": 2222})
            os.remove(os.path.join(etc, "hints", "hints.conf"))
            self.assertEqual(config.load(env).ports, config.DEFAULT_PORTS)

    def test_old_flat_location_is_ignored(self):
        import os, tempfile
        with tempfile.TemporaryDirectory() as home:
            with open(os.path.join(home, "hints.conf"), "w") as f:
                f.write("brave-browser 9999\n")
            self.assertEqual(config.load({"XDG_CONFIG_HOME": home, "XDG_CONFIG_DIRS": home}).ports, config.DEFAULT_PORTS)

if __name__ == "__main__":
    unittest.main()
