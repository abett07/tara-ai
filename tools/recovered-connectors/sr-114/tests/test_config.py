import unittest

from tests.helpers import make  # noqa: F401
from tara_meetings import MeetingsConfig


class ConfigTests(unittest.TestCase):
    def test_secure_defaults(self):
        c = MeetingsConfig()
        self.assertFalse(c.enabled)
        self.assertFalse(c.writes_enabled)
        self.assertFalse(c.llm_enabled)
        self.assertEqual((c.import_dirs, c.export_dirs, c.share_channels, c.share_recipients), ((), (), (), ()))
        self.assertEqual(c.db_path, ":memory:")
        self.assertTrue(c.redact_pii_in_exports)
        self.assertLessEqual(c.approval_ttl_s, 600)

    def test_invalid_values(self):
        bad = [dict(max_transcript_bytes=0), dict(max_turns=0), dict(chunk_chars=10), dict(chunk_overlap_turns=9),
               dict(retention_days=0), dict(retention_days=999), dict(max_retention_days=0), dict(max_items=0),
               dict(max_meetings=0), dict(max_results=0), dict(approval_ttl_s=601), dict(draft_ttl_s=0),
               dict(import_dirs=["/tmp"]), dict(share_channels=("",)), dict(db_path=""), dict(max_recipients=0),
               dict(max_share_chars=10), dict(max_summary_chars=1), dict(max_turn_chars=0)]
        for kw in bad:
            with self.assertRaises(ValueError, msg=str(kw)):
                MeetingsConfig(**kw)

    def test_frozen(self):
        with self.assertRaises(Exception):
            MeetingsConfig().enabled = True

    def test_retention_bounded_by_max(self):
        with self.assertRaises(ValueError):
            MeetingsConfig(retention_days=40, max_retention_days=30)


if __name__ == "__main__":
    unittest.main()
