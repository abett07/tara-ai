import unittest

from tara_whatsapp import (ApprovalRequired, DraftNotFound, DraftStateError, OptedOut, PayloadError, RateLimited,
                           ServerError, TargetNotAllowed, TransportError, Unsupported, WindowClosed, WritesDisabled,
                           call_tool, build_tool_registry)

from .helpers import NOW, NUM, NUM2, OTHER, PHONE_ID, Base, err, inbound, make_stack

OK = {"messaging_product": "whatsapp", "contacts": [{"input": NUM, "wa_id": NUM}], "messages": [{"id": "wamid.SENT1"}]}


class DraftTextTests(Base):
    def setUp(self):
        super().setUp()
        inbound(self.s, "wamid.IN001", NUM, "hi")

    def test_draft_does_not_send(self):
        d = self.s.tools.draft_text(NUM, "Hello there")
        self.assertEqual(d["kind"], "text")
        self.assertEqual(d["payload"], {"kind": "text", "to": NUM, "body": "Hello there"})
        self.assertTrue(d["window"]["open"])
        self.assertEqual(self.s.transport.calls, [])
        self.assertIn("Nothing was sent", d["note"])

    def test_window_closed_requires_template(self):
        self.s.clock.advance(86401)
        with self.assertRaises(WindowClosed) as cm:
            self.s.tools.draft_text(NUM, "late reply")
        self.assertIn("template", str(cm.exception))

    def test_never_messaged_number_needs_template(self):
        with self.assertRaises(WindowClosed):
            self.s.tools.draft_text(NUM2, "cold message")

    def test_not_allow_listed(self):
        with self.assertRaises(TargetNotAllowed):
            self.s.tools.draft_text(OTHER, "x")

    def test_opted_out_refused(self):
        self.s.store.set_optout(NUM, True)
        with self.assertRaises(OptedOut):
            self.s.tools.draft_text(NUM, "x")

    def test_body_validation(self):
        for bad in ("", "   ", "\u200b\u200b", None, 5, ["x"], "x" * 4097):
            with self.assertRaises(PayloadError):
                self.s.tools.draft_text(NUM, bad)

    def test_body_cleaned(self):
        d = self.s.tools.draft_text(NUM, "  hi\u200b there \n")
        self.assertEqual(d["payload"]["body"], "hi there")

    def test_custom_cap(self):
        s = make_stack(self, max_text_chars=10)
        inbound(s, "wamid.IN002", NUM, "x")
        with self.assertRaises(PayloadError):
            s.tools.draft_text(NUM, "x" * 11)

    def test_show_and_discard(self):
        d = self.s.tools.draft_text(NUM, "hi")
        self.assertEqual(self.s.tools.show_draft(d["draft_id"])["payload"]["body"], "hi")
        self.assertEqual(self.s.tools.discard_draft(d["draft_id"]), {"discarded": True})
        with self.assertRaises(DraftNotFound):
            self.s.tools.show_draft(d["draft_id"])


class DraftTemplateTests(Base):
    def test_template_draft_outside_window(self):
        d = self.s.tools.draft_template(NUM, "order_update", "en_US", ["Ann", "42"])
        self.assertEqual(d["payload"]["params"], ["Ann", "42"])
        self.assertFalse(d["window"]["open"])
        self.assertEqual(self.s.transport.calls, [])

    def test_template_must_be_allow_listed(self):
        for t in ("promo", "", None, 5, "ORDER_UPDATE"):
            with self.assertRaises(TargetNotAllowed):
                self.s.tools.draft_template(NUM, t, "en_US")

    def test_no_templates_allowed_by_default(self):
        s = make_stack(self, allowed_templates=[])
        with self.assertRaises(TargetNotAllowed):
            s.tools.draft_template(NUM, "order_update", "en_US")

    def test_language_validated(self):
        for bad in ("english", "en-US", "", None, "EN", "en_us"):
            with self.assertRaises(PayloadError):
                self.s.tools.draft_template(NUM, "order_update", bad)
        self.s.tools.draft_template(NUM, "order_update", "en")
        self.s.tools.draft_template(NUM, "order_update", "pt_BR")

    def test_param_validation(self):
        for bad in (["a\nb"], ["a\tb"], ["a    b"], [""], [5], ["x" * 1025], ["p"] * 11):
            with self.assertRaises(PayloadError):
                self.s.tools.draft_template(NUM, "order_update", "en_US", bad)

    def test_template_opt_out_and_target(self):
        self.s.store.set_optout(NUM, True)
        with self.assertRaises(OptedOut):
            self.s.tools.draft_template(NUM, "order_update", "en_US")
        with self.assertRaises(TargetNotAllowed):
            self.s.tools.draft_template(OTHER, "order_update", "en_US")


class ApplyTests(Base):
    def setUp(self):
        super().setUp()
        inbound(self.s, "wamid.IN001", NUM, "hi")
        self.d = self.s.tools.draft_text(NUM, "Hello there")["draft_id"]

    def approve(self, did=None):
        d = self.s.tools.drafts.get(did or self.d)
        return self.s.gate.grant(d.id, d.sha256, "send")

    def test_happy_path_text(self):
        self.s.transport.add(OK)
        r = self.s.tools.apply_draft(self.d, self.approve())
        self.assertEqual((r["sent"], r["wamid"], r["to"]), (True, "wamid.SENT1", NUM))
        c = self.s.transport.calls[0]
        self.assertEqual((c["method"], c["url"]), ("POST", "https://graph.facebook.com/v21.0/%s/messages" % PHONE_ID))
        self.assertEqual(c["body"], {"messaging_product": "whatsapp", "recipient_type": "individual", "to": NUM,
                                     "type": "text", "text": {"preview_url": False, "body": "Hello there"}})
        out = self.s.store.get_message("wamid.SENT1")
        self.assertEqual((out["direction"], out["status"], out["text"]), ("out", "accepted", "Hello there"))
        self.assertEqual(self.s.tools.drafts.get(self.d).state["send"], "done")

    def test_happy_path_template(self):
        self.s.transport.add(OK)
        d = self.s.tools.draft_template(NUM2, "order_update", "en_US", ["Ann", "42"])["draft_id"]
        self.s.tools.apply_draft(d, self.approve(d))
        b = self.s.transport.calls[0]["body"]
        self.assertEqual(b["type"], "template")
        self.assertEqual(b["template"]["name"], "order_update")
        self.assertEqual(b["template"]["language"], {"code": "en_US"})
        self.assertEqual(b["template"]["components"],
                         [{"type": "body", "parameters": [{"type": "text", "text": "Ann"}, {"type": "text", "text": "42"}]}])
        self.assertEqual(self.s.store.get_message("wamid.SENT1")["text"], "[template:order_update]")

    def test_template_without_params_has_no_components(self):
        self.s.transport.add(OK)
        d = self.s.tools.draft_template(NUM2, "order_update", "en")["draft_id"]
        self.s.tools.apply_draft(d, self.approve(d))
        self.assertNotIn("components", self.s.transport.calls[0]["body"]["template"])

    def test_writes_disabled_by_default(self):
        s = make_stack(self, writes_enabled=False)
        inbound(s, "wamid.IN001", NUM)
        d = s.tools.draft_text(NUM, "x")["draft_id"]
        with self.assertRaises(WritesDisabled):
            s.tools.apply_draft(d, s.gate.grant(d))
        self.assertEqual(s.transport.calls, [])

    def test_writes_flag_must_be_literal_true(self):
        s = make_stack(self, writes_enabled="yes")
        self.assertFalse(s.cfg.writes_enabled)

    def test_missing_or_wrong_approval(self):
        for appr in (None, "", "appr_wrong", 5):
            with self.assertRaises(ApprovalRequired):
                self.s.tools.apply_draft(self.d, appr)
        self.assertEqual(self.s.transport.calls, [])

    def test_no_approver_configured(self):
        s = make_stack(self, approver=None)
        inbound(s, "wamid.IN001", NUM)
        d = s.tools.draft_text(NUM, "x")["draft_id"]
        with self.assertRaises(ApprovalRequired):
            s.tools.apply_draft(d, "anything")

    def test_approver_must_return_literal_true(self):
        for val in ("yes", 1, [1], {}, None):
            s = make_stack(self, approver=lambda i, a, p, v=val: v)
            inbound(s, "wamid.IN001", NUM)
            d = s.tools.draft_text(NUM, "x")["draft_id"]
            with self.assertRaises(ApprovalRequired):
                s.tools.apply_draft(d, "x")
            self.assertEqual(s.transport.calls, [])

    def test_approval_bound_to_other_draft(self):
        other = self.s.tools.draft_text(NUM, "different")["draft_id"]
        with self.assertRaises(ApprovalRequired):
            self.s.tools.apply_draft(self.d, self.approve(other))

    def test_approval_expires(self):
        tok = self.approve()
        self.s.clock.advance(601)
        inbound(self.s, "wamid.IN002", NUM, "again", NOW + 590)     # keep the 24 h window open
        with self.assertRaises(ApprovalRequired):
            self.s.tools.apply_draft(self.d, tok)

    def test_approval_single_use_and_no_double_send(self):
        self.s.transport.add(OK, OK)
        tok = self.approve()
        self.s.tools.apply_draft(self.d, tok)
        with self.assertRaises(DraftStateError):
            self.s.tools.apply_draft(self.d, self.approve())
        self.assertEqual(len(self.s.transport.calls), 1)

    def test_window_rechecked_at_apply(self):
        s = make_stack(self, draft_ttl_seconds=10 ** 6)
        inbound(s, "wamid.IN009", NUM, "hi")
        d = s.tools.draft_text(NUM, "x")["draft_id"]
        tok = s.gate.grant(d)
        s.clock.advance(86400)
        with self.assertRaises(WindowClosed):
            s.tools.apply_draft(d, tok)
        self.assertEqual(s.transport.calls, [])

    def test_opt_out_rechecked_at_apply(self):
        tok = self.approve()
        self.s.store.set_optout(NUM, True)
        with self.assertRaises(OptedOut):
            self.s.tools.apply_draft(self.d, tok)
        self.assertEqual(self.s.transport.calls, [])

    def test_allow_list_rechecked_at_apply(self):
        d = self.s.tools.drafts.create("text", {"kind": "text", "to": OTHER, "body": "x"})
        with self.assertRaises(TargetNotAllowed):
            self.s.tools.apply_draft(d.id, self.s.gate.grant(d.id))

    def test_template_allow_list_rechecked(self):
        d = self.s.tools.drafts.create("template", {"kind": "template", "to": NUM, "template": "promo",
                                                    "language": "en", "params": []})
        with self.assertRaises(TargetNotAllowed):
            self.s.tools.apply_draft(d.id, self.s.gate.grant(d.id))

    def test_phone_number_id_required(self):
        s = make_stack(self, phone_number_id=None)
        inbound(s, "wamid.IN001", NUM)
        d = s.tools.draft_text(NUM, "x")["draft_id"]
        with self.assertRaises(Unsupported):
            s.tools.apply_draft(d, s.gate.grant(d))

    def test_unknown_draft(self):
        with self.assertRaises(DraftNotFound):
            self.s.tools.apply_draft("drf_000000000000", "x")

    def test_failed_4xx_is_retryable_with_new_approval(self):
        self.s.transport.add(err(400, 131047, "Re-engagement message"), OK)
        with self.assertRaises(Exception):
            self.s.tools.apply_draft(self.d, self.approve())
        self.assertEqual(self.s.tools.drafts.get(self.d).state["send"], "failed")
        self.s.tools.apply_draft(self.d, self.approve())
        self.assertEqual(len(self.s.transport.calls), 2)

    def test_5xx_marks_unknown_and_blocks_retry(self):
        self.s.transport.add(err(500), OK)
        with self.assertRaises(ServerError) as cm:
            self.s.tools.apply_draft(self.d, self.approve())
        self.assertTrue(cm.exception.uncertain)
        self.assertEqual(self.s.tools.drafts.get(self.d).state["send"], "unknown")
        with self.assertRaises(DraftStateError) as cm2:
            self.s.tools.apply_draft(self.d, self.approve())
        self.assertIn("UNKNOWN", str(cm2.exception))
        self.assertEqual(len(self.s.transport.calls), 1)

    def test_network_error_marks_unknown(self):
        self.s.transport.add(TransportError("network error: timeout"), OK)
        with self.assertRaises(TransportError):
            self.s.tools.apply_draft(self.d, self.approve())
        self.assertEqual(self.s.tools.drafts.get(self.d).state["send"], "unknown")
        self.assertEqual(len(self.s.transport.calls), 1)

    def test_success_without_message_id_is_unknown(self):
        self.s.transport.add({"messages": []})
        with self.assertRaises(ServerError) as cm:
            self.s.tools.apply_draft(self.d, self.approve())
        self.assertTrue(cm.exception.uncertain)
        self.assertEqual(self.s.tools.drafts.get(self.d).state["send"], "unknown")

    def test_bad_message_id_shape_is_unknown(self):
        self.s.transport.add({"messages": [{"id": "../x"}]})
        with self.assertRaises(ServerError):
            self.s.tools.apply_draft(self.d, self.approve())

    def test_429_exhausted_is_not_unknown(self):
        self.s.transport.add(*[err(429, 130429)] * 4)
        with self.assertRaises(Exception):
            self.s.tools.apply_draft(self.d, self.approve())
        self.assertEqual(self.s.tools.drafts.get(self.d).state["send"], "failed")

    def test_token_not_in_errors(self):
        self.s.transport.add(err(400, 100, "bad EAAFAKETESTTOKEN0000000000000000"))
        with self.assertRaises(Exception) as cm:
            self.s.tools.apply_draft(self.d, self.approve())
        self.assertNotIn("EAAFAKETESTTOKEN", str(cm.exception))


class SendLimitTests(Base):
    def make(self, **kw):
        s = make_stack(self, **kw)
        inbound(s, "wamid.IN001", NUM)
        inbound(s, "wamid.IN002", NUM2)
        return s

    def send(self, s, num=NUM, text="hi"):
        d = s.tools.draft_text(num, text)
        s.transport.add({"messages": [{"id": "wamid.S%s" % (len(s.transport.calls) + 1) + "XXXX"}]})
        return s.tools.apply_draft(d["draft_id"], s.gate.grant(d["draft_id"]))

    def test_per_minute(self):
        s = self.make(send_per_minute=2)
        self.send(s, NUM)
        self.send(s, NUM2)
        with self.assertRaises(RateLimited):
            self.send(s, NUM)
        self.assertEqual(len(s.transport.calls), 2)
        s.clock.advance(61)
        inbound(s, "wamid.IN003", NUM, "x", NOW + 60)
        self.send(s, NUM)

    def test_per_recipient_per_day(self):
        s = self.make(send_per_recipient_per_day=2, send_per_minute=100)
        self.send(s, NUM)
        self.send(s, NUM)
        with self.assertRaises(RateLimited):
            self.send(s, NUM)
        self.send(s, NUM2)

    def test_per_day_global(self):
        s = self.make(send_per_day=2, send_per_minute=100)
        self.send(s, NUM)
        self.send(s, NUM2)
        with self.assertRaises(RateLimited):
            self.send(s, NUM)

    def test_limited_send_does_not_consume_approval_or_mark_state(self):
        s = self.make(send_per_minute=1)
        self.send(s, NUM)
        d = s.tools.draft_text(NUM2, "x")["draft_id"]
        tok = s.gate.grant(d)
        with self.assertRaises(RateLimited):
            s.tools.apply_draft(d, tok)
        self.assertNotIn("send", s.tools.drafts.get(d).state)


class RegistryWriteFlowTests(Base):
    def test_full_flow_via_registry(self):
        inbound(self.s, "wamid.IN001", NUM, "hi")
        reg = build_tool_registry(self.s.tools)
        r = call_tool(reg, "whatsapp_draft_text", {"number": NUM, "body": "ok"})
        self.assertFalse(r["isError"])
        did = r["result"]["draft_id"]
        r = call_tool(reg, "whatsapp_apply_draft", {"draft_id": did, "approval": "appr_guess"})
        self.assertTrue(r["isError"])
        self.assertEqual(r["error"]["type"], "approval_required")
        self.assertEqual(self.s.transport.calls, [])
