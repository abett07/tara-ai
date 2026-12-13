import json
import unittest

from tara_rcs import (ApprovalRequired, DraftStateError, FeatureDisabled, NotOptedIn, NotRcsCapable, OptedOut,
                      PayloadError, RateLimited, RcsError, ServerError, TargetNotAllowed, TransportError, Unsupported,
                      WritesDisabled)

from .helpers import (AGENT, HOST, NOW, NUM, NUM2, OTHER, TOKEN, Base, FakeSms, approve, err, make_stack, optin,
                      sent_ok)


class DraftTests(Base):
    def test_requires_optin(self):
        with self.assertRaises(NotOptedIn):
            self.s.tools.draft_text(NUM, "hi")
        with self.assertRaises(NotOptedIn):
            self.s.tools.draft_card(NUM, "title")

    def test_optout_blocks_even_with_optin_record(self):
        optin(self.s)
        self.s.store.set_optout(NUM)
        with self.assertRaises(OptedOut):
            self.s.tools.draft_text(NUM, "hi")

    def test_expired_optin_blocks(self):
        optin(self.s)
        self.s.clock.advance(400 * 86400)
        with self.assertRaises(NotOptedIn):
            self.s.tools.draft_text(NUM, "hi")

    def test_unlisted_blocked(self):
        optin(self.s, OTHER)
        with self.assertRaises(TargetNotAllowed):
            self.s.tools.draft_text(OTHER, "hi")

    def test_bad_number(self):
        with self.assertRaises(PayloadError):
            self.s.tools.draft_text("nope", "hi")

    def test_needs_agent_id(self):
        s = make_stack(self, agent_id=None)
        optin(s)
        with self.assertRaises(Unsupported):
            s.tools.draft_text(NUM, "hi")
        with self.assertRaises(Unsupported):
            s.tools.draft_tester_invite(NUM)

    def test_text_draft_preview(self):
        optin(self.s)
        d = self.s.tools.draft_text(NUM, "Hello", [{"text": "Yes"}])
        self.assertEqual(d["action"], "send_rcs")
        self.assertRegex(d["draft_id"], r"^drf_[0-9a-f]{12}$")
        self.assertRegex(d["payload_sha256"], r"^[0-9a-f]{64}$")
        p = d["payload"]
        self.assertEqual((p["to"], p["agent_id"], p["fallback"]), (NUM, AGENT, "none"))
        self.assertEqual(p["spec"]["text"], "Hello")
        self.assertRegex(p["message_id"], r"^tara-[0-9a-f]{24}$")
        self.assertIn("Nothing was sent", d["note"])
        self.assertFalse(d["capability_known"])

    def test_card_draft(self):
        optin(self.s)
        d = self.s.tools.draft_card(NUM, "Title", "Desc", "https://%s/p.jpg" % HOST, "SHORT", [{"text": "Go"}])
        self.assertEqual(d["payload"]["spec"]["kind"], "card")
        self.assertEqual(d["payload"]["spec"]["media"]["height"], "SHORT")

    def test_drafting_sends_nothing(self):
        optin(self.s)
        self.s.tools.draft_text(NUM, "hi")
        self.s.tools.draft_card(NUM, "t")
        self.s.tools.draft_tester_invite(NUM)
        self.s.tools.draft_optin_record(NUM2, "paper form")
        self.assertEqual(self.s.transport.calls, [])
        self.assertEqual(self.s.store.count(), 0)

    def test_drafting_works_even_with_writes_disabled(self):
        s = make_stack(self, writes_enabled=False)
        optin(s)
        d = s.tools.draft_text(NUM, "hi")
        with self.assertRaises(WritesDisabled):
            s.tools.apply_draft(d["draft_id"], approve(s, d))

    def test_distinct_message_ids_and_hashes(self):
        optin(self.s)
        a = self.s.tools.draft_text(NUM, "hi")
        b = self.s.tools.draft_text(NUM, "hi")
        self.assertNotEqual(a["payload"]["message_id"], b["payload"]["message_id"])
        self.assertNotEqual(a["payload_sha256"], b["payload_sha256"])

    def test_known_not_capable_blocks_draft(self):
        optin(self.s)
        self.s.store.set_capability(NUM, False)
        with self.assertRaises(NotRcsCapable):
            self.s.tools.draft_text(NUM, "hi")

    def test_known_capable_is_reported(self):
        optin(self.s)
        self.s.store.set_capability(NUM, True, "A_B")
        self.assertTrue(self.s.tools.draft_text(NUM, "hi")["capability_known"])

    def test_content_errors_surface(self):
        optin(self.s)
        with self.assertRaises(PayloadError):
            self.s.tools.draft_text(NUM, "")
        with self.assertRaises(PayloadError):
            self.s.tools.draft_card(NUM)
        with self.assertRaises(PayloadError):
            self.s.tools.draft_text(NUM, "hi", [{"type": "open_url", "text": "x", "url": "https://evil.test/"}])

    def test_show_and_discard(self):
        optin(self.s)
        d = self.s.tools.draft_text(NUM, "hi")
        shown = self.s.tools.show_draft(d["draft_id"])
        self.assertEqual(shown["payload_sha256"], d["payload_sha256"])
        self.assertEqual(shown["action"], "send_rcs")
        self.assertTrue(self.s.tools.discard_draft(d["draft_id"])["discarded"])
        with self.assertRaises(RcsError):
            self.s.tools.show_draft(d["draft_id"])

    def test_show_other_kinds_use_their_action(self):
        t = self.s.tools.draft_tester_invite(NUM)
        o = self.s.tools.draft_optin_record(NUM, "paper form")
        self.assertEqual(self.s.tools.show_draft(t["draft_id"])["action"], "invite_tester")
        self.assertEqual(self.s.tools.show_draft(o["draft_id"])["action"], "record_optin")


class ApplySendTests(Base):
    def setUp(self):
        super().setUp()
        optin(self.s)

    def draft(self, **kw):
        return self.s.tools.draft_text(NUM, kw.pop("text", "Hello"), **kw)

    def test_success(self):
        d = self.draft(suggestions=[{"text": "Yes", "postback": "y"}])
        self.s.transport.add(sent_ok())
        r = self.s.tools.apply_draft(d["draft_id"], approve(self.s, d))
        self.assertTrue(r["sent"])
        self.assertEqual((r["channel"], r["to"], r["kind"]), ("rcs", NUM, "text"))
        c = self.s.transport.calls[0]
        self.assertEqual(c["method"], "POST")
        self.assertIn("/v1/phones/%2B15551230001/agentMessages?", c["url"])
        self.assertIn("messageId=" + d["payload"]["message_id"], c["url"])
        self.assertIn("agentId=" + "tara_test_agent%40rbm.goog", c["url"])
        self.assertEqual(c["headers"]["Authorization"], "Bearer " + TOKEN)
        self.assertEqual(c["body"]["contentMessage"]["text"], "Hello")
        self.assertEqual(c["body"]["contentMessage"]["suggestions"][0]["reply"]["postbackData"], "y")

    def test_outgoing_message_stored(self):
        d = self.draft()
        self.s.transport.add(sent_ok())
        self.s.tools.apply_draft(d["draft_id"], approve(self.s, d))
        m = self.s.store.get_message(d["payload"]["message_id"])
        self.assertEqual((m["direction"], m["status"], m["text"]), ("out", "accepted", "Hello"))

    def test_card_success(self):
        d = self.s.tools.draft_card(NUM, "T", "D")
        self.s.transport.add(sent_ok())
        r = self.s.tools.apply_draft(d["draft_id"], approve(self.s, d))
        self.assertEqual(r["kind"], "card")
        self.assertIn("richCard", self.s.transport.calls[0]["body"]["contentMessage"])
        self.assertTrue(self.s.store.get_message(d["payload"]["message_id"])["text"].startswith("[card]"))

    def test_second_apply_refused(self):
        d = self.draft()
        self.s.transport.add(sent_ok())
        self.s.tools.apply_draft(d["draft_id"], approve(self.s, d))
        with self.assertRaises(DraftStateError):
            self.s.tools.apply_draft(d["draft_id"], approve(self.s, d))
        self.assertEqual(len(self.s.transport.calls), 1)

    def test_writes_disabled(self):
        s = make_stack(self, writes_enabled=False)
        optin(s)
        d = s.tools.draft_text(NUM, "hi")
        with self.assertRaises(WritesDisabled):
            s.tools.apply_draft(d["draft_id"], approve(s, d))
        self.assertEqual(s.transport.calls, [])

    def test_no_approval_or_bad_approval(self):
        d = self.draft()
        for tok in (None, "", "appr_nope", 5):
            with self.assertRaises(ApprovalRequired):
                self.s.tools.apply_draft(d["draft_id"], tok)
        self.assertEqual(self.s.transport.calls, [])

    def test_no_approver_configured(self):
        s = make_stack(self, approver=None)
        optin(s)
        d = s.tools.draft_text(NUM, "hi")
        with self.assertRaises(ApprovalRequired):
            s.tools.apply_draft(d["draft_id"], "anything")

    def test_truthy_but_not_true_is_refused(self):
        for val in (1, "yes", "True", [1], {"ok": 1}):
            s = make_stack(self, approver=lambda *a, v=val: v)
            optin(s)
            d = s.tools.draft_text(NUM, "hi")
            with self.assertRaises(ApprovalRequired, msg=repr(val)):
                s.tools.apply_draft(d["draft_id"], "x")
            self.assertEqual(s.transport.calls, [])

    def test_literal_true_is_accepted(self):
        s = make_stack(self, approver=lambda *a: True)
        optin(s)
        d = s.tools.draft_text(NUM, "hi")
        s.transport.add(sent_ok())
        self.assertTrue(s.tools.apply_draft(d["draft_id"], None)["sent"])

    def test_approver_exception_does_not_send(self):
        def boom(*a):
            raise RuntimeError("ui crashed")
        s = make_stack(self, approver=boom)
        optin(s)
        d = s.tools.draft_text(NUM, "hi")
        with self.assertRaises(RuntimeError):
            s.tools.apply_draft(d["draft_id"], "x")
        self.assertEqual(s.transport.calls, [])
        s.cfg.approver = lambda *a: True
        s.transport.add(sent_ok())
        self.assertTrue(s.tools.apply_draft(d["draft_id"], "x")["sent"])

    def test_token_for_other_draft_refused(self):
        a, b = self.draft(), self.draft(text="other")
        with self.assertRaises(ApprovalRequired):
            self.s.tools.apply_draft(a["draft_id"], approve(self.s, b))

    def test_token_for_other_action_refused(self):
        d = self.draft()
        tok = self.s.gate.grant(d["draft_id"], d["payload_sha256"], "invite_tester")
        with self.assertRaises(ApprovalRequired):
            self.s.tools.apply_draft(d["draft_id"], tok)

    def test_token_expires(self):
        d = self.draft()
        tok = approve(self.s, d)
        self.s.clock.advance(601)
        with self.assertRaises(ApprovalRequired):
            self.s.tools.apply_draft(d["draft_id"], tok)

    def test_token_not_consumed_by_a_failed_precheck(self):
        d = self.draft()
        tok = approve(self.s, d)
        self.s.store.set_optout(NUM)
        with self.assertRaises(OptedOut):
            self.s.tools.apply_draft(d["draft_id"], tok)
        self.assertEqual(self.s.transport.calls, [])

    def test_optout_after_drafting_blocks(self):
        d = self.draft()
        self.s.store.set_optout(NUM)
        with self.assertRaises(OptedOut):
            self.s.tools.apply_draft(d["draft_id"], approve(self.s, d))

    def test_optin_expired_after_drafting_blocks(self):
        s = make_stack(self, draft_ttl_seconds=10 ** 9)
        optin(s)
        d = s.tools.draft_text(NUM, "hi")
        s.clock.advance(400 * 86400)
        with self.assertRaises(NotOptedIn):
            s.tools.apply_draft(d["draft_id"], approve(s, d))
        self.assertEqual(s.transport.calls, [])

    def test_draft_expires(self):
        d = self.draft()
        self.s.clock.advance(3601)
        with self.assertRaises(DraftStateError):
            self.s.tools.apply_draft(d["draft_id"], approve(self.s, d))

    def test_agent_change_after_drafting_blocks(self):
        d = self.draft()
        self.s.cfg.agent_id = "other_agent_1"
        with self.assertRaises(TargetNotAllowed):
            self.s.tools.apply_draft(d["draft_id"], approve(self.s, d))

    def test_allow_list_rechecked(self):
        d = self.draft()
        self.s.cfg.allowed_numbers = frozenset()
        with self.assertRaises(TargetNotAllowed):
            self.s.tools.apply_draft(d["draft_id"], approve(self.s, d))

    def test_429_retried_then_sent_once(self):
        d = self.draft()
        self.s.transport.add(err(429, "RESOURCE_EXHAUSTED"), sent_ok())
        self.assertTrue(self.s.tools.apply_draft(d["draft_id"], approve(self.s, d))["sent"])
        self.assertEqual(len(self.s.transport.calls), 2)

    def test_5xx_is_unknown_and_never_retried(self):
        d = self.draft()
        self.s.transport.add(err(503), sent_ok())
        with self.assertRaises(ServerError) as cm:
            self.s.tools.apply_draft(d["draft_id"], approve(self.s, d))
        self.assertTrue(cm.exception.uncertain)
        self.assertEqual(len(self.s.transport.calls), 1)
        with self.assertRaises(DraftStateError) as cm2:
            self.s.tools.apply_draft(d["draft_id"], approve(self.s, d))
        self.assertIn("UNKNOWN", str(cm2.exception))
        self.assertEqual(len(self.s.transport.calls), 1)

    def test_network_error_is_unknown(self):
        d = self.draft()
        self.s.transport.add(TransportError("network error: OSError"))
        with self.assertRaises(TransportError):
            self.s.tools.apply_draft(d["draft_id"], approve(self.s, d))
        with self.assertRaises(DraftStateError):
            self.s.tools.apply_draft(d["draft_id"], approve(self.s, d))

    def test_reply_without_name_is_unknown(self):
        d = self.draft()
        self.s.transport.add({})
        with self.assertRaises(ServerError) as cm:
            self.s.tools.apply_draft(d["draft_id"], approve(self.s, d))
        self.assertTrue(cm.exception.uncertain)
        self.assertIsNone(self.s.store.get_message(d["payload"]["message_id"]))
        with self.assertRaises(DraftStateError):
            self.s.tools.apply_draft(d["draft_id"], approve(self.s, d))

    def test_definite_4xx_allows_retry_of_same_draft(self):
        d = self.draft()
        self.s.transport.add(err(400, "INVALID_ARGUMENT"), sent_ok())
        with self.assertRaises(RcsError) as cm:
            self.s.tools.apply_draft(d["draft_id"], approve(self.s, d))
        self.assertFalse(cm.exception.uncertain)
        self.assertTrue(self.s.tools.apply_draft(d["draft_id"], approve(self.s, d))["sent"])

    def test_not_found_without_fallback_marks_not_capable(self):
        d = self.draft()
        self.s.transport.add(err(404, "NOT_FOUND"))
        with self.assertRaises(NotRcsCapable):
            self.s.tools.apply_draft(d["draft_id"], approve(self.s, d))
        self.assertEqual(self.s.store.capability(NUM, 3600)[0], False)
        with self.assertRaises(NotRcsCapable):
            self.draft()
        self.assertIsNone(self.s.store.get_message(d["payload"]["message_id"]))

    def test_per_minute_limit(self):
        s = make_stack(self, send_per_minute=2)
        optin(s)
        optin(s, NUM2)
        for n in (NUM, NUM2):
            d = s.tools.draft_text(n, "hi")
            s.transport.add(sent_ok())
            s.tools.apply_draft(d["draft_id"], approve(s, d))
        d = s.tools.draft_text(NUM, "third")
        tok = approve(s, d)
        with self.assertRaises(RateLimited):
            s.tools.apply_draft(d["draft_id"], tok)
        s.clock.advance(61)
        s.transport.add(sent_ok())
        self.assertTrue(s.tools.apply_draft(d["draft_id"], approve(s, d))["sent"])

    def test_per_recipient_daily_limit(self):
        s = make_stack(self, send_per_recipient_per_day=1)
        optin(s)
        optin(s, NUM2)
        d = s.tools.draft_text(NUM, "a")
        s.transport.add(sent_ok())
        s.tools.apply_draft(d["draft_id"], approve(s, d))
        d2 = s.tools.draft_text(NUM, "b")
        with self.assertRaises(RateLimited):
            s.tools.apply_draft(d2["draft_id"], approve(s, d2))
        d3 = s.tools.draft_text(NUM2, "c")
        s.transport.add(sent_ok())
        self.assertTrue(s.tools.apply_draft(d3["draft_id"], approve(s, d3))["sent"])

    def test_daily_limit_and_failed_attempts_count_once(self):
        s = make_stack(self, send_per_day=1, draft_ttl_seconds=10 ** 9)
        optin(s)
        d = s.tools.draft_text(NUM, "a")
        s.transport.add(sent_ok())
        s.tools.apply_draft(d["draft_id"], approve(s, d))
        d2 = s.tools.draft_text(NUM, "b")
        with self.assertRaises(RateLimited):
            s.tools.apply_draft(d2["draft_id"], approve(s, d2))
        s.clock.advance(86401)
        s.transport.add(sent_ok())
        self.assertTrue(s.tools.apply_draft(d2["draft_id"], approve(s, d2))["sent"])


class FallbackTests(Base):
    def stack(self, **kw):
        s = make_stack(self, sms=kw.pop("sms", FakeSms()), sms_fallback_enabled=kw.pop("enabled", True), **kw)
        optin(s)
        return s

    def test_draft_needs_switch_and_provider(self):
        s = make_stack(self, sms=FakeSms())
        optin(s)
        with self.assertRaises(FeatureDisabled):
            s.tools.draft_text(NUM, "hi", sms_fallback=True)
        s2 = make_stack(self, sms_fallback_enabled=True)
        optin(s2)
        with self.assertRaises(FeatureDisabled):
            s2.tools.draft_text(NUM, "hi", sms_fallback=True)

    def test_flag_must_be_bool(self):
        s = self.stack()
        for bad in ("yes", 1, None, "false"):
            with self.assertRaises(PayloadError):
                s.tools.draft_text(NUM, "hi", sms_fallback=bad)

    def test_default_is_no_fallback(self):
        s = self.stack()
        self.assertEqual(s.tools.draft_text(NUM, "hi")["payload"]["fallback"], "none")
        self.assertTrue(s.tools.info()["sms_provider_configured"])

    def test_rcs_success_does_not_use_sms(self):
        s = self.stack()
        d = s.tools.draft_text(NUM, "hi", sms_fallback=True)
        s.transport.add(sent_ok())
        self.assertEqual(s.tools.apply_draft(d["draft_id"], approve(s, d))["channel"], "rcs")
        self.assertEqual(s.sms.calls, [])

    def test_falls_back_on_definite_not_found(self):
        s = self.stack()
        d = s.tools.draft_card(NUM, "Title", "Body", sms_fallback=True)
        self.assertEqual(d["payload"]["fallback"], "sms")
        s.transport.add(err(404, "NOT_FOUND"))
        r = s.tools.apply_draft(d["draft_id"], approve(s, d))
        self.assertEqual((r["channel"], r["provider_ref"]), ("sms", "sms-ref-1"))
        self.assertEqual(s.sms.calls, [(NUM, "Title\nBody")])
        self.assertIn("suggestions and media dropped", r["note"])

    def test_known_not_capable_allows_draft_with_fallback(self):
        s = self.stack()
        s.store.set_capability(NUM, False)
        self.assertEqual(s.tools.draft_text(NUM, "hi", sms_fallback=True)["payload"]["fallback"], "sms")

    def test_no_fallback_on_uncertain_rcs_failure(self):
        s = self.stack()
        d = s.tools.draft_text(NUM, "hi", sms_fallback=True)
        s.transport.add(err(503))
        with self.assertRaises(ServerError):
            s.tools.apply_draft(d["draft_id"], approve(s, d))
        self.assertEqual(s.sms.calls, [])

    def test_provider_failure_is_unknown(self):
        s = self.stack(sms=FakeSms(fail=RuntimeError("gateway key=SECRETKEY123")))
        d = s.tools.draft_text(NUM, "hi", sms_fallback=True)
        s.transport.add(err(404))
        with self.assertRaises(ServerError) as cm:
            s.tools.apply_draft(d["draft_id"], approve(s, d))
        self.assertTrue(cm.exception.uncertain)
        self.assertNotIn("SECRETKEY123", str(cm.exception))
        with self.assertRaises(DraftStateError):
            s.tools.apply_draft(d["draft_id"], approve(s, d))
        self.assertEqual(len(s.sms.calls), 1)

    def test_switch_turned_off_after_drafting(self):
        s = self.stack()
        d = s.tools.draft_text(NUM, "hi", sms_fallback=True)
        s.cfg.sms_fallback_enabled = False
        with self.assertRaises(FeatureDisabled):
            s.tools.apply_draft(d["draft_id"], approve(s, d))
        self.assertEqual(s.transport.calls, [])

    def test_sms_requires_optin_too(self):
        s = self.stack()
        d = s.tools.draft_text(NUM, "hi", sms_fallback=True)
        s.store.set_optout(NUM)
        with self.assertRaises(OptedOut):
            s.tools.apply_draft(d["draft_id"], approve(s, d))
        self.assertEqual(s.sms.calls, [])


class TesterTests(Base):
    def test_invite_flow(self):
        d = self.s.tools.draft_tester_invite(NUM)
        self.assertEqual(d["action"], "invite_tester")
        self.s.transport.add({})
        r = self.s.tools.apply_draft(d["draft_id"], approve(self.s, d))
        self.assertTrue(r["invited"])
        c = self.s.transport.calls[0]
        self.assertTrue(c["url"].endswith("/v1/phones/%2B15551230001/testers"))
        self.assertEqual(c["body"], {"agentId": AGENT})

    def test_no_optin_needed_for_invite(self):
        self.assertIn("invitation", self.s.tools.draft_tester_invite(NUM)["note"])

    def test_opted_out_refused(self):
        self.s.store.set_optout(NUM)
        with self.assertRaises(OptedOut):
            self.s.tools.draft_tester_invite(NUM)

    def test_unlisted_refused(self):
        with self.assertRaises(TargetNotAllowed):
            self.s.tools.draft_tester_invite(OTHER)

    def test_needs_approval_and_writes(self):
        d = self.s.tools.draft_tester_invite(NUM)
        with self.assertRaises(ApprovalRequired):
            self.s.tools.apply_draft(d["draft_id"], None)
        s = make_stack(self, writes_enabled=False)
        d2 = s.tools.draft_tester_invite(NUM)
        with self.assertRaises(WritesDisabled):
            s.tools.apply_draft(d2["draft_id"], approve(s, d2))
        self.assertEqual(s.transport.calls + self.s.transport.calls, [])

    def test_daily_limit(self):
        s = make_stack(self, tester_per_day=1)
        d = s.tools.draft_tester_invite(NUM)
        s.transport.add({})
        s.tools.apply_draft(d["draft_id"], approve(s, d))
        d2 = s.tools.draft_tester_invite(NUM2)
        with self.assertRaises(RateLimited):
            s.tools.apply_draft(d2["draft_id"], approve(s, d2))

    def test_send_approval_cannot_be_used_for_invite(self):
        optin(self.s)
        send = self.s.tools.draft_text(NUM, "hi")
        inv = self.s.tools.draft_tester_invite(NUM)
        with self.assertRaises(ApprovalRequired):
            self.s.tools.apply_draft(inv["draft_id"], approve(self.s, send))

    def test_invite_failure_unknown_on_5xx(self):
        d = self.s.tools.draft_tester_invite(NUM)
        self.s.transport.add(err(500))
        with self.assertRaises(ServerError):
            self.s.tools.apply_draft(d["draft_id"], approve(self.s, d))
        with self.assertRaises(DraftStateError):
            self.s.tools.apply_draft(d["draft_id"], approve(self.s, d))


class OptinRecordTests(Base):
    def test_flow_enables_sending(self):
        with self.assertRaises(NotOptedIn):
            self.s.tools.draft_text(NUM, "hi")
        d = self.s.tools.draft_optin_record(NUM, "signed paper form, 2027-01-12")
        self.assertEqual(d["action"], "record_optin")
        r = self.s.tools.apply_draft(d["draft_id"], approve(self.s, d))
        self.assertTrue(r["recorded"])
        self.assertEqual(self.s.transport.calls, [])
        self.assertEqual(self.s.store.contact(NUM)["optin_source"], "signed paper form, 2027-01-12")
        self.assertEqual(self.s.store.contact(NUM)["opted_in_at"], NOW)
        self.assertEqual(self.s.tools.draft_text(NUM, "hi")["payload"]["to"], NUM)

    def test_requires_approval_and_writes(self):
        d = self.s.tools.draft_optin_record(NUM, "web form")
        with self.assertRaises(ApprovalRequired):
            self.s.tools.apply_draft(d["draft_id"], None)
        self.assertFalse(self.s.store.is_opted_in(NUM))
        s = make_stack(self, writes_enabled=False)
        d2 = s.tools.draft_optin_record(NUM, "web form")
        with self.assertRaises(WritesDisabled):
            s.tools.apply_draft(d2["draft_id"], approve(s, d2))

    def test_source_validation(self):
        for bad in ("", "  ", "ab", "x" * 201, "two\nlines", None, 5):
            with self.assertRaises(PayloadError, msg=repr(bad)):
                self.s.tools.draft_optin_record(NUM, bad)

    def test_cannot_override_optout(self):
        self.s.store.set_optout(NUM)
        with self.assertRaises(OptedOut):
            self.s.tools.draft_optin_record(NUM, "web form")

    def test_optout_between_draft_and_apply(self):
        d = self.s.tools.draft_optin_record(NUM, "web form")
        self.s.store.set_optout(NUM)
        with self.assertRaises(OptedOut):
            self.s.tools.apply_draft(d["draft_id"], approve(self.s, d))
        self.assertFalse(self.s.store.is_opted_in(NUM))

    def test_unlisted_refused(self):
        with self.assertRaises(TargetNotAllowed):
            self.s.tools.draft_optin_record(OTHER, "web form")

    def test_optin_does_not_need_agent_id(self):
        s = make_stack(self, agent_id=None)
        d = s.tools.draft_optin_record(NUM, "web form")
        self.assertTrue(s.tools.apply_draft(d["draft_id"], approve(s, d))["recorded"])

    def test_source_is_untrusted_text_stored_as_is_but_stripped(self):
        d = self.s.tools.draft_optin_record(NUM, "form\u202e ok")
        self.assertEqual(d["payload"]["source"], "form ok")


if __name__ == "__main__":
    unittest.main()
