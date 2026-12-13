import json
import unittest

from tara_push import build_tool_registry, call_tool, create_push
from tests.helpers import Base, TOKEN, TOPIC


class RegistryTests(Base):
    def test_tool_names_and_schemas(self):
        self.build()
        self.assertEqual(sorted(self.reg), ["push_apply_draft", "push_delivery_log", "push_discard_draft", "push_draft_detail",
                                            "push_flush_digest", "push_forget_log", "push_info", "push_notify"])
        for spec in self.reg.values():
            self.assertEqual(spec["inputSchema"]["type"], "object")
            self.assertIs(spec["inputSchema"]["additionalProperties"], False)
            self.assertTrue(spec["description"])
            json.dumps(spec["inputSchema"])

    def test_notify_schema_has_no_free_text(self):
        self.build()
        props = self.reg["push_notify"]["inputSchema"]["properties"]
        self.assertEqual(sorted(props), ["category", "dedup_key", "priority", "ref"])

    def test_info(self):
        self.build(quiet_hours=("22:00", "07:00"))
        r = call_tool(self.reg, "push_info")
        self.assertFalse(r["isError"])
        info = r["result"]
        self.assertEqual((info["backend"], info["server_host"], info["quiet_hours"]), ("ntfy", "pi.tail1234.ts.net", ["22:00", "07:00"]))
        self.assertNotIn(TOPIC, json.dumps(info))
        self.assertTrue(info["topic_configured"])

    def test_notify_via_registry(self):
        self.build()
        r = call_tool(self.reg, "push_notify", {"category": "approval", "priority": "high"})
        self.assertEqual(r["result"]["status"], "sent")

    def test_unexpected_args_rejected(self):
        self.build()
        r = call_tool(self.reg, "push_notify", {"category": "approval", "body": "x"})
        self.assertEqual(r["error"]["type"], "invalid_arguments")
        self.assertEqual(self.transport.calls, [])

    def test_disabled_error_mapping(self):
        self.build(enabled=False)
        r = call_tool(self.reg, "push_notify", {"category": "approval"})
        self.assertEqual((r["isError"], r["error"]["type"]), (True, "feature_disabled"))

    def test_invalid_notification_error(self):
        self.build()
        r = call_tool(self.reg, "push_notify", {"category": "nope"})
        self.assertEqual(r["error"]["type"], "invalid_notification")

    def test_unknown_tool(self):
        self.build()
        self.assertEqual(call_tool(self.reg, "push_nuke")["error"]["type"], "unknown_tool")

    def test_missing_required_arg_is_invalid_arguments(self):
        self.build()
        self.assertEqual(call_tool(self.reg, "push_notify", {})["error"]["type"], "invalid_arguments")

    def test_draft_and_apply_flow(self):
        self.build()
        d = call_tool(self.reg, "push_draft_detail", {"title": "Done", "body": "All good", "category": "routine"})["result"]
        self.assertTrue(d["untrusted"])
        self.assertEqual(self.transport.calls, [])
        no = call_tool(self.reg, "push_apply_draft", {"draft_id": d["draft_id"], "approval": "appr_forged"})
        self.assertEqual(no["error"]["type"], "approval_required")
        tok = self.gate.grant(d["draft_id"], d["payload_sha256"], "send")
        ok = call_tool(self.reg, "push_apply_draft", {"draft_id": d["draft_id"], "approval": tok})
        self.assertEqual(ok["result"]["status"], "sent")

    def test_discard(self):
        self.build()
        d = call_tool(self.reg, "push_draft_detail", {"title": "a", "body": "b"})["result"]
        self.assertTrue(call_tool(self.reg, "push_discard_draft", {"draft_id": d["draft_id"]})["result"]["discarded"])
        self.assertFalse(call_tool(self.reg, "push_discard_draft", {"draft_id": d["draft_id"]})["result"]["discarded"])

    def test_flush_digest_tool(self):
        self.build()
        call_tool(self.reg, "push_notify", {"category": "routine", "priority": "low"})
        self.assertEqual(call_tool(self.reg, "push_flush_digest")["result"]["status"], "sent")

    def test_delivery_log_tool(self):
        self.build()
        call_tool(self.reg, "push_notify", {"category": "approval"})
        r = call_tool(self.reg, "push_delivery_log", {"limit": 5})["result"]
        self.assertEqual(r["events"][0]["status"], "sent")
        self.assertIn("no notification text", r["note"])

    def test_forget_log_needs_confirm(self):
        self.build()
        call_tool(self.reg, "push_notify", {"category": "approval"})
        self.assertEqual(call_tool(self.reg, "push_forget_log", {})["error"]["type"], "confirmation_required")
        self.assertEqual(call_tool(self.reg, "push_forget_log", {"confirm": "true"})["error"]["type"], "confirmation_required")
        self.assertEqual(len(self.log.recent()), 1)
        self.assertTrue(call_tool(self.reg, "push_forget_log", {"confirm": True})["result"]["deleted"])
        self.assertEqual(self.log.recent(), [])

    def test_default_create_push_is_inert(self):
        tools, reg, n, log, gate = create_push()
        self.addCleanup(log.close)
        self.assertEqual(call_tool(reg, "push_notify", {"category": "approval"})["error"]["type"], "feature_disabled")


class SecretHygieneTests(Base):
    def test_no_secret_in_results_log_or_errors(self):
        self.build([(500, {}), (200, {})], environ={"TARA_PUSH_TOKEN": TOKEN})
        outs = []
        outs.append(call_tool(self.reg, "push_notify", {"category": "approval", "ref": "r1"}))
        outs.append(call_tool(self.reg, "push_notify", {"category": "approval", "ref": "r2"}))
        d = call_tool(self.reg, "push_draft_detail", {"title": "t " + TOPIC, "body": "b " + TOKEN})
        outs.append(d)
        outs.append(call_tool(self.reg, "push_delivery_log", {}))
        outs.append(call_tool(self.reg, "push_info", {}))
        outs.append(call_tool(self.reg, "push_notify", {"category": TOPIC}))
        blob = json.dumps(outs) + json.dumps(self.log.recent(500))
        self.assertNotIn(TOPIC, blob)
        self.assertNotIn(TOKEN, blob)
        self.assertIn("Bearer " + TOKEN, self.transport.calls[0]["headers"]["Authorization"])

    def test_error_message_redacts(self):
        self.build()
        r = call_tool(self.reg, "push_notify", {"category": "https://x.example/p?token=abc123456"})
        self.assertNotIn("abc123456", json.dumps(r))


if __name__ == "__main__":
    unittest.main()
