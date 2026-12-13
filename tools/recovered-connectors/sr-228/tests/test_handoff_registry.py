import unittest

from tara_granola import ApprovalGate, call_tool
from tara_granola.errors import (ApprovalRequired, ConsentRequired, Disabled, DraftNotFound, DraftStateError,
                                 HandoffFailed, HandoffNotAllowed, NotFound)
from tests.helpers import CONSENT, MD, NO_HANDOFF, Base, FakeSender


class HandoffBase(Base):
    def setup_g(self, **kw):
        self.sender = kw.pop("sender", None) or FakeSender()
        kw.setdefault("writes_enabled", True)
        kw.setdefault("handoff_targets", ("tasks", "crm"))
        self.g, self.clock = self.make(sender=self.sender, **kw)
        self.mid = self.imported(self.g)
        return self.g

    def draft(self, **kw):
        kw.setdefault("target", "tasks")
        return self.g.handoffs.propose(self.mid, **kw)["content"]

    def token(self, d):
        return self.g.gate.grant(d["draft_id"], d["payload_sha256"], "handoff")


class DraftTests(HandoffBase):
    def test_draft_sends_nothing(self):
        self.setup_g()
        d = self.draft()
        self.assertEqual(self.sender.calls, [])
        self.assertEqual((d["payload"]["target"], d["payload"]["origin"], d["state"]), ("tasks", "granola", {}))
        self.assertTrue(d["payload"]["untrusted_content"])

    def test_items_selection(self):
        self.setup_g()
        n = len(self.draft()["payload"]["items"])
        self.assertEqual(len(self.draft(items=[0])["payload"]["items"]), 1)
        self.assertEqual(n, 3)
        for bad in ([5], [-1], ["0"], [True], "0", [1.0]):
            with self.assertRaises(ValueError, msg=repr(bad)):
                self.draft(items=bad)

    def test_needs_allow_handoff_consent(self):
        self.g, _ = self.make(handoff_targets=("tasks",))
        mid = self.imported(self.g, consent=NO_HANDOFF)
        with self.assertRaises(ConsentRequired):
            self.g.handoffs.propose(mid, "tasks")

    def test_target_allow_list(self):
        self.setup_g()
        for t in ("slack", "", None, "Tasks"):
            with self.assertRaises(HandoffNotAllowed):
                self.draft(target=t)

    def test_no_items(self):
        self.g, _ = self.make({"q.md": "# Q\nnothing to do here\n"}, handoff_targets=("tasks",))
        mid = self.imported(self.g, ref="d0/q.md")
        with self.assertRaises(NotFound):
            self.g.handoffs.propose(mid, "tasks")

    def test_pii_redacted_by_default(self):
        self.g, _ = self.make({"q.md": "# Q with a@b.com\n- [ ] Call 555-123-4567 about it (owner: ann@example.com)\n"},
                              handoff_targets=("tasks",))
        mid = self.imported(self.g, ref="d0/q.md")
        p = self.g.handoffs.propose(mid, "tasks")["content"]["payload"]
        flat = str(p)
        for bad in ("a@b.com", "555-123-4567", "ann@example.com"):
            self.assertNotIn(bad, flat)
        raw = self.g.handoffs.propose(mid, "tasks", redact_pii_flag=False)["content"]["payload"]
        self.assertIn("555-123-4567", str(raw))

    def test_show_discard(self):
        self.setup_g()
        d = self.draft()
        self.assertEqual(self.g.handoffs.show(d["draft_id"])["content"]["payload_sha256"], d["payload_sha256"])
        self.assertEqual(self.g.handoffs.discard(d["draft_id"]), {"discarded": True})
        with self.assertRaises(DraftNotFound):
            self.g.handoffs.show(d["draft_id"])


class ApplyTests(HandoffBase):
    def test_writes_off_by_default(self):
        self.setup_g(writes_enabled=False)
        d = self.draft()
        with self.assertRaises(Disabled):
            self.g.handoffs.apply(d["draft_id"], self.token(d))
        self.assertEqual(self.sender.calls, [])

    def test_no_sender(self):
        self.g, _ = self.make(writes_enabled=True, handoff_targets=("tasks",))
        mid = self.imported(self.g)
        d = self.g.handoffs.propose(mid, "tasks")["content"]
        with self.assertRaises(HandoffNotAllowed):
            self.g.handoffs.apply(d["draft_id"], self.token(d))

    def test_happy_path_once(self):
        self.setup_g()
        d = self.draft()
        r = self.g.handoffs.apply(d["draft_id"], self.token(d))
        self.assertEqual((r["state"], r["target"], r["items"]), ("done", "tasks", 3))
        self.assertEqual(len(self.sender.calls), 1)
        self.assertEqual(self.sender.calls[0][0], "tasks")
        self.assertEqual(self.sender.calls[0][1]["items"], d["payload"]["items"])
        with self.assertRaises(DraftStateError):
            self.g.handoffs.apply(d["draft_id"], self.token(d))
        self.assertEqual(len(self.sender.calls), 1)

    def test_missing_or_wrong_approval(self):
        self.setup_g()
        d = self.draft()
        for bad in (None, "", "appr_nope", 5, True):
            with self.assertRaises(ApprovalRequired, msg=repr(bad)):
                self.g.handoffs.apply(d["draft_id"], bad)
        self.assertEqual(self.sender.calls, [])

    def test_token_bound_to_draft(self):
        self.setup_g()
        d1, d2 = self.draft(), self.draft(items=[0])
        with self.assertRaises(ApprovalRequired):
            self.g.handoffs.apply(d2["draft_id"], self.token(d1))
        self.assertEqual(self.sender.calls, [])

    def test_token_bound_to_content_hash(self):
        self.setup_g()
        d = self.draft()
        tok = self.g.gate.grant(d["draft_id"], "0" * 64, "handoff")
        with self.assertRaises(ApprovalRequired):
            self.g.handoffs.apply(d["draft_id"], tok)

    def test_token_expires(self):
        self.setup_g()
        d = self.draft()
        tok = self.token(d)
        self.clock.advance(601)
        with self.assertRaises(ApprovalRequired):
            self.g.handoffs.apply(d["draft_id"], tok)

    def test_token_not_reusable_after_success_on_new_draft(self):
        self.setup_g()
        d = self.draft()
        tok = self.token(d)
        self.g.handoffs.apply(d["draft_id"], tok)
        d2 = self.draft()
        with self.assertRaises(ApprovalRequired):
            self.g.handoffs.apply(d2["draft_id"], tok)

    def test_only_literal_true_approves(self):
        for val in (1, "yes", "True", {"ok": 1}, [1], None, 1.0):
            self.setup_g(approver=lambda i, a, p, v=val: v)
            d = self.draft()
            with self.assertRaises(ApprovalRequired, msg=repr(val)):
                self.g.handoffs.apply(d["draft_id"], "anything")
        self.assertEqual(self.sender.calls, [])
        self.setup_g(approver=lambda i, a, p: True)
        d = self.draft()
        self.assertEqual(self.g.handoffs.apply(d["draft_id"], "x")["state"], "done")

    def test_approver_exception_is_a_refusal(self):
        def boom(i, a, p):
            raise RuntimeError("secret internals")
        self.setup_g(approver=boom)
        d = self.draft()
        with self.assertRaises(ApprovalRequired) as cm:
            self.g.handoffs.apply(d["draft_id"], "x")
        self.assertNotIn("secret internals", str(cm.exception))

    def test_sender_failure_is_unknown_and_never_retried(self):
        self.setup_g(sender=FakeSender(fail=RuntimeError("boom token=abc123456789")))
        d = self.draft()
        with self.assertRaises(HandoffFailed) as cm:
            self.g.handoffs.apply(d["draft_id"], self.token(d))
        self.assertNotIn("abc123456789", str(cm.exception))
        self.assertEqual(self.g.handoffs.show(d["draft_id"])["content"]["state"], {"handoff": "unknown"})
        with self.assertRaises(DraftStateError):
            self.g.handoffs.apply(d["draft_id"], self.token(d))
        self.assertEqual(len(self.sender.calls), 1)

    def test_sender_refusal(self):
        self.setup_g(sender=FakeSender(result=False))
        d = self.draft()
        with self.assertRaises(HandoffFailed):
            self.g.handoffs.apply(d["draft_id"], self.token(d))

    def test_meeting_expired_before_apply(self):
        self.setup_g(draft_ttl=40 * 86400)
        d = self.draft()
        tok = self.token(d)
        self.clock.advance(31 * 86400)
        with self.assertRaises(NotFound):
            self.g.handoffs.apply(d["draft_id"], tok)
        self.assertEqual(self.sender.calls, [])

    def test_draft_expires(self):
        self.setup_g()
        d = self.draft()
        self.clock.advance(3601)
        with self.assertRaises(DraftStateError):
            self.g.handoffs.apply(d["draft_id"], "x")

    def test_sender_gets_a_copy(self):
        def mutate(target, handoff):
            handoff["items"].clear()
            return True
        self.setup_g(sender=mutate)
        d = self.draft()
        self.g.handoffs.apply(d["draft_id"], self.token(d))
        self.assertEqual(len(self.g.handoffs.show(d["draft_id"])["content"]["payload"]["items"]), 3)

    def test_unknown_draft(self):
        self.setup_g()
        with self.assertRaises(DraftNotFound):
            self.g.handoffs.apply("drf_000000000000", "x")


class RegistryTests(HandoffBase):
    def test_tool_names_and_no_dangerous_tools(self):
        self.setup_g()
        names = set(self.g.registry)
        self.assertEqual(len(names), 14)
        self.assertTrue(all(n.startswith("granola_") for n in names))
        for bad in ("grant", "consent", "approve", "sql", "write", "send", "fetch", "mic"):
            self.assertFalse([n for n in names if bad in n], bad)

    def test_read_only_registry_has_no_apply(self):
        g, _ = self.make(include_apply=True)
        self.assertIn("granola_handoff_apply", g.registry)
        g2, _ = self.make(include_apply=False)
        self.assertNotIn("granola_handoff_apply", g2.registry)

    def test_schemas_closed_and_described(self):
        self.setup_g()
        for spec in self.g.registry.values():
            self.assertFalse(spec["inputSchema"]["additionalProperties"])
            self.assertTrue(spec["description"])

    def test_call_flow(self):
        self.setup_g()
        r = call_tool(self.g.registry, "granola_list_source")
        self.assertFalse(r["isError"])
        ref = r["result"]["content"]["meetings"][-1]["ref"]
        imp = call_tool(self.g.registry, "granola_import", {"ref": ref, "consent": CONSENT})
        mid = imp["result"]["content"]["meeting_id"]
        self.assertFalse(call_tool(self.g.registry, "granola_search", {"query": "launch"})["isError"])
        self.assertFalse(call_tool(self.g.registry, "granola_action_items", {"meeting_id": mid})["isError"])
        self.assertFalse(call_tool(self.g.registry, "granola_sr114_payload", {"meeting_id": mid, "consent": CONSENT})["isError"])

    def test_errors_are_structured(self):
        self.setup_g()
        r = call_tool(self.g.registry, "granola_import", {"ref": "d0/sync.md", "consent": {"granted": 1, "by": "x"}})
        self.assertEqual((r["isError"], r["error"]["type"]), (True, "consent_required"))
        self.assertEqual(call_tool(self.g.registry, "nope")["error"]["type"], "unknown_tool")
        self.assertEqual(call_tool(self.g.registry, "granola_get", {"meeting_id": "x", "bogus": 1})["error"]["type"], "invalid_arguments")
        self.assertEqual(call_tool(self.g.registry, "granola_get", {})["error"]["type"], "invalid_arguments")
        self.assertEqual(call_tool(self.g.registry, "granola_get", {"meeting_id": "gm_000000000000"})["error"]["type"], "not_found")

    def test_delete_needs_confirm(self):
        self.setup_g()
        for args in ({"meeting_id": self.mid}, {"meeting_id": self.mid, "confirm": False}, {"meeting_id": self.mid, "confirm": "true"}):
            self.assertEqual(call_tool(self.g.registry, "granola_delete", args)["error"]["type"], "invalid_arguments")
        self.assertTrue(call_tool(self.g.registry, "granola_delete", {"meeting_id": self.mid, "confirm": True})["result"]["deleted"])

    def test_handoff_via_registry_needs_human_token(self):
        self.setup_g()
        d = call_tool(self.g.registry, "granola_handoff_draft", {"meeting_id": self.mid, "target": "tasks"})["result"]["content"]
        r = call_tool(self.g.registry, "granola_handoff_apply", {"draft_id": d["draft_id"], "approval": "appr_madeupvalue123"})
        self.assertEqual(r["error"]["type"], "approval_required")
        ok = call_tool(self.g.registry, "granola_handoff_apply", {"draft_id": d["draft_id"], "approval": self.token(d)})
        self.assertEqual(ok["result"]["state"], "done")

    def test_status_tool(self):
        self.setup_g()
        self.assertTrue(call_tool(self.g.registry, "granola_status")["result"]["enabled"])

    def test_gate_is_reference_approval_gate(self):
        self.setup_g()
        self.assertIsInstance(self.g.gate, ApprovalGate)


if __name__ == "__main__":
    unittest.main()
