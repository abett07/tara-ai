import os
import tempfile
import unittest

from tests.helpers import ALICE, B, BOB, ME, MID, EID, ApprovalGate, Clock, OutlookConfig, create_outlook, empty, event, gerr, jr, make, msg
from tara_outlook import ApprovalRequired, DraftStateError
import tara_outlook


class Flow(unittest.TestCase):
    def test_read_reply_approve_send(self):
        clock, gate = Clock(), None
        gate = ApprovalGate(clock=clock)
        inbox = msg("1", subject="Lunch?", text="Are you free on Friday?")
        o, tr, _ = make([jr({"value": [inbox]}), jr(inbox), empty()], writes=True, sending=True, approver=gate, clock=clock)
        seen = o.mail.mail_list_messages(is_read=False)["messages"][0]
        d = o.mail.mail_draft_reply(seen["id"], "Yes, Friday works.")
        shown = o.drafts.outlook_show_draft(d["draft_id"])
        self.assertEqual((shown["payload"]["to"], shown["payload"]["comment"], shown["applied"]), ([ALICE], "Yes, Friday works.", False))
        tok = gate.grant(d["draft_id"], shown["payload_sha256"], shown["action"])
        clock.advance(599)
        r = o.drafts.outlook_apply_draft(d["draft_id"], tok)
        self.assertTrue(r["applied"])
        self.assertTrue(o.drafts.outlook_show_draft(d["draft_id"])["applied"])
        self.assertEqual([c["method"] for c in tr.calls], ["GET", "GET", "POST"])

    def test_token_one_second_late(self):
        clock = Clock()
        gate = ApprovalGate(clock=clock)
        o, tr, _ = make(writes=True, approver=gate, clock=clock)
        d = o.mail.mail_draft_create([BOB], "S", "B")
        tok = gate.grant(d["draft_id"], d["payload_sha256"], d["action"])
        clock.advance(601)
        with self.assertRaises(ApprovalRequired):
            o.drafts.outlook_apply_draft(d["draft_id"], tok)
        self.assertEqual(tr.calls, [])


class DraftStoreLimits(unittest.TestCase):
    def test_open_draft_cap(self):
        o, tr, _ = make()
        for i in range(100):
            o.mail.mail_draft_create([BOB], "S%d" % i, "B")
        with self.assertRaises(DraftStateError):
            o.mail.mail_draft_create([BOB], "one too many", "B")
        first = o.drafts.outlook_list_drafts()["drafts"][0]["draft_id"]
        o.drafts.outlook_discard_draft(first)
        o.mail.mail_draft_create([BOB], "now fits", "B")

    def test_list_drafts_shows_kind_and_action_only(self):
        o, tr, _ = make()
        o.mail.mail_draft_send([BOB], "S", "secret body")
        lst = o.drafts.outlook_list_drafts()
        self.assertEqual(set(lst["drafts"][0]), {"draft_id", "kind", "action", "state"})
        self.assertNotIn("secret body", str(lst))


class Misc(unittest.TestCase):
    def test_version_and_exports(self):
        self.assertEqual(tara_outlook.__version__, "0.1.0")
        for n in ("create_outlook", "OutlookConfig", "ApprovalGate", "call_tool", "build_tool_registry", "build_filter", "build_search"):
            self.assertTrue(hasattr(tara_outlook, n), n)

    def test_from_env_flow_defaults_off(self):
        cfg = OutlookConfig.from_env({})
        o = create_outlook(cfg)
        with self.assertRaises(tara_outlook.FeatureDisabled):
            o.mail.mail_list_messages()

    def test_default_timezone_is_chicago_everywhere(self):
        o, tr, _ = make([jr({"value": []}), jr(event("1"))])
        o.calendar.calendar_list_events("2026-12-14T00:00:00-06:00", "2026-12-15T00:00:00-06:00")
        self.assertIn("Central Standard Time", tr.last["headers"]["Prefer"])
        o.calendar.calendar_get_event(EID)
        self.assertIn("Central Standard Time", tr.last["headers"]["Prefer"])

    def test_registry_rebuild_is_independent(self):
        o, tr, _ = make()
        reg2 = build_registry = tara_outlook.build_tool_registry(o)
        self.assertEqual(set(reg2), set(o.registry))


if __name__ == "__main__":
    unittest.main()
