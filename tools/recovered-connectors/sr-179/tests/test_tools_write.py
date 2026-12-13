import threading
import unittest

from tara_crm import (ApprovalGate, ApprovalRequired, BadRequest, CrmConfig, CrmTools, DraftNotFound, DraftStateError,
                      FeatureDisabled, ServerError, SqliteProvider, TargetNotAllowed, Unsupported, WritesDisabled)
from tests.helpers import FAKE_TOKEN, Clock, StubProvider, err, make, ok, stub_tools
import sqlite3

IDS = {"deal": ["8"], "contact": ["3"], "company": ["4"]}


def drafted(**cfg):
    cfg.setdefault("writes_enabled", True)
    cfg.setdefault("write_allowed_ids", IDS)
    return make(cfg.pop("script", [ok({"id": "500"})]), **cfg)


class TestDrafts(unittest.TestCase):
    def test_drafting_touches_no_network(self):
        tools, tr, *_ = drafted()
        d1 = tools.draft_note("contact", "3", "called, wants a quote")
        d2 = tools.draft_deal_stage("8", "closedwon")
        self.assertEqual(tr.calls, [])
        for d in (d1, d2):
            self.assertTrue(d["draft_id"].startswith("drf_"))
            self.assertIn("nothing was sent", d["note"])
            self.assertEqual(len(d["payload_sha256"]), 64)
        self.assertEqual(d1["payload"], {"object_type": "contact", "object_id": "3", "body": "called, wants a quote"})
        self.assertEqual(d2["payload"], {"object_type": "deal", "object_id": "8", "stage": "closedwon"})

    def test_drafts_need_write_allow_list_even_when_writes_off(self):
        tools, *_ = make([], enabled=True)
        with self.assertRaises(TargetNotAllowed):
            tools.draft_note("contact", "3", "x")
        tools, *_ = make([], write_allowed_ids=IDS)
        tools.draft_note("contact", "3", "x")

    def test_draft_target_must_be_allow_listed(self):
        tools, *_ = drafted()
        for fn in (lambda: tools.draft_note("contact", "999", "x"), lambda: tools.draft_note("deal", "3", "x"),
                   lambda: tools.draft_deal_stage("9", "s1")):
            with self.assertRaises(TargetNotAllowed):
                fn()

    def test_draft_validation(self):
        tools, *_ = drafted(max_draft_note_chars=100)
        for fn in (lambda: tools.draft_note("note", "3", "x"), lambda: tools.draft_note("owner", "3", "x"),
                   lambda: tools.draft_note("contact", "3", ""), lambda: tools.draft_note("contact", "3", " \u200b "),
                   lambda: tools.draft_note("contact", "3", 5), lambda: tools.draft_note("contact", "3", "x" * 101),
                   lambda: tools.draft_note("contact", "../3", "x"), lambda: tools.draft_deal_stage("8", "a b"),
                   lambda: tools.draft_deal_stage("8", ""), lambda: tools.draft_deal_stage("8", None),
                   lambda: tools.draft_deal_stage("8", "ok", pipeline="bad pipe")):
            with self.assertRaises(ValueError):
                fn()

    def test_stage_allow_list(self):
        tools, *_ = drafted(write_allowed_stages=["closedwon", "closedlost"])
        tools.draft_deal_stage("8", "closedwon")
        with self.assertRaises(TargetNotAllowed):
            tools.draft_deal_stage("8", "appointmentscheduled")

    def test_note_text_is_cleaned(self):
        tools, *_ = drafted()
        d = tools.draft_note("deal", "8", "  hi\u202e there\u200b  ")
        self.assertEqual(d["payload"]["body"], "hi there")

    def test_show_and_discard(self):
        tools, *_ = drafted()
        d = tools.draft_note("deal", "8", "x")
        self.assertEqual(tools.show_draft(d["draft_id"])["payload"], d["payload"])
        self.assertEqual(tools.discard_draft(d["draft_id"]), {"discarded": True})
        self.assertEqual(tools.discard_draft(d["draft_id"]), {"discarded": False})
        with self.assertRaises(DraftNotFound):
            tools.show_draft(d["draft_id"])
        with self.assertRaises(DraftNotFound):
            tools.show_draft("../../etc/passwd")

    def test_draft_expires(self):
        tools, tr, sleeps, gate, clock = drafted(draft_ttl_seconds=100)
        d = tools.draft_note("deal", "8", "x")
        clock.t += 101
        with self.assertRaises(DraftStateError):
            tools.apply_draft(d["draft_id"], gate.grant(d["draft_id"]))
        self.assertEqual(tr.calls, [])

    def test_draft_store_cap(self):
        tools, *_ = drafted()
        for _ in range(100):
            tools.draft_note("deal", "8", "x")
        with self.assertRaises(DraftStateError):
            tools.draft_note("deal", "8", "x")


class TestApply(unittest.TestCase):
    def test_writes_disabled_by_default(self):
        tools, tr, _, gate, _ = make([], enabled=True, write_allowed_ids=IDS)
        d = tools.draft_note("deal", "8", "x")
        with self.assertRaises(WritesDisabled):
            tools.apply_draft(d["draft_id"], gate.grant(d["draft_id"]))
        self.assertEqual(tr.calls, [])

    def test_writes_flag_must_be_literal_true(self):
        tools, tr, _, gate, _ = make([], write_allowed_ids=IDS, writes_enabled="1")
        d = tools.draft_note("deal", "8", "x")
        with self.assertRaises(WritesDisabled):
            tools.apply_draft(d["draft_id"], gate.grant(d["draft_id"]))

    def test_disabled_integration_refuses(self):
        tools, tr, _, gate, _ = make([], enabled=False, writes_enabled=True, write_allowed_ids=IDS)
        with self.assertRaises(FeatureDisabled):
            tools.apply_draft("drf_000000000000", "x")

    def test_no_approver_or_missing_approval(self):
        tools, tr, *_ = drafted(approver=None)
        d = tools.draft_note("deal", "8", "x")
        with self.assertRaises(ApprovalRequired):
            tools.apply_draft(d["draft_id"], "appr_x")
        tools, tr, *_ = drafted()
        d = tools.draft_note("deal", "8", "x")
        for ap in (None, "", "appr_wrong", 5):
            with self.assertRaises(ApprovalRequired):
                tools.apply_draft(d["draft_id"], ap)
        self.assertEqual(tr.calls, [])

    def test_only_literal_true_approves(self):
        for val in ("yes", 1, "True", [True], {"ok": 1}):
            tools, tr, *_ = drafted(approver=lambda *a, v=val: v)
            d = tools.draft_note("deal", "8", "x")
            with self.assertRaises(ApprovalRequired, msg=repr(val)):
                tools.apply_draft(d["draft_id"], "anything")
            self.assertEqual(tr.calls, [])
        tools, tr, *_ = drafted(approver=lambda *a: True)
        d = tools.draft_note("deal", "8", "x")
        self.assertTrue(tools.apply_draft(d["draft_id"], "anything")["ok"])

    def test_approver_exception_refuses(self):
        def boom(*a):
            raise RuntimeError("secret " + FAKE_TOKEN)
        tools, tr, *_ = drafted(approver=boom)
        d = tools.draft_note("deal", "8", "x")
        with self.assertRaises(ApprovalRequired) as cm:
            tools.apply_draft(d["draft_id"], "a")
        self.assertNotIn(FAKE_TOKEN, str(cm.exception))
        self.assertEqual(tr.calls, [])

    def test_apply_note_end_to_end(self):
        tools, tr, _, gate, _ = drafted()
        d = tools.draft_note("contact", "3", "follow up Tuesday")
        out = tools.apply_draft(d["draft_id"], gate.grant(d["draft_id"]))
        self.assertEqual(out, {"ok": True, "action": "apply_add_note", "id": "500"})
        self.assertEqual(len(tr.calls), 1)
        self.assertEqual(tr.calls[0]["method"], "POST")
        self.assertEqual(tr.calls[0]["body"]["properties"]["hs_note_body"], "follow up Tuesday")

    def test_apply_stage_end_to_end(self):
        tools, tr, _, gate, _ = drafted(script=[ok({"id": "8"})])
        d = tools.draft_deal_stage("8", "closedwon")
        out = tools.apply_draft(d["draft_id"], gate.grant(d["draft_id"]))
        self.assertEqual(out["action"], "apply_update_deal_stage")
        self.assertEqual(tr.calls[0]["body"], {"properties": {"dealstage": "closedwon"}})

    def test_approval_is_single_use_and_action_done_once(self):
        tools, tr, _, gate, _ = drafted(script=[ok({"id": "1"}), ok({"id": "2"})])
        d = tools.draft_note("deal", "8", "x")
        tok = gate.grant(d["draft_id"])
        tools.apply_draft(d["draft_id"], tok)
        with self.assertRaises(DraftStateError):          # already done, even with a fresh approval
            tools.apply_draft(d["draft_id"], gate.grant(d["draft_id"]))
        self.assertEqual(len(tr.calls), 1)
        self.assertFalse(gate(d["draft_id"], tok, tools.show_draft(d["draft_id"])))

    def test_approval_expires_after_600s(self):
        tools, tr, _, gate, clock = drafted()
        d = tools.draft_note("deal", "8", "x")
        tok = gate.grant(d["draft_id"])
        clock.t += 601
        with self.assertRaises(ApprovalRequired):
            tools.apply_draft(d["draft_id"], tok)
        self.assertEqual(tr.calls, [])

    def test_approval_valid_just_before_expiry(self):
        tools, tr, _, gate, clock = drafted()
        d = tools.draft_note("deal", "8", "x")
        tok = gate.grant(d["draft_id"])
        clock.t += 599
        tools.apply_draft(d["draft_id"], tok)
        self.assertEqual(len(tr.calls), 1)

    def test_approval_bound_to_draft_and_not_consumed_by_mismatch(self):
        tools, tr, _, gate, _ = drafted(script=[ok({"id": "1"})])
        d1 = tools.draft_note("deal", "8", "one")
        d2 = tools.draft_note("deal", "8", "two")
        tok = gate.grant(d1["draft_id"])
        with self.assertRaises(ApprovalRequired):
            tools.apply_draft(d2["draft_id"], tok)
        self.assertEqual(tr.calls, [])
        tools.apply_draft(d1["draft_id"], tok)       # still valid for its own draft
        self.assertEqual(len(tr.calls), 1)

    def test_approval_bound_to_content_hash_and_action(self):
        tools, tr, _, gate, _ = drafted()
        d = tools.draft_note("deal", "8", "x")
        with self.assertRaises(ApprovalRequired):
            tools.apply_draft(d["draft_id"], gate.grant(d["draft_id"], payload_sha256="0" * 64))
        with self.assertRaises(ApprovalRequired):
            tools.apply_draft(d["draft_id"], gate.grant(d["draft_id"], action="apply_other"))
        tools.apply_draft(d["draft_id"], gate.grant(d["draft_id"], payload_sha256=d["payload_sha256"],
                                                    action="apply_add_note"))
        self.assertEqual(len(tr.calls), 1)

    def test_allow_list_rechecked_at_apply_time(self):
        tools, tr, _, gate, _ = drafted()
        d = tools.draft_note("deal", "8", "x")
        tools.cfg.write_allowed_ids["deal"] = frozenset()
        with self.assertRaises(TargetNotAllowed):
            tools.apply_draft(d["draft_id"], gate.grant(d["draft_id"]))
        self.assertEqual(tr.calls, [])

    def test_stage_allow_list_rechecked_at_apply_time(self):
        tools, tr, _, gate, _ = drafted(write_allowed_stages=["a"])
        d = tools.draft_deal_stage("8", "a")
        tools.cfg.write_allowed_stages = frozenset(["b"])
        with self.assertRaises(TargetNotAllowed):
            tools.apply_draft(d["draft_id"], gate.grant(d["draft_id"]))
        self.assertEqual(tr.calls, [])

    def test_5xx_marks_unknown_and_blocks_retry(self):
        tools, tr, _, gate, _ = drafted(script=[err(500), ok({"id": "1"})])
        d = tools.draft_note("deal", "8", "x")
        with self.assertRaises(ServerError):
            tools.apply_draft(d["draft_id"], gate.grant(d["draft_id"]))
        self.assertEqual(tools.show_draft(d["draft_id"])["state"], {"apply_add_note": "unknown"})
        with self.assertRaises(DraftStateError) as cm:
            tools.apply_draft(d["draft_id"], gate.grant(d["draft_id"]))
        self.assertIn("unknown", str(cm.exception))
        self.assertEqual(len(tr.calls), 1)

    def test_400_is_failed_and_retry_needs_new_approval(self):
        tools, tr, _, gate, _ = drafted(script=[err(400), ok({"id": "1"})])
        d = tools.draft_note("deal", "8", "x")
        tok = gate.grant(d["draft_id"])
        with self.assertRaises(BadRequest):
            tools.apply_draft(d["draft_id"], tok)
        self.assertEqual(tools.show_draft(d["draft_id"])["state"], {"apply_add_note": "failed"})
        with self.assertRaises(ApprovalRequired):        # the used token is gone
            tools.apply_draft(d["draft_id"], tok)
        tools.apply_draft(d["draft_id"], gate.grant(d["draft_id"]))
        self.assertEqual(len(tr.calls), 2)

    def test_unexpected_exception_marks_unknown(self):
        tools, *_ = drafted(approver=lambda *a: True)
        tools.provider.apply = lambda kind, payload: (_ for _ in ()).throw(RuntimeError("x"))
        d = tools.draft_note("deal", "8", "x")
        with self.assertRaises(RuntimeError):
            tools.apply_draft(d["draft_id"], "a")
        self.assertEqual(tools.show_draft(d["draft_id"])["state"], {"apply_add_note": "unknown"})

    def test_concurrent_apply_sends_once(self):
        tools, tr, _, gate, _ = drafted(approver=lambda *a: True, script=[ok({"id": "1"})] * 4)
        d = tools.draft_note("deal", "8", "x")
        results = []

        def run():
            try:
                tools.apply_draft(d["draft_id"], "a")
                results.append("ok")
            except DraftStateError:
                results.append("state")
        ts = [threading.Thread(target=run) for _ in range(4)]
        [t.start() for t in ts]
        [t.join() for t in ts]
        self.assertEqual(results.count("ok"), 1)
        self.assertEqual(len(tr.calls), 1)

    def test_read_only_adapter_cannot_apply(self):
        c = sqlite3.connect(":memory:")
        gate = ApprovalGate()
        cfg = CrmConfig(enabled=True, writes_enabled=True, approver=gate, write_allowed_ids=IDS)
        tools = CrmTools(cfg, SqliteProvider(conn=c))
        d = tools.draft_note("deal", "8", "x")
        with self.assertRaises(Unsupported):
            tools.apply_draft(d["draft_id"], gate.grant(d["draft_id"]))

    def test_stub_provider_receives_a_copy_of_payload(self):
        tools, p = stub_tools(writes_enabled=True, approver=lambda *a: True, write_allowed_ids=IDS)
        d = tools.draft_note("deal", "8", "x")
        tools.apply_draft(d["draft_id"], "a")
        p.applied[0][1]["body"] = "mutated"
        self.assertEqual(tools.show_draft(d["draft_id"])["payload"]["body"], "x")
