import json
import unittest

from tara_whatsapp import (AccessDenied, AuthRequired, BadRequest, DisallowedRequest, GraphHTTP, NotFound,
                           RateLimited, ServerError, TransportError, WhatsAppError, classify)

from .helpers import PHONE_ID, TOKEN, WABA, FakeTransport, err, make_cfg

SEND = "/v21.0/%s/messages" % PHONE_ID
TPL = "/v21.0/%s/message_templates" % WABA


def mk(*responses, **kw):
    cfg = make_cfg(**kw)
    t = FakeTransport(*responses)
    sleeps = []
    return GraphHTTP(cfg, t, sleep=sleeps.append, rand=lambda: 0.0), t, sleeps, cfg


class ClassifyTests(unittest.TestCase):
    def setUp(self):
        self.cfg = make_cfg()

    def test_read_endpoints(self):
        self.assertEqual(classify("GET", TPL, self.cfg), "read")
        self.assertEqual(classify("GET", "/v21.0/123456789", self.cfg), "read")

    def test_send_endpoint(self):
        self.assertEqual(classify("POST", SEND, self.cfg), "write")

    def test_other_phone_number_id_refused(self):
        with self.assertRaises(DisallowedRequest):
            classify("POST", "/v21.0/999999999/messages", self.cfg)

    def test_other_waba_refused(self):
        with self.assertRaises(DisallowedRequest):
            classify("GET", "/v21.0/999999999/message_templates", self.cfg)

    def test_dangerous_calls_refused(self):
        for m, p in [("DELETE", SEND), ("PUT", SEND), ("POST", TPL), ("GET", SEND), ("POST", "/v21.0/%s" % PHONE_ID),
                     ("POST", "/v21.0/%s/register" % PHONE_ID), ("POST", "/v21.0/%s/message_templates" % WABA),
                     ("DELETE", "/v21.0/%s/message_templates" % WABA), ("GET", "/v21.0/me/accounts"),
                     ("POST", "/v21.0/%s/messages/../x" % PHONE_ID), ("GET", "/v20.0/123456789"),
                     ("POST", "/%s/messages" % PHONE_ID), ("GET", "/v21.0/123456789/subscribed_apps")]:
            with self.assertRaises(DisallowedRequest, msg=(m, p)):
                classify(m, p, self.cfg)

    def test_unconfigured_ids_refuse(self):
        cfg = make_cfg(phone_number_id=None, waba_id=None)
        with self.assertRaises(DisallowedRequest):
            classify("POST", SEND, cfg)
        with self.assertRaises(DisallowedRequest):
            classify("GET", TPL, cfg)


class RequestTests(unittest.TestCase):
    def test_get_ok_and_headers(self):
        g, t, _, _ = mk({"data": []})
        self.assertEqual(g.request("GET", TPL, {"limit": 5}), {"data": []})
        c = t.calls[0]
        self.assertTrue(c["url"].startswith("https://graph.facebook.com/v21.0/%s/message_templates?" % WABA))
        self.assertEqual(c["headers"]["Authorization"], "Bearer " + TOKEN)
        self.assertIn("limit=5", c["url"])

    def test_post_body_and_content_type(self):
        g, t, _, _ = mk({"messages": [{"id": "wamid.X"}]})
        g.request("POST", SEND, None, {"a": 1}, write=True)
        self.assertEqual(t.calls[0]["body"], {"a": 1})
        self.assertEqual(t.calls[0]["headers"]["Content-Type"], "application/json")

    def test_write_flag_mismatch(self):
        g, t, _, _ = mk()
        with self.assertRaises(DisallowedRequest):
            g.request("POST", SEND, None, {}, write=False)
        with self.assertRaises(DisallowedRequest):
            g.request("GET", TPL, write=True)
        self.assertEqual(t.calls, [])

    def test_query_in_path_refused(self):
        g, t, _, _ = mk()
        with self.assertRaises(DisallowedRequest):
            g.request("GET", TPL + "?access_token=x")
        self.assertEqual(t.calls, [])

    def test_429_retry_then_ok_honours_retry_after(self):
        g, t, sleeps, _ = mk(err(429, 130429, headers={"Retry-After": "7"}), {"data": []})
        self.assertEqual(g.request("GET", TPL), {"data": []})
        self.assertEqual(len(t.calls), 2)
        self.assertGreaterEqual(sleeps[0], 7)

    def test_retry_after_capped(self):
        g, t, sleeps, _ = mk(err(429, headers={"retry-after": "9999"}), {"data": []})
        g.request("GET", TPL)
        self.assertLessEqual(sleeps[0], 60)

    def test_429_exhausted(self):
        g, t, _, cfg = mk(*[err(429)] * 10, max_retries=2)
        with self.assertRaises(RateLimited):
            g.request("GET", TPL)
        self.assertEqual(len(t.calls), 3)

    def test_rate_limit_code_on_400_is_rate_limited(self):
        g, t, _, _ = mk(err(400, 80007), err(400, 80007), err(400, 80007), err(400, 80007), max_retries=3)
        with self.assertRaises(RateLimited):
            g.request("GET", TPL)

    def test_429_on_write_is_retried_because_not_processed(self):
        g, t, _, _ = mk(err(429, 130429), {"messages": [{"id": "wamid.X"}]})
        g.request("POST", SEND, None, {}, write=True)
        self.assertEqual(len(t.calls), 2)

    def test_5xx_retried_for_reads(self):
        g, t, _, _ = mk(err(503), err(502), {"data": []})
        g.request("GET", TPL)
        self.assertEqual(len(t.calls), 3)

    def test_5xx_not_retried_for_writes_and_uncertain(self):
        g, t, _, _ = mk(err(500), {"messages": []})
        with self.assertRaises(ServerError) as cm:
            g.request("POST", SEND, None, {}, write=True)
        self.assertTrue(cm.exception.uncertain)
        self.assertEqual(len(t.calls), 1)

    def test_transport_error_on_write_is_uncertain_and_not_retried(self):
        g, t, _, _ = mk(TransportError("network error: timeout"), {"messages": []})
        with self.assertRaises(TransportError) as cm:
            g.request("POST", SEND, None, {}, write=True)
        self.assertTrue(cm.exception.uncertain)
        self.assertEqual(len(t.calls), 1)

    def test_transport_error_on_read_retried_then_raised(self):
        g, t, _, _ = mk(*[TransportError("network error: x")] * 10, max_retries=2)
        with self.assertRaises(TransportError):
            g.request("GET", TPL)
        self.assertEqual(len(t.calls), 3)

    def test_error_mapping(self):
        cases = [(401, None, AuthRequired), (400, 190, AuthRequired), (403, None, AccessDenied),
                 (404, None, NotFound), (400, 131047, BadRequest), (422, None, BadRequest),
                 (418, None, WhatsAppError)]
        for status, code, exc in cases:
            g, _, _, _ = mk(err(status, code))
            with self.assertRaises(exc, msg=(status, code)):
                g.request("GET", TPL)

    def test_error_message_has_code_and_is_redacted(self):
        g, _, _, _ = mk(err(400, 100, message="bad token " + TOKEN + " for 15551230001"))
        with self.assertRaises(BadRequest) as cm:
            g.request("GET", TPL)
        s = str(cm.exception)
        self.assertIn("code 100", s)
        self.assertNotIn(TOKEN, s)
        self.assertNotIn("15551230001", s)

    def test_unparseable_error_body(self):
        g, _, _, _ = mk((400, {}, b"<html>nope</html>"))
        with self.assertRaises(BadRequest) as cm:
            g.request("GET", TPL)
        self.assertIn("request failed", str(cm.exception))

    def test_invalid_json_success(self):
        g, _, _, _ = mk((200, {}, b"not json"))
        with self.assertRaises(ServerError):
            g.request("GET", TPL)
        g2, _, _, _ = mk((200, {}, b"[1,2]"))
        with self.assertRaises(ServerError):
            g2.request("GET", TPL)

    def test_response_too_large(self):
        g, _, _, _ = mk((200, {}, b"{" + b" " * 5000 + b"}"), max_response_bytes=1024)
        with self.assertRaises(BadRequest):
            g.request("GET", TPL)

    def test_token_problems(self):
        for prov in (None, lambda: "", lambda: "tok with space", lambda: "t\u00e9st", lambda: 5):
            g, t, _, _ = mk(token_provider=prov)
            with self.assertRaises(AuthRequired):
                g.request("GET", TPL)
            self.assertEqual(t.calls, [])

    def test_provider_exception_message_not_leaked(self):
        def boom():
            raise RuntimeError("secret-" + TOKEN)
        g, _, _, _ = mk(token_provider=boom)
        with self.assertRaises(AuthRequired) as cm:
            g.request("GET", TPL)
        self.assertNotIn(TOKEN, str(cm.exception))
        self.assertIn("RuntimeError", str(cm.exception))


class DownloadTests(unittest.TestCase):
    URL = "https://lookaside.fbsbx.com/whatsapp_business/attachments/?mid=1"

    def test_ok(self):
        g, t, _, _ = mk(b"BYTES")
        self.assertEqual(g.download(self.URL, 100), b"BYTES")
        self.assertEqual(t.calls[0]["headers"]["Authorization"], "Bearer " + TOKEN)

    def test_host_allow_list(self):
        g, t, _, _ = mk()
        for bad in ("http://lookaside.fbsbx.com/x", "https://evil.example.com/x", "https://fbsbx.com.evil.com/x",
                    "https://user:pw@lookaside.fbsbx.com/x", "https://lookaside.fbsbx.com:8443/x", "file:///etc/passwd",
                    "https://graph.facebook.com/v21.0/123456789", None, 5, "https://evilfbsbx.com/x"):
            with self.assertRaises(DisallowedRequest, msg=bad):
                g.download(bad, 100)
        self.assertEqual(t.calls, [])

    def test_too_large(self):
        g, _, _, _ = mk(b"x" * 101)
        with self.assertRaises(BadRequest):
            g.download(self.URL, 100)

    def test_error_status(self):
        g, _, _, _ = mk(err(404))
        with self.assertRaises(NotFound):
            g.download(self.URL, 100)
