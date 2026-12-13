import json
import unittest
from unittest import mock

from tests.helpers import ALL_SCOPES, B, READ, TOKEN, TOKEN2, TransportError, Clock, empty, jr, make, page, verr, vtest
from tara_vanta import (AccessDenied, AuthRequired, BadRequest, Conflict, DisallowedRequest, InvalidResponse, NotFound,
                        RateLimited, ResponseTooLarge, ScopeMissing, ServerError, VantaError, WritesDisabled, match_endpoint,
                        urllib_transport)
from tara_vanta.http import build_multipart, url_for


class Match(unittest.TestCase):
    def ok(self, method, url, name):
        self.assertEqual(match_endpoint(method, url)[0].name, name)

    def bad(self, method, url):
        with self.assertRaises(DisallowedRequest):
            match_endpoint(method, url)

    def test_allowed_reads(self):
        self.ok("GET", B + "/tests?pageSize=10&statusFilter=NEEDS_ATTENTION", "tests")
        self.ok("GET", B + "/tests/abc", "test")
        self.ok("GET", B + "/tests/abc/entities?entityStatus=FAILING", "test_entities")
        self.ok("GET", B + "/vulnerabilities?severity=HIGH&isFixAvailable=true", "vulnerabilities")
        self.ok("GET", B + "/audits/a1/evidence-requests", "evidence_requests")
        self.ok("GET", B + "/monitored-computers", "computers")

    def test_allowed_writes(self):
        self.ok("POST", B + "/documents/d1/uploads", "document_upload")
        self.ok("POST", B + "/documents/d1/comments", "document_comment")
        self.ok("POST", B + "/tests/t1/comments", "test_comment")

    def test_wrong_host(self):
        for u in ("http://api.vanta.com/v1/tests", "https://api.vanta.com.evil.test/v1/tests", "https://evil.test/v1/tests",
                  "https://user@api.vanta.com/v1/tests", "https://api.vanta.com:8443/v1/tests", "https://api.vanta.com/v1/tests#x",
                  "https://API.vanta.com.evil/v1/tests"):
            self.bad("GET", u)

    def test_delete_put_patch_never_allowed(self):
        for m in ("DELETE", "PUT", "PATCH"):
            for p in ("/tests/t1", "/documents/d1", "/documents/d1/uploads", "/people/p1", "/tests/t1/comments"):
                self.bad(m, B + p)

    def test_post_to_read_only_paths_refused(self):
        self.bad("POST", B + "/tests/t1")
        self.bad("POST", B + "/tests")
        self.bad("POST", B + "/people")

    def test_get_on_write_only_paths_refused(self):
        self.bad("GET", B + "/documents/d1/comments")
        self.bad("GET", B + "/tests/t1/comments")

    def test_unknown_paths_refused(self):
        for p in ("/users", "/users/u1/offboard", "/people/p1/offboard", "/tests/t1/deactivate", "/tests/t1/deactivations",
                  "/me", "/oauth/token", "/documents/d1/uploads/u1", ""):
            self.bad("GET", B + p)
            self.bad("POST", B + p)

    def test_traversal_and_encoding(self):
        self.bad("GET", B + "/tests/../people")
        self.bad("GET", B + "/tests/%2e%2e/people")
        self.bad("GET", B + "/tests/a%252fb")
        self.bad("GET", B + "/tests/a%2Fb")

    def test_query_param_rules(self):
        self.bad("GET", B + "/tests?foo=1")
        self.bad("GET", B + "/tests?pageSize=1&pageSize=2")
        self.bad("GET", B + "/people?statusFilter=OK")

    def test_non_string_and_long_urls(self):
        self.bad("GET", None)
        self.bad("GET", B + "/tests?pageCursor=" + "a" * 5000)

    def test_url_for_quotes_params(self):
        u = url_for("/tests", {"statusFilter": "A B", "pageCursor": "x/y="})
        self.assertIn("A%20B", u)
        self.assertEqual(match_endpoint("GET", u)[0].name, "tests")


class Requests(unittest.TestCase):
    def test_get_sends_bearer_and_no_redirect_headers(self):
        v, tr, _ = make([jr({"results": {"data": []}})])
        v.http.get("/tests", {"pageSize": "5"})
        c = tr.last
        self.assertEqual(c["headers"]["Authorization"], "Bearer " + TOKEN)
        self.assertEqual(c["headers"]["User-Agent"], "tara-vanta/0.1")
        self.assertEqual(c["method"], "GET")
        self.assertTrue(c["url"].startswith(B + "/tests?"))
        self.assertNotIn("Content-Type", c["headers"])

    def test_scope_checked_before_token_requested(self):
        calls = []
        v, tr, _ = make([], scopes=[], token=lambda refresh=False: calls.append(1) or TOKEN)
        with self.assertRaises(ScopeMissing):
            v.http.get("/tests")
        self.assertEqual((calls, tr.calls), ([], []))

    def test_write_scope_not_implied_by_read(self):
        v, tr, _ = make([], writes=True, scopes=READ)
        with self.assertRaises(ScopeMissing):
            v.http.post("/tests/t1/comments", {"text": "x"})
        self.assertEqual(tr.calls, [])

    def test_post_needs_writes_enabled(self):
        v, tr, _ = make([], writes=False)
        with self.assertRaises(WritesDisabled):
            v.http.post("/tests/t1/comments", {"text": "x"})
        self.assertEqual(tr.calls, [])

    def test_access_class_mismatch(self):
        v, tr, _ = make([], writes=True)
        with self.assertRaises(DisallowedRequest):
            v.http._request("GET", B + "/tests/t1/comments", None, None, True, None)
        with self.assertRaises(DisallowedRequest):
            v.http._request("POST", B + "/tests/t1/comments", b"{}", "application/json", False, None)

    def test_401_refreshes_once(self):
        seen = []

        def prov(refresh=False):
            seen.append(refresh)
            return TOKEN2 if refresh else TOKEN
        v, tr, _ = make([verr(401, "expired"), jr({"ok": 1})], token=prov)
        self.assertEqual(v.http.get("/tests"), {"ok": 1})
        self.assertEqual(seen, [False, True])
        self.assertEqual(tr.last["headers"]["Authorization"], "Bearer " + TOKEN2)

    def test_second_401_raises(self):
        v, tr, _ = make([verr(401), verr(401)])
        with self.assertRaises(AuthRequired):
            v.http.get("/tests")
        self.assertEqual(len(tr.calls), 2)

    def test_429_retries_with_retry_after(self):
        v, tr, sleeps = make([verr(429, headers={"Retry-After": "7"}), jr({"ok": 1})])
        self.assertEqual(v.http.get("/tests"), {"ok": 1})
        self.assertEqual(sleeps, [7.0])

    def test_retry_after_http_date(self):
        clock = Clock()
        v, tr, sleeps = make([verr(429, headers={"Retry-After": "Sun, 13 Dec 2026 00:00:09 GMT"}), jr({})], clock=clock)
        v.http.get("/tests")
        self.assertAlmostEqual(sleeps[0], 9.0, places=3)

    def test_retry_after_too_long_surfaces(self):
        v, tr, sleeps = make([verr(429, headers={"Retry-After": "600"})])
        with self.assertRaises(RateLimited) as cm:
            v.http.get("/tests")
        self.assertEqual(cm.exception.retry_after, 600.0)
        self.assertEqual(sleeps, [])
        self.assertTrue(cm.exception.retryable)

    def test_429_gives_up_after_max_retries(self):
        v, tr, sleeps = make([verr(429)] * 4)
        with self.assertRaises(RateLimited):
            v.http.get("/tests")
        self.assertEqual(len(tr.calls), 4)
        self.assertEqual(len(sleeps), 3)

    def test_backoff_is_exponential(self):
        v, tr, sleeps = make([verr(503), verr(503), verr(503), jr({})])
        v.http.get("/tests")
        self.assertEqual(sleeps, [0.5, 1.0, 2.0])

    def test_read_5xx_then_ok(self):
        v, tr, _ = make([verr(502), jr({"ok": 1})])
        self.assertEqual(v.http.get("/tests"), {"ok": 1})

    def test_read_transport_error_retries(self):
        v, tr, _ = make([TransportError("x"), jr({"ok": 1})])
        self.assertEqual(v.http.get("/tests"), {"ok": 1})

    def test_read_transport_error_gives_up(self):
        v, tr, _ = make([TransportError("x")] * 4)
        with self.assertRaises(VantaError):
            v.http.get("/tests")
        self.assertEqual(len(tr.calls), 4)

    def test_write_429_retries_once_then_ok(self):
        v, tr, sleeps = make([verr(429, headers={"Retry-After": "2"}), jr({"id": "c1"})], writes=True)
        self.assertEqual(v.http.post("/tests/t1/comments", {"text": "x"}), {"id": "c1"})
        self.assertEqual(len(tr.calls), 2)
        self.assertEqual(sleeps, [2.0])

    def test_write_5xx_is_unknown_and_not_retried(self):
        v, tr, sleeps = make([verr(500, "boom")], writes=True)
        with self.assertRaises(ServerError) as cm:
            v.http.post("/tests/t1/comments", {"text": "x"})
        self.assertTrue(cm.exception.uncertain)
        self.assertEqual((len(tr.calls), sleeps), (1, []))

    def test_write_503_not_retried(self):
        v, tr, _ = make([verr(503)], writes=True)
        with self.assertRaises(ServerError) as cm:
            v.http.post("/tests/t1/comments", {"text": "x"})
        self.assertEqual(len(tr.calls), 1)

    def test_write_transport_error_is_unknown_and_not_retried(self):
        v, tr, _ = make([TransportError("x")], writes=True)
        with self.assertRaises(VantaError) as cm:
            v.http.post("/tests/t1/comments", {"text": "x"})
        self.assertTrue(cm.exception.uncertain)
        self.assertEqual(len(tr.calls), 1)

    def test_write_4xx_not_uncertain(self):
        v, tr, _ = make([verr(400, "bad")], writes=True)
        with self.assertRaises(BadRequest) as cm:
            v.http.post("/tests/t1/comments", {"text": "x"})
        self.assertFalse(cm.exception.uncertain)

    def test_status_mapping(self):
        for status, cls in ((403, AccessDenied), (404, NotFound), (400, BadRequest), (409, Conflict), (413, BadRequest),
                            (422, BadRequest), (410, NotFound)):
            v, _, _ = make([verr(status, "m")])
            with self.assertRaises(cls):
                v.http.get("/tests")

    def test_other_status_is_generic(self):
        v, _, _ = make([verr(418, "teapot")])
        with self.assertRaises(VantaError) as cm:
            v.http.get("/tests")
        self.assertEqual(cm.exception.code, "vanta_error")

    def test_error_message_redacts_token_and_email(self):
        v, _, _ = make([verr(400, "bad token " + TOKEN + " for bob@example.test")])
        with self.assertRaises(BadRequest) as cm:
            v.http.get("/tests")
        self.assertNotIn(TOKEN, str(cm.exception))
        self.assertNotIn("bob@example.test", str(cm.exception))

    def test_error_body_shapes(self):
        for body in (b"<html>", b"[]", b'{"error": "plain"}', b'{"message": "m", "code": "C"}', b"\xff\xfe"):
            v, _, _ = make([(400, {}, body)])
            with self.assertRaises(BadRequest):
                v.http.get("/tests")

    def test_invalid_json(self):
        v, _, _ = make([(200, {}, b"{nope")])
        with self.assertRaises(InvalidResponse):
            v.http.get("/tests")

    def test_non_object_json(self):
        v, _, _ = make([(200, {}, b"[1]")])
        with self.assertRaises(InvalidResponse):
            v.http.get("/tests")

    def test_empty_body_ok(self):
        v, _, _ = make([empty(200)])
        self.assertEqual(v.http.get("/tests"), {})

    def test_response_too_large(self):
        v, _, _ = make([(200, {}, b"x" * 5000)], max_response_bytes=1024)
        with self.assertRaises(ResponseTooLarge):
            v.http.get("/tests")

    def test_token_provider_failures_are_sanitized(self):
        def boom(refresh=False):
            raise RuntimeError("secret " + TOKEN)
        v, tr, _ = make([], token=boom)
        with self.assertRaises(AuthRequired) as cm:
            v.http.get("/tests")
        self.assertNotIn(TOKEN, str(cm.exception))
        self.assertEqual(tr.calls, [])

    def test_provider_returning_nothing(self):
        v, _, _ = make([], token=lambda refresh=False: "")
        with self.assertRaises(AuthRequired):
            v.http.get("/tests")

    def test_no_provider(self):
        from tara_vanta import VantaConfig, create_vanta
        v = create_vanta(VantaConfig(enabled=True, granted_scopes=READ), transport=lambda *a, **k: None)
        with self.assertRaises(AuthRequired):
            v.http.get("/tests")

    def test_write_payload_is_json_with_header(self):
        v, tr, _ = make([jr({"id": "c1"})], writes=True)
        v.http.post("/documents/d1/comments", {"text": "hi"})
        self.assertEqual(tr.last["body"], {"text": "hi"})
        self.assertTrue(tr.last["headers"]["Content-Type"].startswith("application/json"))

    def test_multipart_upload_request(self):
        v, tr, _ = make([jr({"id": "u1"})], writes=True)
        v.http.post_multipart("/documents/d1/uploads", "a.pdf", b"%PDF-bytes", "application/pdf")
        c = tr.last
        self.assertTrue(c["headers"]["Content-Type"].startswith("multipart/form-data; boundary=tara"))
        self.assertIn(b'name="file"; filename="a.pdf"', c["raw"])
        self.assertIn(b"%PDF-bytes", c["raw"])

    def test_multipart_builder(self):
        body, ctype = build_multipart("a.txt", b"hello", "text/plain")
        boundary = ctype.split("boundary=")[1].encode()
        self.assertTrue(body.startswith(b"--" + boundary + b"\r\n"))
        self.assertTrue(body.endswith(b"\r\n--" + boundary + b"--\r\n"))
        self.assertIn(b"Content-Type: text/plain\r\n\r\nhello\r\n", body)


class UrllibTransport(unittest.TestCase):
    def test_redirects_disabled(self):
        import urllib.request
        captured = {}

        def fake_build(*handlers):
            captured["h"] = handlers
            op = mock.Mock()
            op.open.side_effect = __import__("urllib.error").error.URLError("x")
            return op
        with mock.patch.object(urllib.request, "build_opener", fake_build):
            with self.assertRaises(TransportError):
                urllib_transport("GET", B + "/tests", {}, 5, 100)
        h = captured["h"][0]()
        self.assertIsNone(h.redirect_request(None, None, 302, "Found", {}, "https://evil.test/"))

    def test_success_path(self):
        import urllib.request

        class Resp:
            status = 200
            headers = {"X": "y"}

            def read(self, n):
                return b"abc"[:n]

            def close(self):
                self.closed = True
        op = mock.Mock()
        op.open.return_value = Resp()
        with mock.patch.object(urllib.request, "build_opener", lambda *h: op):
            st, hd, body = urllib_transport("GET", B + "/tests", {}, 5, 100)
        self.assertEqual((st, hd, body), (200, {"X": "y"}, b"abc"))

    def test_http_error_returns_status(self):
        import io
        import urllib.error
        import urllib.request
        err = urllib.error.HTTPError(B + "/tests", 429, "Too Many", {"Retry-After": "3"}, io.BytesIO(b"{}"))
        op = mock.Mock()
        op.open.side_effect = err
        with mock.patch.object(urllib.request, "build_opener", lambda *h: op):
            st, hd, body = urllib_transport("GET", B + "/tests", {}, 5, 100)
        self.assertEqual((st, hd.get("Retry-After"), body), (429, "3", b"{}"))


if __name__ == "__main__":
    unittest.main()
