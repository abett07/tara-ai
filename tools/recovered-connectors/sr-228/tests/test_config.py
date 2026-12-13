import dataclasses
import unittest

from tara_granola import GranolaConfig
from tara_granola.errors import ConfigError


class ConfigTests(unittest.TestCase):
    def test_defaults_are_off(self):
        c = GranolaConfig()
        self.assertFalse(c.enabled)
        self.assertFalse(c.writes_enabled)
        self.assertEqual((c.import_dirs, c.handoff_targets, c.cache_path), ((), (), ""))
        c.validate()

    def test_bad_source(self):
        with self.assertRaises(ConfigError):
            GranolaConfig(source="cloud").validate()

    def test_retention_bounds(self):
        for v in (0, -1, 366, True, "30", None):
            with self.assertRaises(ConfigError, msg=repr(v)):
                GranolaConfig(retention_days=v).validate()
        GranolaConfig(retention_days=365).validate()

    def test_dirs_must_be_strings(self):
        with self.assertRaises(ConfigError):
            GranolaConfig(import_dirs="/tmp").validate()
        with self.assertRaises(ConfigError):
            GranolaConfig(import_dirs=("",)).validate()

    def test_targets_must_be_strings(self):
        with self.assertRaises(ConfigError):
            GranolaConfig(handoff_targets=(1,)).validate()

    def test_positive_ints(self):
        with self.assertRaises(ConfigError):
            GranolaConfig(max_turns=0).validate()
        with self.assertRaises(ConfigError):
            GranolaConfig(max_cache_bytes=True).validate()

    def test_bool_flags(self):
        with self.assertRaises(ConfigError):
            GranolaConfig(enabled="yes").validate()

    def test_frozen(self):
        with self.assertRaises(dataclasses.FrozenInstanceError):
            GranolaConfig().enabled = True


if __name__ == "__main__":
    unittest.main()
