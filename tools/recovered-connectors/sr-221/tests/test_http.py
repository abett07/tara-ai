import unittest

from tara_notion import (AccessDenied, AuthRequired, BadRequest, DisallowedRequest, NotFound, NotionConfig,
                         NotionHTTP, RateLimited, ServerError, TransportError, classify, normalize_id, redact)
from tests.helpers import FAKE_TOKEN, P1, P2, FakeTransport, err, make, ok


class TestIds(unittest.TestCase):
    def test_normalize(self):
        self.assertEqual(normalize_id(P2), "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee")
        self.assertEqual(normalize_id(P1.upper()), P1)

    def test_invalid(self):
        for bad in ("", "abc", None, 5, P1 + "0", "../" + P1, "zzzzzzzz-2222-3333-4444-555555555555"):
            with self.assertRaises(ValueError):
                normalize_id(bad)


class TestAllowList(unittest.TestCase):
    def test_classify(self):
        self.assertEqual(classify("POST", "/v1/search"), "read")
        self.assertEqual(classify("POST", "/v1/databases/%s/query" % P1), "read")
        self.assertEqual(classify("GET", "/v1/pages/" + P1), "read")
        self.assertEqual(classify("POST", "/v1/pages"), "write")
        self.assertEqual(classify("PATCH", "/v1/pages/" + P1), "write")

    def test_refused(self):
        for m, p in [("DELETE", "/v1/blocks/" + P1), ("DELETE", "/v1/pages/" + P1), ("POST", "/v1/comments"),
                     ("GET", "/v1/pages/not-an-id"), ("GET", "/v2/pages/" + P1), ("PATCH", "/v1/blocks/" + P1),
                     ("POST", "/v1/databases"), ("PATCH", "/v1/databases/" + P1), ("GET", "/v1/pages/%s/../x" % P1)]:
            with self.assertRaises(DisallowedRequest, msg=(m, p)):
                classify(m, p)

    def test_write_flag_must_match(self):
        tools, tr, *_ = make([])
        with self.assertRaises(DisallowedRequest):
            tools.http.request("POST", "/v1/pages", body={})          # write endpoint without write=True
        with self.assertRaises(DisallowedRequest):
            tools.http.request("GET", "/v1/pages/" + P1, write=True)  # read endpoint with write=True
        self.assertEqual(tr.calls, [])

    def test_query_in_path_refused(self):
        tools, tr, *_ = make([])
        with self.assertRaises(DisallowedRequest):
            tools.http.request("GET", "/v1/pages/%s?x=1" % P1)


class TestRequest(unittest.TestCase):
    def test_headers_and_version(self):
        tools, tr, *_ = make([ok({"object": "page"})])
        tools.http.request("GET", "/v1/pages/" + P1)
        h = tr.calls[0]["headers"]
        self.assertEqual(h["Authorization"], "Bearer " + FAKE_TOKEN)
        self.assertEqual(h["Notion-Version"], "2022-06-28")
        self.assertTrue(tr.calls[0]["url"].startswith("https://api.notion.com/v1/pages/"))

    def test_no_token(self):
        for prov in (None, lambda: "", lambda: None, lambda: 1 / 0):
            tools, *_ = make([], token_provider=prov)
            with self.assertRaises(AuthRequired):
                tools.http.request("GET", "/v1/pages/" + P1)

    def test_provider_error_not_leaked(self):
        def prov():
            raise RuntimeError("boom " + FAKE_TOKEN)
        tools, *_ = make([], token_provider=prov)
        try:
            tools.http.request("GET", "/v1/pages/" + P1)
        except AuthRequired as e:
            self.assertNotIn(FAKE_TOKEN, str(e))

    def test_error_mapping(self):
        for status, cls in [(400, BadRequest), (401, AuthRequired), (403, AccessDenied), (404, NotFound)]:
            tools, *_ = make([err(status)])
            with self.assertRaises(cls):
                tools.http.request("GET", "/v1/pages/" + P1)

    def test_429_retry_after(self):
        tools, tr, sleeps, *_ = make([err(429, headers={"Retry-After": "7"}), ok({"a": 1})])
        self.assertEqual(tools.http.request("GET", "/v1/pages/" + P1), {"a": 1})
        self.assertEqual(len(tr.calls), 2)
        self.assertEqual(sleeps, [7.0])

    def test_retry_after_capped(self):
        tools, tr, sleeps, *_ = make([err(429, headers={"Retry-After": "9999"}), ok({})])
        tools.http.request("GET", "/v1/pages/" + P1)
        self.assertEqual(sleeps, [60.0])

    def test_429_exhausted(self):
        tools, tr, *_ = make([err(429)] * 4, max_retries=3)
        with self.assertRaises(RateLimited):
            tools.http.request("GET", "/v1/pages/" + P1)
        self.assertEqual(len(tr.calls), 4)

    def test_5xx_retry_read(self):
        tools, tr, *_ = make([err(503), err(502), ok({"ok": 1})])
        self.assertEqual(tools.http.request("GET", "/v1/pages/" + P1), {"ok": 1})

    def test_5xx_exhausted(self):
        tools, *_ = make([err(500)] * 4)
        with self.assertRaises(ServerError):
            tools.http.request("GET", "/v1/pages/" + P1)

    def test_transport_retry_then_fail(self):
        tools, tr, *_ = make([TransportError("x")] * 4)
        with self.assertRaises(TransportError):
            tools.http.request("GET", "/v1/pages/" + P1)
        self.assertEqual(len(tr.calls), 4)

    def test_write_not_retried_on_5xx_or_transport(self):
        tools, tr, *_ = make([err(500)])
        with self.assertRaises(ServerError) as c:
            tools.http.request("POST", "/v1/pages", body={}, write=True)
        self.assertTrue(c.exception.uncertain)
        self.assertEqual(len(tr.calls), 1)
        tools, tr, *_ = make([TransportError("x")])
        with self.assertRaises(TransportError) as c:
            tools.http.request("POST", "/v1/pages", body={}, write=True)
        self.assertTrue(c.exception.uncertain)
        self.assertEqual(len(tr.calls), 1)

    def test_write_retried_on_429(self):
        tools, tr, *_ = make([err(429), ok({"id": "x"})])
        self.assertEqual(tools.http.request("POST", "/v1/pages", body={}, write=True), {"id": "x"})

    def test_error_message_redacted(self):
        tools, *_ = make([err(400, message="bad Bearer abc.def and %s mail a@b.com" % FAKE_TOKEN)])
        try:
            tools.http.request("GET", "/v1/pages/" + P1)
        except BadRequest as e:
            self.assertNotIn(FAKE_TOKEN, str(e))
            self.assertNotIn("a@b.com", str(e))

    def test_bad_json(self):
        tools, *_ = make([ok(b"<html>")])
        with self.assertRaises(ServerError):
            tools.http.request("GET", "/v1/pages/" + P1)
        tools, *_ = make([ok([1, 2])])
        with self.assertRaises(ServerError):
            tools.http.request("GET", "/v1/pages/" + P1)

    def test_paginate(self):
        a = {"results": [1, 2], "has_more": True, "next_cursor": "c1"}
        b = {"results": [3], "has_more": False, "next_cursor": None}
        tools, tr, *_ = make([ok(a), ok(b)])
        res, cur = tools.http.paginate("GET", "/v1/blocks/%s/children" % P1, {"page_size": 100})
        self.assertEqual((res, cur), ([1, 2, 3], None))
        self.assertIn("start_cursor=c1", tr.calls[1]["url"])

    def test_paginate_post_and_limit(self):
        a = {"results": [1, 2], "has_more": True, "next_cursor": "c1"}
        tools, tr, *_ = make([ok(a)])
        res, cur = tools.http.paginate("POST", "/v1/search", body={"page_size": 2}, limit=2)
        self.assertEqual((res, cur), ([1, 2], "c1"))
        tools, tr, *_ = make([ok(a), ok(dict(a, next_cursor="c2")), ok({"results": [], "has_more": False})])
        tools.http.paginate("POST", "/v1/search", body={}, max_pages=2)
        self.assertEqual(len(tr.calls), 2)
        self.assertEqual(tr.calls[1]["body"]["start_cursor"], "c1")

    def test_redact_function(self):
        s = redact("Authorization: Bearer abcdef token=zzz secret_ABCDEFGHIJKLMN appr_xyz x@y.org", ["mysecretvalue"])
        for bad in ("abcdef", "zzz", "secret_ABCDEFGHIJKLMN", "appr_xyz", "x@y.org"):
            self.assertNotIn(bad, s)

    def test_config_repr_hides_token(self):
        self.assertNotIn(FAKE_TOKEN, repr(NotionConfig(token_provider=lambda: FAKE_TOKEN)))


if __name__ == "__main__":
    unittest.main()
