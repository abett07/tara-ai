import http.client
import json
import threading
import unittest

from tara_rcs import serve, sign

from .helpers import CLIENT_TOKEN, NUM, SECRET, Base, envelope, ev_text


class ServerTests(Base):
    def setUp(self):
        super().setUp()
        self.srv = serve(self.s.proc, "127.0.0.1", 0)
        self.t = threading.Thread(target=self.srv.serve_forever, daemon=True)
        self.t.start()
        self.addCleanup(self.stop)
        self.port = self.srv.server_address[1]

    def stop(self):
        self.srv.shutdown()
        self.srv.server_close()
        self.t.join(5)

    def req(self, method, path, body=None, headers=None):
        c = http.client.HTTPConnection("127.0.0.1", self.port, timeout=5)
        try:
            c.request(method, path, body=body, headers=headers or {})
            r = c.getresponse()
            return r.status, r.read(), dict(r.getheaders())
        finally:
            c.close()

    def test_binds_loopback_by_default(self):
        self.assertEqual(self.srv.server_address[0], "127.0.0.1")

    def test_signed_post_ok(self):
        raw = json.dumps(envelope(ev_text("m1", text="over http"))).encode()
        st, body, _h = self.req("POST", "/rcs/webhook", raw, {"X-Goog-Signature": sign(SECRET, raw)})
        self.assertEqual((st, body), (200, b"ok"))
        self.assertEqual(self.s.store.get_message("m1")["text"], "over http")

    def test_bad_signature(self):
        st, _b, _h = self.req("POST", "/rcs/webhook", b"{}", {"X-Goog-Signature": "nope"})
        self.assertEqual(st, 401)

    def test_handshake_over_http(self):
        raw = json.dumps({"clientToken": CLIENT_TOKEN, "secret": "abc"}).encode()
        st, body, h = self.req("POST", "/rcs/webhook", raw)
        self.assertEqual((st, json.loads(body)), (200, {"secret": "abc"}))
        self.assertEqual(h["Content-Type"], "application/json")

    def test_get_and_other_methods_405(self):
        for m in ("GET", "PUT", "DELETE", "PATCH"):
            self.assertEqual(self.req(m, "/rcs/webhook")[0], 405, m)

    def test_unknown_path(self):
        self.assertEqual(self.req("POST", "/x", b"{}")[0], 404)

    def test_too_large_declared(self):
        s2 = self.s
        st, _b, _h = self.req("POST", "/rcs/webhook", b"x" * (s2.cfg.max_webhook_bytes + 1))
        self.assertEqual(st, 413)

    def test_missing_content_length(self):
        c = http.client.HTTPConnection("127.0.0.1", self.port, timeout=5)
        c.putrequest("POST", "/rcs/webhook")
        c.endheaders()
        self.assertEqual(c.getresponse().status, 411)
        c.close()

    def test_server_header_does_not_leak_versions(self):
        _s, _b, h = self.req("GET", "/")
        self.assertEqual(h.get("Server"), "tara")

    def test_request_lines_not_logged(self):
        import io
        import sys
        old, sys.stderr = sys.stderr, io.StringIO()
        try:
            self.req("POST", "/rcs/webhook?token=SECRETQUERY", b"{}")
            out = sys.stderr.getvalue()
        finally:
            sys.stderr = old
        self.assertNotIn("SECRETQUERY", out)


if __name__ == "__main__":
    unittest.main()
