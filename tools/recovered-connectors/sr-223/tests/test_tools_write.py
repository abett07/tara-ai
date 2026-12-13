import base64
import json
import os
import unittest

from tara_canva import (ApprovalRequired, DraftNotFound, DraftStateError, FeatureDisabled, JobFailed, JobTimeout,
                        ServerError, TargetNotAllowed, TransportError, UploadError, WritesDisabled)
from tests.helpers import BT, D1, F1, F2, FAKE_TOKEN, design, err, make, ok, readb, tmpdir, writeb

FOLDER_OK = ok({"folder": {"id": F2, "name": "New"}})


class Base(unittest.TestCase):
    def setUp(self):
        self.up = tmpdir(self)
        self.png = b"\x89PNGfake-image-bytes"
        writeb(os.path.join(self.up, "logo.png"), self.png)

    def wmk(self, script=(), **cfg):
        cfg.setdefault("writes_enabled", True)
        cfg.setdefault("write_allowed_folder_ids", [F1, "root"])
        cfg.setdefault("allowed_brand_template_ids", [BT])
        cfg.setdefault("upload_dir", self.up)
        return make(script, **cfg)

    @staticmethod
    def approve(gate, draft, kind=None, **kw):
        return gate.grant(draft["draft_id"], draft["payload_sha256"], "apply_" + (kind or draft["kind"]), **kw)


class TestDrafting(Base):
    def test_drafting_touches_no_network(self):
        t, tr, *_ = self.wmk()
        ds = [t.draft_create_design("doc", title="T"), t.draft_autofill(BT, {"a": "b"}), t.draft_upload_asset("logo.png"),
              t.draft_create_folder("N", F1), t.draft_move_item("ITEM1", "root")]
        self.assertEqual(tr.calls, [])
        self.assertTrue(all(d["draft_id"].startswith("drf_") and "Local draft" in d["note"] for d in ds))
        self.assertEqual([d["kind"] for d in ds], ["create_design", "autofill", "upload_asset", "create_folder", "move_item"])

    def test_create_design_variants(self):
        t, *_ = self.wmk()
        self.assertEqual(t.draft_create_design("presentation")["payload"]["body"], {"design_type": {"type": "preset", "name": "presentation"}})
        self.assertEqual(t.draft_create_design(width=800, height=600, title=" X ")["payload"]["body"],
                         {"design_type": {"type": "custom", "width": 800, "height": 600}, "title": "X"})
        self.assertEqual(t.draft_create_design(asset_id="AS1")["payload"]["body"], {"asset_id": "AS1"})
        for kw in ({}, {"preset": "doc", "asset_id": "AS1"}, {"asset_id": "../x"}, {"preset": "doc", "title": "x" * 300},
                   {"width": 10, "height": 10}):
            with self.assertRaises(ValueError, msg=str(kw)):
                t.draft_create_design(**kw)

    def test_autofill_needs_allow_listed_template(self):
        t, *_ = self.wmk()
        with self.assertRaises(TargetNotAllowed):
            t.draft_autofill("OTHERT1", {"a": "b"})
        t, *_ = self.wmk(allowed_brand_template_ids=[])
        with self.assertRaises(TargetNotAllowed):
            t.draft_autofill(BT, {"a": "b"})
        t, *_ = self.wmk()
        with self.assertRaises(ValueError):
            t.draft_autofill(BT, {"a": {"type": "chart"}})
        d = t.draft_autofill(BT, {"Title": "Hi", "Logo": {"type": "image", "asset_id": "AS1"}}, title="Out")
        self.assertEqual(d["payload"]["body"]["title"], "Out")
        self.assertEqual(d["payload"]["endpoint"], "/v1/autofills")

    def test_upload_payload_is_hash_bound_and_validated(self):
        t, *_ = self.wmk()
        d = t.draft_upload_asset("logo.png")
        up = d["payload"]["upload"]
        self.assertEqual((up["name"], up["bytes"], up["path"]), ("logo", len(self.png), "logo.png"))
        self.assertEqual(len(up["sha256"]), 64)
        self.assertNotIn(self.png.decode("latin1"), json.dumps(d))        # content is never in the preview
        self.assertEqual(t.draft_upload_asset("logo.png", name="Brand logo")["payload"]["upload"]["name"], "Brand logo")
        with self.assertRaises(ValueError):
            t.draft_upload_asset("logo.png", name="n" * 51)
        for bad in ("../x.png", "/etc/passwd", "nope.png", "logo.exe"):
            with self.assertRaises(UploadError):
                t.draft_upload_asset(bad)
        t2, *_ = self.wmk(upload_dir=None)
        with self.assertRaises(UploadError):
            t2.draft_upload_asset("logo.png")

    def test_folder_targets_need_allow_list_even_with_writes_off(self):
        t, *_ = self.wmk(writes_enabled=False)
        with self.assertRaises(TargetNotAllowed):
            t.draft_create_folder("x", "OTHER1")
        with self.assertRaises(TargetNotAllowed):
            t.draft_move_item("I1", "OTHER1")
        t, *_ = self.wmk(write_allowed_folder_ids=[F1])
        with self.assertRaises(TargetNotAllowed):
            t.draft_create_folder("x", "root")          # root must be listed explicitly
        t, *_ = self.wmk(write_allowed_folder_ids=[])
        with self.assertRaises(TargetNotAllowed):
            t.draft_move_item("I1", F1)

    def test_folder_and_move_validation(self):
        t, *_ = self.wmk()
        for kw in ({"name": "  ", "parent_id": F1}, {"name": "x" * 101, "parent_id": F1}, {"name": "a\x00b", "parent_id": F1}):
            with self.assertRaises(ValueError):
                t.draft_create_folder(**kw)
        for item in ("a/b", "", "x" * 51):
            with self.assertRaises(ValueError):
                t.draft_move_item(item, F1)

    def test_show_discard_unknown_expired(self):
        t, _tr, _s, _g, clock = self.wmk()
        d = t.draft_create_folder("x", F1)
        self.assertEqual(t.show_draft(d["draft_id"])["payload"], d["payload"])
        self.assertEqual(t.discard_draft(d["draft_id"]), {"discarded": True})
        self.assertEqual(t.discard_draft(d["draft_id"]), {"discarded": False})
        with self.assertRaises(DraftNotFound):
            t.show_draft(d["draft_id"])
        for bad in ("drf_zzz", "", None, "../x", 5):
            with self.assertRaises(DraftNotFound):
                t.show_draft(bad)
        d = t.draft_create_folder("x", F1)
        clock.t += 3601
        with self.assertRaises(DraftStateError):
            t.show_draft(d["draft_id"])

    def test_draft_limit(self):
        t, *_ = self.wmk()
        for _i in range(100):
            t.draft_create_folder("x", F1)
        with self.assertRaises(DraftStateError):
            t.draft_create_folder("x", F1)


class TestApplyGuards(Base):
    def test_off_by_default_even_with_valid_token(self):
        t, tr, _s, gate, _c = self.wmk(writes_enabled=False)
        d = t.draft_create_folder("x", F1)
        tok = self.approve(gate, d)
        with self.assertRaises(WritesDisabled):
            t.apply_draft(d["draft_id"], tok)
        self.assertEqual(tr.calls, [])
        self.assertIn(tok, gate._grants)                       # not consumed

    def test_integration_disabled(self):
        t, *_ = self.wmk()
        d = t.draft_create_folder("x", F1)
        t.cfg.enabled = False
        with self.assertRaises(FeatureDisabled):
            t.apply_draft(d["draft_id"], "x")

    def test_no_approver_refuses(self):
        t, tr, *_ = self.wmk(approver=None)
        d = t.draft_create_folder("x", F1)
        with self.assertRaises(ApprovalRequired):
            t.apply_draft(d["draft_id"], "anything")
        self.assertEqual(tr.calls, [])

    def test_only_literal_true_approves(self):
        for val in ("yes", "True", 1, [1], {"ok": 1}, object(), None, False, 0, ""):
            t, tr, *_ = self.wmk(approver=lambda *a, v=val: v)
            d = t.draft_create_folder("x", F1)
            with self.assertRaises(ApprovalRequired, msg=repr(val)):
                t.apply_draft(d["draft_id"], "tok")
            self.assertEqual(tr.calls, [])

    def test_literal_true_approves(self):
        t, tr, *_ = self.wmk([FOLDER_OK], approver=lambda *a: True)
        d = t.draft_create_folder("x", F1)
        self.assertTrue(t.apply_draft(d["draft_id"], "tok")["ok"])

    def test_approver_exception_refuses(self):
        def boom(*a):
            raise RuntimeError("leaks " + FAKE_TOKEN)
        t, tr, *_ = self.wmk(approver=boom)
        d = t.draft_create_folder("x", F1)
        with self.assertRaises(ApprovalRequired) as cm:
            t.apply_draft(d["draft_id"], "tok")
        self.assertNotIn(FAKE_TOKEN, str(cm.exception))
        self.assertEqual(tr.calls, [])

    def test_missing_or_garbage_token(self):
        t, tr, *_ = self.wmk()
        d = t.draft_create_folder("x", F1)
        for tok in (None, "", "appr_nope", 5):
            with self.assertRaises(ApprovalRequired):
                t.apply_draft(d["draft_id"], tok)
        self.assertEqual(tr.calls, [])

    def test_token_bound_to_draft(self):
        t, tr, _s, gate, _c = self.wmk([FOLDER_OK])
        d1, d2 = t.draft_create_folder("a", F1), t.draft_create_folder("b", F1)
        tok = self.approve(gate, d1)
        with self.assertRaises(ApprovalRequired):
            t.apply_draft(d2["draft_id"], tok)
        self.assertEqual(tr.calls, [])
        self.assertTrue(t.apply_draft(d1["draft_id"], tok)["ok"])     # mismatch did not consume it

    def test_token_bound_to_content_hash_and_action(self):
        t, tr, _s, gate, _c = self.wmk([FOLDER_OK])
        d = t.draft_create_folder("a", F1)
        with self.assertRaises(ApprovalRequired):
            t.apply_draft(d["draft_id"], gate.grant(d["draft_id"], "0" * 64, "apply_create_folder"))
        with self.assertRaises(ApprovalRequired):
            t.apply_draft(d["draft_id"], gate.grant(d["draft_id"], d["payload_sha256"], "apply_move_item"))
        self.assertEqual(tr.calls, [])
        self.assertTrue(t.apply_draft(d["draft_id"], self.approve(gate, d))["ok"])

    def test_token_expires_after_600s(self):
        t, tr, _s, gate, clock = self.wmk([FOLDER_OK])
        d = t.draft_create_folder("a", F1)
        tok = self.approve(gate, d)
        clock.t += 601
        with self.assertRaises(ApprovalRequired):
            t.apply_draft(d["draft_id"], tok)
        self.assertEqual(tr.calls, [])
        d = t.draft_create_folder("a", F1)
        tok = self.approve(gate, d)
        clock.t += 599
        self.assertTrue(t.apply_draft(d["draft_id"], tok)["ok"])

    def test_token_single_use(self):
        t, tr, _s, gate, _c = self.wmk([FOLDER_OK, FOLDER_OK])
        d1, d2 = t.draft_create_folder("a", F1), t.draft_create_folder("a", F1)
        tok = gate.grant(d1["draft_id"])
        t.apply_draft(d1["draft_id"], tok)
        with self.assertRaises(DraftStateError):               # same draft, same action: done
            t.apply_draft(d1["draft_id"], tok)
        with self.assertRaises(ApprovalRequired):
            t.apply_draft(d2["draft_id"], tok)
        self.assertEqual(len(tr.calls), 1)

    def test_unknown_draft_and_unknown_kind(self):
        t, tr, _s, gate, _c = self.wmk()
        with self.assertRaises(DraftNotFound):
            t.apply_draft("drf_000000000000", "x")
        d = t.draft_create_folder("a", F1)
        t.drafts.get(d["draft_id"]).kind = "delete_everything"
        with self.assertRaises(DraftStateError):
            t.apply_draft(d["draft_id"], gate.grant(d["draft_id"]))
        self.assertEqual(tr.calls, [])

    def test_allow_list_rechecked_at_apply_and_approval_kept(self):
        t, tr, _s, gate, _c = self.wmk([FOLDER_OK])
        d = t.draft_create_folder("a", F1)
        tok = self.approve(gate, d)
        t.cfg.write_allowed_folder_ids = frozenset()
        with self.assertRaises(TargetNotAllowed):
            t.apply_draft(d["draft_id"], tok)
        self.assertEqual(tr.calls, [])
        self.assertIn(tok, gate._grants)

    def test_tampered_payload_target_is_caught(self):
        t, tr, _s, gate, _c = self.wmk()
        d = t.draft_move_item("ITEM1", F1)
        t.drafts.get(d["draft_id"]).payload["body"]["to_folder_id"] = "SOMEWHERE9"
        with self.assertRaises(TargetNotAllowed):
            t.apply_draft(d["draft_id"], gate.grant(d["draft_id"]))
        self.assertEqual(tr.calls, [])
        d = t.draft_autofill(BT, {"a": "b"})
        t.drafts.get(d["draft_id"]).payload["body"]["brand_template_id"] = "OTHERT1"
        with self.assertRaises(TargetNotAllowed):
            t.apply_draft(d["draft_id"], gate.grant(d["draft_id"]))

    def test_sending_state_blocks_parallel_apply(self):
        t, tr, _s, gate, _c = self.wmk()
        d = t.draft_create_folder("a", F1)
        t.drafts.get(d["draft_id"]).state["apply_create_folder"] = "sending"
        with self.assertRaises(DraftStateError):
            t.apply_draft(d["draft_id"], gate.grant(d["draft_id"]))
        self.assertEqual(tr.calls, [])


class TestApplySuccess(Base):
    def test_create_folder(self):
        t, tr, _s, gate, _c = self.wmk([FOLDER_OK])
        d = t.draft_create_folder(" Brand ", F1)
        out = t.apply_draft(d["draft_id"], self.approve(gate, d))
        c = tr.calls[0]
        self.assertEqual((c["method"], c["url"]), ("POST", "https://api.canva.com/rest/v1/folders"))
        self.assertEqual(c["body"], {"name": "Brand", "parent_folder_id": F1})
        self.assertEqual(out["folder"]["id"], F2)
        self.assertTrue(out["untrusted"] and out["ok"])
        self.assertEqual(t.show_draft(d["draft_id"])["state"], {"apply_create_folder": "done"})

    def test_move_item_to_root(self):
        t, tr, _s, gate, _c = self.wmk([ok({})])
        d = t.draft_move_item("ITEM1", "root")
        t.apply_draft(d["draft_id"], self.approve(gate, d))
        self.assertEqual(tr.calls[0]["url"], "https://api.canva.com/rest/v1/folders/move")
        self.assertEqual(tr.calls[0]["body"], {"item_id": "ITEM1", "to_folder_id": "root"})

    def test_create_design(self):
        t, tr, _s, gate, _c = self.wmk([ok({"design": design("NEWD1", "Doc")})])
        d = t.draft_create_design("doc", title="Doc")
        out = t.apply_draft(d["draft_id"], self.approve(gate, d))
        self.assertEqual(tr.calls[0]["body"], {"design_type": {"type": "preset", "name": "doc"}, "title": "Doc"})
        self.assertEqual(out["design"]["id"], "NEWD1")

    def test_autofill_polls_job(self):
        script = [ok({"job": {"id": "AFJOB1", "status": "in_progress"}}),
                  ok({"job": {"id": "AFJOB1", "status": "in_progress"}}),
                  ok({"job": {"id": "AFJOB1", "status": "success", "result": {"type": "create_design", "design": design("OUT1")}}})]
        t, tr, sleeps, gate, _c = self.wmk(script)
        d = t.draft_autofill(BT, {"Title": "Hello"}, title="Out")
        out = t.apply_draft(d["draft_id"], self.approve(gate, d))
        self.assertEqual([c["method"] for c in tr.calls], ["POST", "GET", "GET"])
        self.assertEqual(tr.calls[0]["body"], {"brand_template_id": BT, "data": {"Title": {"type": "text", "text": "Hello"}}, "title": "Out"})
        self.assertTrue(tr.calls[2]["url"].endswith("/v1/autofills/AFJOB1"))
        self.assertEqual(out["job"]["design"]["id"], "OUT1")
        self.assertEqual(len(sleeps), 1)

    def test_upload_asset_sends_raw_bytes_and_metadata(self):
        script = [ok({"job": {"id": "UPJOB1", "status": "in_progress"}}),
                  ok({"job": {"id": "UPJOB1", "status": "success", "asset": {"id": "AS9", "name": "logo"}}})]
        t, tr, _s, gate, _c = self.wmk(script)
        d = t.draft_upload_asset("logo.png", name="Logo \u00e9")
        out = t.apply_draft(d["draft_id"], self.approve(gate, d))
        c = tr.calls[0]
        self.assertEqual(c["raw"], self.png)
        self.assertEqual(c["headers"]["Content-Type"], "application/octet-stream")
        meta = json.loads(c["headers"]["Asset-Upload-Metadata"])
        self.assertEqual(base64.b64decode(meta["name_base64"]).decode("utf-8"), "Logo \u00e9")
        self.assertEqual(out["job"]["asset"]["id"], "AS9")
        self.assertEqual(c["headers"]["Authorization"], "Bearer " + FAKE_TOKEN)

    def test_outputs_never_contain_token_or_approval(self):
        t, _tr, _s, gate, _c = self.wmk([FOLDER_OK])
        d = t.draft_create_folder("a", F1)
        tok = self.approve(gate, d)
        out = json.dumps(t.apply_draft(d["draft_id"], tok)) + json.dumps(t.show_draft(d["draft_id"]))
        self.assertNotIn(FAKE_TOKEN, out)
        self.assertNotIn(tok, out)


class TestUploadChanges(Base):
    def test_file_changed_after_draft_is_refused_without_consuming_approval(self):
        t, tr, _s, gate, _c = self.wmk()
        d = t.draft_upload_asset("logo.png")
        tok = self.approve(gate, d)
        writeb(os.path.join(self.up, "logo.png"), b"\x89PNG-DIFFERENT")
        with self.assertRaises(DraftStateError):
            t.apply_draft(d["draft_id"], tok)
        self.assertEqual(tr.calls, [])
        self.assertIn(tok, gate._grants)

    def test_file_removed_or_swapped_for_symlink(self):
        t, tr, _s, gate, _c = self.wmk()
        d = t.draft_upload_asset("logo.png")
        os.unlink(os.path.join(self.up, "logo.png"))
        with self.assertRaises(UploadError):
            t.apply_draft(d["draft_id"], gate.grant(d["draft_id"]))
        os.symlink("/etc/hostname", os.path.join(self.up, "logo.png"))
        with self.assertRaises(UploadError):
            t.apply_draft(d["draft_id"], gate.grant(d["draft_id"]))
        self.assertEqual(tr.calls, [])


class TestFailureStates(Base):
    def test_5xx_on_write_is_unknown_and_never_retried(self):
        t, tr, _s, gate, _c = self.wmk([err(500), FOLDER_OK])
        d = t.draft_create_folder("a", F1)
        with self.assertRaises(ServerError) as cm:
            t.apply_draft(d["draft_id"], self.approve(gate, d))
        self.assertTrue(cm.exception.uncertain)
        self.assertEqual(t.show_draft(d["draft_id"])["state"]["apply_create_folder"], "unknown")
        with self.assertRaises(DraftStateError):
            t.apply_draft(d["draft_id"], self.approve(gate, d))        # even with a fresh approval
        self.assertEqual(len(tr.calls), 1)

    def test_transport_error_on_write_is_unknown(self):
        t, tr, _s, gate, _c = self.wmk([TransportError("x"), FOLDER_OK])
        d = t.draft_create_folder("a", F1)
        with self.assertRaises(TransportError):
            t.apply_draft(d["draft_id"], self.approve(gate, d))
        self.assertEqual(t.show_draft(d["draft_id"])["state"]["apply_create_folder"], "unknown")
        self.assertEqual(len(tr.calls), 1)

    def test_400_is_failed_and_retry_needs_new_approval(self):
        t, tr, _s, gate, _c = self.wmk([err(400, "bad_name"), FOLDER_OK])
        d = t.draft_create_folder("a", F1)
        tok = self.approve(gate, d)
        with self.assertRaises(Exception):
            t.apply_draft(d["draft_id"], tok)
        self.assertEqual(t.show_draft(d["draft_id"])["state"]["apply_create_folder"], "failed")
        with self.assertRaises(ApprovalRequired):
            t.apply_draft(d["draft_id"], tok)                          # old token is spent
        self.assertTrue(t.apply_draft(d["draft_id"], self.approve(gate, d))["ok"])
        self.assertEqual(len(tr.calls), 2)

    def test_429_retried_without_new_approval(self):
        t, tr, sleeps, gate, _c = self.wmk([err(429, headers={"Retry-After": "2"}), FOLDER_OK])
        d = t.draft_create_folder("a", F1)
        self.assertTrue(t.apply_draft(d["draft_id"], self.approve(gate, d))["ok"])
        self.assertEqual((len(tr.calls), sleeps), (2, [2.0]))

    def test_unreadable_success_response_is_unknown(self):
        t, _tr, _s, gate, _c = self.wmk([(200, {}, b"garbage")])
        d = t.draft_create_folder("a", F1)
        with self.assertRaises(ServerError):
            t.apply_draft(d["draft_id"], self.approve(gate, d))
        self.assertEqual(t.show_draft(d["draft_id"])["state"]["apply_create_folder"], "unknown")

    def test_autofill_poll_timeout_is_unknown_and_names_the_job(self):
        script = [ok({"job": {"id": "AFJOB1", "status": "in_progress"}})] + [ok({"job": {"id": "AFJOB1", "status": "in_progress"}})] * 200
        t, tr, _s, gate, _c = self.wmk(script, poll_timeout=5)
        d = t.draft_autofill(BT, {"a": "b"})
        with self.assertRaises(JobTimeout) as cm:
            t.apply_draft(d["draft_id"], self.approve(gate, d))
        self.assertEqual(cm.exception.job_id, "AFJOB1")
        self.assertTrue(cm.exception.uncertain)
        n = len(tr.calls)
        with self.assertRaises(DraftStateError) as cm2:
            t.apply_draft(d["draft_id"], self.approve(gate, d))
        self.assertIn("AFJOB1", str(cm2.exception))
        self.assertEqual(len(tr.calls), n)

    def test_autofill_job_failure_is_failed_state(self):
        script = [ok({"job": {"id": "AFJOB1", "status": "in_progress"}}),
                  ok({"job": {"id": "AFJOB1", "status": "failed", "error": {"code": "autofill_error", "message": "m"}}})]
        t, _tr, _s, gate, _c = self.wmk(script)
        d = t.draft_autofill(BT, {"a": "b"})
        with self.assertRaises(JobFailed):
            t.apply_draft(d["draft_id"], self.approve(gate, d))
        self.assertEqual(t.show_draft(d["draft_id"])["state"]["apply_autofill"], "failed")

    def test_job_without_usable_id_is_unknown(self):
        for bad in ({"job": {}}, {"job": {"id": "../x"}}, {}):
            t, _tr, _s, gate, _c = self.wmk([ok(bad)])
            d = t.draft_autofill(BT, {"a": "b"})
            with self.assertRaises(ServerError) as cm:
                t.apply_draft(d["draft_id"], self.approve(gate, d))
            self.assertTrue(cm.exception.uncertain)
            self.assertEqual(t.show_draft(d["draft_id"])["state"]["apply_autofill"], "unknown")


if __name__ == "__main__":
    unittest.main()
