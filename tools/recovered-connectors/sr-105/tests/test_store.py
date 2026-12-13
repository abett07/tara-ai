import os
import stat
import unittest

from tests.helpers import ALICE, BOB, Base, Clock
from tara_agentmail import ProcessedStore, StoreError
from tara_agentmail.core import rcpt_hash
from tara_agentmail.store import sha


class Dedupe(Base, unittest.TestCase):
    def store(self, **kw):
        s = ProcessedStore(":memory:", **kw)
        self.addCleanup(s.close)
        return s

    def test_mark_and_check(self):
        s = self.store()
        self.assertFalse(s.is_processed("k"))
        s.mark("k")
        self.assertTrue(s.is_processed("k"))
        s.mark("k")
        self.assertEqual(s.count_processed(), 1)

    def test_row_cap_trims_oldest(self):
        clock = Clock()
        s = self.store(clock=clock, max_rows=3)
        for i in range(6):
            clock.advance(1)
            s.mark("k%d" % i)
        self.assertEqual(s.count_processed(), 3)
        self.assertFalse(s.is_processed("k0"))
        self.assertTrue(s.is_processed("k5"))

    def test_meta_roundtrip(self):
        s = self.store()
        self.assertEqual(s.get_meta("x", "d"), "d")
        s.set_meta("x", 5)
        s.set_meta("x", 6)
        self.assertEqual(s.get_meta("x"), "6")

    def test_purge_by_retention(self):
        clock = Clock()
        s = self.store(clock=clock)
        s.mark("old")
        s.record_send("drf_1", ["h"], clock())
        clock.advance(31 * 86400)
        s.mark("new")
        r = s.purge(30)
        self.assertEqual(r, {"processed_deleted": 1, "send_log_deleted": 1})
        self.assertFalse(s.is_processed("old"))
        self.assertTrue(s.is_processed("new"))

    def test_send_log_counts(self):
        clock = Clock()
        s = self.store(clock=clock)
        s.record_send("drf_1", ["a", "b"])
        clock.advance(10)
        s.record_send("drf_2", ["a"])
        self.assertEqual(s.sent_messages_since(0), 2)
        self.assertEqual(s.sent_to_since("a", 0), 2)
        self.assertEqual(s.sent_to_since("b", 0), 1)
        self.assertEqual(len(s.send_times_since(0)), 2)
        self.assertEqual(len(s.recipient_times_since("a", clock() - 5)), 1)
        self.assertEqual(s.sent_messages_since(clock() + 1), 0)

    def test_stats(self):
        s = self.store()
        s.mark("a")
        s.record_send("d", ["h"])
        self.assertEqual(s.stats(), {"processed": 1, "send_log_rows": 1})


class OnDisk(Base, unittest.TestCase):
    def test_file_created_0600(self):
        p = os.path.join(self.tmp(), "s.db")
        s = ProcessedStore(p)
        self.addCleanup(s.close)
        self.assertEqual(stat.S_IMODE(os.stat(p).st_mode), 0o600)

    def test_open_permissions_refused(self):
        p = os.path.join(self.tmp(), "s.db")
        open(p, "w").close()
        os.chmod(p, 0o644)
        with self.assertRaises(StoreError):
            ProcessedStore(p)

    def test_unwritable_location_refused(self):
        with self.assertRaises(StoreError):
            ProcessedStore("/nonexistent-dir-xyz/s.db")

    def test_database_contains_no_addresses_or_content(self):
        p = os.path.join(self.tmp(), "s.db")
        s = ProcessedStore(p)
        s.mark("mid:" + sha("<abc@example.test>"))
        s.record_send("drf_1", [rcpt_hash(ALICE)])
        s.set_meta("last_uid:1", 5)
        s.close()
        with open(p, "rb") as fh:
            data = fh.read()
        for needle in (ALICE.encode(), b"example.test", b"abc@"):
            self.assertNotIn(needle, data)

    def test_reopen_keeps_state(self):
        p = os.path.join(self.tmp(), "s.db")
        s = ProcessedStore(p)
        s.mark("k")
        s.close()
        s2 = ProcessedStore(p)
        self.addCleanup(s2.close)
        self.assertTrue(s2.is_processed("k"))

    def test_recipient_hash_is_case_insensitive_and_not_plain(self):
        self.assertEqual(rcpt_hash("A@x.test"), rcpt_hash("a@x.test"))
        self.assertNotIn("x.test", rcpt_hash("a@x.test"))


if __name__ == "__main__":
    unittest.main()
