"""Structural safety checks: no tap-to-approve path, no network code outside transport, no telemetry."""
import ast
import json
import os
import re
import unittest

import tara_push
from tara_push.errors import InvalidNotification
from tests.helpers import Base

PKG = os.path.dirname(tara_push.__file__)
def _read(n):
    with open(os.path.join(PKG, n), encoding="ascii") as fh:
        return fh.read()


SOURCES = {n: _read(n) for n in os.listdir(PKG) if n.endswith(".py")}
NET_MODULES = {"socket", "http", "urllib.request", "urllib3", "requests", "ssl", "ftplib", "smtplib", "asyncio", "subprocess",
               "webbrowser", "xmlrpc", "websockets", "aiohttp", "httpx"}


def imported(src):
    out = set()
    for node in ast.walk(ast.parse(src)):
        if isinstance(node, ast.Import):
            out.update(a.name for a in node.names)
        elif isinstance(node, ast.ImportFrom) and node.level == 0:
            out.add(node.module)
    return out


class StructureTests(unittest.TestCase):
    def test_sources_are_ascii(self):
        self.assertGreater(len(SOURCES), 10)

    def test_stdlib_only(self):
        std = {"json", "re", "os", "stat", "time", "sqlite3", "threading", "hashlib", "secrets", "logging", "ipaddress",
               "socket", "ssl", "urllib.error", "urllib.request", "urllib.parse", "collections", "datetime", "zoneinfo"}
        for name, src in SOURCES.items():
            for mod in imported(src):
                self.assertTrue(mod in std, "%s imports %s" % (name, mod))

    def test_network_modules_only_in_transport(self):
        for name, src in SOURCES.items():
            if name == "transport.py":
                continue
            bad = imported(src) & NET_MODULES
            self.assertFalse(bad, "%s imports %s" % (name, bad))

    def test_no_inbound_server_or_callback_code(self):
        for name, src in SOURCES.items():
            for banned in ("http.server", "socketserver", "listen(", "webhook", "BaseHTTPRequestHandler", "on_tap", "on_click"):
                self.assertNotIn(banned, src, name)

    def test_no_http_action_generation(self):
        for name, src in SOURCES.items():
            self.assertFalse(re.search(r"[\"']action[\"']\s*:\s*[\"'](?!view)", src), name)
            consts = [x.value for x in ast.walk(ast.parse(src)) if isinstance(x, ast.Constant) and x.value == "http"]
            self.assertEqual(len(consts), 0 if name != "config.py" else len(consts), name)
            if name != "config.py":
                self.assertEqual(consts, [], name)

    def test_no_telemetry_or_cloud_sdks(self):
        for name, src in SOURCES.items():
            for banned in ("firebase_admin", "google.cloud", "sentry", "analytics", "telemetry", "mixpanel", "segment"):
                self.assertNotIn(banned, src.lower().replace("no telemetry", ""), name)

    def test_apply_is_the_only_send_path_for_detail(self):
        self.assertEqual(SOURCES["notifier.py"].count("self.approver("), 1)
        self.assertEqual(SOURCES["notifier.py"].count("_deliver("), 4)   # def + notify + flush + apply

    def test_gate_grant_not_called_in_package(self):
        for name, src in SOURCES.items():
            if name != "drafts.py":
                self.assertNotIn(".grant(", src, name)

    def test_no_approval_tool_exposed(self):
        self.assertFalse([n for n in tara_push.build_tool_registry.__code__.co_names if "grant" in n])


class TapCannotApproveTests(Base):
    def test_click_url_contains_only_ref(self):
        self.build(approval_ui_base="https://pi.tail1234.ts.net/approvals")
        self.notifier.notify("approval", ref="apr_77")
        doc = self.transport.docs()[0]
        self.assertEqual(doc["click"], "https://pi.tail1234.ts.net/approvals/apr_77")
        self.assertNotIn("?", doc["click"])
        self.assertNotIn("appr_", json.dumps(doc))

    def test_ref_cannot_smuggle_approval_token_or_draft_id(self):
        self.build(approval_ui_base="https://pi.tail1234.ts.net/approvals")
        d = self.notifier.draft_detail("a", "b")
        tok = self.gate.grant(d["draft_id"], d["payload_sha256"], "send")
        for bad in (tok, d["draft_id"], "APPR_x"):
            with self.assertRaises(InvalidNotification):
                self.notifier.notify("approval", ref=bad)
            with self.assertRaises(InvalidNotification):
                self.notifier.draft_detail("a", "b", ref=bad)
        self.assertEqual(self.transport.calls, [])

    def test_notification_never_pre_approves_draft(self):
        self.build()
        d = self.notifier.draft_detail("Approve me", "please")
        self.notifier.notify("approval", ref="x1")
        self.assertEqual(self.notifier.drafts.get(d["draft_id"], "push_detail").state, {})
        self.assertEqual(len(self.transport.calls), 1)

    def test_all_actions_are_view(self):
        self.build(approval_ui_base="https://pi.tail1234.ts.net/approvals")
        self.notifier.notify("approval", "high", ref="r1")
        self.notifier.notify("security", "urgent", ref="r2")
        d = self.notifier.draft_detail("a", "b", ref="r3")
        self.notifier.apply_draft(d["draft_id"], self.gate.grant(d["draft_id"], d["payload_sha256"], "send"))
        self.notifier.notify("routine", "low")
        self.notifier.flush_digest()
        for doc in self.transport.docs():
            for a in doc.get("actions", []):
                self.assertEqual(a["action"], "view")


if __name__ == "__main__":
    unittest.main()
