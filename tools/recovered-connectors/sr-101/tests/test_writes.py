import json
import unittest

from helpers import B, CHAN, CHAT, MSG, TEAM, ApprovalGate, Clock, SEND_SCOPES, READ_SCOPES, gerr, jr, make
from tara_teams import (AccessDenied, ApprovalRequired, DraftNotFound, DraftStateError, NotAllowed, ScopeMissing,
                        ServerError, WritesDisabled)

CH_TARGET = "channel:%s/%s" % (TEAM, CHAN)
CHAT_TARGET = "chat:" + CHAT


class Base(unittest.TestCase):
    def setUp(self):
        self.clock = Clock()
        self.gate = ApprovalGate(clock=self.clock)

    def mk(self, responses=(), **kw):
        kw.setdefault("writes", True)
        kw.setdefault("approver", self.gate)
        kw.setdefault("allowed_send_targets", [CH_TARGET, CHAT_TARGET])
        return make(responses, clock=self.clock, **kw)


class Drafts(Base):
    def test_draft_is_local_only(self):
        t, tr, _s, _p = self.mk()
        d = t.tools.teams_draft_chat_message(CHAT, "hello team")
        self.assertEqual(tr.calls, [])
        self.assertFalse(d["sent"])
        self.assertIn("Nothing was sent", d["notice"])
        self.assertRegex(d["draft_id"], r"^drf_[0-9a-f]{12}$")

    def test_draft_works_even_when_writes_disabled(self):
        t, tr, _s, _p = self.mk(writes=False)
        self.assertIn("draft_id", t.tools.teams_draft_chat_message(CHAT, "hi"))

    def test_draft_requires_allowed_target(self):
        t, _tr, _s, _p = self.mk(allowed_send_targets=[])
        with self.assertRaises(NotAllowed):
            t.tools.teams_draft_chat_message(CHAT, "hi")
        t, _tr, _s, _p = self.mk(allowed_send_targets=[CHAT_TARGET])
        with self.assertRaises(NotAllowed):
            t.tools.teams_draft_channel_message(TEAM, CHAN, "hi")

    def test_body_validation(self):
        t, _tr, _s, _p = self.mk(max_body_chars=20)
        for bad in ("", "   ", None, 5, "x" * 21, "bad\x00char", "esc\x1b[0m"):
            with self.subTest(bad=bad):
                with self.assertRaises(ValueError):
                    t.tools.teams_draft_chat_message(CHAT, bad)
        t.tools.teams_draft_chat_message(CHAT, "line1\nline2\ttab")

    def test_id_validation(self):
        t, _tr, _s, _p = self.mk()
        with self.assertRaises(ValueError):
            t.tools.teams_draft_channel_message(TEAM, "../x", "hi")
        with self.assertRaises(ValueError):
            t.tools.teams_draft_channel_message(TEAM, CHAN, "hi", reply_to_message_id="a/b")

    def test_discard_and_unknown_draft(self):
        t, _tr, _s, _p = self.mk()
        d = t.tools.teams_draft_chat_message(CHAT, "hi")
        self.assertTrue(t.tools.teams_discard_draft(d["draft_id"])["discarded"])
        self.assertFalse(t.tools.teams_discard_draft(d["draft_id"])["discarded"])
        with self.assertRaises(DraftNotFound):
            t.tools.teams_send_draft(d["draft_id"], "x")
        with self.assertRaises(DraftNotFound):
            t.tools.teams_send_draft("drf_not_a_real_id", "x")

    def test_draft_expires(self):
        t, tr, _s, _p = self.mk()
        d = t.tools.teams_draft_chat_message(CHAT, "hi")
        self.clock.t += 3601
        with self.assertRaises(DraftStateError):
            t.tools.teams_send_draft(d["draft_id"], self.gate.grant(d["draft_id"]))
        self.assertEqual(tr.calls, [])

    def test_too_many_drafts(self):
        t, _tr, _s, _p = self.mk()
        t.core.drafts.max_drafts = 3
        for _ in range(3):
            t.tools.teams_draft_chat_message(CHAT, "hi")
        with self.assertRaises(DraftStateError):
            t.tools.teams_draft_chat_message(CHAT, "hi")


class Send(Base):
    def draft(self, t, kind="chat"):
        if kind == "chat":
            return t.tools.teams_draft_chat_message(CHAT, "Hello <b>team</b> & friends")["draft_id"]
        if kind == "channel":
            return t.tools.teams_draft_channel_message(TEAM, CHAN, "Channel post")["draft_id"]
        return t.tools.teams_draft_channel_message(TEAM, CHAN, "A reply", reply_to_message_id=MSG)["draft_id"]

    def test_chat_send_happy_path_posts_text_not_html(self):
        t, tr, _s, _p = self.mk([jr({"id": "m1", "createdDateTime": "2026-12-13T10:00:00Z"}, 201)])
        did = self.draft(t)
        r = t.tools.teams_send_draft(did, self.gate.grant(did))
        self.assertEqual((r["sent"], r["message_id"], r["target"]), (True, "m1", CHAT_TARGET))
        self.assertEqual(tr.last["method"], "POST")
        self.assertEqual(tr.last["url"], B + "/chats/%s/messages" % CHAT)
        self.assertEqual(tr.last["body"], {"body": {"contentType": "text", "content": "Hello <b>team</b> & friends"}})

    def test_channel_and_reply_paths(self):
        t, tr, _s, _p = self.mk([jr({"id": "m1"}, 201), jr({"id": "m2"}, 201)])
        d1, d2 = self.draft(t, "channel"), self.draft(t, "reply")
        t.tools.teams_send_draft(d1, self.gate.grant(d1))
        self.assertEqual(tr.last["url"], B + "/teams/%s/channels/%s/messages" % (TEAM, CHAN))
        t.tools.teams_send_draft(d2, self.gate.grant(d2))
        self.assertEqual(tr.last["url"], B + "/teams/%s/channels/%s/messages/%s/replies" % (TEAM, CHAN, MSG))

    def test_writes_disabled(self):
        t, tr, _s, prov = self.mk(writes=False)
        did = self.draft(t)
        tok = self.gate.grant(did)
        with self.assertRaises(WritesDisabled):
            t.tools.teams_send_draft(did, tok)
        self.assertEqual((tr.calls, prov.calls), ([], []))
        self.assertIn(tok, self.gate._grants)          # approval token NOT consumed

    def test_scope_missing_does_not_consume_approval(self):
        t, tr, _s, _p = self.mk(scopes=READ_SCOPES)
        did = self.draft(t)
        tok = self.gate.grant(did)
        with self.assertRaises(ScopeMissing):
            t.tools.teams_send_draft(did, tok)
        self.assertIn(tok, self.gate._grants)
        self.assertEqual(tr.calls, [])

    def test_send_scope_must_match_kind(self):
        t, _tr, _s, _p = self.mk(scopes=READ_SCOPES + ["ChatMessage.Send"])
        did = self.draft(t, "channel")
        with self.assertRaises(ScopeMissing):
            t.tools.teams_send_draft(did, self.gate.grant(did))

    def test_no_approver(self):
        t, tr, _s, _p = self.mk(approver=None)
        did = self.draft(t)
        with self.assertRaises(ApprovalRequired):
            t.tools.teams_send_draft(did, "appr_whatever")
        self.assertEqual(tr.calls, [])

    def test_missing_wrong_or_forged_approval(self):
        t, tr, _s, _p = self.mk()
        did = self.draft(t)
        for bad in (None, "", "yes", "appr_forged", True, 1):
            with self.subTest(bad=bad):
                with self.assertRaises(ApprovalRequired):
                    t.tools.teams_send_draft(did, bad)
        self.assertEqual(tr.calls, [])

    def test_only_literal_true_approves(self):
        for val in (1, "yes", [1], object()):
            t, tr, _s, _p = self.mk(approver=lambda d, a, p, v=val: v)
            did = self.draft(t)
            with self.subTest(val=val):
                with self.assertRaises(ApprovalRequired):
                    t.tools.teams_send_draft(did, "x")
            self.assertEqual(tr.calls, [])

    def test_approver_exception_refuses(self):
        def boom(*a):
            raise RuntimeError("secret")
        t, tr, _s, _p = self.mk(approver=boom)
        did = self.draft(t)
        with self.assertRaises(ApprovalRequired) as cm:
            t.tools.teams_send_draft(did, "x")
        self.assertNotIn("secret", str(cm.exception))
        self.assertEqual(tr.calls, [])

    def test_approval_expires_after_600_seconds(self):
        t, tr, _s, _p = self.mk([jr({"id": "m"}, 201)] * 2)
        d1, d2 = self.draft(t), self.draft(t)
        tok1, tok2 = self.gate.grant(d1), self.gate.grant(d2)
        self.clock.t += 600
        t.tools.teams_send_draft(d1, tok1)          # exactly at ttl still valid
        self.clock.t += 1
        with self.assertRaises(ApprovalRequired):
            t.tools.teams_send_draft(d2, tok2)
        self.assertEqual(len(tr.calls), 1)

    def test_approval_bound_to_draft_hash_and_action(self):
        t, tr, _s, _p = self.mk([jr({"id": "m"}, 201)])
        d1, d2 = self.draft(t), self.draft(t)
        tok = self.gate.grant(d1)
        with self.assertRaises(ApprovalRequired):
            t.tools.teams_send_draft(d2, tok)           # other draft
        sha = t.core.drafts._d[d1].sha256
        bad_sha = self.gate.grant(d1, payload_sha256="0" * 64)
        with self.assertRaises(ApprovalRequired):
            t.tools.teams_send_draft(d1, bad_sha)
        wrong_action = self.gate.grant(d1, payload_sha256=sha, action="delete")
        with self.assertRaises(ApprovalRequired):
            t.tools.teams_send_draft(d1, wrong_action)
        self.assertEqual(tr.calls, [])
        t.tools.teams_send_draft(d1, tok)               # mismatching attempts did not consume the right token
        self.assertEqual(len(tr.calls), 1)

    def test_single_use_and_done_state(self):
        t, tr, _s, _p = self.mk([jr({"id": "m"}, 201)])
        did = self.draft(t)
        tok = self.gate.grant(did)
        t.tools.teams_send_draft(did, tok)
        with self.assertRaises(DraftStateError):
            t.tools.teams_send_draft(did, self.gate.grant(did))      # already sent: even a fresh approval is refused
        self.assertFalse(self.gate(did, tok, {"payload_sha256": "x"}))       # the used token is gone
        self.assertEqual(len(tr.calls), 1)

    def test_429_retry_then_sent_once(self):
        t, tr, sleeps, _p = self.mk([gerr(429, headers={"Retry-After": "3"}), jr({"id": "m"}, 201)])
        did = self.draft(t)
        t.tools.teams_send_draft(did, self.gate.grant(did))
        self.assertEqual(len(tr.calls), 2)
        self.assertGreaterEqual(sleeps[0], 3)

    def test_503_marks_unknown_and_blocks_resend(self):
        t, tr, _s, _p = self.mk([gerr(503)])
        did = self.draft(t)
        with self.assertRaises(ServerError) as cm:
            t.tools.teams_send_draft(did, self.gate.grant(did))
        self.assertTrue(cm.exception.uncertain)
        with self.assertRaises(DraftStateError) as cm2:
            t.tools.teams_send_draft(did, self.gate.grant(did))
        self.assertIn("unknown", str(cm2.exception))
        self.assertEqual(len(tr.calls), 1)

    def test_definite_failure_allows_retry_with_new_approval(self):
        t, tr, _s, _p = self.mk([gerr(403, "no"), jr({"id": "m"}, 201)])
        did = self.draft(t)
        with self.assertRaises(AccessDenied):
            t.tools.teams_send_draft(did, self.gate.grant(did))
        self.assertEqual(t.core.drafts._d[did].state["send"], "failed")
        t.tools.teams_send_draft(did, self.gate.grant(did))
        self.assertEqual(t.core.drafts._d[did].state["send"], "done")

    def test_allow_list_rechecked_at_send(self):
        t, tr, _s, _p = self.mk()
        did = self.draft(t)
        t.cfg.allowed_send_targets = frozenset()
        tok = self.gate.grant(did)
        with self.assertRaises(NotAllowed):
            t.tools.teams_send_draft(did, tok)
        self.assertEqual(tr.calls, [])
        self.assertIn(tok, self.gate._grants)

    def test_enabled_switch_blocks_send(self):
        t, tr, _s, _p = self.mk()
        did = self.draft(t)
        t.cfg.enabled = False
        with self.assertRaises(Exception) as cm:
            t.tools.teams_send_draft(did, self.gate.grant(did))
        self.assertEqual(cm.exception.code, "feature_disabled")

    def test_response_without_id_is_ok(self):
        t, _tr, _s, _p = self.mk([jr({}, 201)])
        did = self.draft(t)
        self.assertIsNone(t.tools.teams_send_draft(did, self.gate.grant(did))["message_id"])

    def test_result_never_contains_token(self):
        t, _tr, _s, _p = self.mk([jr({"id": "m"}, 201)])
        did = self.draft(t)
        from helpers import TOKEN
        self.assertNotIn(TOKEN, json.dumps(t.tools.teams_send_draft(did, self.gate.grant(did))))


if __name__ == "__main__":
    unittest.main()
