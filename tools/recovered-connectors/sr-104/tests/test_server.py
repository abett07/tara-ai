import contextlib
import http.client
import io
import json
import threading
import unittest

from tara_whatsapp import make_handler, serve, sign

from .helpers import NUM, SECRET, VERIFY, Base, event, text_msg


class ServerTests(Base):
    """Loopback only (127.0.0.1, ephemeral port); no external network."""

    def setUp(self):
        super().setUp()
        self.srv = serve(self.s.proc, "127.0.0.1", 0)
        self.port = self.srv.server_address[1]
        self.th = threading.Thread(target=self.srv.serve_forever, kwargs={"poll_interval": 0.05}, daemon=True)
        self.th.start()
        self.addCleanup(self._stop)

    def _stop(self):
        self.srv.shutdown()
        self.srv.server_close()
        self.th.join(5)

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

    def test_verification_handshake(self):
        st, body, _ = self.req("GET", "/webhook?hub.mode=subscribe&hub.verify_token=%s&hub.challenge=777" % VERIFY)
        self.assertEqual((st, body), (200, b"777"))

    def test_verification_wrong_token(self):
        st, _, _ = self.req("GET", "/webhook?hub.mode=subscribe&hub.verify_token=bad&hub.challenge=777")
        self.assertEqual(st, 403)

    def test_post_signed(self):
        raw = json.dumps(event([text_msg("wamid.AAAA1", NUM, "over http")])).encode()
        st, body, _ = self.req("POST", "/webhook", raw, {"X-Hub-Signature-256": sign(SECRET, raw),
                                                         "Content-Type": "application/json"})
        self.assertEqual((st, body), (200, b"ok"))
        self.assertEqual(self.s.store.messages(NUM)[0]["text"], "over http")

    def test_post_unsigned(self):
        raw = json.dumps(event([text_msg("wamid.AAAA1")])).encode()
        st, _, _ = self.req("POST", "/webhook", raw)
        self.assertEqual(st, 401)
        self.assertEqual(self.s.store.count(), 0)

    def test_post_too_large_rejected_before_reading(self):
        s_cap = self.s.cfg.max_webhook_bytes
        c = http.client.HTTPConnection("127.0.0.1", self.port, timeout=5)
        try:
            c.putrequest("POST", "/webhook")
            c.putheader("Content-Length", str(s_cap + 1))
            c.endheaders()
            self.assertEqual(c.getresponse().status, 413)
        finally:
            c.close()

    def test_missing_or_bad_content_length(self):
        c = http.client.HTTPConnection("127.0.0.1", self.port, timeout=5)
        try:
            c.putrequest("POST", "/webhook")
            c.endheaders()
            self.assertEqual(c.getresponse().status, 411)
        finally:
            c.close()
        c = http.client.HTTPConnection("127.0.0.1", self.port, timeout=5)
        try:
            c.putrequest("POST", "/webhook")
            c.putheader("Content-Length", "-5")
            c.endheaders()
            self.assertEqual(c.getresponse().status, 400)
        finally:
            c.close()

    def test_other_paths_and_methods(self):
        self.assertEqual(self.req("GET", "/")[0], 404)
        self.assertEqual(self.req("GET", "/admin")[0], 404)
        self.assertEqual(self.req("PUT", "/webhook", b"x")[0], 405)
        self.assertEqual(self.req("DELETE", "/webhook")[0], 405)

    def test_rate_limited_has_retry_after(self):
        s = self.s
        s.cfg.webhook_per_minute = 1
        raw = json.dumps(event([text_msg("wamid.AAAA1")])).encode()
        h = {"X-Hub-Signature-256": sign(SECRET, raw)}
        self.assertEqual(self.req("POST", "/webhook", raw, h)[0], 200)
        st, _, hdrs = self.req("POST", "/webhook", raw, h)
        self.assertEqual(st, 429)
        self.assertEqual(hdrs.get("Retry-After"), "60")

    def test_server_header_is_generic(self):
        _, _, hdrs = self.req("GET", "/nope")
        self.assertNotIn("Python", hdrs.get("Server", ""))

    def test_request_lines_are_not_logged(self):
        buf = io.StringIO()
        with contextlib.redirect_stderr(buf):
            self.req("GET", "/webhook?hub.mode=subscribe&hub.verify_token=SECRETVALUE&hub.challenge=1")
        self.assertNotIn("SECRETVALUE", buf.getvalue())
        self.assertEqual(buf.getvalue(), "")
        self.assertTrue(make_handler(self.s.proc).log_message(None, "%s", "x") is None)
