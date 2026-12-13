"""OPTIONAL real-browser check. Skipped unless TARA_BROWSER_E2E=1 (set TARA_BROWSER_NO_SANDBOX=1 in containers).
Uses a real local Chrome/Chromium against a throw-away HTTP server on 127.0.0.1: no internet, no real site."""
import http.server
import os
import tempfile
import threading
import unittest

from tara_browser import ApprovalGate, BrowserConfig, SensitiveField, launch

PAGE = (b"<html><head><title>Local test</title></head><body><h1>Hello</h1>"
        b"<form onsubmit='return false'><label for=u>Username</label><input id=u name=user>"
        b"<input type=password name=pw><button type=submit>Sign in</button></form>"
        b"<form onsubmit='return false'><input name=q placeholder=Search>"
        b"<button onclick=\"this.setAttribute('data-c','1')\">Find</button></form>"
        b"<script>document.getElementById('u').value='SECRETVALUE'</scr" b"ipt></body></html>")


class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(PAGE)))
        self.end_headers()
        self.wfile.write(PAGE)

    def log_message(self, *a):
        pass


@unittest.skipUnless(os.environ.get("TARA_BROWSER_E2E") == "1", "set TARA_BROWSER_E2E=1 to run against a real browser")
class TestRealBrowser(unittest.TestCase):
    def test_flow(self):
        srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), H)
        threading.Thread(target=srv.serve_forever, daemon=True).start()
        d, gate = tempfile.mkdtemp(), ApprovalGate()
        cfg = BrowserConfig(enabled=True, writes_enabled=True, allowed_domains=["127.0.0.1"], allow_private_hosts=True,
                            approver=gate, profile_dir=d + "/profile", screenshot_dir=d + "/shots",
                            no_sandbox=os.environ.get("TARA_BROWSER_NO_SANDBOX") == "1")
        sess = launch(cfg)
        T = sess.tools
        try:
            self.assertEqual(T.open_url("http://127.0.0.1:%d/" % srv.server_port)["title"], "Local test")
            self.assertNotIn("SECRETVALUE", str(T.read_page()))
            snap = T.snapshot()
            self.assertNotIn("SECRETVALUE", str(snap))
            ref = {e["name"] + ":" + str(e["type"]): e["ref"] for e in snap["elements"]}
            with self.assertRaises(SensitiveField):
                T.draft_type(ref["pw:password"], "x")
            dr = T.draft_type(ref["Username:None"], "alice")
            T.apply_draft(dr["draft_id"], gate.grant(dr["draft_id"], dr["payload_sha256"], "apply_type"))
            snap = T.snapshot()
            find = [e["ref"] for e in snap["elements"] if e["name"] == "Find"][0]
            dc = T.draft_click(find)
            T.apply_draft(dc["draft_id"], gate.grant(dc["draft_id"], dc["payload_sha256"], "apply_click"))
            tab = T._pick()["id"]
            self.assertEqual(T.driver.evaluate(tab, "document.querySelector('button[data-c]')?1:0"), 1)
            self.assertGreater(T.screenshot()["bytes"], 100)
        finally:
            sess.close()
            srv.shutdown()
            srv.server_close()


if __name__ == "__main__":
    unittest.main()
