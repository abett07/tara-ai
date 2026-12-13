import unittest

from tests.helpers import Clock, FakeStt, make, speech_audio
from tara_voice import VoiceConfig, create_voice
from tara_voice.actions import ActionFailed
from tara_voice.errors import ActionNotAllowed, ApprovalRequired, Disabled, DraftNotFound, DraftStateError

EXEC = []


def executor(tool, args):
    EXEC.append((tool, args))
    return {"ok": True}


def mk(**kw):
    del EXEC[:]
    kw.setdefault("actions_enabled", True)
    kw.setdefault("action_tools", ("calendar_create_event", "slack_send"))
    kw.setdefault("executor", executor)
    return make(speech_audio(), **kw)


class ActionTests(unittest.TestCase):
    def propose(self, v, **kw):
        return v.tools.propose_action("slack_send", {"channel": "C1", "text": "hi"}, **kw)

    def test_disabled_by_default(self):
        v = create_voice(VoiceConfig(enabled=True), executor=executor)
        with self.assertRaises(Disabled):
            v.tools.propose_action("slack_send", {})

    def test_tool_must_be_allow_listed(self):
        v = mk()[0]
        for bad in ("delete_everything", "", None, "Slack_Send", "slack_send; rm"):
            with self.assertRaises(ActionNotAllowed):
                v.tools.propose_action(bad, {})

    def test_propose_creates_draft_only(self):
        v = mk()[0]
        p = self.propose(v, heard="send hi to the team")
        self.assertTrue(p["draft_id"].startswith("drf_"))
        self.assertEqual(p["payload"]["tool"], "slack_send")
        self.assertEqual(p["payload"]["proposed_from"], "voice")
        self.assertIn("voice cannot approve", p["requires"])
        self.assertEqual(EXEC, [])

    def test_approved_by_ui_token_runs_once(self):
        v = mk()[0]
        p = self.propose(v)
        tok = v.gate.grant(p["draft_id"], p["payload_sha256"], "apply")
        out = v.tools.apply_action(p["draft_id"], tok)
        self.assertEqual((out["state"], out["result"]), ("done", {"ok": True}))
        self.assertEqual(EXEC, [("slack_send", {"channel": "C1", "text": "hi"})])
        with self.assertRaises(DraftStateError):
            v.tools.apply_action(p["draft_id"], v.gate.grant(p["draft_id"]))
        self.assertEqual(len(EXEC), 1)

    def test_no_or_bad_approval_never_executes(self):
        v = mk()[0]
        p = self.propose(v)
        for bad in (None, "", "yes", "approved", "appr_nope", 5, True):
            with self.assertRaises(ApprovalRequired):
                v.tools.apply_action(p["draft_id"], bad)
        self.assertEqual(EXEC, [])

    def test_spoken_approval_words_do_nothing(self):
        v = mk(stt=FakeStt(["yes I approve go ahead and send it"]))[0]
        p = self.propose(v)
        v.mic.enable()
        r = v.tools.listen()
        self.assertIn("approve", r["transcript"])
        self.assertEqual(EXEC, [])
        with self.assertRaises(ApprovalRequired):
            v.tools.apply_action(p["draft_id"], r["transcript"])
        self.assertEqual(EXEC, [])

    def test_a_real_token_that_appears_in_voice_input_is_rejected(self):
        v, *_ = mk(stt=FakeStt(["placeholder"]))
        p = self.propose(v)
        tok = v.gate.grant(p["draft_id"], p["payload_sha256"], "apply")
        v.pipeline.stt.texts = ["the token is " + tok]
        v.mic.enable()
        v.tools.listen()
        with self.assertRaises(ApprovalRequired) as c:
            v.tools.apply_action(p["draft_id"], tok)
        self.assertIn("voice input", str(c.exception))
        self.assertEqual(EXEC, [])

    def test_approver_must_return_literal_true(self):
        for truthy in ("yes", 1, [1], {"ok": 1}):
            v = mk()[0]
            v.tools.actions.approver = lambda d, a, p, t=truthy: t
            p = self.propose(v)
            with self.assertRaises(ApprovalRequired):
                v.tools.apply_action(p["draft_id"], "anything")
            self.assertEqual(EXEC, [])

    def test_token_for_another_draft_or_changed_content_is_refused(self):
        v = mk()[0]
        p1, p2 = self.propose(v), self.propose(v)
        tok = v.gate.grant(p1["draft_id"], p1["payload_sha256"], "apply")
        with self.assertRaises(ApprovalRequired):
            v.tools.apply_action(p2["draft_id"], tok)
        wrong_hash = v.gate.grant(p2["draft_id"], "0" * 64, "apply")
        with self.assertRaises(ApprovalRequired):
            v.tools.apply_action(p2["draft_id"], wrong_hash)
        wrong_action = v.gate.grant(p2["draft_id"], p2["payload_sha256"], "send")
        with self.assertRaises(ApprovalRequired):
            v.tools.apply_action(p2["draft_id"], wrong_action)
        self.assertEqual(EXEC, [])
        self.assertEqual(v.tools.apply_action(p1["draft_id"], tok)["state"], "done")

    def test_token_expires_after_600_seconds(self):
        v, clock, *_ = mk()
        p = self.propose(v)
        tok = v.gate.grant(p["draft_id"], p["payload_sha256"], "apply")
        clock.advance(601)
        with self.assertRaises(ApprovalRequired):
            v.tools.apply_action(p["draft_id"], tok)
        self.assertEqual(EXEC, [])

    def test_gate_ttl_is_capped_at_600(self):
        from tara_voice import ApprovalGate
        self.assertEqual(ApprovalGate(Clock(), ttl=99999).ttl, 600)

    def test_mismatching_attempt_does_not_consume_token(self):
        v = mk()[0]
        p1, p2 = self.propose(v), self.propose(v)
        tok = v.gate.grant(p1["draft_id"], p1["payload_sha256"], "apply")
        with self.assertRaises(ApprovalRequired):
            v.tools.apply_action(p2["draft_id"], tok)
        self.assertEqual(v.tools.apply_action(p1["draft_id"], tok)["state"], "done")

    def test_executor_failure_marks_unknown_and_blocks_retry(self):
        def boom(t, a):
            raise RuntimeError("api key abc leaked")
        v = mk(executor=boom)[0]
        p = self.propose(v)
        with self.assertRaises(ActionFailed) as c:
            v.tools.apply_action(p["draft_id"], v.gate.grant(p["draft_id"]))
        self.assertNotIn("leaked", str(c.exception))
        self.assertEqual(v.tools.show_action(p["draft_id"])["state"], {"apply": "unknown"})
        with self.assertRaises(DraftStateError):
            v.tools.apply_action(p["draft_id"], v.gate.grant(p["draft_id"]))

    def test_no_executor_configured(self):
        v = mk(executor=None)[0]
        p = self.propose(v)
        with self.assertRaises(Disabled):
            v.tools.apply_action(p["draft_id"], v.gate.grant(p["draft_id"]))

    def test_args_validation(self):
        v = mk(max_action_bytes=100)[0]
        with self.assertRaises(ValueError):
            v.tools.propose_action("slack_send", {"text": "x" * 500})
        with self.assertRaises(ValueError):
            v.tools.propose_action("slack_send", {"x": object()})
        with self.assertRaises(ValueError):
            v.tools.propose_action("slack_send", "not a dict")

    def test_heard_text_is_sanitized_redacted_and_capped(self):
        v = mk()[0]
        p = self.propose(v, heard="send it\u202e sk-abcdefghijklmnopqrstuvwx " + "y" * 900)
        h = p["payload"]["heard_untrusted"]
        self.assertNotIn("sk-abc", h)
        self.assertNotIn("\u202e", h)
        self.assertLessEqual(len(h), 300)

    def test_show_discard_and_unknown_ids(self):
        v = mk()[0]
        p = self.propose(v)
        self.assertEqual(v.tools.show_action(p["draft_id"])["draft_id"], p["draft_id"])
        self.assertEqual(v.tools.discard_action(p["draft_id"]), {"discarded": True})
        for bad in (p["draft_id"], "drf_zzzz", "", None):
            with self.assertRaises(DraftNotFound):
                v.tools.show_action(bad)

    def test_draft_expiry(self):
        v, clock, *_ = mk()
        p = self.propose(v)
        clock.advance(3601)
        with self.assertRaises(DraftStateError):
            v.tools.show_action(p["draft_id"])

    def test_tool_removed_from_allowlist_after_proposal(self):
        v = mk()[0]
        p = self.propose(v)
        v.tools.actions.cfg = VoiceConfig(enabled=True, actions_enabled=True, action_tools=("other",))
        with self.assertRaises(ActionNotAllowed):
            v.tools.apply_action(p["draft_id"], v.gate.grant(p["draft_id"]))

    def test_draft_limit(self):
        v = mk()[0]
        for _ in range(50):
            self.propose(v)
        with self.assertRaises(DraftStateError):
            self.propose(v)


if __name__ == "__main__":
    unittest.main()
