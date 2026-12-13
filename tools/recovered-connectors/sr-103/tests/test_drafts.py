import unittest

from tara_rcs import ApprovalGate, DraftNotFound, DraftStateError, DraftStore

from .helpers import Clock


class DraftTests(unittest.TestCase):
    def setUp(self):
        self.clock = Clock()
        self.ds = DraftStore(self.clock, ttl=100, max_drafts=3)

    def test_create_get(self):
        d = self.ds.create("send", {"a": 1})
        self.assertRegex(d.id, r"^drf_[0-9a-f]{12}$")
        self.assertIs(self.ds.get(d.id), d)

    def test_hash_tracks_content(self):
        a = self.ds.create("send", {"a": 1})
        b = self.ds.create("send", {"a": 1})
        c = self.ds.create("send", {"a": 2})
        self.assertEqual(a.sha256, b.sha256)
        self.assertNotEqual(a.sha256, c.sha256)
        self.assertRegex(a.sha256, r"^[0-9a-f]{64}$")

    def test_preview_shape(self):
        d = self.ds.create("send", {"a": 1})
        p = d.preview("send_rcs")
        self.assertEqual((p["draft_id"], p["action"], p["payload"]), (d.id, "send_rcs", {"a": 1}))
        self.assertEqual(p["payload_sha256"], d.sha256)

    def test_unknown_and_malformed_ids(self):
        for bad in ("drf_000000000000", "x", None, 5, "drf_" + "z" * 12):
            with self.assertRaises(DraftNotFound):
                self.ds.get(bad)

    def test_expiry(self):
        d = self.ds.create("send", {})
        self.clock.advance(101)
        with self.assertRaises(DraftStateError):
            self.ds.get(d.id)

    def test_max_drafts(self):
        for _ in range(3):
            self.ds.create("send", {})
        with self.assertRaises(DraftStateError):
            self.ds.create("send", {})

    def test_done_drafts_are_evicted_first(self):
        ds = [self.ds.create("send", {}) for _ in range(3)]
        ds[0].state["apply"] = "done"
        self.ds.create("send", {})
        with self.assertRaises(DraftNotFound):
            self.ds.get(ds[0].id)

    def test_discard(self):
        d = self.ds.create("send", {})
        self.assertTrue(self.ds.discard(d.id))
        self.assertFalse(self.ds.discard(d.id))


class GateTests(unittest.TestCase):
    def setUp(self):
        self.clock = Clock()
        self.g = ApprovalGate(self.clock)
        self.prev = {"payload_sha256": "h1", "action": "send_rcs"}

    def test_grant_and_use_once(self):
        t = self.g.grant("drf_a", "h1", "send_rcs")
        self.assertTrue(t.startswith("appr_"))
        self.assertIs(self.g("drf_a", t, self.prev), True)
        self.assertIs(self.g("drf_a", t, self.prev), False)

    def test_expires_after_600s(self):
        t = self.g.grant("drf_a", "h1", "send_rcs")
        self.clock.advance(601)
        self.assertFalse(self.g("drf_a", t, self.prev))
        t = self.g.grant("drf_a", "h1", "send_rcs")
        self.clock.advance(599)
        self.assertTrue(self.g("drf_a", t, self.prev))

    def test_bound_to_draft_hash_action(self):
        t = self.g.grant("drf_a", "h1", "send_rcs")
        self.assertFalse(self.g("drf_b", t, self.prev))
        self.assertFalse(self.g("drf_a", t, {"payload_sha256": "h2", "action": "send_rcs"}))
        self.assertFalse(self.g("drf_a", t, {"payload_sha256": "h1", "action": "invite_tester"}))
        self.assertTrue(self.g("drf_a", t, self.prev))         # mismatches did not consume it

    def test_garbage_tokens(self):
        for t in (None, "", "appr_nope", 5, {}):
            self.assertFalse(self.g("drf_a", t, self.prev))

    def test_returns_literal_bools(self):
        t = self.g.grant("drf_a")
        self.assertIs(self.g("drf_a", t, self.prev), True)
        self.assertIs(self.g("drf_a", "x", self.prev), False)


if __name__ == "__main__":
    unittest.main()
