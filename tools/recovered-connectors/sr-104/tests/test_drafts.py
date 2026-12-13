import unittest

from tara_whatsapp import ApprovalGate, DraftNotFound, DraftStateError, DraftStore

from .helpers import Clock


class DraftTests(unittest.TestCase):
    def setUp(self):
        self.clock = Clock()
        self.ds = DraftStore(self.clock, ttl=100, max_drafts=3)

    def test_create_get_hash(self):
        d = self.ds.create("text", {"to": "1", "body": "a"})
        self.assertRegex(d.id, r"^drf_[0-9a-f]{12}$")
        self.assertIs(self.ds.get(d.id), d)
        d2 = self.ds.create("text", {"body": "a", "to": "1"})
        self.assertEqual(d.sha256, d2.sha256)
        self.assertNotEqual(d.sha256, self.ds.create("text", {"to": "1", "body": "b"}).sha256)

    def test_unknown_and_malformed_ids(self):
        for bad in ("drf_000000000000", "x", None, 5, "drf_../../x"):
            with self.assertRaises(DraftNotFound):
                self.ds.get(bad)

    def test_expiry(self):
        d = self.ds.create("text", {})
        self.clock.advance(101)
        with self.assertRaises(DraftStateError):
            self.ds.get(d.id)

    def test_cap_and_cleanup_of_done(self):
        ds = [self.ds.create("text", {"n": i}) for i in range(3)]
        with self.assertRaises(DraftStateError):
            self.ds.create("text", {})
        ds[0].state["send"] = "done"
        self.ds.create("text", {})

    def test_discard(self):
        d = self.ds.create("text", {})
        self.assertTrue(self.ds.discard(d.id))
        self.assertFalse(self.ds.discard(d.id))
        with self.assertRaises(DraftNotFound):
            self.ds.get(d.id)

    def test_preview_contents(self):
        d = self.ds.create("template", {"to": "1"})
        p = d.preview("send")
        self.assertEqual((p["draft_id"], p["kind"], p["action"]), (d.id, "template", "send"))
        self.assertEqual(p["payload"], {"to": "1"})
        self.assertEqual(p["payload_sha256"], d.sha256)


class GateTests(unittest.TestCase):
    def setUp(self):
        self.clock = Clock()
        self.gate = ApprovalGate(self.clock, ttl=600)
        self.ds = DraftStore(self.clock)
        self.d = self.ds.create("text", {"to": "1", "body": "a"})

    def test_grant_and_use_once(self):
        tok = self.gate.grant(self.d.id, self.d.sha256, "send")
        self.assertTrue(self.gate(self.d.id, tok, self.d.preview("send")))
        self.assertFalse(self.gate(self.d.id, tok, self.d.preview("send")))

    def test_expires_after_600s(self):
        tok = self.gate.grant(self.d.id)
        self.clock.advance(601)
        self.assertFalse(self.gate(self.d.id, tok, self.d.preview("send")))

    def test_valid_just_before_expiry(self):
        tok = self.gate.grant(self.d.id)
        self.clock.advance(600)
        self.assertTrue(self.gate(self.d.id, tok, self.d.preview("send")))

    def test_bound_to_draft_id(self):
        other = self.ds.create("text", {"to": "1", "body": "a"})
        tok = self.gate.grant(self.d.id)
        self.assertFalse(self.gate(other.id, tok, other.preview("send")))

    def test_bound_to_content(self):
        tok = self.gate.grant(self.d.id, self.d.sha256)
        self.d.payload["body"] = "changed"
        self.d.sha256 = "0" * 64
        self.assertFalse(self.gate(self.d.id, tok, self.d.preview("send")))

    def test_bound_to_action(self):
        tok = self.gate.grant(self.d.id, None, "send")
        self.assertFalse(self.gate(self.d.id, tok, self.d.preview("other")))

    def test_mismatch_does_not_consume(self):
        tok = self.gate.grant(self.d.id, self.d.sha256, "send")
        self.assertFalse(self.gate("drf_000000000000", tok, self.d.preview("send")))
        self.assertTrue(self.gate(self.d.id, tok, self.d.preview("send")))

    def test_garbage_tokens(self):
        for bad in (None, "", "appr_nope", 5, ["x"]):
            self.assertFalse(self.gate(self.d.id, bad, self.d.preview("send")))

    def test_returns_literal_bool(self):
        tok = self.gate.grant(self.d.id)
        self.assertIs(self.gate(self.d.id, tok, self.d.preview("send")), True)
        self.assertIs(self.gate(self.d.id, tok, self.d.preview("send")), False)
