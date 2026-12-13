import unittest

from tara_notion import (ApprovalRequired, DraftNotFound, DraftStateError, FeatureDisabled, NotionError, ServerError,
                         TargetNotAllowed, WritesDisabled)
from tests.helpers import DB, FAKE_TOKEN, P1, P2, err, make, ok


def drafted(**cfg):
    cfg.setdefault("writes_enabled", True)
    cfg.setdefault("write_allowed_ids", [P1, DB])
    return make(cfg.pop("script", [ok({"id": "new", "url": "https://n/new"})]), **cfg)


class TestDrafts(unittest.TestCase):
    def test_drafting_touches_no_network(self):
        tools, tr, *_ = drafted()
        d1 = tools.draft_create_page(P1, "page", "T", text="# a\nb")
        d2 = tools.draft_append_blocks(P1, "hello")
        d3 = tools.draft_update_properties(P1, {"Done": {"type": "checkbox", "value": True}})
        self.assertEqual(tr.calls, [])
        self.assertTrue(all(d["draft_id"].startswith("drf_") and "Local draft" in d["note"] for d in (d1, d2, d3)))
        self.assertEqual(d1["payload"]["parent"], {"page_id": P1})

    def test_database_parent_uses_title_property(self):
        tools, *_ = drafted()
        d = tools.draft_create_page(DB, "database", "Row", properties={"N": {"type": "number", "value": 1}}, title_property="Task")
        self.assertEqual(set(d["payload"]["properties"]), {"Task", "N"})
        self.assertEqual(d["payload"]["parent"], {"database_id": DB})

    def test_drafts_need_write_allow_list_even_when_writes_off(self):
        tools, *_ = make([], write_allowed_ids=[P1])
        with self.assertRaises(TargetNotAllowed):
            tools.draft_append_blocks(P2, "x")
        tools, *_ = make([])
        with self.assertRaises(TargetNotAllowed):
            tools.draft_append_blocks(P1, "x")

    def test_draft_validation(self):
        tools, *_ = drafted()
        with self.assertRaises(ValueError):
            tools.draft_create_page(P1, "workspace", "T")
        with self.assertRaises(ValueError):
            tools.draft_create_page(P1, "page", "  ")
        with self.assertRaises(ValueError):
            tools.draft_append_blocks(P1, "   ")
        with self.assertRaises(ValueError):
            tools.draft_update_properties(P1, {"a": {"type": "formula", "value": 1}})

    def test_show_and_discard(self):
        tools, *_ = drafted()
        d = tools.draft_append_blocks(P1, "x")
        self.assertEqual(tools.show_draft(d["draft_id"])["payload_sha256"], d["payload_sha256"])
        self.assertEqual(tools.discard_draft(d["draft_id"]), {"discarded": True})
        with self.assertRaises(DraftNotFound):
            tools.show_draft(d["draft_id"])
        with self.assertRaises(DraftNotFound):
            tools.show_draft("../etc")

    def test_draft_expires(self):
        tools, tr, sl, gate, clock = drafted()
        d = tools.draft_append_blocks(P1, "x")
        clock.t += 3601
        with self.assertRaises(DraftStateError):
            tools.show_draft(d["draft_id"])


class TestApply(unittest.TestCase):
    def test_disabled_by_default(self):
        tools, tr, sl, gate, clock = make([], write_allowed_ids=[P1])
        d = tools.draft_append_blocks(P1, "x")
        tok = gate.grant(d["draft_id"])
        with self.assertRaises(WritesDisabled):
            tools.apply_draft(d["draft_id"], tok)
        self.assertEqual(tr.calls, [])
        self.assertIn(tok, gate._grants)         # token not consumed

    def test_feature_disabled_blocks_apply(self):
        tools, tr, *_ = drafted()
        d = tools.draft_append_blocks(P1, "x")
        tools.cfg.enabled = False
        with self.assertRaises(FeatureDisabled):
            tools.apply_draft(d["draft_id"], "x")

    def test_writes_enabled_must_be_true(self):
        tools, *_ = make([], writes_enabled="yes", write_allowed_ids=[P1])
        self.assertIs(tools.cfg.writes_enabled, False)

    def test_no_token_refused(self):
        tools, tr, *_ = drafted()
        d = tools.draft_append_blocks(P1, "x")
        for tok in (None, "", "appr_nope", 1, True):
            with self.assertRaises(ApprovalRequired):
                tools.apply_draft(d["draft_id"], tok)
        self.assertEqual(tr.calls, [])

    def test_no_approver_refused(self):
        tools, tr, *_ = drafted(approver=None)
        d = tools.draft_append_blocks(P1, "x")
        with self.assertRaises(ApprovalRequired):
            tools.apply_draft(d["draft_id"], "anything")

    def test_only_literal_true_approves(self):
        for val in (1, "yes", [1], object()):
            tools, tr, *_ = drafted(approver=lambda *a, v=val: v)
            d = tools.draft_append_blocks(P1, "x")
            with self.assertRaises(ApprovalRequired):
                tools.apply_draft(d["draft_id"], "t")
            self.assertEqual(tr.calls, [])
        tools, tr, *_ = drafted(approver=lambda *a: True)
        d = tools.draft_append_blocks(P1, "x")
        tools.apply_draft(d["draft_id"], "t")
        self.assertEqual(len(tr.calls), 1)

    def test_approver_exception_refused(self):
        def boom(*a):
            raise RuntimeError(FAKE_TOKEN)
        tools, tr, *_ = drafted(approver=boom)
        d = tools.draft_append_blocks(P1, "x")
        with self.assertRaises(ApprovalRequired) as c:
            tools.apply_draft(d["draft_id"], "t")
        self.assertNotIn(FAKE_TOKEN, str(c.exception))

    def test_apply_create_page(self):
        tools, tr, sl, gate, clock = drafted()
        d = tools.draft_create_page(P1, "page", "Title", text="body")
        r = tools.apply_draft(d["draft_id"], gate.grant(d["draft_id"], d["payload_sha256"], "apply_create_page"))
        self.assertEqual(r, {"ok": True, "action": "apply_create_page", "id": "new", "url": "https://n/new"})
        c = tr.calls[0]
        self.assertEqual((c["method"], c["url"]), ("POST", "https://api.notion.com/v1/pages"))
        self.assertEqual(c["body"]["parent"], {"page_id": P1})
        self.assertEqual(c["body"]["children"][0]["paragraph"]["rich_text"][0]["text"]["content"], "body")

    def test_apply_append_and_update(self):
        tools, tr, sl, gate, clock = drafted(script=[ok({"id": "a"}), ok({"id": "b"})])
        d = tools.draft_append_blocks(P1, "more")
        tools.apply_draft(d["draft_id"], gate.grant(d["draft_id"]))
        d = tools.draft_update_properties(P1, {"Done": {"type": "checkbox", "value": True}})
        tools.apply_draft(d["draft_id"], gate.grant(d["draft_id"]))
        self.assertEqual([(c["method"], c["url"].split("/v1")[1]) for c in tr.calls],
                         [("PATCH", "/blocks/%s/children" % P1), ("PATCH", "/pages/" + P1)])
        self.assertEqual(tr.calls[1]["body"], {"properties": {"Done": {"checkbox": True}}})

    def test_token_single_use_and_no_double_apply(self):
        tools, tr, sl, gate, clock = drafted(script=[ok({"id": "a"}), ok({"id": "a"})])
        d = tools.draft_append_blocks(P1, "x")
        tok = gate.grant(d["draft_id"])
        tools.apply_draft(d["draft_id"], tok)
        with self.assertRaises(DraftStateError):
            tools.apply_draft(d["draft_id"], gate.grant(d["draft_id"]))
        self.assertEqual(len(tr.calls), 1)

    def test_token_expires_after_600s(self):
        tools, tr, sl, gate, clock = drafted()
        d = tools.draft_append_blocks(P1, "x")
        tok = gate.grant(d["draft_id"])
        clock.t += 601
        with self.assertRaises(ApprovalRequired):
            tools.apply_draft(d["draft_id"], tok)
        self.assertEqual(tr.calls, [])
        tok = gate.grant(d["draft_id"])
        clock.t += 599
        tools.apply_draft(d["draft_id"], tok)

    def test_token_bound_to_draft_content_and_action(self):
        tools, tr, sl, gate, clock = drafted(script=[ok({"id": "a"})])
        d1 = tools.draft_append_blocks(P1, "one")
        d2 = tools.draft_append_blocks(P1, "two")
        tok = gate.grant(d1["draft_id"], d1["payload_sha256"], "apply_append_blocks")
        with self.assertRaises(ApprovalRequired):
            tools.apply_draft(d2["draft_id"], tok)            # other draft
        wrong = gate.grant(d1["draft_id"], "0" * 64)
        with self.assertRaises(ApprovalRequired):
            tools.apply_draft(d1["draft_id"], wrong)          # other content hash
        wrong = gate.grant(d1["draft_id"], None, "apply_create_page")
        with self.assertRaises(ApprovalRequired):
            tools.apply_draft(d1["draft_id"], wrong)          # other action
        self.assertEqual(tr.calls, [])
        tools.apply_draft(d1["draft_id"], tok)                # right token was not consumed by mismatches

    def test_write_allow_list_rechecked_at_apply(self):
        tools, tr, sl, gate, clock = drafted()
        d = tools.draft_append_blocks(P1, "x")
        tools.cfg.write_allowed_ids = frozenset()
        tok = gate.grant(d["draft_id"])
        with self.assertRaises(TargetNotAllowed):
            tools.apply_draft(d["draft_id"], tok)
        self.assertIn(tok, gate._grants)

    def test_failed_write_needs_new_approval_unknown_never_retried(self):
        tools, tr, sl, gate, clock = drafted(script=[err(400, "validation_error"), ok({"id": "a"})])
        d = tools.draft_append_blocks(P1, "x")
        with self.assertRaises(NotionError):
            tools.apply_draft(d["draft_id"], gate.grant(d["draft_id"]))
        with self.assertRaises(ApprovalRequired):
            tools.apply_draft(d["draft_id"], "old-token")
        tools.apply_draft(d["draft_id"], gate.grant(d["draft_id"]))        # retry with NEW approval
        tools, tr, sl, gate, clock = drafted(script=[err(500)])
        d = tools.draft_append_blocks(P1, "x")
        with self.assertRaises(ServerError):
            tools.apply_draft(d["draft_id"], gate.grant(d["draft_id"]))
        with self.assertRaises(DraftStateError):
            tools.apply_draft(d["draft_id"], gate.grant(d["draft_id"]))
        self.assertEqual(len(tr.calls), 1)

    def test_default_config_cannot_write_via_http_layer(self):
        tools, tr, *_ = make([])
        from tara_notion import DisallowedRequest
        with self.assertRaises(DisallowedRequest):
            tools.http.request("PATCH", "/v1/pages/" + P1, body={"archived": True})
        with self.assertRaises(DisallowedRequest):
            tools.http.request("DELETE", "/v1/blocks/" + P1)
        self.assertEqual(tr.calls, [])


if __name__ == "__main__":
    unittest.main()
