import unittest
from hintslib import config

class ConfigTest(unittest.TestCase):
    def test_ports_and_options(self):
        cfg = config.parse("# c\nbrave-browser 9222  # main\nchromium 9300\nset calibrate on\nbad line here\nfoo notaport\n")
        self.assertEqual(cfg.ports, {"brave-browser": 9222, "chromium": 9300})
        self.assertTrue(cfg.calibrate)

    def test_calibrate_defaults_off(self):
        self.assertFalse(config.parse("brave-browser 9222").calibrate)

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
