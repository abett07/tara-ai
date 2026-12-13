import unittest

from tara_imessage import ApprovalGate, DraftNotFound, DraftStateError, DraftStore, SlidingLimiter

from .helpers import Clock


class DraftStoreTests(unittest.TestCase):
    def setUp(self):
        self.clock = Clock()
        self.ds = DraftStore(self.clock, ttl=100, max_drafts=3)

    def test_create_get_hash(self):
        d = self.ds.create("imessage", {"to": "1", "text": "a"})
        self.assertRegex(d.id, r"^drf_[0-9a-f]{12}$")
        self.assertIs(self.ds.get(d.id), d)
        self.assertEqual(d.sha256, self.ds.create("imessage", {"text": "a", "to": "1"}).sha256)

    def test_bad_ids(self):
        for bad in ("drf_000000000000", "x", None, 5, "drf_../../x"):
            with self.assertRaises(DraftNotFound):
                self.ds.get(bad)

    def test_expiry_cap_discard(self):
        d = self.ds.create("t", {})
        self.clock.advance(101)
        with self.assertRaises(DraftStateError):
            self.ds.get(d.id)
        ds = [self.ds.create("t", {"n": i}) for i in range(2)]
        with self.assertRaises(DraftStateError):
            self.ds.create("t", {})
        ds[0].state["send"] = "done"
        self.ds.create("t", {})
        self.assertTrue(self.ds.discard(ds[1].id))
        self.assertFalse(self.ds.discard(ds[1].id))

    def test_preview(self):
        d = self.ds.create("imessage", {"to": "1"})
        p = d.preview("send")
        self.assertEqual((p["draft_id"], p["action"], p["payload"], p["payload_sha256"]), (d.id, "send", {"to": "1"}, d.sha256))


class GateTests(unittest.TestCase):
    def setUp(self):
        self.clock = Clock()
        self.gate = ApprovalGate(self.clock, ttl=600)
        self.d = DraftStore(self.clock).create("imessage", {"to": "1", "text": "a"})
        self.pv = self.d.preview("send")

    def test_grant_and_single_use(self):
        tok = self.gate.grant(self.d.id, self.d.sha256, "send")
        self.assertTrue(tok.startswith("appr_"))
        self.assertIs(self.gate(self.d.id, tok, self.pv), True)
        self.assertIs(self.gate(self.d.id, tok, self.pv), False)

    def test_bindings_and_expiry(self):
        tok = self.gate.grant(self.d.id, self.d.sha256, "send")
        self.assertIs(self.gate("drf_other", tok, self.pv), False)
        self.assertIs(self.gate(self.d.id, tok, dict(self.pv, payload_sha256="0" * 64)), False)
        self.assertIs(self.gate(self.d.id, tok, dict(self.pv, action="x")), False)
        self.assertIs(self.gate(self.d.id, tok, self.pv), True)
        tok = self.gate.grant(self.d.id)
        self.clock.advance(601)
        self.assertIs(self.gate(self.d.id, tok, self.pv), False)
        self.assertIs(self.gate(self.d.id, tok, self.pv), False)

    def test_junk(self):
        for tok in (None, 5, "", "appr_x"):
            self.assertIs(self.gate(self.d.id, tok, self.pv), False)


class LimiterTests(unittest.TestCase):
    def test_window(self):
        c = Clock()
        lim = SlidingLimiter(c)
        self.assertTrue(lim.check("k", 2, 60))
        self.assertTrue(lim.hit("k", 2, 60))
        self.assertTrue(lim.hit("k", 2, 60))
        self.assertFalse(lim.hit("k", 2, 60))
        self.assertFalse(lim.check("k", 2, 60))
        self.assertGreater(lim.retry_after("k", 60), 0)
        c.advance(61)
        self.assertTrue(lim.check("k", 2, 60))
        self.assertEqual(lim.retry_after("zzz", 60), 0)
