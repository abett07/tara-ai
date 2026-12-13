import json
import unittest

from tara_whatsapp import build_tool_registry, call_tool

from .helpers import NUM, Base, inbound

READ = {"whatsapp_info", "whatsapp_list_conversations", "whatsapp_read_conversation", "whatsapp_search_messages",
        "whatsapp_window_status", "whatsapp_list_templates", "whatsapp_list_optouts", "whatsapp_download_media"}
WRITE = {"whatsapp_draft_text", "whatsapp_draft_template", "whatsapp_show_draft", "whatsapp_discard_draft",
         "whatsapp_apply_draft"}


class RegistryTests(Base):
    def test_tool_sets(self):
        self.assertEqual(set(build_tool_registry(self.s.tools)), READ | WRITE)
        self.assertEqual(set(build_tool_registry(self.s.tools, include_writes=False)), READ)

    def test_no_tool_can_send_without_apply(self):
        reg = build_tool_registry(self.s.tools)
        sending = [n for n in reg if "send" in n or "post" in n or "reply" in n]
        self.assertEqual(sending, [])

    def test_no_tool_exposes_approval_granting(self):
        for n, spec in build_tool_registry(self.s.tools).items():
            self.assertNotIn("grant", n)
            self.assertNotIn("optin", n)
            self.assertNotIn("clear_optout", n)

    def test_schemas_are_json_and_strict(self):
        for n, spec in build_tool_registry(self.s.tools).items():
            json.dumps(spec["inputSchema"])
            self.assertFalse(spec["inputSchema"]["additionalProperties"], n)
            self.assertTrue(spec["description"], n)

    def test_untrusted_warning_in_read_descriptions(self):
        reg = build_tool_registry(self.s.tools)
        for n in ("whatsapp_list_conversations", "whatsapp_read_conversation", "whatsapp_search_messages"):
            self.assertIn("untrusted", reg[n]["description"].lower())

    def test_unknown_tool(self):
        r = call_tool(build_tool_registry(self.s.tools), "whatsapp_delete_everything")
        self.assertEqual((r["isError"], r["error"]["type"]), (True, "unknown_tool"))

    def test_extra_arguments_rejected(self):
        reg = build_tool_registry(self.s.tools)
        r = call_tool(reg, "whatsapp_read_conversation", {"number": NUM, "to": "x"})
        self.assertEqual(r["error"]["type"], "invalid_arguments")

    def test_missing_argument(self):
        r = call_tool(build_tool_registry(self.s.tools), "whatsapp_read_conversation", {})
        self.assertEqual(r["error"]["type"], "invalid_arguments")

    def test_read_call(self):
        inbound(self.s, "wamid.A0001", NUM, "hello")
        r = call_tool(build_tool_registry(self.s.tools), "whatsapp_read_conversation", {"number": NUM})
        self.assertFalse(r["isError"])
        self.assertTrue(r["result"]["untrusted"])

    def test_errors_are_mapped_and_redacted(self):
        r = call_tool(build_tool_registry(self.s.tools), "whatsapp_read_conversation", {"number": "15559990000"})
        self.assertTrue(r["isError"])
        self.assertEqual(r["error"]["type"], "target_not_allowed")
        self.assertFalse(r["error"]["uncertain"])

    def test_none_arguments_ok(self):
        r = call_tool(build_tool_registry(self.s.tools), "whatsapp_info")
        self.assertFalse(r["isError"])
