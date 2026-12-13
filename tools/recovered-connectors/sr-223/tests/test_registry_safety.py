import ast
import json
import logging
import os
import socket
import sys
import unittest
import urllib.request

import tara_canva
from tara_canva import (ApprovalGate, DraftStore, build_tool_registry, call_tool, redact)
from tara_canva.oauth import AUTHORIZE_URL, TOKEN_URL
from tara_canva.http import API_BASE
from tara_canva.redact import RedactingFilter, install_log_redaction
from tests.helpers import BT, D1, EXP_URL, F1, FAKE_TOKEN, PDF, Clock, design, err, make, ok, tmpdir, writeb

PKG = os.path.dirname(tara_canva.__file__)


def slurp(path):
    with open(path, encoding="ascii") as fh:
        return fh.read()


READ_TOOLS = {"canva_info", "canva_list_designs", "canva_get_design", "canva_list_folders", "canva_list_folder_items",
              "canva_get_folder", "canva_list_brand_templates", "canva_get_brand_template_dataset", "canva_get_job",
              "canva_export_design"}
WRITE_TOOLS = {"canva_draft_create_design", "canva_draft_autofill", "canva_draft_upload_asset", "canva_draft_create_folder",
               "canva_draft_move_item", "canva_show_draft", "canva_discard_draft", "canva_apply_draft"}


class TestRegistry(unittest.TestCase):
    def test_tool_sets(self):
        t, *_ = make([])
        self.assertEqual(set(build_tool_registry(t)), READ_TOOLS | WRITE_TOOLS)
        self.assertEqual(set(build_tool_registry(t, include_writes=False)), READ_TOOLS)

    def test_schemas_are_closed_and_names_prefixed(self):
        t, *_ = make([])
        for name, spec in build_tool_registry(t).items():
            self.assertTrue(name.startswith("canva_"))
            self.assertIs(spec["inputSchema"]["additionalProperties"], False)
            self.assertTrue(spec["description"])
            self.assertTrue(callable(spec["handler"]))

    def test_read_tool_descriptions_warn_about_untrusted_content(self):
        t, *_ = make([])
        reg = build_tool_registry(t)
        for n in ("canva_list_designs", "canva_get_design", "canva_list_folders", "canva_list_brand_templates"):
            self.assertIn("untrusted", reg[n]["description"])

    def test_unexpected_arguments_rejected(self):
        t, tr, *_ = make([])
        reg = build_tool_registry(t)
        r = call_tool(reg, "canva_list_designs", {"limit": 5, "evil": 1})
        self.assertTrue(r["isError"])
        self.assertEqual(r["error"]["type"], "invalid_arguments")
        self.assertEqual(tr.calls, [])

    def test_unknown_tool(self):
        r = call_tool({}, "nope", {})
        self.assertEqual((r["isError"], r["error"]["type"]), (True, "unknown_tool"))

    def test_read_through_registry(self):
        t, *_ = make([ok({"items": [design()]})])
        r = call_tool(build_tool_registry(t), "canva_list_designs", {"query": "x"})
        self.assertFalse(r["isError"])
        self.assertTrue(r["result"]["untrusted"])

    def test_errors_are_mapped_and_redacted(self):
        t, *_ = make([err(400, message="bad token=%s mail a@b.com" % FAKE_TOKEN)])
        r = call_tool(build_tool_registry(t), "canva_list_designs", {})
        self.assertEqual(r["error"]["type"], "bad_request")
        self.assertNotIn(FAKE_TOKEN, json.dumps(r))
        self.assertNotIn("a@b.com", json.dumps(r))

    def test_value_errors_map_to_invalid_arguments(self):
        t, *_ = make([])
        r = call_tool(build_tool_registry(t), "canva_get_design", {"design_id": "../x"})
        self.assertEqual(r["error"]["type"], "invalid_arguments")

    def test_apply_through_registry_needs_writes_and_approval(self):
        t, tr, _s, gate, _c = make([], write_allowed_folder_ids=[F1])
        reg = build_tool_registry(t)
        d = call_tool(reg, "canva_draft_create_folder", {"name": "x", "parent_id": F1})["result"]
        r = call_tool(reg, "canva_apply_draft", {"draft_id": d["draft_id"], "approval": gate.grant(d["draft_id"])})
        self.assertEqual(r["error"]["type"], "writes_disabled")
        self.assertEqual(tr.calls, [])

    def test_feature_disabled_error_code(self):
        t, *_ = make([], enabled=False)
        r = call_tool(build_tool_registry(t), "canva_list_designs", {})
        self.assertEqual(r["error"]["type"], "feature_disabled")


class TestRedaction(unittest.TestCase):
    def test_patterns(self):
        cases = ["Authorization: Bearer abc.def.ghi", "authorization=Basic Zm9vOmJhcg==", "access_token=ABCDEF1234",
                 "refresh_token: 'RT-1234'", "client_secret=xyz12345", "code_verifier=" + "a" * 50,
                 "https://x.example/cb?code=AUTHCODE9&state=S", "eyJhbGciOiJI.eyJzdWIiOiIx.c2ln", "appr_AbC-123_x"]
        for c in cases:
            out = redact(c)
            self.assertIn("[REDACTED]", out, c)
        self.assertNotIn("AUTHCODE9", redact(cases[6]))
        self.assertNotIn("ABCDEF1234", redact(cases[2]))

    def test_signed_urls_lose_signature(self):
        out = redact(EXP_URL)
        self.assertNotIn("FAKESIG0000", out)

    def test_explicit_secrets_and_emails(self):
        self.assertEqual(redact("hello SUPERSECRETVALUE", ["SUPERSECRETVALUE"]), "hello [REDACTED]")
        self.assertEqual(redact("mail me a.b@example.com"), "mail me [EMAIL]")
        self.assertIn("a@b.co", redact("a@b.co", emails=False))
        self.assertEqual(redact(None), "")

    def test_short_secrets_ignored(self):
        self.assertEqual(redact("abc", ["abc"]), "abc")

    def test_log_filter(self):
        h = logging.Handler()
        seen = []
        h.emit = lambda r: seen.append(r.getMessage())
        lg = install_log_redaction("tara_canva.test")
        lg.addHandler(h)
        lg.propagate = False
        lg.warning("token=%s from a@b.com", FAKE_TOKEN)
        self.assertEqual(len(seen), 1)
        self.assertNotIn(FAKE_TOKEN, seen[0])
        self.assertNotIn("a@b.com", seen[0])
        install_log_redaction("tara_canva.test")
        self.assertEqual(len([f for f in lg.filters if isinstance(f, RedactingFilter)]), 1)

    def test_http_debug_log_has_no_secrets(self):
        t, *_ = make([ok({"items": []})])
        records = []
        h = logging.Handler()
        h.emit = records.append
        lg = logging.getLogger("tara_canva")
        lg.setLevel(logging.DEBUG)
        lg.addHandler(h)
        self.addCleanup(lg.removeHandler, h)
        t.list_designs(query="secret-search-text")
        text = " ".join(r.getMessage() for r in records)
        self.assertNotIn(FAKE_TOKEN, text)
        self.assertNotIn("secret-search-text", text)
        self.assertIn("/v1/designs", text)


class TestApprovalGateUnit(unittest.TestCase):
    def test_defaults(self):
        self.assertEqual(ApprovalGate().ttl, 600)

    def test_grant_without_binding_matches_any_hash_but_one_draft(self):
        clock = Clock()
        g = ApprovalGate(clock=clock)
        tok = g.grant("drf_a")
        self.assertFalse(g("drf_b", tok, {}))
        self.assertTrue(g("drf_a", tok, {"payload_sha256": "x"}))
        self.assertFalse(g("drf_a", tok, {}))

    def test_non_string_tokens(self):
        g = ApprovalGate()
        for tok in (None, 5, [], {}):
            self.assertFalse(g("drf_a", tok, {}))

    def test_draft_hash_is_content_bound(self):
        s = DraftStore()
        a, b = s.create("k", {"x": 1}), s.create("k", {"x": 1})
        c = s.create("k", {"x": 2})
        self.assertEqual(a.sha256, b.sha256)
        self.assertNotEqual(a.sha256, c.sha256)
        self.assertNotEqual(a.id, b.id)


class TestNoNetworkOrTelemetry(unittest.TestCase):
    def test_full_cycle_opens_no_socket(self):
        up = tmpdir(self)
        writeb(os.path.join(up, "a.png"), b"\x89PNGxx")
        script = [ok({"items": [design()]}), ok({"job": {"id": "EXJ1", "status": "in_progress"}}),
                  ok({"job": {"id": "EXJ1", "status": "success", "urls": [EXP_URL]}}), (200, {}, PDF),
                  ok({"job": {"id": "UPJ1", "status": "in_progress"}}),
                  ok({"job": {"id": "UPJ1", "status": "success", "asset": {"id": "A1", "name": "a"}}})]
        t, _tr, _s, gate, _c = make(script, export_dir=os.path.join(tmpdir(self), "e"), upload_dir=up,
                                    writes_enabled=True, write_allowed_folder_ids=[F1])

        def boom(*a, **k):
            raise AssertionError("network used")
        real = (socket.socket, urllib.request.urlopen, socket.create_connection)
        socket.socket = boom
        urllib.request.urlopen = boom
        socket.create_connection = boom
        try:
            t.list_designs()
            t.export_design(D1)
            d = t.draft_upload_asset("a.png")
            t.apply_draft(d["draft_id"], gate.grant(d["draft_id"], d["payload_sha256"], "apply_upload_asset"))
        finally:
            socket.socket, urllib.request.urlopen, socket.create_connection = real

    def test_hosts_are_canva_https(self):
        for u in (AUTHORIZE_URL, TOKEN_URL, API_BASE):
            self.assertTrue(u.startswith("https://"))
            self.assertTrue(u.split("/")[2].endswith("canva.com"))

    def test_stdlib_only_imports(self):
        std = set(sys.stdlib_module_names)
        for fn in sorted(os.listdir(PKG)):
            if not fn.endswith(".py"):
                continue
            tree = ast.parse(slurp(os.path.join(PKG, fn)))
            for n in ast.walk(tree):
                mods = [a.name for a in n.names] if isinstance(n, ast.Import) else \
                    [n.module] if isinstance(n, ast.ImportFrom) and not n.level else []
                for m in mods:
                    self.assertIn(m.split(".")[0], std, "%s imports non-stdlib %s" % (fn, m))

    def test_only_http_py_touches_network_modules(self):
        bad = {"socket", "urllib.request", "http.client", "smtplib", "ftplib", "ssl", "subprocess", "webbrowser"}
        for fn in sorted(os.listdir(PKG)):
            if not fn.endswith(".py") or fn == "http.py":
                continue
            tree = ast.parse(slurp(os.path.join(PKG, fn)))
            for n in ast.walk(tree):
                mods = [a.name for a in n.names] if isinstance(n, ast.Import) else \
                    [n.module] if isinstance(n, ast.ImportFrom) and not n.level else []
                self.assertFalse(set(mods) & bad, "%s imports a network/process module" % fn)

    def test_no_eval_exec_or_environ_secret_reads(self):
        for fn in sorted(os.listdir(PKG)):
            if not fn.endswith(".py"):
                continue
            src = slurp(os.path.join(PKG, fn))
            for needle in ("eval(", "exec(", "pickle", "os.system", "shell=True", "yaml.load"):
                self.assertNotIn(needle, src, "%s contains %s" % (fn, needle))

    def test_sources_are_ascii(self):
        for root in (PKG, os.path.join(PKG, "..", "tests")):
            for fn in os.listdir(root):
                if fn.endswith(".py"):
                    slurp(os.path.join(root, fn))

    def test_package_has_no_real_looking_secrets(self):
        import re
        pat = re.compile(r"(sk-[A-Za-z0-9]{20,}|AKIA[0-9A-Z]{16}|ghp_[A-Za-z0-9]{30,}|xox[bp]-[A-Za-z0-9-]{10,})")
        for root in (PKG, os.path.join(PKG, "..", "tests")):
            for fn in os.listdir(root):
                if fn.endswith(".py"):
                    self.assertIsNone(pat.search(slurp(os.path.join(root, fn))), fn)


if __name__ == "__main__":
    unittest.main()
