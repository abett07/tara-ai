import logging
import unittest

from tara_crm import (ApprovalGate, build_tool_registry, call_tool, redact)
from tara_crm.redact import RedactingFilter, install_log_redaction
from tests.helpers import FAKE_TOKEN, err, hs, make, ok

READ = {"crm_info", "crm_search", "crm_get", "crm_list", "crm_related", "crm_list_pipelines"}
WRITE = {"crm_draft_note", "crm_draft_deal_stage", "crm_show_draft", "crm_discard_draft", "crm_apply_draft"}


class TestRegistry(unittest.TestCase):
    def test_tool_names(self):
        tools, *_ = make()
        self.assertEqual(set(build_tool_registry(tools)), READ | WRITE)
        self.assertEqual(set(build_tool_registry(tools, include_writes=False)), READ)

    def test_schemas_are_closed(self):
        tools, *_ = make()
        for spec in build_tool_registry(tools).values():
            self.assertFalse(spec["inputSchema"]["additionalProperties"])
            self.assertTrue(spec["description"])
            for r in spec["inputSchema"]["required"]:
                self.assertIn(r, spec["inputSchema"]["properties"])

    def test_read_tool_descriptions_warn_untrusted(self):
        tools, *_ = make()
        reg = build_tool_registry(tools)
        for n in ("crm_search", "crm_get", "crm_list", "crm_related"):
            self.assertIn("untrusted", reg[n]["description"])

    def test_call_ok(self):
        tools, *_ = make([ok({"results": [hs(1, firstname="Ada")]})])
        out = call_tool(build_tool_registry(tools), "crm_search", {"object_type": "contact", "query": "ada"})
        self.assertFalse(out["isError"])
        self.assertEqual(out["result"]["records"][0]["fields"], {"firstname": "Ada"})

    def test_unexpected_argument_rejected(self):
        tools, tr, *_ = make()
        out = call_tool(build_tool_registry(tools), "crm_search",
                        {"object_type": "contact", "query": "a", "properties": ["email"]})
        self.assertTrue(out["isError"])
        self.assertEqual(out["error"]["type"], "invalid_arguments")
        self.assertEqual(tr.calls, [])

    def test_unknown_tool_and_none_args(self):
        tools, *_ = make()
        self.assertEqual(call_tool(build_tool_registry(tools), "nope")["error"]["type"], "unknown_tool")
        out = call_tool(build_tool_registry(tools), "crm_search")
        self.assertEqual(out["error"]["type"], "invalid_arguments")

    def test_error_mapping_and_redaction(self):
        tools, *_ = make([err(401, "bad " + FAKE_TOKEN + " for jo@example.com")])
        out = call_tool(build_tool_registry(tools), "crm_get", {"object_type": "contact", "id": "1"})
        self.assertEqual(out["error"]["type"], "auth_required")
        self.assertNotIn(FAKE_TOKEN, str(out))
        self.assertNotIn("jo@example.com", str(out))

    def test_disabled_error_type(self):
        tools, *_ = make(enabled=False)
        out = call_tool(build_tool_registry(tools), "crm_info")
        self.assertEqual(out["error"]["type"], "feature_disabled")

    def test_write_tools_flow_through_registry(self):
        tools, tr, _, gate, _ = make([ok({"id": "7"})], writes_enabled=True, write_allowed_ids={"deal": ["8"]})
        reg = build_tool_registry(tools)
        d = call_tool(reg, "crm_draft_note", {"object_type": "deal", "id": "8", "body": "hello"})["result"]
        self.assertEqual(tr.calls, [])
        out = call_tool(reg, "crm_apply_draft", {"draft_id": d["draft_id"], "approval": gate.grant(d["draft_id"])})
        self.assertEqual(out["result"]["id"], "7")
        again = call_tool(reg, "crm_apply_draft", {"draft_id": d["draft_id"], "approval": gate.grant(d["draft_id"])})
        self.assertEqual(again["error"]["type"], "draft_state")

    def test_apply_without_approval_is_error_result(self):
        tools, tr, *_ = make(writes_enabled=True, write_allowed_ids={"deal": ["8"]})
        reg = build_tool_registry(tools)
        d = call_tool(reg, "crm_draft_deal_stage", {"id": "8", "stage": "x"})["result"]
        out = call_tool(reg, "crm_apply_draft", {"draft_id": d["draft_id"]})
        self.assertEqual(out["error"]["type"], "approval_required")
        self.assertEqual(tr.calls, [])


class TestRedact(unittest.TestCase):
    def test_hubspot_token(self):
        self.assertNotIn("FAKEFAKE", redact("token is " + FAKE_TOKEN))
        self.assertNotIn("abcdefghij1234", redact("pat-eu1-abcdefghij1234-5678"))

    def test_bearer_and_authorization(self):
        self.assertNotIn("abc123", redact("Authorization: Bearer abc123xyz"))
        self.assertNotIn("abc123", redact("bearer abc123xyz"))
        self.assertNotIn("s3cr3t", redact("access_token=s3cr3tvalue&x=1"))

    def test_approval_tokens_and_explicit_secrets(self):
        self.assertNotIn("appr_Zm9v", redact("use appr_Zm9vYmFy"))
        self.assertNotIn("hunter22", redact("pw hunter22", secrets=["hunter22"]))

    def test_email_masking_optional(self):
        self.assertEqual(redact("a@b.co"), "[EMAIL]")
        self.assertEqual(redact("a@b.co", emails=False), "a@b.co")
        self.assertEqual(redact(None), "")

    def test_log_filter(self):
        lg = install_log_redaction("tara_crm_test")
        self.assertIs(install_log_redaction("tara_crm_test"), lg)
        self.assertEqual(sum(isinstance(f, RedactingFilter) for f in lg.filters), 1)
        rec = logging.LogRecord("x", logging.INFO, "f", 1, "tok %s mail %s", (FAKE_TOKEN, "a@b.co"), None)
        RedactingFilter().filter(rec)
        self.assertNotIn("FAKEFAKE", rec.msg)
        self.assertNotIn("a@b.co", rec.msg)

    def test_no_token_in_http_debug_logs(self):
        tools, *_ = make([ok({"results": []})])
        with self.assertLogs("tara_crm", level="DEBUG") as cm:
            tools.search("contact", "secret-query-ada")
        text = "\n".join(cm.output)
        self.assertNotIn(FAKE_TOKEN, text)
        self.assertNotIn("secret-query-ada", text)
        self.assertNotIn("Bearer", text)
