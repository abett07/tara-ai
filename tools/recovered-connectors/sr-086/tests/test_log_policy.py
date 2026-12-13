import os
import stat
import tempfile
import unittest

from tara_push import PushConfig
from tara_push.log import DeliveryLog
from tara_push.models import (InvalidNotification, check_category, check_dedup_key, check_ref, parse_priority,
                              priority_name)
from tara_push.policy import bypasses_quiet, dedup_hash, in_quiet_hours, local_minutes
from tests.helpers import T0


class PolicyTests(unittest.TestCase):
    def test_overnight_window(self):
        c = PushConfig(quiet_hours=("22:00", "07:00"), utc_offset_minutes=0)
        h = lambda hh, mm=0: T0 - 8 * 3600 + hh * 3600 + mm * 60   # T0 is 08:00 UTC
        self.assertTrue(in_quiet_hours(c, h(23)))
        self.assertTrue(in_quiet_hours(c, h(0)))
        self.assertTrue(in_quiet_hours(c, h(6, 59)))
        self.assertFalse(in_quiet_hours(c, h(7)))
        self.assertFalse(in_quiet_hours(c, h(12)))
        self.assertTrue(in_quiet_hours(c, h(22)))
        self.assertFalse(in_quiet_hours(c, h(21, 59)))

    def test_same_day_window(self):
        c = PushConfig(quiet_hours=("13:00", "15:00"), utc_offset_minutes=0)
        base = T0 - 8 * 3600
        self.assertTrue(in_quiet_hours(c, base + 13 * 3600))
        self.assertFalse(in_quiet_hours(c, base + 15 * 3600))
        self.assertFalse(in_quiet_hours(c, base + 12 * 3600))

    def test_no_quiet_hours(self):
        self.assertFalse(in_quiet_hours(PushConfig(), T0))

    def test_offset_applied(self):
        c = PushConfig(quiet_hours=("22:00", "07:00"), utc_offset_minutes=-360)   # CST
        self.assertEqual(local_minutes(c, T0), 2 * 60)                            # 08:00 UTC = 02:00 CST
        self.assertTrue(in_quiet_hours(c, T0))

    def test_timezone_name(self):
        try:
            c = PushConfig(quiet_hours=("22:00", "07:00"), timezone="America/Chicago")
        except ValueError:
            self.skipTest("tzdata not installed")
        self.assertEqual(local_minutes(c, T0), 2 * 60)

    def test_default_is_utc(self):
        self.assertEqual(local_minutes(PushConfig(), T0), 8 * 60)

    def test_bypass(self):
        c = PushConfig()
        self.assertTrue(bypasses_quiet(c, 5))
        self.assertFalse(bypasses_quiet(c, 4))
        self.assertFalse(bypasses_quiet(PushConfig(quiet_bypass_priority=6), 5))
        self.assertTrue(bypasses_quiet(PushConfig(quiet_bypass_priority=4), 4))

    def test_dedup_hash(self):
        self.assertEqual(dedup_hash("a", "k", "r"), dedup_hash("a", "k", "r"))
        self.assertNotEqual(dedup_hash("a", "k", "r"), dedup_hash("b", "k", "r"))
        self.assertNotEqual(dedup_hash("a", None, "r"), dedup_hash("a", None, None))
        self.assertEqual(len(dedup_hash("a", None, None)), 32)


class ModelTests(unittest.TestCase):
    def test_priority(self):
        self.assertEqual([parse_priority(x) for x in ("min", "LOW", " default ", "high", "urgent", "4", 2)], [1, 2, 3, 4, 5, 4, 2])
        for bad in (0, 6, True, "max", None, 3.5, ""):
            with self.assertRaises(InvalidNotification, msg=repr(bad)):
                parse_priority(bad)
        self.assertEqual(priority_name(5), "urgent")

    def test_category_ref_key(self):
        self.assertEqual(check_category("approval"), "approval")
        for bad in ("Approval", "1a", "a b", "", None, "x" * 33):
            with self.assertRaises(InvalidNotification, msg=repr(bad)):
                check_category(bad)
        self.assertIsNone(check_ref(None))
        self.assertEqual(check_ref("apr_12-x"), "apr_12-x")
        for bad in ("a/b", "a b", "", "../x", "x" * 65, 5, "a?b"):
            with self.assertRaises(InvalidNotification, msg=repr(bad)):
                check_ref(bad)
        self.assertIsNone(check_dedup_key(None))
        for bad in ("has space", "", "x" * 65, 3):
            with self.assertRaises(InvalidNotification, msg=repr(bad)):
                check_dedup_key(bad)


class LogTests(unittest.TestCase):
    def setUp(self):
        self.log = DeliveryLog()
        self.addCleanup(self.log.close)

    def test_record_and_recent(self):
        self.log.record(10.0, "approval", 3, "ntfy", "minimal", "sent", 1, 200)
        self.log.record(11.0, "routine", 2, "ntfy", "minimal", "failed", 3, None, "connect_failed")
        rows = self.log.recent()
        self.assertEqual([r["status"] for r in rows], ["failed", "sent"])
        self.assertEqual(rows[0]["error_code"], "connect_failed")
        self.assertEqual(len(self.log.recent(1)), 1)

    def test_count_sent_since_counts_uncertain(self):
        for i, st in enumerate(("sent", "uncertain", "failed", "queued_digest")):
            self.log.record(100.0 + i, "a", 3, "ntfy", "minimal", st)
        self.assertEqual(self.log.count_sent_since(0), 2)
        self.assertEqual(self.log.count_sent_since(101.5), 0)

    def test_seen_dedup(self):
        self.log.record(100.0, "a", 3, "ntfy", "minimal", "sent", dedup="h1")
        self.log.record(100.0, "a", 3, "ntfy", "minimal", "failed", dedup="h2")
        self.assertTrue(self.log.seen_dedup("h1", 50))
        self.assertFalse(self.log.seen_dedup("h1", 150))
        self.assertFalse(self.log.seen_dedup("h2", 50))
        self.assertFalse(self.log.seen_dedup("h3", 0))

    def test_pending(self):
        self.log.add_pending(1.0, "a", 2, "digest", None, "h")
        self.log.add_pending(2.0, "b", 3, "quiet", "r1", "h2")
        rows = self.log.pending_rows(10)
        self.assertEqual([r["category"] for r in rows], ["a", "b"])
        self.assertEqual(self.log.pending_count(), 2)
        self.log.delete_pending([rows[0]["id"]])
        self.assertEqual(self.log.pending_count(), 1)
        self.log.delete_pending([])
        self.assertEqual(len(self.log.pending_rows(1)), 1)

    def test_purge_retention_and_cap(self):
        now = 100 * 86400.0
        self.log.record(now - 40 * 86400, "a", 3, "ntfy", "minimal", "sent")
        for i in range(15):
            self.log.record(now - i, "a", 3, "ntfy", "minimal", "sent")
        self.log.purge(now, 30, 10)
        self.assertEqual(len(self.log.recent(100)), 10)

    def test_forget_all(self):
        self.log.record(1.0, "a", 3, "ntfy", "minimal", "sent")
        self.log.add_pending(1.0, "a", 2, "digest", None, "h")
        self.log.forget_all()
        self.assertEqual((len(self.log.recent()), self.log.pending_count()), (0, 0))

    def test_no_text_columns(self):
        cols = [r[1] for r in self.log.db.execute("PRAGMA table_info(events)")]
        cols += [r[1] for r in self.log.db.execute("PRAGMA table_info(pending)")]
        for banned in ("title", "body", "message", "text", "topic", "token", "url"):
            self.assertNotIn(banned, cols)

    def test_file_permissions(self):
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, "push.db")
            with DeliveryLog(p) as lg:
                lg.record(1.0, "a", 3, "ntfy", "minimal", "sent")
            self.assertEqual(stat.S_IMODE(os.stat(p).st_mode), 0o600)
            with DeliveryLog(p) as lg:
                self.assertEqual(len(lg.recent()), 1)


if __name__ == "__main__":
    unittest.main()
