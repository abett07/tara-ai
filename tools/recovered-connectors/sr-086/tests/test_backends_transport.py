import io
import json
import socket
import ssl
import unittest
import urllib.error
from unittest import mock

from tara_push import PushConfig
from tara_push import transport as tr
from tara_push.backends import (FcmBackend, GotifyBackend, NtfyBackend, UnifiedPushBackend, make_backend)
from tara_push.errors import (BackendUnavailable, ConnectFailed, ResponseTooLarge, TimedOut, TlsFailed, TransportError)
from tara_push.models import OutMessage
from tests.helpers import HOST, SERVER, TOPIC, cfg_kwargs

MSG = OutMessage("T.A.R.A. - approval needed", "Open T.A.R.A. for details.", 4, "https://pi.ts.net/approvals/r1", "minimal")


class BackendTests(unittest.TestCase):
    def test_ntfy_request(self):
        b = NtfyBackend(PushConfig(**cfg_kwargs()))
        r = b.build(MSG, "tk_fake_1")
        self.assertEqual((r.method, r.url), ("POST", SERVER + "/"))
        doc = json.loads(r.body)
        self.assertEqual(doc["topic"], TOPIC)
        self.assertEqual(doc["priority"], 4)
        self.assertEqual(doc["click"], MSG.click)
        self.assertEqual(r.headers["Authorization"], "Bearer tk_fake_1")

    def test_ntfy_actions_are_view_only(self):
        doc = json.loads(NtfyBackend(PushConfig(**cfg_kwargs())).build(MSG).body)
        self.assertEqual([a["action"] for a in doc["actions"]], ["view"])
        self.assertEqual(doc["actions"][0]["url"], MSG.click)

    def test_ntfy_no_click_no_actions(self):
        m = OutMessage("t", "b", 3, None)
        doc = json.loads(NtfyBackend(PushConfig(**cfg_kwargs())).build(m).body)
        self.assertNotIn("actions", doc)
        self.assertNotIn("click", doc)

    def test_no_token_no_auth_header(self):
        r = NtfyBackend(PushConfig(**cfg_kwargs())).build(MSG)
        self.assertNotIn("Authorization", r.headers)

    def test_body_is_ascii_json(self):
        m = OutMessage("caf\u00e9 \u2603", "x", 3)
        body = NtfyBackend(PushConfig(**cfg_kwargs())).build(m).body
        body.decode("ascii")
        self.assertEqual(json.loads(body)["title"], "caf\u00e9 \u2603")

    def test_ntfy_needs_server_and_topic(self):
        with self.assertRaises(BackendUnavailable):
            NtfyBackend(PushConfig(**cfg_kwargs(topic=None))).build(MSG)

    def test_unifiedpush(self):
        cfg = PushConfig(backend="unifiedpush", server_url=SERVER + "/UPxyz1234", allowed_hosts=[HOST])
        b = UnifiedPushBackend(cfg)
        r = b.build(MSG)
        self.assertEqual(r.url, SERVER + "/UPxyz1234")
        self.assertEqual(json.loads(r.body)["message"], MSG.body)
        self.assertTrue(b.ok(201) and b.ok(202) and b.ok(200))
        self.assertFalse(b.ok(204))
        with self.assertRaises(BackendUnavailable):
            UnifiedPushBackend(PushConfig(backend="unifiedpush")).build(MSG)

    def test_gotify(self):
        cfg = PushConfig(**cfg_kwargs(backend="gotify", topic=None))
        r = GotifyBackend(cfg).build(MSG, "tk_gotify_fake")
        self.assertEqual(r.url, SERVER + "/message")
        self.assertEqual(r.headers["X-Gotify-Key"], "tk_gotify_fake")
        self.assertEqual(json.loads(r.body)["priority"], 7)
        self.assertNotIn("Authorization", r.headers)
        with self.assertRaises(BackendUnavailable):
            GotifyBackend(cfg).build(MSG, None)

    def test_gotify_click_extra(self):
        cfg = PushConfig(**cfg_kwargs(backend="gotify", topic=None))
        d = json.loads(GotifyBackend(cfg).build(MSG, "tk_fake").body)
        self.assertEqual(d["extras"]["client::notification"]["click"]["url"], MSG.click)

    def test_fcm_is_stub(self):
        b = make_backend(PushConfig(backend="fcm", allow_cloud=True))
        self.assertIsInstance(b, FcmBackend)
        with self.assertRaises(BackendUnavailable):
            b.build(MSG)

    def test_make_backend(self):
        self.assertIsInstance(make_backend(PushConfig(**cfg_kwargs())), NtfyBackend)


class ClassifyTests(unittest.TestCase):
    def test_classes(self):
        cases = [
            (urllib.error.URLError(ConnectionRefusedError()), ConnectFailed),
            (urllib.error.URLError(socket.gaierror(-2, "x")), ConnectFailed),
            (urllib.error.URLError(ssl.SSLCertVerificationError("bad")), TlsFailed),
            (urllib.error.URLError(socket.timeout()), TimedOut),
            (socket.timeout(), TimedOut),
            (ConnectionResetError(), TransportError),
            (ValueError("x"), TransportError),
        ]
        for exc, cls in cases:
            self.assertIs(type(tr.classify_exception(exc)), cls, repr(exc))

    def test_unreachable_errno(self):
        e = urllib.error.URLError(OSError(113, "No route"))
        self.assertIsInstance(tr.classify_exception(e), ConnectFailed)

    def test_flags(self):
        self.assertTrue(ConnectFailed.definitely_not_sent and ConnectFailed.retryable)
        self.assertTrue(TlsFailed.definitely_not_sent and not TlsFailed.retryable)
        self.assertFalse(TimedOut.definitely_not_sent)
        self.assertFalse(TransportError.definitely_not_sent)


class FakeResp:
    def __init__(self, status, data=b"{}", headers=None):
        self.status, self._data, self.headers = status, data, headers or {}

    def read(self, n=-1):
        return self._data[:n] if n >= 0 else self._data

    def __enter__(self):
        return self

    def __exit__(self, *a):
        return False


class FakeOpener:
    def __init__(self, result):
        self.result, self.requests = result, []

    def open(self, req, timeout=None):
        self.requests.append((req, timeout))
        if isinstance(self.result, Exception):
            raise self.result
        return self.result


class UrllibTransportTests(unittest.TestCase):
    def run_t(self, result, max_bytes=100):
        op = FakeOpener(result)
        with mock.patch.object(tr.urllib.request, "build_opener", return_value=op) as bo:
            try:
                out = tr.urllib_transport("POST", "https://h.example/", {"X-A": "1"}, b"{}", 5, max_bytes)
            finally:
                self.built = bo.call_args
        self.op = op
        return out

    def test_success(self):
        status, hdrs, body = self.run_t(FakeResp(200, b"ok", {"A": "b"}))
        self.assertEqual((status, body), (200, b"ok"))
        req, timeout = self.op.requests[0]
        self.assertEqual((req.get_method(), timeout), ("POST", 5))

    def test_no_redirects_or_proxies(self):
        self.run_t(FakeResp(200))
        names = [getattr(a, "__name__", type(a).__name__) for a in self.built[0]]
        self.assertIn("_NoRedirect", names)
        self.assertTrue(any(isinstance(a, tr.urllib.request.ProxyHandler) for a in self.built[0]))

    def test_no_redirect_handler_returns_none(self):
        h = tr._NoRedirect()
        self.assertIsNone(h.redirect_request(None, None, 302, "x", {}, "https://x"))

    def test_http_error_status_returned(self):
        err = urllib.error.HTTPError("https://h.example/", 503, "x", {"Retry-After": "3"}, io.BytesIO(b"no"))
        status, hdrs, body = self.run_t(err)
        self.assertEqual((status, hdrs.get("Retry-After"), body), (503, "3", b"no"))

    def test_connection_refused(self):
        with self.assertRaises(ConnectFailed):
            self.run_t(urllib.error.URLError(ConnectionRefusedError()))

    def test_error_message_hides_url(self):
        try:
            self.run_t(urllib.error.URLError("https://h.example/secrettopic failed"))
        except TransportError as e:
            self.assertNotIn("secrettopic", str(e))

    def test_response_too_large(self):
        with self.assertRaises(ResponseTooLarge):
            self.run_t(FakeResp(200, b"x" * 500), max_bytes=100)


if __name__ == "__main__":
    unittest.main()
