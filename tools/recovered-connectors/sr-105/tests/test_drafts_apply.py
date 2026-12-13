import unittest

from tests.helpers import (AGENT, ALICE, BOB, EVIL, Base, Clock, FakeSmtpServer, grant, make, mk)
import smtplib
from tara_agentmail import (ApprovalGate, ApprovalRequired, AutomatedSenderRefused, BadRequest, DraftNotFound, DraftStateError,
                            FeatureDisabled, NotFound, RateLimited, RecipientNotAllowed, SendRefused, UnknownOutcome,
                            WritesDisabled)


class Setup(Base):
    def setUp(self):
        self.clock = Clock()
        self.gate = ApprovalGate(clock=self.clock)

    def mk_am(self, messages=None, **kw):
        kw.setdefault("writes", True)
        kw.setdefault("approver", self.gate)
        kw.setdefault("clock", self.clock)
        return self.mkam(messages, **kw)

    def draft(self, am, to=(ALICE,), subject="Subj", body="Body", cc=None):
        return am.mail.mail_draft_new(list(to), subject, body, cc)

    def apply(self, am, d, tok=None):
        return am.drafts.agentmail_apply_draft(d["draft_id"], tok or grant(self.gate, d))


class Switches(Setup, unittest.TestCase):
    def test_disabled_blocks_everything(self):
        am, *_ = self.mkam(enabled=False)
        for fn in (lambda: am.mail.mail_poll(), lambda: am.mail.mail_draft_new([ALICE], "s", "b"),
                   lambda: am.drafts.agentmail_list_drafts(), lambda: am.drafts.agentmail_apply_draft("drf_000000000000"),
                   lambda: am.mail.agentmail_purge()):
            with self.assertRaises(FeatureDisabled):
                fn()

    def test_writes_off_refuses_apply_without_consuming_token(self):
        am, imap, smtp, *_ = self.mkam(writes=False, approver=self.gate, clock=self.clock)
        d = self.draft(am)
        tok = grant(self.gate, d)
        with self.assertRaises(WritesDisabled):
            am.drafts.agentmail_apply_draft(d["draft_id"], tok)
        self.assertEqual(smtp.events, [])
        am.cfg.writes_enabled = True
        self.assertTrue(am.drafts.agentmail_apply_draft(d["draft_id"], tok)["applied"])

    def test_drafting_works_with_writes_off(self):
        am, *_ = self.mkam(writes=False)
        self.assertEqual(self.draft(am)["will_send_to"], [ALICE])


class Allowlist(Setup, unittest.TestCase):
    def test_empty_allow_list_refuses_draft(self):
        am, *_ = self.mk_am(allowed=())
        with self.assertRaises(RecipientNotAllowed):
            self.draft(am)

    def test_unlisted_recipient_refused(self):
        am, *_ = self.mk_am()
        with self.assertRaises(RecipientNotAllowed):
            self.draft(am, to=[EVIL])
        with self.assertRaises(RecipientNotAllowed):
            self.draft(am, to=[ALICE], cc=[EVIL])

    def test_domain_entry(self):
        am, *_ = self.mk_am(allowed=["@example.test"])
        self.assertEqual(self.draft(am, to=[ALICE, BOB])["will_send_to"], [ALICE, BOB])

    def test_error_does_not_leak_address(self):
        am, *_ = self.mk_am()
        try:
            self.draft(am, to=[EVIL])
        except RecipientNotAllowed as e:
            self.assertNotIn(EVIL, str(e))

    def test_allow_list_rechecked_at_apply(self):
        am, imap, smtp, *_ = self.mk_am()
        d = self.draft(am)
        am.cfg.allowed_recipients = frozenset()
        with self.assertRaises(RecipientNotAllowed):
            self.apply(am, d)
        self.assertEqual(smtp.sent, [])


class ApplyFlow(Setup, unittest.TestCase):
    def test_draft_shows_exact_content_and_hash(self):
        am, *_ = self.mk_am()
        d = self.draft(am, cc=[BOB], subject="Plan", body="Details")
        p = d["payload"]
        self.assertEqual((p["from"], p["to"], p["cc"], p["subject"], p["body"]), (AGENT, [ALICE], [BOB], "Plan", "Details"))
        self.assertEqual(len(d["payload_sha256"]), 64)
        self.assertEqual(d["action"], "send_mail")
        shown = am.drafts.agentmail_show_draft(d["draft_id"])
        self.assertEqual((shown["payload"], shown["applied"]), (p, False))

    def test_apply_sends_exactly_once_with_exact_envelope(self):
        am, imap, smtp, *_ = self.mk_am()
        d = self.draft(am, cc=[BOB])
        r = self.apply(am, d)
        self.assertTrue(r["applied"])
        self.assertEqual(len(smtp.sent), 1)
        s = smtp.sent[0]
        self.assertEqual((s["from"], s["to"]), (AGENT, [ALICE, BOB]))
        self.assertEqual((s["msg"]["To"], s["msg"]["Cc"], s["msg"]["Subject"]), (ALICE, BOB, "Subj"))
        self.assertIsNone(s["msg"]["Bcc"])
        self.assertTrue(am.drafts.agentmail_show_draft(d["draft_id"])["applied"])

    def test_no_approver(self):
        am, imap, smtp, *_ = self.mk_am(approver=None)
        d = self.draft(am)
        with self.assertRaises(ApprovalRequired):
            am.drafts.agentmail_apply_draft(d["draft_id"], "x")
        self.assertEqual(smtp.events, [])

    def test_truthy_but_not_true_refused(self):
        for val in (1, "True", "yes", [1], object()):
            with self.subTest(val=val):
                am, imap, smtp, *_ = self.mk_am(approver=lambda *a, v=val: v)
                d = self.draft(am)
                with self.assertRaises(ApprovalRequired):
                    am.drafts.agentmail_apply_draft(d["draft_id"], "t")
                self.assertEqual(smtp.events, [])

    def test_approver_exception_refuses(self):
        def boom(*a):
            raise RuntimeError("x")
        am, imap, smtp, *_ = self.mk_am(approver=boom)
        d = self.draft(am)
        with self.assertRaises(ApprovalRequired):
            am.drafts.agentmail_apply_draft(d["draft_id"], "t")

    def test_missing_or_wrong_token(self):
        am, imap, smtp, *_ = self.mk_am()
        d = self.draft(am)
        for tok in (None, "", "appr_nope", 5):
            with self.subTest(tok=tok):
                with self.assertRaises(ApprovalRequired):
                    am.drafts.agentmail_apply_draft(d["draft_id"], tok)
        self.assertEqual(smtp.events, [])

    def test_token_single_use(self):
        am, imap, smtp, *_ = self.mk_am()
        d, d2 = self.draft(am), self.draft(am, subject="Other")
        tok = grant(self.gate, d)
        am.drafts.agentmail_apply_draft(d["draft_id"], tok)
        with self.assertRaises(DraftStateError):
            am.drafts.agentmail_apply_draft(d["draft_id"], tok)
        with self.assertRaises(ApprovalRequired):
            am.drafts.agentmail_apply_draft(d2["draft_id"], tok)
        self.assertEqual(len(smtp.sent), 1)

    def test_token_expires_after_600s(self):
        am, imap, smtp, *_ = self.mk_am()
        d = self.draft(am)
        tok = grant(self.gate, d)
        self.clock.advance(601)
        with self.assertRaises(ApprovalRequired):
            am.drafts.agentmail_apply_draft(d["draft_id"], tok)

    def test_token_valid_at_599s(self):
        am, imap, smtp, *_ = self.mk_am()
        d = self.draft(am)
        tok = grant(self.gate, d)
        self.clock.advance(599)
        self.assertTrue(am.drafts.agentmail_apply_draft(d["draft_id"], tok)["applied"])

    def test_token_bound_to_draft_hash_and_action(self):
        am, imap, smtp, *_ = self.mk_am()
        d = self.draft(am)
        bad_action = self.gate.grant(d["draft_id"], d["payload_sha256"], "send_reply")
        bad_hash = self.gate.grant(d["draft_id"], "0" * 64, d["action"])
        for tok in (bad_action, bad_hash):
            with self.assertRaises(ApprovalRequired):
                am.drafts.agentmail_apply_draft(d["draft_id"], tok)
        self.assertEqual(smtp.events, [])

    def test_grant_requires_hash_and_action(self):
        with self.assertRaises(ValueError):
            self.gate.grant("drf_000000000000", "", "send_mail")

    def test_tampered_draft_refused(self):
        am, imap, smtp, *_ = self.mk_am()
        d = self.draft(am)
        stored = am.core.drafts.get(d["draft_id"])
        stored._payload["subject"] = "changed after approval"
        with self.assertRaises(DraftStateError):
            self.apply(am, d)
        self.assertEqual(smtp.events, [])

    def test_payload_deep_copied(self):
        am, *_ = self.mk_am()
        d = self.draft(am)
        d["payload"]["to"].append(EVIL)
        self.assertEqual(am.core.drafts.get(d["draft_id"]).payload["to"], [ALICE])

    def test_unknown_or_malformed_draft_id(self):
        am, *_ = self.mk_am()
        for bad in ("drf_000000000000", "../x", None, "drf_zz"):
            with self.subTest(bad=bad):
                with self.assertRaises(DraftNotFound):
                    am.drafts.agentmail_show_draft(bad)

    def test_draft_expires(self):
        am, *_ = self.mk_am(draft_ttl_seconds=100)
        d = self.draft(am)
        self.clock.advance(101)
        with self.assertRaises(DraftStateError):
            self.apply(am, d)

    def test_discard(self):
        am, *_ = self.mk_am()
        d = self.draft(am)
        self.assertTrue(am.drafts.agentmail_discard_draft(d["draft_id"])["discarded"])
        self.assertFalse(am.drafts.agentmail_discard_draft(d["draft_id"])["discarded"])
        self.assertEqual(am.drafts.agentmail_list_drafts(), {"drafts": []})

    def test_draft_cap(self):
        am, *_ = self.mk_am(send_per_hour=1000, send_per_day=1000, send_per_recipient_per_day=1000)
        for i in range(100):
            self.draft(am, subject="s%d" % i)
        with self.assertRaises(DraftStateError):
            self.draft(am, subject="one more")

    def test_partial_refusal_reported(self):
        am, imap, smtp, *_ = self.mk_am(smtp=FakeSmtpServer(refused={BOB: (550, b"no")}))
        r = self.apply(am, self.draft(am, to=[ALICE, BOB]))
        self.assertEqual(r["partially_refused"], 1)


class FailureStates(Setup, unittest.TestCase):
    def test_certain_refusal_is_failed_and_needs_new_approval(self):
        smtp = FakeSmtpServer(send_error=smtplib.SMTPRecipientsRefused({ALICE: (550, b"no")}))
        am, imap, smtp, *_ = self.mk_am(smtp=smtp)
        d = self.draft(am)
        with self.assertRaises(SendRefused):
            self.apply(am, d)
        self.assertEqual(am.core.drafts.get(d["draft_id"]).state["send_mail"], "failed")
        smtp.send_error = None
        self.assertTrue(self.apply(am, d)["applied"])      # a NEW approval token
        self.assertEqual(len(smtp.sent), 1)

    def test_failed_retry_without_new_token_refused(self):
        smtp = FakeSmtpServer(send_error=smtplib.SMTPDataError(554, b"no"))
        am, imap, smtp, *_ = self.mk_am(smtp=smtp)
        d = self.draft(am)
        tok = grant(self.gate, d)
        with self.assertRaises(SendRefused):
            am.drafts.agentmail_apply_draft(d["draft_id"], tok)
        smtp.send_error = None
        with self.assertRaises(ApprovalRequired):
            am.drafts.agentmail_apply_draft(d["draft_id"], tok)
        self.assertEqual(smtp.sent, [])

    def test_unknown_outcome_never_auto_retried(self):
        smtp = FakeSmtpServer(send_error=smtplib.SMTPServerDisconnected("gone"))
        am, imap, smtp, *_ = self.mk_am(smtp=smtp)
        d = self.draft(am)
        with self.assertRaises(UnknownOutcome):
            self.apply(am, d)
        self.assertEqual(am.core.drafts.get(d["draft_id"]).state["send_mail"], "unknown")
        smtp.send_error = None
        with self.assertRaises(DraftStateError):
            self.apply(am, d)
        self.assertEqual((len(smtp.connects), smtp.sent), (1, []))

    def test_unexpected_exception_marks_unknown(self):
        am, imap, smtp, *_ = self.mk_am()
        am.core.smtp.send = lambda *a: (_ for _ in ()).throw(KeyError("x"))
        d = self.draft(am)
        with self.assertRaises(KeyError):
            self.apply(am, d)
        self.assertEqual(am.core.drafts.get(d["draft_id"]).state["send_mail"], "unknown")

    def test_unknown_outcome_counts_against_quota(self):
        smtp = FakeSmtpServer(send_error=smtplib.SMTPServerDisconnected("gone"))
        am, imap, smtp, *_ = self.mk_am(smtp=smtp, send_per_hour=1)
        d = self.draft(am)
        with self.assertRaises(UnknownOutcome):
            self.apply(am, d)
        with self.assertRaises(RateLimited):
            self.draft(am, subject="again")

    def test_double_apply_after_success_refused(self):
        am, imap, smtp, *_ = self.mk_am()
        d = self.draft(am)
        self.apply(am, d)
        with self.assertRaises(DraftStateError):
            self.apply(am, d)
        self.assertEqual(len(smtp.sent), 1)


class Quotas(Setup, unittest.TestCase):
    def test_hourly_quota_and_retry_after(self):
        am, imap, smtp, *_ = self.mk_am(send_per_hour=2, send_per_recipient_per_day=100)
        for i in range(2):
            self.apply(am, self.draft(am, subject="s%d" % i))
            self.clock.advance(60)
        with self.assertRaises(RateLimited) as cm:
            self.draft(am, subject="third")
        self.assertEqual(cm.exception.retry_after, 3600 - 120)
        self.assertTrue(cm.exception.retryable)
        self.clock.advance(3600 - 120)
        self.draft(am, subject="third")

    def test_daily_quota(self):
        am, *_ = self.mk_am(send_per_hour=100, send_per_day=3, send_per_recipient_per_day=100)
        for i in range(3):
            self.apply(am, self.draft(am, subject="s%d" % i))
            self.clock.advance(3601)
        with self.assertRaises(RateLimited):
            self.draft(am, subject="x")

    def test_per_recipient_quota(self):
        am, *_ = self.mk_am(send_per_recipient_per_day=1)
        self.apply(am, self.draft(am, to=[ALICE]))
        with self.assertRaises(RateLimited):
            self.draft(am, to=[ALICE, BOB])
        self.assertTrue(self.draft(am, to=[BOB])["draft_id"])

    def test_zero_quota_disables_sending(self):
        am, *_ = self.mk_am(send_per_hour=0)
        with self.assertRaises(RateLimited) as cm:
            self.draft(am)
        self.assertFalse(cm.exception.retryable)

    def test_quota_rechecked_at_apply(self):
        am, imap, smtp, *_ = self.mk_am(send_per_hour=1)
        d1 = self.draft(am, subject="one")
        d2 = self.draft(am, subject="two")
        self.apply(am, d1)
        with self.assertRaises(RateLimited):
            self.apply(am, d2)
        self.assertEqual(len(smtp.sent), 1)

    def test_send_is_logged_before_smtp(self):
        am, imap, smtp, *_ = self.mk_am()
        seen = []
        orig = am.core.smtp.send
        am.core.smtp.send = lambda *a: (seen.append(am.core.store.stats()["send_log_rows"]), orig(*a))[1]
        self.apply(am, self.draft(am))
        self.assertEqual(seen, [1])


class Replies(Setup, unittest.TestCase):
    def inbox(self, **kw):
        return {1: mk(mid="<orig@example.test>", subject="Lunch?", body="Are you free?", **kw)}

    def test_reply_draft_fields(self):
        am, imap, smtp, *_ = self.mk_am(self.inbox(headers={"References": "<root@example.test>"}))
        d = am.mail.mail_draft_reply(1, 7, "Yes, Friday.")
        p = d["payload"]
        self.assertEqual((p["to"], p["subject"], p["body"], p["in_reply_to"]), ([ALICE], "Re: Lunch?", "Yes, Friday.", "<orig@example.test>"))
        self.assertEqual(p["references"], ["<root@example.test>"])
        self.assertEqual(d["action"], "send_reply")
        self.assertEqual(d["kind"], "mail_reply")

    def test_reply_does_not_quote_original(self):
        am, *_ = self.mk_am(self.inbox())
        d = am.mail.mail_draft_reply(1, 7, "Yes.")
        self.assertNotIn("Are you free", str(d["payload"]))

    def test_re_prefix_not_doubled(self):
        am, *_ = self.mk_am({1: mk(subject="RE: Lunch?", mid="<o@example.test>")})
        self.assertEqual(am.mail.mail_draft_reply(1, 7, "ok")["payload"]["subject"], "RE: Lunch?")

    def test_reply_sent_with_threading_headers(self):
        am, imap, smtp, *_ = self.mk_am(self.inbox())
        self.apply(am, am.mail.mail_draft_reply(1, 7, "Yes."))
        m = smtp.sent[0]["msg"]
        self.assertEqual(m["In-Reply-To"], "<orig@example.test>")
        self.assertEqual(smtp.sent[0]["to"], [ALICE])

    def test_reply_to_header_used_but_still_allow_listed(self):
        am, *_ = self.mk_am(self.inbox(headers={"Reply-To": EVIL}))
        with self.assertRaises(RecipientNotAllowed):
            am.mail.mail_draft_reply(1, 7, "Yes.")
        am2, *_ = self.mk_am(self.inbox(headers={"Reply-To": BOB}))
        self.assertEqual(am2.mail.mail_draft_reply(1, 7, "Yes.")["payload"]["to"], [BOB])

    def test_automated_mail_never_replied_to(self):
        for hdr in ({"Auto-Submitted": "auto-generated"}, {"Precedence": "bulk"}, {"List-Id": "<l.example.test>"}):
            with self.subTest(hdr=hdr):
                am, *_ = self.mk_am(self.inbox(headers=hdr))
                with self.assertRaises(AutomatedSenderRefused):
                    am.mail.mail_draft_reply(1, 7, "hi")

    def test_noreply_and_out_of_office_refused(self):
        am, *_ = self.mk_am({1: mk(frm="noreply@example.test", mid="<n@example.test>")})
        with self.assertRaises(AutomatedSenderRefused):
            am.mail.mail_draft_reply(1, 7, "hi")
        am2, *_ = self.mk_am({1: mk(subject="Out of office", mid="<o@example.test>")})
        with self.assertRaises(AutomatedSenderRefused):
            am2.mail.mail_draft_reply(1, 7, "hi")

    def test_reply_uidvalidity_mismatch(self):
        am, *_ = self.mk_am(self.inbox())
        with self.assertRaises(NotFound):
            am.mail.mail_draft_reply(1, 8, "hi")

    def test_reply_without_sender(self):
        am, *_ = self.mk_am({1: mk(frm="garbage", mid="<g@example.test>")})
        with self.assertRaises(BadRequest):
            am.mail.mail_draft_reply(1, 7, "hi")

    def test_reply_to_self_refused(self):
        am, *_ = self.mk_am({1: mk(frm=AGENT, mid="<s@example.test>")}, allowed=[AGENT])
        with self.assertRaises(BadRequest):
            am.mail.mail_draft_reply(1, 7, "hi")

    def test_hostile_subject_cannot_inject_headers(self):
        raw = mk(mid="<h@example.test>").replace(b"Subject: Hello", b"Subject: x =?utf-8?q?=0D=0ABcc:_evil=40evil.test?=")
        am, imap, smtp, *_ = self.mk_am({1: raw})
        self.apply(am, am.mail.mail_draft_reply(1, 7, "ok"))
        m = smtp.sent[0]["msg"]
        self.assertIsNone(m["Bcc"])
        self.assertEqual(smtp.sent[0]["to"], [ALICE])

    def test_wrong_kind_action_pair_cannot_apply(self):
        am, imap, smtp, *_ = self.mk_am(self.inbox())
        d = am.mail.mail_draft_reply(1, 7, "ok")
        am.core.drafts.get(d["draft_id"]).action = "send_mail"
        with self.assertRaises(DraftStateError):
            self.apply(am, d)


if __name__ == "__main__":
    unittest.main()
