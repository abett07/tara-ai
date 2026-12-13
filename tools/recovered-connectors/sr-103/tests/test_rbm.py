import json
import unittest

from tara_rcs import (AccessDenied, AuthRequired, BadRequest, DisallowedRequest, NotFound, RateLimited, RbmHTTP,
                      ServerError, TransportError, classify)
from tara_rcs.rbm import phone_path

from .helpers import AGENT, NUM, TOKEN, FakeTransport, err, make_cfg

CAP = phone_path(NUM, "capability")
MSG = phone_path(NUM, "agentMessages")


class ClassifyTests(unittest.TestCase):
    def test_allowed(self):
        self.assertEqual(classify("GET", CAP), "read")
        self.assertEqual(classify("POST", MSG), "write")
        self.assertEqual(classify("POST", phone_path(NUM, "testers")), "write")
        self.assertEqual(classify("get", CAP), "read")

    def test_phone_path(self):
        self.assertEqual(CAP, "/v1/phones/%2B15551230001/capability")

    def test_disallowed(self):
        for m, p in (("POST", CAP), ("GET", MSG), ("DELETE", MSG), ("PUT", MSG), ("GET", "/v1/phones/+15551230001/capability"),
                     ("GET", "/v1/brands"), ("POST", "/v1/phones/%2B15551230001/agentEvents"),
                     ("POST", "/v1/phones/%2B0555/agentMessages"), ("GET", "/v2/phones/%2B15551230001/capability"),
                     ("GET", CAP + "/../x"), ("POST", MSG + "?agentId=x"), ("GET", "/"),
                     ("POST", "/v1/phones/%2B15551230001/agentMessages/extra")):
            with self.assertRaises(DisallowedRequest, msg=(m, p)):
                classify(m, p)


class RequestTests(unittest.TestCase):
    def make(self, *resp, **kw):
        self.cfg = make_cfg(**kw)
        self.tr = FakeTransport(*resp)
        self.sleeps = []
        return RbmHTTP(self.cfg, self.tr, sleep=self.sleeps.append, rand=lambda: 0.0)

    def test_get_ok_and_headers(self):
        h = self.make({"features": ["A"]})
        self.assertEqual(h.request("GET", CAP, {"requestId": "r1"}), {"features": ["A"]})
        c = self.tr.calls[0]
        self.assertEqual(c["url"], "https://rcsbusinessmessaging.googleapis.com" + CAP + "?requestId=r1")
        self.assertEqual(c["headers"]["Authorization"], "Bearer " + TOKEN)
        self.assertNotIn("Content-Type", c["headers"])

    def test_post_body(self):
        h = self.make({"name": "n"})
        h.request("POST", MSG, {"messageId": "m1", "agentId": AGENT}, {"a": 1}, write=True)
        c = self.tr.calls[0]
        self.assertEqual(c["body"], {"a": 1})
        self.assertEqual(c["headers"]["Content-Type"], "application/json")
        self.assertIn("messageId=m1", c["url"])

    def test_write_flag_must_match(self):
        h = self.make()
        with self.assertRaises(DisallowedRequest):
            h.request("POST", MSG, None, {}, write=False)
        with self.assertRaises(DisallowedRequest):
            h.request("GET", CAP, None, None, write=True)
        self.assertEqual(self.tr.calls, [])

    def test_query_in_path_rejected(self):
        h = self.make()
        with self.assertRaises(DisallowedRequest):
            h.request("GET", CAP + "?x=1")

    def test_429_retried_honoring_retry_after(self):
        h = self.make(err(429, "RESOURCE_EXHAUSTED", headers={"Retry-After": "7"}), {"ok": 1})
        self.assertEqual(h.request("GET", CAP), {"ok": 1})
        self.assertEqual(len(self.tr.calls), 2)
        self.assertGreaterEqual(self.sleeps[0], 7)

    def test_429_retry_after_is_capped(self):
        h = self.make(err(429, headers={"retry-after": "99999"}), {"ok": 1})
        h.request("GET", CAP)
        self.assertLessEqual(self.sleeps[0], 61)

    def test_429_exhausted(self):
        h = self.make(*[err(429, "RESOURCE_EXHAUSTED")] * 4, max_retries=3)
        with self.assertRaises(RateLimited):
            h.request("GET", CAP)
        self.assertEqual(len(self.tr.calls), 4)

    def test_429_on_write_is_retried_safely(self):
        h = self.make(err(429), {"name": "n"})
        self.assertEqual(h.request("POST", MSG, None, {}, write=True), {"name": "n"})
        self.assertEqual(len(self.tr.calls), 2)

    def test_get_5xx_retried(self):
        h = self.make(err(503), err(500), {"ok": 1})
        self.assertEqual(h.request("GET", CAP), {"ok": 1})

    def test_write_5xx_not_retried_and_uncertain(self):
        h = self.make(err(503), {"name": "n"})
        with self.assertRaises(ServerError) as cm:
            h.request("POST", MSG, None, {}, write=True)
        self.assertTrue(cm.exception.uncertain)
        self.assertEqual(len(self.tr.calls), 1)

    def test_write_transport_error_uncertain_no_retry(self):
        h = self.make(TransportError("network error: OSError"), {"name": "n"})
        with self.assertRaises(TransportError) as cm:
            h.request("POST", MSG, None, {}, write=True)
        self.assertTrue(cm.exception.uncertain)
        self.assertEqual(len(self.tr.calls), 1)

    def test_get_transport_error_retried_then_raised(self):
        h = self.make(*[TransportError("x")] * 4, max_retries=3)
        with self.assertRaises(TransportError) as cm:
            h.request("GET", CAP)
        self.assertFalse(cm.exception.uncertain)
        self.assertEqual(len(self.tr.calls), 4)

    def test_redirect_refused(self):
        h = self.make((302, {"Location": "https://evil.test/"}, b""))
        with self.assertRaises(BadRequest):
            h.request("GET", CAP)
        self.assertEqual(len(self.tr.calls), 1)

    def test_401_reauth_once_with_invalidating_provider(self):
        class P:
            n = 0

            def __call__(self):
                self.n += 1
                return "ya29.tok%d" % self.n

            def invalidate(self):
                self.inv = True
        p = P()
        h = self.make(err(401, "UNAUTHENTICATED"), {"ok": 1}, token_provider=p)
        self.assertEqual(h.request("POST", MSG, None, {}, write=True), {"ok": 1})
        self.assertEqual(self.tr.calls[1]["headers"]["Authorization"], "Bearer ya29.tok2")

    def test_401_twice_fails(self):
        class P:
            def __call__(self):
                return "ya29.tok"

            def invalidate(self):
                pass
        h = self.make(err(401), err(401), token_provider=P())
        with self.assertRaises(AuthRequired):
            h.request("GET", CAP)
        self.assertEqual(len(self.tr.calls), 2)

    def test_401_plain_provider(self):
        h = self.make(err(401, "UNAUTHENTICATED"))
        with self.assertRaises(AuthRequired):
            h.request("GET", CAP)
        self.assertEqual(len(self.tr.calls), 1)

    def test_status_mapping(self):
        for status, exc in ((403, AccessDenied), (404, NotFound), (400, BadRequest), (409, BadRequest)):
            h = self.make(err(status))
            with self.assertRaises(exc, msg=status):
                h.request("GET", CAP)

    def test_error_message_redacted(self):
        h = self.make(err(400, "INVALID_ARGUMENT", "bad %s for +15551230001 and bob@example.test" % TOKEN))
        with self.assertRaises(BadRequest) as cm:
            h.request("GET", CAP)
        s = str(cm.exception)
        for leak in (TOKEN, "15551230001", "bob@example.test"):
            self.assertNotIn(leak, s)

    def test_error_body_not_json(self):
        h = self.make((400, {}, b"<html>Bearer abc</html>"))
        with self.assertRaises(BadRequest) as cm:
            h.request("GET", CAP)
        self.assertNotIn("html", str(cm.exception))

    def test_empty_2xx_body(self):
        h = self.make(b"")
        self.assertEqual(h.request("GET", CAP), {})

    def test_invalid_json_and_non_object(self):
        for raw in (b"not json", b"[1,2]"):
            h = self.make(raw)
            with self.assertRaises(ServerError):
                h.request("GET", CAP)

    def test_response_too_large(self):
        h = self.make(b'{"a":"' + b"x" * 2000 + b'"}', max_response_bytes=1024)
        with self.assertRaises(BadRequest):
            h.request("GET", CAP)

    def test_no_token_provider(self):
        h = self.make(token_provider=None)
        with self.assertRaises(AuthRequired):
            h.request("GET", CAP)
        self.assertEqual(self.tr.calls, [])

    def test_token_provider_failure_does_not_leak(self):
        def bad():
            raise RuntimeError("ya29.LEAKYSECRETTOKEN")
        h = self.make(token_provider=bad)
        with self.assertRaises(AuthRequired) as cm:
            h.request("GET", CAP)
        self.assertNotIn("LEAKY", str(cm.exception))

    def test_bad_tokens_rejected(self):
        for tok in ("", "   ", None, "a b", "tok\r\nX-Evil: 1", "t\u00e9k"):
            h = self.make(token_provider=lambda t=tok: t)
            with self.assertRaises(AuthRequired, msg=repr(tok)):
                h.request("GET", CAP)
        self.assertEqual(self.tr.calls, [])

    def test_max_bytes_passed_to_transport(self):
        h = self.make({}, max_response_bytes=2048)
        h.request("GET", CAP)
        self.assertEqual(self.tr.calls[0]["max_bytes"], 2048)


if __name__ == "__main__":
    unittest.main()
