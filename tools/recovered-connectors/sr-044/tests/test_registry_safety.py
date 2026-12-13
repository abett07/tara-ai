import unittest

from tara_browser import BrowserConfig, build_tool_registry, call_tool
from tara_browser.cdp import ALLOWED_METHODS
from tara_browser.errors import CDPTimeout

from .helpers import approve, el, make

BANNED_WORDS = ("evaluate", "eval", "script", "javascript", "cookie", "storage", "download", "upload", "password",
                "credential", "token", "pdf", "clipboard", "permission", "devtools", "cdp", "raw")


def reg(**kw):
    t, drv, ops, gate, clock = make(elements=[el("button", "Save", "body:2>button:1"),
                                              el("input", "Password", "body:2>input:2", editable=True, type="password")], **kw)
    return build_tool_registry(t), t, drv, gate


class TestRegistry(unittest.TestCase):
    def test_tool_surface_has_no_script_cookie_download_or_secret_tools(self):
        names = set(reg()[0])
        self.assertEqual(len(names), 16)
        for n in names:
            self.assertTrue(n.startswith("browser_"))
            for w in BANNED_WORDS:
                self.assertNotIn(w, n[len("browser_"):], n)
        for spec in reg()[0].values():
            for prop in spec["inputSchema"]["properties"]:
                self.assertNotIn(prop, ("script", "js", "expression", "cookie", "selector", "path", "headers", "method"))

    def test_read_only_registry_has_no_write_tools(self):
        t, *_ = make()
        names = set(build_tool_registry(t, include_writes=False))
        self.assertEqual(len(names), 9)
        self.assertFalse([n for n in names if "draft" in n or "apply" in n])

    def test_schemas_are_strict_and_handlers_reject_extra_arguments(self):
        r, t, *_ = reg()
        for spec in r.values():
            self.assertFalse(spec["inputSchema"]["additionalProperties"])
        res = call_tool(r, "browser_read_page", {"selector": "body"})
        self.assertTrue(res["isError"])
        self.assertEqual(res["error"]["type"], "invalid_arguments")
        self.assertEqual(call_tool(r, "nope")["error"]["type"], "unknown_tool")

    def test_every_cdp_method_is_documented_safe(self):
        for m in ALLOWED_METHODS:
            self.assertRegex(m, r"^(Browser|Target|Page|Runtime|Input)\.")
        self.assertNotIn("Runtime.callFunctionOn", ALLOWED_METHODS)
        self.assertNotIn("Network.enable", ALLOWED_METHODS)

    def test_end_to_end_through_registry(self):
        r, t, drv, gate = reg()
        self.assertFalse(call_tool(r, "browser_list_tabs")["isError"])
        snap = call_tool(r, "browser_snapshot")["result"]
        self.assertEqual([e["protected"] for e in snap["elements"]], [None, "password"])
        res = call_tool(r, "browser_draft_type", {"ref": "e2", "text": "x"})
        self.assertEqual(res["error"]["type"], "sensitive_field")
        d = call_tool(r, "browser_draft_click", {"ref": "e1"})["result"]
        bad = call_tool(r, "browser_apply_draft", {"draft_id": d["draft_id"], "approval": "appr_nope"})
        self.assertEqual(bad["error"]["type"], "approval_required")
        self.assertNotIn("click", drv.names())
        ok = call_tool(r, "browser_apply_draft", {"draft_id": d["draft_id"], "approval": approve(gate, d, "apply_click")})
        self.assertTrue(ok["result"]["ok"])

    def test_errors_are_redacted_and_flag_uncertainty(self):
        r, t, drv, gate = reg()
        call_tool(r, "browser_snapshot")
        d = call_tool(r, "browser_draft_click", {"ref": "e1"})["result"]
        drv.click_error = CDPTimeout("timed out at https://alpha.example/p?token=SECRET123 password=hunter2")
        res = call_tool(r, "browser_apply_draft", {"draft_id": d["draft_id"], "approval": approve(gate, d, "apply_click")})
        self.assertTrue(res["error"]["uncertain"])
        self.assertNotIn("SECRET123", str(res))
        self.assertNotIn("hunter2", str(res))

    def test_disabled_config_blocks_every_registry_tool(self):
        t, drv, *_ = make(cfg_kw={"enabled": False})
        r = build_tool_registry(t)
        drv.calls.clear()
        for name, spec in r.items():
            required = spec["inputSchema"]["required"]
            args = {k: "https://alpha.example/" if k == "url" else "x" for k in required}
            res = call_tool(r, name, args)
            self.assertTrue(res["isError"], name)
            self.assertEqual(res["error"]["type"], "feature_disabled", name)
        self.assertEqual(drv.calls, [])


if __name__ == "__main__":
    unittest.main()
