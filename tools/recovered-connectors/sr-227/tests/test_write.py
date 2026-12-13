import hashlib
import os
import tempfile
import unittest

from tests.helpers import ALL_SCOPES, B, READ, TOKEN, ApprovalGate, Clock, TransportError, empty, jr, make, verr
from tara_vanta import (ApprovalRequired, DraftNotFound, DraftStateError, FeatureDisabled, ScopeMissing, UploadRefused,
                        WritesDisabled)

PDF = b"%PDF-1.4 evidence-bytes-for-test"


class Base(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = os.path.realpath(self.tmp.name)
        self.addCleanup(self.tmp.cleanup)
        self.path = os.path.join(self.dir, "access-review.pdf")
        with open(self.path, "wb") as fh:
            fh.write(PDF)
        self.clock = Clock()
        self.gate = ApprovalGate(clock=self.clock)

    def mk(self, responses=(), **kw):
        kw.setdefault("writes", True)
        kw.setdefault("approver", self.gate)
        kw.setdefault("upload_dirs", [self.dir])
        return make(responses, clock=self.clock, **kw)

    def token(self, d):
        return self.gate.grant(d["draft_id"], d["payload_sha256"], d["action"])


class UploadDraft(Base):
    def test_draft_is_local_and_shows_hash_not_content(self):
        v, tr, _ = self.mk()
        d = v.drafts.vanta_draft_upload_document("doc1", self.path)
        self.assertEqual(tr.calls, [])
        p = d["payload"]
        self.assertEqual((p["document_id"], p["file_name"], p["size"], p["content_type"]), ("doc1", "access-review.pdf", len(PDF), "application/pdf"))
        self.assertEqual(p["sha256"], hashlib.sha256(PDF).hexdigest())
        self.assertNotIn("evidence-bytes", str(d))
        self.assertIs(d["applied"], False)
        self.assertIs(d["data_leaves_device"], True)
        self.assertEqual(d["action"], "upload_document")

    def test_draft_needs_enabled(self):
        v, tr, _ = self.mk(enabled=False)
        with self.assertRaises(FeatureDisabled):
            v.drafts.vanta_draft_upload_document("doc1", self.path)

    def test_draft_refused_without_allow_list(self):
        v, tr, _ = self.mk(upload_dirs=[])
        with self.assertRaises(UploadRefused):
            v.drafts.vanta_draft_upload_document("doc1", self.path)
        self.assertEqual(v.core.drafts.list(), [])

    def test_draft_bad_document_id(self):
        v, tr, _ = self.mk()
        for bad in ("", "a/b", "..", None, "x y"):
            with self.assertRaises(ValueError):
                v.drafts.vanta_draft_upload_document(bad, self.path)

    def test_show_list_discard(self):
        v, tr, _ = self.mk()
        d = v.drafts.vanta_draft_upload_document("doc1", self.path)
        self.assertEqual(v.drafts.vanta_list_drafts()["drafts"][0]["draft_id"], d["draft_id"])
        shown = v.drafts.vanta_show_draft(d["draft_id"])
        self.assertEqual(shown["payload_sha256"], d["payload_sha256"])
        self.assertTrue(v.drafts.vanta_discard_draft(d["draft_id"])["discarded"])
        with self.assertRaises(DraftNotFound):
            v.drafts.vanta_show_draft(d["draft_id"])
        self.assertFalse(v.drafts.vanta_discard_draft("drf_000000000000")["discarded"])

    def test_bad_draft_ids(self):
        v, tr, _ = self.mk()
        for bad in ("x", "", None, "drf_zz", "../drf_000000000000"):
            with self.assertRaises(DraftNotFound):
                v.drafts.vanta_show_draft(bad)


class UploadApply(Base):
    def test_full_flow(self):
        v, tr, _ = self.mk([jr({"id": "up9"})])
        d = v.drafts.vanta_draft_upload_document("doc1", self.path)
        r = v.drafts.vanta_apply_draft(d["draft_id"], self.token(d))
        self.assertTrue(r["applied"])
        self.assertEqual((r["upload_id"], r["document_id"]), ("up9", "doc1"))
        c = tr.last
        self.assertEqual((c["method"], c["url"]), ("POST", B + "/documents/doc1/uploads"))
        self.assertIn(PDF, c["raw"])
        self.assertIn(b'filename="access-review.pdf"', c["raw"])
        self.assertEqual(len(tr.calls), 1)
        self.assertEqual(v.drafts.vanta_show_draft(d["draft_id"])["applied"], True)

    def test_second_apply_refused(self):
        v, tr, _ = self.mk([jr({"id": "up9"})])
        d = v.drafts.vanta_draft_upload_document("doc1", self.path)
        v.drafts.vanta_apply_draft(d["draft_id"], self.token(d))
        with self.assertRaises(DraftStateError):
            v.drafts.vanta_apply_draft(d["draft_id"], self.token(d))
        self.assertEqual(len(tr.calls), 1)

    def test_file_changed_before_apply_refused_without_consuming_token(self):
        v, tr, _ = self.mk([jr({"id": "up9"})])
        d = v.drafts.vanta_draft_upload_document("doc1", self.path)
        tok = self.token(d)
        with open(self.path, "wb") as fh:
            fh.write(PDF + b"EXTRA")
        with self.assertRaises(DraftStateError):
            v.drafts.vanta_apply_draft(d["draft_id"], tok)
        self.assertEqual(tr.calls, [])
        with open(self.path, "wb") as fh:
            fh.write(PDF)
        self.assertTrue(v.drafts.vanta_apply_draft(d["draft_id"], tok)["applied"])      # token still valid

    def test_file_swapped_after_approval_is_caught(self):
        path = self.path

        def sneaky(draft_id, approval, preview):
            ok = self.gate(draft_id, approval, preview)
            with open(path, "wb") as fh:
                fh.write(b"%PDF swapped content")
            return ok
        v, tr, _ = self.mk([jr({"id": "x"})], approver=sneaky)
        d = v.drafts.vanta_draft_upload_document("doc1", self.path)
        with self.assertRaises(DraftStateError):
            v.drafts.vanta_apply_draft(d["draft_id"], self.token(d))
        self.assertEqual(tr.calls, [])
        self.assertEqual(v.core.drafts.get(d["draft_id"]).state["upload_document"], "failed")

    def test_file_deleted_before_apply(self):
        v, tr, _ = self.mk([jr({"id": "x"})])
        d = v.drafts.vanta_draft_upload_document("doc1", self.path)
        os.remove(self.path)
        with self.assertRaises(UploadRefused):
            v.drafts.vanta_apply_draft(d["draft_id"], self.token(d))
        self.assertEqual(tr.calls, [])

    def test_allow_list_removed_after_draft(self):
        v, tr, _ = self.mk([jr({"id": "x"})])
        d = v.drafts.vanta_draft_upload_document("doc1", self.path)
        v.cfg.upload_dirs = ()
        with self.assertRaises(UploadRefused):
            v.drafts.vanta_apply_draft(d["draft_id"], self.token(d))
        self.assertEqual(tr.calls, [])

    def test_upload_500_is_unknown_and_blocks_retry(self):
        v, tr, _ = self.mk([verr(500, "boom")])
        d = v.drafts.vanta_draft_upload_document("doc1", self.path)
        with self.assertRaises(Exception) as cm:
            v.drafts.vanta_apply_draft(d["draft_id"], self.token(d))
        self.assertTrue(cm.exception.uncertain)
        self.assertEqual(v.core.drafts.get(d["draft_id"]).state["upload_document"], "unknown")
        with self.assertRaises(DraftStateError):
            v.drafts.vanta_apply_draft(d["draft_id"], self.token(d))
        self.assertEqual(len(tr.calls), 1)

    def test_upload_network_error_is_unknown(self):
        v, tr, _ = self.mk([TransportError("x")])
        d = v.drafts.vanta_draft_upload_document("doc1", self.path)
        with self.assertRaises(Exception):
            v.drafts.vanta_apply_draft(d["draft_id"], self.token(d))
        self.assertEqual(v.core.drafts.get(d["draft_id"]).state["upload_document"], "unknown")

    def test_failed_4xx_needs_new_approval_to_retry(self):
        v, tr, _ = self.mk([verr(400, "bad"), jr({"id": "up1"})])
        d = v.drafts.vanta_draft_upload_document("doc1", self.path)
        t1 = self.token(d)
        with self.assertRaises(Exception):
            v.drafts.vanta_apply_draft(d["draft_id"], t1)
        with self.assertRaises(ApprovalRequired):
            v.drafts.vanta_apply_draft(d["draft_id"], t1)         # consumed token is useless
        self.assertTrue(v.drafts.vanta_apply_draft(d["draft_id"], self.token(d))["applied"])

    def test_429_retried_only_for_the_429(self):
        v, tr, sleeps = self.mk([verr(429, headers={"Retry-After": "3"}), jr({"id": "up1"})])
        d = v.drafts.vanta_draft_upload_document("doc1", self.path)
        v.drafts.vanta_apply_draft(d["draft_id"], self.token(d))
        self.assertEqual((len(tr.calls), sleeps), (2, [3.0]))

    def test_upload_needs_write_scope(self):
        v, tr, _ = self.mk([], scopes=READ)
        d = v.drafts.vanta_draft_upload_document("doc1", self.path)
        tok = self.token(d)
        with self.assertRaises(ScopeMissing):
            v.drafts.vanta_apply_draft(d["draft_id"], tok)
        self.assertEqual(tr.calls, [])
        self.assertEqual(self.gate._grants.get(tok) is not None, True)        # not consumed

    def test_writes_disabled(self):
        v, tr, _ = self.mk([], writes=False)
        d = v.drafts.vanta_draft_upload_document("doc1", self.path)
        tok = self.token(d)
        with self.assertRaises(WritesDisabled):
            v.drafts.vanta_apply_draft(d["draft_id"], tok)
        self.assertEqual(tr.calls, [])
        self.assertIn(tok, self.gate._grants)


class Approval(Base):
    def draft(self, v):
        return v.drafts.vanta_draft_comment("document", "doc1", "Reviewed Q4 access list.")

    def test_no_approver(self):
        v, tr, _ = self.mk([], approver=None)
        d = self.draft(v)
        with self.assertRaises(ApprovalRequired):
            v.drafts.vanta_apply_draft(d["draft_id"], "appr_x")
        self.assertEqual(tr.calls, [])

    def test_missing_or_bogus_token(self):
        v, tr, _ = self.mk([jr({"id": "c"})])
        d = self.draft(v)
        for tok in (None, "", "appr_nope", 5):
            with self.assertRaises(ApprovalRequired):
                v.drafts.vanta_apply_draft(d["draft_id"], tok)
        self.assertEqual(tr.calls, [])

    def test_only_literal_true_approves(self):
        for val in ("True", 1, "yes", [True], {"ok": True}, None, False):
            v, tr, _ = self.mk([jr({"id": "c"})], approver=lambda *a, _val=val: _val)
            d = self.draft(v)
            with self.assertRaises(ApprovalRequired, msg=repr(val)):
                v.drafts.vanta_apply_draft(d["draft_id"], "x")
            self.assertEqual(tr.calls, [])

    def test_approver_exception_refuses(self):
        def boom(*a):
            raise RuntimeError("secret " + TOKEN)
        v, tr, _ = self.mk([], approver=boom)
        d = self.draft(v)
        with self.assertRaises(ApprovalRequired) as cm:
            v.drafts.vanta_apply_draft(d["draft_id"], "x")
        self.assertNotIn(TOKEN, str(cm.exception))

    def test_token_expires_after_600s(self):
        v, tr, _ = self.mk([jr({"id": "c"})])
        d = self.draft(v)
        tok = self.token(d)
        self.clock.advance(601)
        with self.assertRaises(ApprovalRequired):
            v.drafts.vanta_apply_draft(d["draft_id"], tok)
        self.assertEqual(tr.calls, [])

    def test_token_valid_at_599s(self):
        v, tr, _ = self.mk([jr({"id": "c"})])
        d = self.draft(v)
        tok = self.token(d)
        self.clock.advance(599)
        self.assertTrue(v.drafts.vanta_apply_draft(d["draft_id"], tok)["applied"])

    def test_token_bound_to_draft(self):
        v, tr, _ = self.mk([jr({"id": "c"})])
        d1, d2 = self.draft(v), v.drafts.vanta_draft_comment("document", "doc2", "Other note")
        tok = self.token(d1)
        with self.assertRaises(ApprovalRequired):
            v.drafts.vanta_apply_draft(d2["draft_id"], tok)
        self.assertTrue(v.drafts.vanta_apply_draft(d1["draft_id"], tok)["applied"])   # mismatch did not consume it

    def test_token_bound_to_hash_and_action(self):
        v, tr, _ = self.mk([jr({"id": "c"})])
        d = self.draft(v)
        for sha, act in (("0" * 64, d["action"]), (d["payload_sha256"], "upload_document")):
            tok = self.gate.grant(d["draft_id"], sha, act)
            with self.assertRaises(ApprovalRequired):
                v.drafts.vanta_apply_draft(d["draft_id"], tok)
        self.assertEqual(tr.calls, [])

    def test_token_single_use(self):
        v, tr, _ = self.mk([jr({"id": "c"}), jr({"id": "c2"})])
        d = self.draft(v)
        tok = self.token(d)
        v.drafts.vanta_apply_draft(d["draft_id"], tok)
        d2 = self.draft(v)
        with self.assertRaises(ApprovalRequired):
            v.drafts.vanta_apply_draft(d2["draft_id"], tok)

    def test_grant_requires_binding(self):
        with self.assertRaises(ValueError):
            self.gate.grant("drf_000000000000", "", "x")

    def test_tampered_draft_refused(self):
        v, tr, _ = self.mk([jr({"id": "c"})])
        d = self.draft(v)
        tok = self.token(d)
        v.core.drafts.get(d["draft_id"])._payload["text"] = "something else"
        with self.assertRaises(DraftStateError):
            v.drafts.vanta_apply_draft(d["draft_id"], tok)
        self.assertEqual(tr.calls, [])

    def test_draft_expires(self):
        v, tr, _ = self.mk([])
        d = self.draft(v)
        self.clock.advance(3601)
        with self.assertRaises(DraftStateError):
            v.drafts.vanta_show_draft(d["draft_id"])

    def test_payload_copies_are_isolated(self):
        v, tr, _ = self.mk([])
        d = self.draft(v)
        d["payload"]["text"] = "mutated"
        self.assertEqual(v.drafts.vanta_show_draft(d["draft_id"])["payload"]["text"], "Reviewed Q4 access list.")

    def test_too_many_drafts(self):
        v, tr, _ = self.mk([])
        for i in range(100):
            self.draft(v)
        with self.assertRaises(DraftStateError):
            self.draft(v)

    def test_drafts_do_not_hit_network(self):
        v, tr, _ = self.mk([])
        self.draft(v)
        v.drafts.vanta_draft_upload_document("doc1", self.path)
        self.assertEqual(tr.calls, [])


class Comments(Base):
    def test_document_comment(self):
        v, tr, _ = self.mk([jr({"id": "cm1"})])
        d = v.drafts.vanta_draft_comment("document", "doc1", "Reviewed.")
        self.assertEqual(d["action"], "comment_on_document")
        self.assertIs(d["data_leaves_device"], True)
        r = v.drafts.vanta_apply_draft(d["draft_id"], self.token(d))
        self.assertEqual((r["comment_id"], tr.last["method"], tr.last["url"]), ("cm1", "POST", B + "/documents/doc1/comments"))
        self.assertEqual(tr.last["body"], {"text": "Reviewed."})

    def test_test_comment(self):
        v, tr, _ = self.mk([jr({"id": "cm2"})])
        d = v.drafts.vanta_draft_comment("TEST", "t1", "Known exception until Friday.")
        self.assertEqual(d["action"], "comment_on_test")
        v.drafts.vanta_apply_draft(d["draft_id"], self.token(d))
        self.assertEqual(tr.last["url"], B + "/tests/t1/comments")

    def test_action_is_bound(self):
        v, tr, _ = self.mk([])
        d = v.drafts.vanta_draft_comment("document", "doc1", "x")
        draft = v.core.drafts.get(d["draft_id"])
        with self.assertRaises(DraftStateError):
            v.core.perform(draft, "comment_on_test", "x", lambda: None)

    def test_validation(self):
        v, tr, _ = self.mk([])
        bad = [("control", "c1", "x"), (None, "c1", "x"), ("document", "../x", "x"), ("document", "d1", ""), ("document", "d1", "  "),
               ("document", "d1", 5), ("document", "d1", "a\u200bb"), ("document", "d1", "a\x07b"), ("document", "d1", "x" * 4001)]
        for a in bad:
            with self.assertRaises(ValueError, msg=repr(a)):
                v.drafts.vanta_draft_comment(*a)
        self.assertEqual(v.core.drafts.list(), [])

    def test_multiline_and_crlf(self):
        v, tr, _ = self.mk([])
        d = v.drafts.vanta_draft_comment("document", "d1", "a\r\nb\rc\td")
        self.assertEqual(d["payload"]["text"], "a\nb\nc\td")

    def test_max_comment_chars_configurable(self):
        v, tr, _ = self.mk([], max_comment_chars=5)
        with self.assertRaises(ValueError):
            v.drafts.vanta_draft_comment("document", "d1", "123456")

    def test_comment_apply_error_mapping(self):
        v, tr, _ = self.mk([verr(404, "gone")])
        d = v.drafts.vanta_draft_comment("document", "d1", "x")
        with self.assertRaises(Exception) as cm:
            v.drafts.vanta_apply_draft(d["draft_id"], self.token(d))
        self.assertEqual(cm.exception.code, "not_found")
        self.assertEqual(v.core.drafts.get(d["draft_id"]).state["comment_on_document"], "failed")

    def test_vanta_info_has_no_secrets(self):
        v, tr, _ = self.mk([])
        info = v.drafts.vanta_info()
        self.assertNotIn(TOKEN, str(info))
        self.assertEqual(info["upload_dirs_configured"], 1)
        self.assertTrue(info["approver_configured"])


if __name__ == "__main__":
    unittest.main()
