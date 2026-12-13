import json
import unittest

from tara_imessage import (AuthRequired, BadRequest, ClientConfig, DisallowedRequest, NotFound, RateLimited, RelayClient,
                           ReplayError, ScriptError, ServerError, TargetNotAllowed, TransportError, WritesDisabled,
                           classify)

from .helpers import ALICE, RELAY_URL, TOKEN, FakeTransport, err


def mk(*resp, **kw):
    cfg = ClientConfig(enabled=True, relay_url=RELAY_URL, token_provider=kw.pop("token", lambda: TOKEN), **kw)
    t = FakeTransport(*resp)
    sleeps = []
    return RelayClient(cfg, t, sleep=sleeps.append, rand=lambda: 0.0), t, sleeps


class ClassifyTests(unittest.TestCase):
    def test_reads(self):
        for p in ("/v1/health", "/v1/chats", "/v1/chats/12/messages", "/v1/search"):
            self.assertEqual(classify("GET", p), "read")
        self.assertEqual(classify("POST", "/v1/send"), "write")

    def test_everything_else_refused(self):
        for m, p in (("POST", "/v1/chats"), ("GET", "/v1/send"), ("DELETE", "/v1/chats"), ("GET", "/v1/chats/x/messages"),
                     ("GET", "/v1/chats/1/messages/2"), ("GET", "/"), ("GET", "/v1/health?x=1"), ("PUT", "/v1/send"),
                     ("GET", "//evil.com/v1/health"), ("GET", "/v1/chats/1234567890123/messages")):
            with self.assertRaises(DisallowedRequest, msg=(m, p)):
                classify(m, p)


class RequestTests(unittest.TestCase):
    def test_get_ok_and_headers(self):
        c, t, _ = mk({"ok": True})
        self.assertEqual(c.request("GET", "/v1/health"), {"ok": True})
        call = t.calls[0]
        self.assertEqual(call["url"], RELAY_URL + "/v1/health")
        self.assertEqual(call["headers"]["Authorization"], "Bearer " + TOKEN)
        self.assertNotIn("Content-Type", call["headers"])

    def test_params_encoded(self):
        c, t, _ = mk({"results": []})
        c.request("GET", "/v1/search", {"q": "a b&c=d", "limit": 5})
        self.assertIn("q=a+b%26c%3Dd", t.calls[0]["url"])

    def test_write_flag_must_match(self):
        c, t, _ = mk()
        with self.assertRaises(DisallowedRequest):
            c.request("POST", "/v1/send", None, {}, write=False)
        with self.assertRaises(DisallowedRequest):
            c.request("GET", "/v1/health", write=True)
        self.assertEqual(t.calls, [])

    def test_no_relay_url(self):
        c = RelayClient(ClientConfig(enabled=True, token_provider=lambda: TOKEN), FakeTransport())
        with self.assertRaises(DisallowedRequest):
            c.request("GET", "/v1/health")

    def test_token_problems(self):
        for prov in (None, lambda: "", lambda: "short", lambda: 1 / 0, lambda: "x" * 30 + " y", lambda: None):
            c, t, _ = mk(token=prov)
            c.cfg.token_provider = prov
            with self.assertRaises(AuthRequired):
                c.request("GET", "/v1/health")
            self.assertEqual(t.calls, [])

    def test_provider_exception_message_not_leaked(self):
        def bad():
            raise RuntimeError("secret " + TOKEN)
        c, _, _ = mk(token=bad)
        with self.assertRaises(AuthRequired) as cm:
            c.request("GET", "/v1/health")
        self.assertNotIn(TOKEN, str(cm.exception))

    def test_read_retried_on_503_then_ok(self):
        c, t, sl = mk(err(503), {"ok": True})
        self.assertEqual(c.request("GET", "/v1/health"), {"ok": True})
        self.assertEqual(len(t.calls), 2)
        self.assertEqual(len(sl), 1)

    def test_read_gives_up(self):
        c, t, _ = mk(err(503), err(503), err(503), max_retries=2)
        with self.assertRaises(ServerError):
            c.request("GET", "/v1/health")
        self.assertEqual(len(t.calls), 3)

    def test_read_transport_error_retried(self):
        c, t, _ = mk(TransportError("net"), {"ok": True})
        self.assertEqual(c.request("GET", "/v1/health"), {"ok": True})

    def test_retry_after_honoured_and_capped(self):
        c, _, sl = mk(err(429, "rate_limited", headers={"Retry-After": "7"}), err(429, headers={"Retry-After": "9999"}),
                      {"ok": True})
        c.request("GET", "/v1/health")
        self.assertEqual(sl, [7.0, 60.0])

    def test_write_never_retried_on_5xx_or_network(self):
        for r in (err(503), err(500), TransportError("net")):
            c, t, sl = mk(r, {"sent": True})
            with self.assertRaises(Exception) as cm:
                c.request("POST", "/v1/send", None, {"x": 1}, write=True)
            self.assertTrue(cm.exception.uncertain)
            self.assertEqual(len(t.calls), 1)
            self.assertEqual(sl, [])

    def test_write_429_is_safe_to_retry(self):
        c, t, _ = mk(err(429, "rate_limited"), {"sent": True})
        self.assertEqual(c.request("POST", "/v1/send", None, {"x": 1}, write=True), {"sent": True})
        self.assertEqual(t.calls[1]["body"], {"x": 1})

    def test_write_429_exhausted_is_not_uncertain(self):
        c, _, _ = mk(err(429, "rate_limited"), err(429, "rate_limited"), err(429, "rate_limited"), max_retries=2)
        with self.assertRaises(RateLimited) as cm:
            c.request("POST", "/v1/send", None, {}, write=True)
        self.assertFalse(cm.exception.uncertain)

    def test_error_mapping(self):
        cases = [(401, "auth_required", AuthRequired), (403, "target_not_allowed", TargetNotAllowed),
                 (403, "writes_disabled", WritesDisabled), (404, "not_found", NotFound), (400, "payload_error", BadRequest),
                 (409, "replay", ReplayError), (502, "script_error", ScriptError)]
        for status, etype, cls in cases:
            c, _, _ = mk(err(status, etype))
            with self.assertRaises(cls, msg=etype):
                c.request("POST", "/v1/send", None, {}, write=True)

    def test_script_error_certain_failure_is_not_uncertain(self):
        c, _, _ = mk(err(502, "script_error", uncertain=False))
        with self.assertRaises(ScriptError) as cm:
            c.request("POST", "/v1/send", None, {}, write=True)
        self.assertFalse(cm.exception.uncertain)
        c, _, _ = mk(err(502, "script_error", uncertain=True))
        with self.assertRaises(ScriptError) as cm:
            c.request("POST", "/v1/send", None, {}, write=True)
        self.assertTrue(cm.exception.uncertain)

    def test_error_text_redacted(self):
        c, _, _ = mk(err(400, "bad_request", message="token=%s for +15551230001" % TOKEN))
        with self.assertRaises(BadRequest) as cm:
            c.request("GET", "/v1/health")
        self.assertNotIn(TOKEN, str(cm.exception))
        self.assertNotIn("0001", str(cm.exception))

    def test_garbage_responses(self):
        for raw in (b"not json", b"[1,2]", b"\xff\xfe", b""):
            c, _, _ = mk((200, {}, raw))
            with self.assertRaises(ServerError):
                c.request("GET", "/v1/health")
        c, _, _ = mk((500, {}, b"<html>"), max_retries=0)
        with self.assertRaises(ServerError):
            c.request("GET", "/v1/health")

    def test_response_too_large(self):
        c, _, _ = mk((200, {}, b"{" + b" " * 2000 + b"}"), max_response_bytes=1024)
        with self.assertRaises(BadRequest):
            c.request("GET", "/v1/health")

    def test_post_body_is_compact_json(self):
        c, t, _ = mk({"sent": True})
        c.request("POST", "/v1/send", None, {"to": ALICE, "text": "x"}, write=True)
        self.assertEqual(t.calls[0]["headers"]["Content-Type"], "application/json")
        self.assertEqual(t.calls[0]["body"], {"to": ALICE, "text": "x"})
