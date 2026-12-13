import ast
import json
import os
import re
import socket
import unittest
import urllib.error
import urllib.request

from tests.helpers import B, DL, DRIVE, ITEM, TOKEN, ApprovalGate, FakeTransport, TmpCase, gerr, item, jr, make
import tara_onedrive
from tara_onedrive import (TransportError, build_tool_registry, call_tool, create_onedrive, register_with_routines)
from tara_onedrive.http import urllib_transport

PKG = os.path.join(os.path.dirname(__file__), "..", "tara_onedrive")
STDLIB_OK = {"email", "hashlib", "inspect", "json", "logging", "os", "random", "re", "secrets", "stat", "tempfile", "threading",
             "time", "unicodedata", "urllib", "html", "__future__"}
WRITE_TOOL = "onedrive_apply_draft"


def sources():
    for f in sorted(os.listdir(PKG)):
        if f.endswith(".py"):
            with open(os.path.join(PKG, f), encoding="utf-8") as fh:
                yield f, fh.read()


class Registry(unittest.TestCase):
    def setUp(self):
        self.od, self.tr, _s, _p = make([], writes=True, approver=ApprovalGate(), allowed_write_drive_ids=["me"])
        self.reg = self.od.registry

    def test_exactly_one_write_tool(self):
        self.assertEqual([n for n, s in self.reg.items() if s["write"]], [WRITE_TOOL])
        for n, s in self.reg.items():
            if s["write"]:
                self.assertTrue(s["side_effecting"])
                self.assertFalse(s["local_only"])

    def test_side_effect_classes(self):
        self.assertEqual({n for n, s in self.reg.items() if s["side_effecting"]},
                         {WRITE_TOOL, "onedrive_download", "onedrive_delta", "onedrive_delta_commit"})
        self.assertEqual({n for n, s in self.reg.items() if s["local_only"]},
                         {"onedrive_status", "onedrive_draft_upload", "onedrive_draft_create_folder", "onedrive_draft_rename",
                          "onedrive_draft_move", "onedrive_draft_share_link", "onedrive_draft_delete", "onedrive_show_draft",
                          "onedrive_discard_draft"})

    def test_names_and_schemas(self):
        self.assertEqual(len(self.reg), 19)
        for n, s in self.reg.items():
            self.assertTrue(n.startswith("onedrive_"))
            self.assertIs(s["inputSchema"]["additionalProperties"], False)
            for r in s["inputSchema"]["required"]:
                self.assertIn(r, s["inputSchema"]["properties"])
            json.dumps(s["inputSchema"])
            self.assertTrue(s["description"])

    def test_no_tool_takes_urls_paths_hosts_or_tokens(self):
        for n, s in self.reg.items():
            for p in s["inputSchema"]["properties"]:
                self.assertNotIn(p, ("url", "path", "endpoint", "host", "method", "headers", "token", "access_token",
                                     "download_url", "permanent", "overwrite", "conflict", "replace", "destination_path"), n)

    def test_no_permanent_delete_or_overwrite_tool(self):
        for n in self.reg:
            self.assertNotRegex(n, r"(?i)permanent|purge|overwrite|replace|copy|invite|permission")

    def test_unknown_extra_missing_and_bad_args(self):
        self.assertEqual(call_tool(self.reg, "nope")["error"]["type"], "unknown_tool")
        r = call_tool(self.reg, "onedrive_status", {"x": 1})
        self.assertEqual(r["error"]["type"], "invalid_arguments")
        self.assertIn("missing", call_tool(self.reg, "onedrive_get_item", {"drive_id": "me"})["error"]["message"])
        self.assertEqual(call_tool(self.reg, "onedrive_get_item", {"drive_id": "../x", "item_id": "a"})["error"]["type"],
                         "invalid_arguments")
        self.assertEqual(call_tool(self.reg, "onedrive_get_item", {"drive_id": "me", "item_id": ["a"]})["error"]["type"],
                         "invalid_arguments")
        self.assertEqual(self.tr.calls, [])

    def test_error_mapping(self):
        od, tr, _s, _p = make([gerr(429, "slow", headers={"Retry-After": "300"}, rid="rid-1")], max_retry_after=10)
        r = call_tool(od.registry, "onedrive_list_children", {"drive_id": "me"})
        e = r["error"]
        self.assertTrue(r["isError"])
        self.assertEqual((e["type"], e["retryable"], e["retry_after_seconds"], e["request_id"]), ("rate_limited", True, 300.0, "rid-1"))
        od, tr, _s, _p = make([], enabled=False)
        self.assertEqual(call_tool(od.registry, "onedrive_list_children", {"drive_id": "me"})["error"]["type"], "feature_disabled")
        od, tr, _s, _p = make([gerr(503)], max_retries=0)
        r = call_tool(od.registry, "onedrive_get_item", {"drive_id": "me", "item_id": ITEM})
        self.assertEqual(r["error"]["type"], "server_error")

    def test_errors_never_carry_tokens_urls_or_emails(self):
        od, tr, _s, _p = make([gerr(400, "x %s y alex@example.invalid z %s" % (TOKEN, DL))])
        r = call_tool(od.registry, "onedrive_list_children", {"drive_id": "me"})
        s = json.dumps(r)
        for bad in (TOKEN, "alex@example.invalid", "tempauth"):
            self.assertNotIn(bad, s)

    def test_unexpected_exception_reports_type_only(self):
        od, tr, _s, _p = make([])
        od.tools.onedrive_status = lambda: (_ for _ in ()).throw(KeyError("secret-" + TOKEN))
        reg = build_tool_registry(od)
        r = call_tool(reg, "onedrive_status", {})
        self.assertEqual(r["error"], {"type": "tool_error", "message": "KeyError"})

    def test_register_with_routines(self):
        calls = {}

        class R:
            def register(self, name, handler, side_effecting=False, idempotent=True, description=""):
                calls[name] = (handler, side_effecting, idempotent, description)

        class Perm(Exception):
            pass
        names = register_with_routines(self.reg, R(), permanent_error=Perm, prefix="x.")
        self.assertEqual(len(names), 19)
        self.assertTrue(all(n.startswith("x.onedrive_") for n in names))
        self.assertTrue(all(v[2] is False for v in calls.values()))
        self.assertTrue(calls["x." + WRITE_TOOL][1])
        self.assertFalse(calls["x.onedrive_search"][1])
        with self.assertRaises(Perm):
            calls["x.onedrive_get_item"][0]({"drive_id": "../x", "item_id": "a"}, None)
        with self.assertRaises(Perm):
            calls["x.onedrive_draft_delete"][0]({"drive_id": "zzz", "item_id": ITEM}, None)      # drive not on the write allow-list
        od, tr, _s, _p = make([gerr(429, headers={"Retry-After": "999"})])
        reg = od.registry
        calls.clear()
        register_with_routines(reg, R(), permanent_error=Perm)
        from tara_onedrive import RateLimited
        with self.assertRaises(RateLimited):         # retryable errors are re-raised so the engine may retry later
            calls["onedrive_list_children"][0]({"drive_id": "me"}, None)


class StaticSafety(unittest.TestCase):
    def test_imports_are_stdlib_only(self):
        for f, src in sources():
            for node in ast.walk(ast.parse(src)):
                names = []
                if isinstance(node, ast.Import):
                    names = [a.name.split(".")[0] for a in node.names]
                elif isinstance(node, ast.ImportFrom) and node.level == 0 and node.module:
                    names = [node.module.split(".")[0]]
                for n in names:
                    self.assertIn(n, STDLIB_OK, "%s imports %s" % (f, n))

    def test_no_dangerous_calls_or_modules(self):
        for f, src in sources():
            for bad in ("subprocess", "socket", "pickle", "marshal", "ctypes", "eval(", "exec(", "os.system", "shutil.rmtree", "webbrowser",
                        "requests", "http.client", "ftplib", "smtplib"):
                self.assertNotIn(bad, src, "%s uses %s" % (f, bad))

    def test_network_only_in_http_module(self):
        for f, src in sources():
            if f != "http.py":
                self.assertNotIn("urlopen", src, f)
                self.assertNotIn("urllib.request", src, f)

    def test_no_dangerous_string_constants(self):
        for f, src in sources():
            tree = ast.parse(src)
            docs = {id(n.value) for n in ast.walk(tree) if isinstance(n, ast.Expr)}      # docstrings may MENTION the rule
            for node in ast.walk(tree):
                if isinstance(node, ast.Constant) and isinstance(node.value, str) and id(node) not in docs:
                    v = node.value.lower()
                    self.assertNotIn("permanentdelete", v, f)
                    self.assertNotIn("anonymous-default", v, f)
                    if f in ("tools.py", "scopes.py"):
                        self.assertNotEqual(v, "replace", f)

    def test_no_real_looking_secrets_in_source_or_tests(self):
        pats = [r"eyJ[A-Za-z0-9_\-]{20,}\.[A-Za-z0-9_\-]{20,}", r"ghp_[A-Za-z0-9]{20,}", r"AKIA[0-9A-Z]{16}", r"xox[bp]-[0-9A-Za-z-]{10,}",
                r"(?i)client_secret\s*=\s*[\"'][A-Za-z0-9~._\-]{20,}", r"[A-Za-z0-9~._\-]{8}~[A-Za-z0-9~._\-]{30,}"]
        root = os.path.join(PKG, "..")
        for d in ("tara_onedrive", "tests"):
            for f in os.listdir(os.path.join(root, d)):
                if f.endswith(".py"):
                    with open(os.path.join(root, d, f), encoding="utf-8") as fh:
                        src = fh.read()
                    for p in pats:
                        self.assertIsNone(re.search(p, src), "%s/%s matches %s" % (d, f, p))

    def test_source_is_ascii(self):
        for f, src in sources():
            src.encode("ascii")

    def test_writes_only_through_http_write_methods_after_gate(self):
        src = dict(sources())["tools.py"]
        # every http write call lives inside the onedrive_apply_draft method (and its inner closures)
        tree, seen = ast.parse(src), 0
        for cls in [n for n in tree.body if isinstance(n, ast.ClassDef)]:
            for fn in [n for n in cls.body if isinstance(n, ast.FunctionDef)]:
                seg = ast.get_source_segment(src, fn)
                hits = [m for m in ("put_bytes(", "post_json(", "patch_json(", "http.delete(") if m in seg]
                if fn.name == "onedrive_apply_draft":
                    seen = len(hits)
                else:
                    self.assertEqual(hits, [], fn.name)
        self.assertEqual(seen, 4)


class Transport(unittest.TestCase):
    def test_default_transport_never_follows_redirects(self):
        seen = {}

        class FakeOpener:
            def open(self, req, timeout=None):
                seen["method"], seen["url"] = req.get_method(), req.full_url
                raise urllib.error.HTTPError(req.full_url, 302, "Found", {"Location": DL}, None)
        orig = urllib.request.build_opener
        try:
            def spy(*handlers):
                seen["handlers"] = handlers
                return FakeOpener()
            urllib.request.build_opener = spy
            status, headers, body = urllib_transport("GET", B + "/me/drive", {"Authorization": "x"}, 5, 100)
        finally:
            urllib.request.build_opener = orig
        self.assertEqual((status, headers["Location"]), (302, DL))
        h = seen["handlers"][0]
        self.assertTrue(issubclass(h, urllib.request.HTTPRedirectHandler))
        self.assertIsNone(h().redirect_request(None, None, 302, "", {}, "https://evil.invalid/"))

    def test_default_transport_maps_network_errors_without_details(self):
        class FakeOpener:
            def open(self, req, timeout=None):
                raise urllib.error.URLError("dns failed for token=" + TOKEN)
        orig = urllib.request.build_opener
        try:
            urllib.request.build_opener = lambda *h: FakeOpener()
            with self.assertRaises(TransportError) as cm:
                urllib_transport("GET", B + "/me/drive", {}, 5, 100)
        finally:
            urllib.request.build_opener = orig
        self.assertNotIn(TOKEN, str(cm.exception))


class NoNetwork(TmpCase):
    """Whole read -> draft -> approve -> apply flow with every socket primitive booby-trapped."""

    def test_full_flow_opens_no_socket(self):
        def boom(*a, **k):
            raise AssertionError("network access attempted")
        saved = (socket.socket.connect, socket.getaddrinfo, socket.create_connection)
        socket.socket.connect, socket.getaddrinfo, socket.create_connection = boom, boom, boom
        try:
            gate = ApprovalGate()
            od, tr, _s, _p = make([jr({"value": [item("1")]}), jr(item("1")), (204, {}, b"")], writes=True, approver=gate,
                                  allowed_write_drive_ids=["me"])
            r = call_tool(od.registry, "onedrive_list_children", {"drive_id": "me"})
            self.assertFalse(r["isError"])
            d = call_tool(od.registry, "onedrive_draft_delete", {"drive_id": "me", "item_id": ITEM})["result"]
            tok = gate.grant(d["draft_id"], d["payload_sha256"], "apply")
            r = call_tool(od.registry, WRITE_TOOL, {"draft_id": d["draft_id"], "approval": tok})
            self.assertEqual(r["result"]["recycled"], True)
        finally:
            socket.socket.connect, socket.getaddrinfo, socket.create_connection = saved


if __name__ == "__main__":
    unittest.main()
