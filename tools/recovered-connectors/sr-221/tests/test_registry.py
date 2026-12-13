import unittest

from tara_notion import ApprovalGate, build_tool_registry, call_tool
from tests.helpers import DB, FAKE_TOKEN, P1, err, make, ok, page


class TestRegistry(unittest.TestCase):
    def test_names_and_schemas(self):
        tools, *_ = make([])
        reg = build_tool_registry(tools)
        self.assertEqual(len(reg), 12)
        for name, spec in reg.items():
            self.assertTrue(name.startswith("notion_"))
            self.assertIs(spec["inputSchema"]["additionalProperties"], False)
            self.assertTrue(callable(spec["handler"]))

    def test_read_only_registry(self):
        tools, *_ = make([])
        reg = build_tool_registry(tools, include_writes=False)
        self.assertEqual(len(reg), 6)
        self.assertFalse([n for n in reg if "draft" in n])

    def test_call_ok_and_errors(self):
        tools, tr, *_ = make([ok(page()), err(404, message="gone Bearer abc123 " + FAKE_TOKEN)])
        reg = build_tool_registry(tools)
        r = call_tool(reg, "notion_get_page", {"page_id": P1})
        self.assertFalse(r["isError"])
        self.assertTrue(r["result"]["untrusted"])
        r = call_tool(reg, "notion_get_page", {"page_id": P1})
        self.assertEqual(r["error"]["type"], "not_found")
        self.assertNotIn(FAKE_TOKEN, str(r))
        self.assertNotIn("abc123", str(r))

    def test_bad_args_and_unknown_tool(self):
        tools, *_ = make([])
        reg = build_tool_registry(tools)
        self.assertEqual(call_tool(reg, "nope")["error"]["type"], "unknown_tool")
        self.assertEqual(call_tool(reg, "notion_get_page", {"page_id": P1, "x": 1})["error"]["type"], "invalid_arguments")
        self.assertEqual(call_tool(reg, "notion_get_page", {})["error"]["type"], "invalid_arguments")
        self.assertEqual(call_tool(reg, "notion_search", {"kind": "block"})["error"]["type"], "invalid_arguments")

    def test_feature_disabled_error_type(self):
        tools, *_ = make([], enabled=False)
        reg = build_tool_registry(tools)
        self.assertEqual(call_tool(reg, "notion_search", {})["error"]["type"], "feature_disabled")

    def test_apply_via_registry_needs_everything(self):
        tools, tr, sl, gate, clock = make([ok({"id": "n"})], write_allowed_ids=[P1])
        reg = build_tool_registry(tools)
        d = call_tool(reg, "notion_draft_append_blocks", {"page_id": P1, "text": "hi"})["result"]
        r = call_tool(reg, "notion_apply_draft", {"draft_id": d["draft_id"], "approval": gate.grant(d["draft_id"])})
        self.assertEqual(r["error"]["type"], "writes_disabled")
        tools.cfg.writes_enabled = True
        r = call_tool(reg, "notion_apply_draft", {"draft_id": d["draft_id"]})
        self.assertEqual(r["error"]["type"], "approval_required")
        self.assertEqual(tr.calls, [])
        r = call_tool(reg, "notion_apply_draft", {"draft_id": d["draft_id"], "approval": gate.grant(d["draft_id"])})
        self.assertTrue(r["result"]["ok"])

    def test_log_redaction_filter(self):
        import io, logging
        from tara_notion.redact import install_log_redaction
        lg = install_log_redaction("tara_notion_test")
        buf = io.StringIO()
        h = logging.StreamHandler(buf)
        h.addFilter(lg.filters[0])
        lg.addHandler(h)
        lg.warning("token=%s Bearer zzz9999", "abcdef123")
        self.assertNotIn("abcdef123", buf.getvalue())
        self.assertNotIn("zzz9999", buf.getvalue())


if __name__ == "__main__":
    unittest.main()
