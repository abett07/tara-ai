import os
import stat
import tempfile
import unittest

from tests.helpers import Clock
from tara_meetings.chunk import chunk_turns
from tara_meetings.errors import LimitExceeded, NotFound
from tara_meetings.parse import Turn
from tara_meetings.store import MeetingStore


def meeting(clock, days=1, title="T", notes=None):
    return {"title": title, "source": "paste", "retention_until": clock() + days * 86400, "consent": {"granted": True, "by": "x"},
            "notes": notes, "char_count": 10, "sha256": "ab"}


def add(store, clock, texts=("alpha beta gamma",), **kw):
    turns = [Turn("A", None, None, t) for t in texts]
    return store.add(meeting(clock, **kw), turns, chunk_turns(turns, 500))


class StoreTests(unittest.TestCase):
    def setUp(self):
        self.clock = Clock()
        self.s = MeetingStore(":memory:", self.clock)

    def test_add_get(self):
        mid = add(self.s, self.clock, notes={"summary": "s"})
        m = self.s.get(mid)
        self.assertEqual((m["title"], m["turn_count"], m["notes"]["summary"], m["transcript_stored"]), ("T", 1, "s", True))
        self.assertTrue(mid.startswith("mtg_"))

    def test_bad_ids(self):
        for bad in (None, "", "mtg_zz", "mtg_" + "0" * 12 + "'; DROP TABLE meetings;--", 5):
            with self.assertRaises(NotFound):
                self.s.get(bad)

    def test_expired_is_invisible_then_purged(self):
        mid = add(self.s, self.clock, days=1)
        self.clock.advance(86400 + 1)
        with self.assertRaises(NotFound):
            self.s.get(mid)
        self.assertEqual(self.s.search("alpha"), [])
        self.assertEqual(self.s.list(), [])
        self.assertEqual(self.s.purge_expired(), 1)
        self.assertEqual(self.s.db.execute("SELECT COUNT(*) FROM chunks").fetchone()[0], 0)
        self.assertEqual(self.s.db.execute("SELECT COUNT(*) FROM turns").fetchone()[0], 0)

    def test_delete_cascades(self):
        mid = add(self.s, self.clock)
        self.assertTrue(self.s.delete(mid))
        self.assertFalse(self.s.delete(mid))
        self.assertEqual(self.s.db.execute("SELECT COUNT(*) FROM turns").fetchone()[0], 0)

    def test_delete_bad_id(self):
        self.assertFalse(self.s.delete("x"))

    def test_without_transcript(self):
        mid = self.s.add(meeting(self.clock), [], [])
        self.assertFalse(self.s.get(mid)["transcript_stored"])
        self.assertEqual(self.s.turns(mid), [])

    def test_search_ranking(self):
        a = add(self.s, self.clock, ("alpha only here",))
        b = add(self.s, self.clock, ("alpha and beta together",))
        hits = self.s.search("alpha beta")
        self.assertEqual([h["meeting_id"] for h in hits], [b, a])
        self.assertEqual(hits[0]["matched"], ["alpha", "beta"])

    def test_search_case_insensitive_and_snippet(self):
        add(self.s, self.clock, ("The QUARTERLY budget review",))
        h = self.s.search("Quarterly")[0]
        self.assertIn("QUARTERLY", h["snippet"])

    def test_search_wildcards_are_literal(self):
        add(self.s, self.clock, ("100% sure", "snake_case name"))
        self.assertEqual(len(self.s.search("100")), 1)

    def test_search_needs_a_word(self):
        with self.assertRaises(ValueError):
            self.s.search("% _ !")

    def test_search_sql_injection_is_inert(self):
        add(self.s, self.clock)
        self.assertEqual(self.s.search("alpha' OR 1=1 --")[0]["matched"], ["alpha"])
        self.assertEqual(self.s.count(), 1)

    def test_search_limit(self):
        for i in range(5):
            add(self.s, self.clock, ("shared word %d" % i,))
        self.assertEqual(len(self.s.search("shared", limit=3)), 3)

    def test_list_order_and_paging(self):
        ids = []
        for i in range(3):
            ids.append(add(self.s, self.clock, title="m%d" % i))
            self.clock.advance(1)
        self.assertEqual([m["title"] for m in self.s.list()], ["m2", "m1", "m0"])
        self.assertEqual([m["title"] for m in self.s.list(limit=1, offset=1)], ["m1"])

    def test_max_meetings(self):
        s = MeetingStore(":memory:", self.clock, max_meetings=2)
        add(s, self.clock)
        add(s, self.clock)
        with self.assertRaises(LimitExceeded):
            add(s, self.clock)

    def test_transaction_rolls_back(self):
        before = self.s.count()
        with self.assertRaises(Exception):
            self.s.add(meeting(self.clock), [Turn("A", None, None, "x")], [{"idx": 0}])    # malformed chunk
        self.assertEqual((self.s.count(), self.s.db.execute("SELECT COUNT(*) FROM turns").fetchone()[0]), (before, 0))

    def test_set_notes(self):
        mid = add(self.s, self.clock)
        self.s.set_notes(mid, {"summary": "new"})
        self.assertEqual(self.s.get(mid)["notes"]["summary"], "new")

    def test_turn_paging(self):
        mid = add(self.s, self.clock, ("a one", "b two", "c three"))
        self.assertEqual([t["text"] for t in self.s.turns(mid, 1, 1)], ["b two"])

    def test_file_is_private(self):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "sub", "m.db")
            s = MeetingStore(path, self.clock)
            add(s, self.clock)
            s.close()
            self.assertEqual(stat.S_IMODE(os.stat(path).st_mode), 0o600)
            self.assertEqual(stat.S_IMODE(os.stat(os.path.dirname(path)).st_mode), 0o700)
            s2 = MeetingStore(path, self.clock)                      # persists across opens
            self.assertEqual(s2.count(), 1)
            s2.close()


if __name__ == "__main__":
    unittest.main()
