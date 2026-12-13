import json
import unittest

from tara_imessage import (ApprovalRequired, DraftNotFound, DraftStateError, PayloadError, RateLimited, ScriptError,
                           TargetNotAllowed, TransportError, WritesDisabled, send_hash)

from .helpers import ALICE, BOB, CAROL, NOW, STRANGER, TOKEN, Base, FakeRunner, FakeTransport, approve, make_stack, err


class DraftTests(Base):
    def test_draft_is_local_only(self):
        d = self.s.tools.draft_send(ALICE, "hello there")
        self.assertEqual(self.s.transport.calls, [])
        self.assertEqual(self.s.runner.calls, [])
        self.assertEqual(d["payload"]["to"], ALICE)
        self.assertEqual(d["payload"]["text"], "hello there")
        self.assertIn("send ", d["audit"])
        self.assertIn('"+15551230001"', d["audit"])
        self.assertRegex(d["draft_id"], r"^drf_[0-9a-f]{12}$")
        self.assertIn("Nothing was sent", d["note"])

    def test_normalises_recipient_and_text(self):
        d = self.s.tools.draft_send("+1 (555) 123-0001", "  hi \u200b")
        self.assertEqual((d["payload"]["to"], d["payload"]["text"]), (ALICE, "hi"))
        self.assertEqual(self.s.tools.draft_send("CAROL@Example.com", "x")["payload"]["to"], CAROL)

    def test_allow_list_enforced_at_draft_time(self):
        for to in (STRANGER, "evil@example.com"):
            with self.assertRaises(TargetNotAllowed):
                self.s.tools.draft_send(to, "x")
        for to in ("chat1", "", None, 5, "+1"):
            with self.assertRaises(PayloadError):
                self.s.tools.draft_send(to, "x")

    def test_text_validation(self):
        for t in ("", "  ", "a\u0000", "x" * 2001, None, 5):
            with self.assertRaises(PayloadError):
                self.s.tools.draft_send(ALICE, t)

    def test_show_and_discard(self):
        d = self.s.tools.draft_send(ALICE, "hi")
        self.assertEqual(self.s.tools.show_draft(d["draft_id"])["payload_sha256"], d["payload_sha256"])
        self.assertTrue(self.s.tools.discard_draft(d["draft_id"])["discarded"])
        self.assertFalse(self.s.tools.discard_draft(d["draft_id"])["discarded"])
        with self.assertRaises(DraftNotFound):
            self.s.tools.show_draft(d["draft_id"])

    def test_hash_changes_with_content(self):
        a = self.s.tools.draft_send(ALICE, "one")["payload_sha256"]
        b = self.s.tools.draft_send(ALICE, "two")["payload_sha256"]
        c = self.s.tools.draft_send(BOB, "one")["payload_sha256"]
        self.assertEqual(len({a, b, c}), 3)

    def test_expiry(self):
        d = self.s.tools.draft_send(ALICE, "hi")
        self.s.clock.advance(3601)
        with self.assertRaises(DraftStateError):
            self.s.tools.apply_draft(d["draft_id"], approve(self.s, d["draft_id"]) if False else "x")


class ApplyTests(Base):
    def draft(self, to=ALICE, text="hello"):
        return self.s.tools.draft_send(to, text)["draft_id"]

    def test_full_flow_sends_once(self):
        did = self.draft()
        r = self.s.tools.apply_draft(did, approve(self.s, did))
        self.assertTrue(r["sent"])
        self.assertEqual(r["to"], ALICE)
        self.assertEqual(r["state"], "handed_to_messages")
        self.assertEqual(len(self.s.runner.calls), 1)
        self.assertEqual(self.s.runner.calls[0][-2:], ["H:" + ALICE, "T:hello"])
        body = self.s.transport.calls[-1][2]
        self.assertEqual(body["draft_sha256"], send_hash(ALICE, "hello"))
        with self.assertRaises(DraftStateError):
            self.s.tools.apply_draft(did, approve(self.s, did))
        self.assertEqual(len(self.s.runner.calls), 1)

    def test_writes_off_by_default_on_client(self):
        s = make_stack(self, client_kw={"writes_enabled": False})
        did = s.tools.draft_send(ALICE, "hi")["draft_id"]
        with self.assertRaises(WritesDisabled):
            s.tools.apply_draft(did, approve(s, did))
        self.assertEqual(s.transport.calls, [])

    def test_writes_off_on_relay_even_if_client_on(self):
        s = make_stack(self, relay_kw={"writes_enabled": False})
        did = s.tools.draft_send(ALICE, "hi")["draft_id"]
        with self.assertRaises(WritesDisabled):
            s.tools.apply_draft(did, approve(s, did))
        self.assertEqual(s.runner.calls, [])
        self.assertEqual(s.tools.drafts.get(did).state["send"], "failed")

    def test_relay_allow_list_is_independent(self):
        s = make_stack(self, relay_kw={"allowed_handles": [BOB]})
        did = s.tools.draft_send(ALICE, "hi")["draft_id"]
        with self.assertRaises(TargetNotAllowed):
            s.tools.apply_draft(did, approve(s, did))
        self.assertEqual(s.runner.calls, [])

    def test_no_approver(self):
        s = make_stack(self, client_kw={"approver": None})
        did = s.tools.draft_send(ALICE, "hi")["draft_id"]
        with self.assertRaises(ApprovalRequired):
            s.tools.apply_draft(did, "anything")
        self.assertEqual(s.transport.calls, [])

    def test_approver_must_return_literal_true(self):
        for ret in (False, None, 1, "yes", "True", [1], object()):
            s = make_stack(self, client_kw={"approver": lambda d, a, p, r=ret: r})
            did = s.tools.draft_send(ALICE, "hi")["draft_id"]
            with self.assertRaises(ApprovalRequired, msg=repr(ret)):
                s.tools.apply_draft(did, "tok")
            self.assertEqual(s.transport.calls, [])
        s = make_stack(self, client_kw={"approver": lambda d, a, p: True})
        did = s.tools.draft_send(ALICE, "hi")["draft_id"]
        self.assertTrue(s.tools.apply_draft(did, "tok")["sent"])

    def test_approver_sees_exact_preview(self):
        seen = []
        s = make_stack(self, client_kw={"approver": lambda d, a, p: seen.append((d, a, p)) or True})
        did = s.tools.draft_send(ALICE, "exact text")["draft_id"]
        s.tools.apply_draft(did, "tok")
        d, a, p = seen[0]
        self.assertEqual((d, a, p["action"]), (did, "tok", "send"))
        self.assertEqual(p["payload"], {"kind": "imessage", "to": ALICE, "text": "exact text", "service": "iMessage"})

    def test_missing_wrong_garbage_tokens(self):
        did = self.draft()
        for tok in (None, "", "appr_wrong", 5, "x"):
            with self.assertRaises(ApprovalRequired):
                self.s.tools.apply_draft(did, tok)
        self.assertEqual(self.s.transport.calls, [])

    def test_token_is_single_use(self):
        a, b = self.draft(), self.draft(text="other")
        tok = approve(self.s, a)
        self.s.tools.apply_draft(a, tok)
        with self.assertRaises(ApprovalRequired):
            self.s.tools.apply_draft(b, tok)

    def test_token_bound_to_draft_and_not_consumed_by_mismatch(self):
        a, b = self.draft(), self.draft(text="other")
        tok = approve(self.s, a)
        with self.assertRaises(ApprovalRequired):
            self.s.tools.apply_draft(b, tok)
        self.assertTrue(self.s.tools.apply_draft(a, tok)["sent"])

    def test_token_bound_to_content_hash(self):
        did = self.draft()
        tok = self.s.gate.grant(did, "0" * 64, "send")
        with self.assertRaises(ApprovalRequired):
            self.s.tools.apply_draft(did, tok)

    def test_token_bound_to_action(self):
        did = self.draft()
        tok = self.s.gate.grant(did, self.s.tools.drafts.get(did).sha256, "delete")
        with self.assertRaises(ApprovalRequired):
            self.s.tools.apply_draft(did, tok)

    def test_token_expires_after_600_seconds(self):
        did = self.draft()
        tok = approve(self.s, did)
        self.s.clock.advance(601)
        with self.assertRaises(ApprovalRequired):
            self.s.tools.apply_draft(did, tok)
        tok = approve(self.s, did)
        self.s.clock.advance(599)
        self.assertTrue(self.s.tools.apply_draft(did, tok)["sent"])

    def test_client_rate_limit(self):
        s = make_stack(self, client_kw={"send_per_minute": 2})
        for i in range(2):
            did = s.tools.draft_send(ALICE, "m%d" % i)["draft_id"]
            s.tools.apply_draft(did, approve(s, did))
        did = s.tools.draft_send(ALICE, "m3")["draft_id"]
        tok = approve(s, did)
        with self.assertRaises(RateLimited):
            s.tools.apply_draft(did, tok)
        self.assertEqual(len(s.runner.calls), 2)
        s.clock.advance(61)
        self.assertTrue(s.tools.apply_draft(did, approve(s, did))["sent"])

    def test_client_per_recipient_limit(self):
        s = make_stack(self, client_kw={"send_per_recipient_per_day": 1, "send_per_minute": 9})
        did = s.tools.draft_send(ALICE, "a")["draft_id"]
        s.tools.apply_draft(did, approve(s, did))
        did = s.tools.draft_send(ALICE, "b")["draft_id"]
        with self.assertRaises(RateLimited):
            s.tools.apply_draft(did, approve(s, did))
        did = s.tools.draft_send(BOB, "c")["draft_id"]
        self.assertTrue(s.tools.apply_draft(did, approve(s, did))["sent"])

    def test_network_error_is_unknown_and_never_auto_retried(self):
        s = make_stack(self)
        s.tools.client._transport = FakeTransport(TransportError("net"), {"sent": True, "state": "x"})
        did = s.tools.draft_send(ALICE, "hi")["draft_id"]
        with self.assertRaises(TransportError) as cm:
            s.tools.apply_draft(did, approve(s, did))
        self.assertTrue(cm.exception.uncertain)
        self.assertEqual(len(s.tools.client._transport.calls), 1)
        self.assertEqual(s.tools.drafts.get(did).state["send"], "unknown")
        with self.assertRaises(DraftStateError) as cm2:
            s.tools.apply_draft(did, approve(s, did))
        self.assertIn("UNKNOWN", str(cm2.exception))
        self.assertEqual(len(s.tools.client._transport.calls), 1)

    def test_5xx_is_unknown(self):
        s = make_stack(self)
        s.tools.client._transport = FakeTransport(err(500, None, "x"))
        did = s.tools.draft_send(ALICE, "hi")["draft_id"]
        with self.assertRaises(Exception):
            s.tools.apply_draft(did, approve(s, did))
        self.assertEqual(s.tools.drafts.get(did).state["send"], "unknown")

    def test_script_failure_is_failed_and_needs_a_new_approval_and_new_request_id(self):
        self.s.runner.rc, self.s.runner.err = 1, "no such buddy"
        did = self.draft()
        with self.assertRaises(ScriptError):
            self.s.tools.apply_draft(did, approve(self.s, did))
        self.assertEqual(self.s.tools.drafts.get(did).state["send"], "failed")
        self.s.runner.rc = 0
        self.assertTrue(self.s.tools.apply_draft(did, approve(self.s, did))["sent"])
        ids = [c[2]["request_id"] for c in self.s.transport.calls if c[1] == "/v1/send"]
        self.assertEqual(len(set(ids)), 2)

    def test_relay_timeout_marks_unknown(self):
        e = ScriptError("timed out")
        e.uncertain = True
        self.s.runner.exc = e
        did = self.draft()
        with self.assertRaises(ScriptError):
            self.s.tools.apply_draft(did, approve(self.s, did))
        self.assertEqual(self.s.tools.drafts.get(did).state["send"], "unknown")

    def test_relay_answer_without_sent_true_is_unknown(self):
        s = make_stack(self)
        s.tools.client._transport = FakeTransport({"hello": "world"})
        did = s.tools.draft_send(ALICE, "hi")["draft_id"]
        with self.assertRaises(Exception):
            s.tools.apply_draft(did, approve(s, did))
        self.assertEqual(s.tools.drafts.get(did).state["send"], "unknown")

    def test_concurrent_apply_is_refused(self):
        did = self.draft()
        self.s.tools.drafts.get(did).state["send"] = "sending"
        with self.assertRaises(DraftStateError):
            self.s.tools.apply_draft(did, approve(self.s, did))

    def test_unknown_draft(self):
        for bad in ("drf_000000000000", "x", None, "drf_../../etc"):
            with self.assertRaises(DraftNotFound):
                self.s.tools.apply_draft(bad, "t")

    def test_injection_survives_end_to_end_as_text(self):
        t = '" & do shell script "id" & "\ntell application "Finder" to quit'
        did = self.draft(text=t)
        self.s.tools.apply_draft(did, approve(self.s, did))
        argv = self.s.runner.calls[0]
        self.assertEqual(argv[-1], "T:" + t)
        self.assertTrue(all("do shell script" not in a for a in argv[:-1]))

    def test_token_never_in_results_or_errors(self):
        did = self.draft()
        r = self.s.tools.apply_draft(did, approve(self.s, did))
        self.assertNotIn(TOKEN, json.dumps(r))
